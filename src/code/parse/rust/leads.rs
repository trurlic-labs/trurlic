//! Which of a Rust file's paths are imports, of what kind and lead, by
//! what its first segment is where it stands ([`Setting::imports`]).
//!
//! A path leads into the crate when its first segment is `crate`,
//! `$crate`, `self` or `super`, or the name of a module the file declares
//! in the module the path stands in (`mod child;` then `child::f()`): a
//! dependency of its file, unresolvable where the child module's name may
//! be bound anew (`rebinding.rs`). Any other first name leads a path the
//! facts read over the tree for what it names alone, `std`, `core` and
//! `alloc` among them, as a dependency may take their names; `Self`, a
//! metavariable and a path in test code lead none. An `extern crate` is
//! an import of the crate's name alone, marked as one, that binds its
//! name, and `extern crate self` one of `crate`. A trailing `self` of a `use` list
//! is no step: `use a::{self}` imports `a`. A path in an attribute's
//! string is one, a doc comment's none, and `$crate` in a `macro_rules!`
//! body is one of the file that defines the macro. A `use` in a block or
//! among a macro's tokens binds nothing in the module, and is a re-export
//! where a visibility opens it among a macro's tokens.

use std::collections::{BTreeMap, BTreeSet};

use super::imports::Regions;
use super::paths::{End, Named, PathKind, Paths, Spelled};
use super::reading::{ExternCrate, Reading};
use super::rebinding::Rebinding;
use crate::code::index::{Binds, DefinitionKind, ImportKind, Lead, Role, ScopeId, Segment};
use crate::code::parse::tree_index::TreeIndex;

/// A path that is an import: its first and last segments' tokens, the
/// inline module it stands in, the role of its bytes, its kind and its
/// lead.
pub(super) struct Kept {
    pub(super) first: usize,
    pub(super) last: usize,
    pub(super) module: Option<ScopeId>,
    pub(super) role: Role,
    pub(super) kind: ImportKind,
    pub(super) lead: Lead,
    /// The segment of its first step where it is not its token's text:
    /// `crate` for `extern crate self`, which binds the crate's root.
    pub(super) root: Option<&'static str>,
}

/// The names of the modules each module of the file declares, by the
/// scope it stands in.
type Declared = BTreeMap<Option<ScopeId>, BTreeSet<String>>;

/// What a file's paths are read in: its reading and its paths, where its
/// test items and inline modules are, the modules it declares, and where
/// a child module's name may be bound anew.
pub(super) struct Setting<'r, 't> {
    reading: &'r Reading<'t>,
    paths: &'r Paths,
    regions: &'r Regions<'t>,
    declared: Declared,
    rebinding: Rebinding<'r>,
}

impl<'r, 't> Setting<'r, 't> {
    /// The setting of `paths`, those of `reading`, with `regions` and the
    /// modules `build` has defined.
    pub(super) fn of(
        reading: &'r Reading<'t>,
        paths: &'r Paths,
        regions: &'r Regions<'t>,
        build: &TreeIndex<'_>,
    ) -> Self {
        Self {
            reading,
            paths,
            regions,
            declared: declared(build),
            rebinding: Rebinding::of(&regions.bound),
        }
    }

    /// Each of the file's paths as an import or none, in their order,
    /// then each of its `extern crate`s.
    pub(super) fn imports(&self) -> Vec<Option<Kept>> {
        let paths = self.paths.named.iter().map(|named| self.kept(named));
        let crates = self.reading.crates.iter();
        paths
            .chain(crates.map(|named| self.extern_crate(named)))
            .collect()
    }

    /// `named` as an import, by what its first segment is; `None` where
    /// it names nothing a rule or an edge reads.
    fn kept(&self, named: &Named) -> Option<Kept> {
        let first = self.reading.tokens.get(named.first)?;
        let module = self.module_of(named)?;
        let lead = match Spelled::of(&first.text) {
            Spelled::Crate | Spelled::Current | Spelled::Parent => Lead::Crate,
            Spelled::Name(name) if self.declares(module, name) => {
                match self.rebinding.may_rebind(name, first.start, self.reading) {
                    true => Lead::Unresolvable,
                    false => Lead::Crate,
                }
            }
            Spelled::Name(name) => {
                if names_nothing(name) || self.regions.role_at(first.start) == Role::Test {
                    return None;
                }
                Lead::Name
            }
        };
        self.import(named, self.kind_of(named), lead)
    }

    /// `named`, an `extern crate`, as an import of the crate's name alone
    /// that binds its name or alias, `extern crate self` by `crate`;
    /// `None` in test code.
    fn extern_crate(&self, named: &ExternCrate<'_>) -> Option<Kept> {
        let module = self.scope_of(named.module)?;
        if self.regions.role_at(named.start) == Role::Test {
            return None;
        }
        let (lead, root) = match named.name {
            "self" => (Lead::Crate, Some("crate")),
            _ => (Lead::Name, None),
        };
        let tokens = &self.reading.tokens;
        let token = tokens.partition_point(|token| token.start < named.start);
        let at = tokens.get(token).filter(|t| t.start == named.start)?;
        let binds = match (&named.block, named.bound == named.name) {
            (Some(_), _) => Binds::Nothing,
            (None, true) => Binds::Last,
            (None, false) => Binds::Alias(named.bound.to_owned()),
        };
        (at.text == named.name).then_some(Kept {
            first: token,
            last: token,
            module,
            role: Role::Code,
            kind: ImportKind::ExternCrate(binds),
            lead,
            root,
        })
    }

    /// Whether the module of `module`'s scope declares a child `name`.
    fn declares(&self, module: Option<ScopeId>, name: &str) -> bool {
        let declared = self.declared.get(&module);
        declared.is_some_and(|names| names.contains(name))
    }

    /// `named` as an import of `kind` and `lead`: its last segment the one
    /// before a trailing `self`; `None` for a word alone in code.
    fn import(&self, named: &Named, kind: ImportKind, lead: Lead) -> Option<Kept> {
        let module = self.module_of(named)?;
        let reading = self.reading;
        let first = reading.tokens.get(named.first)?;
        let is_self = |at: usize| reading.tokens.get(at).is_some_and(|t| t.text == "self");
        let last = match is_self(named.last) && named.last != named.first {
            true => self.paths.before(named.last)?,
            false => named.last,
        };
        // A word alone in code is no path, `self` of `a::self` left out.
        if named.kind == PathKind::Code && last == named.first {
            return None;
        }
        Some(Kept {
            first: named.first,
            last,
            module,
            role: self.regions.role_at(first.start),
            kind,
            lead,
            root: None,
        })
    }

    /// The inline module `named` stands in, `None` for the file's own;
    /// `None` outside when that module has no scope.
    fn module_of(&self, named: &Named) -> Option<Option<ScopeId>> {
        let first = self.reading.tokens.get(named.first)?;
        self.scope_of(first.module)
    }

    /// The scope of `module`, an inline module of the reading's, `None`
    /// for the file's own; `None` outside when it has no scope.
    fn scope_of(&self, module: Option<usize>) -> Option<Option<ScopeId>> {
        match module {
            None => Some(None),
            Some(inline) => {
                let item = self.reading.modules.get(inline)?;
                Some(Some(*self.regions.modules.get(&item.start_byte())?))
            }
        }
    }

    /// The import kind of `named`, with what it binds if it is a `use` of
    /// the module.
    fn kind_of(&self, named: &Named) -> ImportKind {
        let binds = || match (binds(named, self.reading, self.paths), named.end) {
            (_, End::Glob) => Binds::Glob,
            (Some(_), End::Path) => Binds::Last,
            (Some(name), End::Alias(_)) => Binds::Alias(name.to_owned()),
            (None, End::Path | End::Alias(_)) => Binds::Nothing,
        };
        match named.kind {
            PathKind::Code => ImportKind::Code,
            PathKind::Use => ImportKind::Use(binds()),
            PathKind::Reexport => ImportKind::Reexport(binds()),
            PathKind::InMacro { exported: true } => ImportKind::Reexport(Binds::Nothing),
            PathKind::InBlock | PathKind::InMacro { exported: false } => {
                ImportKind::Use(Binds::Nothing)
            }
        }
    }
}

/// Whether `name`, leading a path, names nothing a rule reads: `Self`,
/// or a macro's metavariable.
fn names_nothing(name: &str) -> bool {
    name == "Self" || name.starts_with('$')
}

/// The names of the modules the file declares, `mod` items inline or in
/// a file of their own, by the scope they stand in: those `build` has
/// defined.
fn declared(build: &TreeIndex<'_>) -> Declared {
    let mut declared = Declared::new();
    for definition in build.definitions() {
        if definition.kind != DefinitionKind::Module {
            continue;
        }
        let Some(scope) = build.scopes.get(definition.scope) else {
            continue;
        };
        // A module's scope is its name alone; an impl's segment is none.
        if let [Segment::Name(name)] = scope.name.as_slice() {
            // clone: the names outlive the borrow of the scope tree, which
            // adding the steps takes.
            let names = declared.entry(scope.parent).or_default();
            names.insert(name.clone());
        }
    }
    declared
}

/// The name the `use` leaf `named` binds: its last segment, the segment
/// before a trailing `self`, or its alias; none for a glob or `as _`.
pub(super) fn binds<'r>(named: &Named, reading: &'r Reading<'_>, paths: &Paths) -> Option<&'r str> {
    let text = |at: usize| reading.tokens.get(at).map(|token| token.text.as_ref());
    let name = match named.end {
        End::Path if text(named.last) == Some("self") => text(paths.before(named.last)?),
        End::Path => text(named.last),
        End::Alias(alias) => text(alias),
        End::Glob => None,
    };
    name.filter(|name| *name != "_")
}
