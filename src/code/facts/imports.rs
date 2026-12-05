//! The imports between a tree's Rust files: each path a file's index
//! holds (`index::Import`) that leads into its crate resolved to the file
//! of the module it goes into, by name and path alone ([`Resolver`]).
//! What a path names, read from its first segment in rustc's order, is
//! `reading.rs`'s, over the same steps.
//!
//! The edge is an approximation by names and paths: no macro is expanded,
//! no type is inferred, no glob is followed, no `cfg` is evaluated. What
//! resolves is resolved by the rules [`Resolver`] states; what they cannot
//! settle is stated unresolved. Read by names and paths alone, they cannot
//! see, and so may resolve past or to another file than rustc:
//!
//! - what a derive or an attribute macro makes or rewrites in the item it
//!   marks: an item in its module, or a `use` an attribute macro on a
//!   function prepends to its body;
//! - an item in a block inside a field's type (`[u8; { struct x; .. }]`),
//!   which the walk of a file's items does not enter;
//! - which `cfg` branch is built: every branch's items and paths are read
//!   at once;
//! - a `self` or `super` path in a `macro_rules!` body, read from the
//!   module that defines the macro, where rustc reads it from each module
//!   that invokes it.
//!
//! Nor is a dependency read that no path into the crate spells where it
//! stands: a name an `extern crate` or a `use` led by a name binds, a path
//! a macro puts together from tokens handed to it (`$root::x`), a method
//! call or a field access.

use std::collections::{BTreeMap, BTreeSet};

use super::crates::Files;
use super::editions::FirstRead;
use super::held::{HeldNames, Holder};
use super::modules::{ModuleKey, Modules};
use super::packages::Packages;
use super::places::{ModulePath, ModulePaths, Place};
use crate::code::index::{Before, Binds, FileIndex, Import, ImportKind, Invocation, Lead, Role};
use crate::code::parse::{Led, lead};

/// The imports of one file into one file, or into none it resolves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileEdge<'i> {
    /// The file they resolve to; `None` for imports that do not resolve.
    pub(crate) to: Option<&'i str>,
    /// The imports that are dependencies of the file: every import but a
    /// re-export.
    pub(crate) imports: usize,
    /// The re-exports, `use`s a visibility opens, which are none.
    pub(crate) reexports: usize,
    /// Whether every one of them, dependency or re-export, is test code.
    pub(crate) test: bool,
}

/// The edges of each walked Rust file that imports anything, by its path:
/// its unresolved imports first, then its imports of each file in path
/// order. A macro it invokes by name alone is an import of the file that
/// defines it, unresolved where several do (`macros.rs`). `role` gives the
/// role of a file the tree makes test code whole.
pub(super) fn file_edges<'i>(
    resolver: &mut Resolver<'_, 'i>,
    role: impl Fn(&str) -> Role,
) -> BTreeMap<&'i str, Vec<FileEdge<'i>>> {
    let mut edges = BTreeMap::new();
    let files = resolver.files;
    for (&file, (_, index)) in files {
        let file_role = role(file);
        let mut tally: BTreeMap<Option<&str>, FileEdge<'_>> = BTreeMap::new();
        let mut add = |to, kind: &ImportKind, role: Role| {
            let empty = FileEdge {
                to,
                imports: 0,
                reexports: 0,
                test: true,
            };
            let test = role.or(file_role) == Role::Test;
            tally.entry(to).or_insert(empty).add(kind, test);
        };
        for import in &index.rust.imports {
            if let Some(to) = resolver.edge_target(file, import) {
                add(to, &import.kind, import.role);
            }
        }
        for invocation in &index.rust.invocations {
            if let Some(to) = resolver.invoked_target(file, invocation) {
                // An invocation is code that depends on the macro.
                add(to, &ImportKind::Code, invocation.role);
            }
        }
        if !tally.is_empty() {
            edges.insert(file, tally.into_values().collect());
        }
    }
    edges
}

/// An import of a file that resolves to no file: the line of its last
/// segment, and its path as spelled, a glob's ending `::*` and a macro
/// invoked by name alone ending `!`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct UnresolvedImport {
    pub(crate) line: usize,
    pub(crate) path: String,
}

impl<'i> Resolver<'_, 'i> {
    /// The imports of `file`, whose index is `index`, that its edges count
    /// unresolved ([`file_edges`]), by line, then path.
    pub(super) fn unresolved(
        &mut self,
        file: &'i str,
        index: &'i FileIndex,
    ) -> Vec<UnresolvedImport> {
        let mut unresolved = Vec::new();
        for import in &index.rust.imports {
            if self.edge_target(file, import) == Some(None) {
                let mut path = index.rust.spelled(import.last);
                if import.kind.is_glob() {
                    path.push_str("::*");
                }
                let line = import.line;
                unresolved.push(UnresolvedImport { line, path });
            }
        }
        for invocation in &index.rust.invocations {
            if self.invoked_target(file, invocation) == Some(None) {
                let path = format!("{}!", invocation.name);
                let line = invocation.line;
                unresolved.push(UnresolvedImport { line, path });
            }
        }
        unresolved.sort_unstable();
        unresolved
    }
}

impl FileEdge<'_> {
    /// Count one more import of `kind` in it, test code or not.
    const fn add(&mut self, kind: &ImportKind, test: bool) {
        // A re-export binds a name and is no dependency of its file.
        match kind {
            ImportKind::Code | ImportKind::Use(_) | ImportKind::ExternCrate(_) => self.imports += 1,
            ImportKind::Reexport(_) => self.reexports += 1,
        }
        self.test &= test;
    }
}

/// A step of a file's imports: the file and the step's place.
pub(super) type StepKey<'i> = (&'i str, usize);

/// Where a path has got to after one of its steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Position<'i> {
    /// Into a module, to be read on.
    Module(ModuleKey<'i>),
    /// Into `child`, a module whose name, `name`, the module above, `of`,
    /// also defines or binds as an item: the module where the path goes
    /// on; where it ends, the one file both are in, or none.
    ModuleOrItem {
        child: ModuleKey<'i>,
        of: ModuleKey<'i>,
        name: &'i str,
    },
    /// Into an item `file` defines, a type or not: what follows is the
    /// item's.
    Item { file: &'i str, types: bool },
    /// Nowhere it can follow.
    Unresolved,
}

/// What a path names after one of its steps, as `reading.rs` states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Naming<'i> {
    /// Nothing yet: the steps reached a module, where they go on or end.
    Open,
    /// This file, whatever follows.
    File(&'i str),
    /// A name out of the crate, whatever follows.
    Outward(&'i str),
    /// One of several files the reading cannot choose between, whatever
    /// follows.
    OneOf(Candidates<'i>),
    /// Nothing it can tell, whatever follows.
    Unknown,
}

/// Where the files a path may name lie, where they are several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Candidates<'i> {
    /// The files that hold this module as `cfg` twins, of which a build
    /// holds one.
    Holders(ModuleKey<'i>),
    /// The files that export a macro of `name` to the root module of the
    /// crate of `root` (`macros.rs`).
    Exported { root: &'i str, name: &'i str },
}

/// What a step reaches: its position and what its path names so far. A
/// position no path can follow, or an item, names a file or is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct At<'i> {
    pub(super) position: Position<'i>,
    pub(super) naming: Naming<'i>,
}

impl At<'_> {
    /// Where a step that reaches nothing is.
    pub(super) const NOWHERE: Self = Self {
        position: Position::Unresolved,
        naming: Naming::Unknown,
    };
}

/// What a step gives: what it reaches; the step it needs reached first,
/// and what it reaches should that step close a cycle; or the module
/// whose names a glob brings, to be gathered first.
pub(super) enum Advance<'i> {
    Known(At<'i>),
    Needs { step: StepKey<'i>, cycle: At<'i> },
    Brought(ModuleKey<'i>),
}

/// What a reading needs done before it goes on: a step reached, or what a
/// glob into a module brings gathered.
#[derive(Debug, Clone, Copy)]
pub(super) enum Pending<'i> {
    Step(StepKey<'i>),
    Gather(ModuleKey<'i>),
}

impl<'i> From<Pending<'i>> for Advance<'i> {
    fn from(pending: Pending<'i>) -> Self {
        match pending {
            Pending::Step(step) => Self::Needs {
                step,
                cycle: At::NOWHERE,
            },
            Pending::Gather(module) => Self::Brought(module),
        }
    }
}

/// What a glob into a module brings, as a reading of names reads it: each
/// name the module holds as a module, a type or a binding, and whether a
/// file of it may bind any name.
#[derive(Debug, Default)]
pub(super) struct Brought<'i> {
    pub(super) names: BTreeSet<&'i str>,
    pub(super) opaque: bool,
}

/// What a segment is in a module, as [`Resolver`] states.
#[derive(Debug, Clone, Copy)]
pub(super) enum Meaning<'i> {
    /// The module `crate`, `self` or `super` leads to.
    Led(ModuleKey<'i>),
    /// `super` above the root.
    AboveRoot,
    /// A module the module declares that no file holds: one outside the
    /// walk, missing, or claimed by two files.
    Hollow,
    /// A macro's metavariable but `$crate`, which names nothing.
    Metavariable,
    /// A child module whose name the module neither defines nor binds as
    /// an item, nor may.
    Child(ModuleKey<'i>),
    /// A child module whose name the module also defines or binds, or may,
    /// as an item.
    ModuleOrItem(ModuleKey<'i>),
    /// A name past the modules.
    Name(Held<'i>),
}

/// What a module holds of a name as an item, a `use` into the crate
/// binding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Held<'i> {
    /// Defined by the holders of one file, or of several (`None`).
    Defined(Option<&'i str>),
    /// Bound by the one `use` whose last step this is.
    Bound(StepKey<'i>),
    /// Bound by several `use`s: the one file that holds them all, or none.
    BoundSeveral(Option<&'i str>),
    /// Neither defined nor bound.
    Neither,
}

/// What a resolver reads a path's first segment for.
#[derive(Debug, Clone, Copy)]
pub(super) enum Reader<'t, 'i> {
    /// Where an edge goes: as any next segment, in the module it stands
    /// in.
    Edges,
    /// What it names, in rustc's order (`reading.rs`), the crates its
    /// code names out of its own by these packages.
    Names(&'t Packages<'i>),
}

/// The modules of a tree's Rust files, what each defines and binds, and
/// what each step resolved so far reaches.
///
/// A path starts in the module it stands in. `crate` (or `$crate`) leads
/// to the root module of the importing file's root directory, `self` to
/// the module, `super` to the one above (`lead`). Each next segment goes
/// into a module below, the longest prefix that is a module winning, an
/// inline module resolving to the file that holds it. At a path's last
/// segment, a child module whose name the module also defines or binds as
/// an item, or may bind by a glob `use` or a macro invocation as an item,
/// could be either. So the path is unresolved there, but where module and
/// item are in one file; with more segments after it, it is the module,
/// and a glob's path is the module. Past the modules, a name the module
/// defines (an item, an enum's variant and an associated item after it
/// alike) ends at the module's file, and so does one a `use` led by a name
/// binds there, as of another crate, which no edge follows. A name a
/// crate's root module neither
/// defines nor binds ends at the file whose `#[macro_export]` macro of
/// the name puts it there (`macros.rs`). A name the module binds by a `use`
/// into the crate, with a visibility or not, goes where that `use`'s path
/// goes, so re-exports are followed through chains, each step resolved
/// once and a cycle ended as unresolved.
///
/// An import does not resolve when:
///
/// - its file is at no module path, or it stands in a module declared
///   inside an item;
/// - `super` goes above the root;
/// - a name is neither a module nor defined nor bound once: a macro-made
///   item, a glob-imported name, a binding the index does not hold, a
///   macro's metavariable, a macro several files export to the root;
/// - a module's file is at no one place;
/// - its last segment is both a child module and an item (above);
/// - it ends at a module, or at a name, that more than one file holds:
///   the root of a library and a binary sharing a directory, `cfg` twins;
/// - the index holds it unresolvable: a path led by a child module's name
///   where that name may be bound anew (`parse/rust/rebinding.rs`).
pub(super) struct Resolver<'t, 'i> {
    pub(super) files: &'t Files<'i>,
    pub(super) paths: &'t ModulePaths<'i>,
    pub(super) modules: &'t Modules<'i>,
    pub(super) places: &'t BTreeMap<&'i str, Place<'i>>,
    /// What the holders of the modules define and bind, as the resolver
    /// reads it.
    pub(super) names: &'t HeldNames<'i>,
    pub(super) reader: Reader<'t, 'i>,
    /// The first steps the edition of their crate reads apart
    /// (`editions.rs`).
    pub(super) first_reads: &'t BTreeMap<StepKey<'i>, FirstRead>,
    /// What each step resolved so far reaches. A step a binding ends at
    /// is read by every path through it, of whichever file: its position
    /// is each one's, its naming only that of a path of its own file.
    pub(super) reached: BTreeMap<StepKey<'i>, At<'i>>,
    /// What a glob into each module read so far brings, each gathered
    /// once however many globs and paths read it.
    pub(super) brought: BTreeMap<ModuleKey<'i>, Brought<'i>>,
    /// How many times the names a glob brings were gathered: the measure
    /// of [`Resolver::brought`]'s work.
    pub(super) gathered: usize,
}

impl<'t, 'i> Resolver<'t, 'i> {
    /// A resolver over `files` at `places`, with `paths`, `modules` and
    /// `names`, what their holders define and bind, whose first segments
    /// are read by `reader`, as `names` was gathered, and by the editions
    /// of their crates where `first_reads` holds them.
    pub(super) fn of(
        (files, places): (&'t Files<'i>, &'t BTreeMap<&'i str, Place<'i>>),
        paths: &'t ModulePaths<'i>,
        (modules, names): (&'t Modules<'i>, &'t HeldNames<'i>),
        reader: Reader<'t, 'i>,
        first_reads: &'t BTreeMap<StepKey<'i>, FirstRead>,
    ) -> Self {
        Self {
            files,
            paths,
            modules,
            places,
            names,
            reader,
            first_reads,
            reached: BTreeMap::new(),
            brought: BTreeMap::new(),
            gathered: 0,
        }
    }

    /// The file of the edge `import`, an import of `file`, is one of,
    /// `Some(None)` where it does not resolve; `None` for a path led by a
    /// name, which no edge holds.
    fn edge_target(&mut self, file: &'i str, import: &Import) -> Option<Option<&'i str>> {
        match (self.lead_of(file, import), &import.kind) {
            (Lead::Name, _) => None,
            (Lead::Unresolvable, _) => Some(None),
            (Lead::Crate, ImportKind::Use(Binds::Glob) | ImportKind::Reexport(Binds::Glob)) => {
                Some(self.glob_target(file, import.last))
            }
            (
                Lead::Crate,
                ImportKind::Code
                | ImportKind::Use(_)
                | ImportKind::Reexport(_)
                | ImportKind::ExternCrate(_),
            ) => Some(self.target(file, import.last)),
        }
    }

    /// The file of the edge `invocation`, a macro `file` invokes by name
    /// alone, is one of: the one file of its crates that defines the
    /// macro, `Some(None)` where several do (`Macros::invoked`); `None`
    /// where none does, which no edge holds.
    fn invoked_target(&self, file: &str, invocation: &'i Invocation) -> Option<Option<&'i str>> {
        match self.names.macros.invoked(file, &invocation.name).as_slice() {
            [] => None,
            [to] => Some(Some(*to)),
            [_, _, ..] => Some(None),
        }
    }

    /// The file the import of `file` whose last step is `last` resolves
    /// to; `None` when it does not resolve.
    fn target(&mut self, file: &'i str, last: usize) -> Option<&'i str> {
        let position = self.reach((file, last)).position;
        self.file_of(position)
    }

    /// The file the glob of the import of `file` whose last step is `last`
    /// takes its names from: a module, whatever item of its name the
    /// module above holds, as only a module or an enum is globbed.
    fn glob_target(&mut self, file: &'i str, last: usize) -> Option<&'i str> {
        match self.reach((file, last)).position {
            Position::Module(module) | Position::ModuleOrItem { child: module, .. } => {
                self.only_file(module)
            }
            Position::Item { file, .. } => Some(file),
            Position::Unresolved => None,
        }
    }

    /// The one file that holds `module`; `None` when several do.
    pub(super) fn only_file(&self, module: ModuleKey<'i>) -> Option<&'i str> {
        only(self.holders_of(module).iter().map(|(file, _)| *file))
    }

    /// What a path that ends in `module` names: its one file, one of the
    /// files that hold it as `cfg` twins, or nothing it can tell where no
    /// file holds it.
    pub(super) fn naming_of(&self, module: ModuleKey<'i>) -> Naming<'i> {
        let holders = self.holders_of(module);
        match only(holders.iter().map(|(file, _)| *file)) {
            Some(file) => Naming::File(file),
            None if holders.is_empty() => Naming::Unknown,
            None => Naming::OneOf(Candidates::Holders(module)),
        }
    }

    /// The holders of `module`.
    pub(super) fn holders_of(&self, module: ModuleKey<'i>) -> &'t [Holder<'i>] {
        let modules = self.modules;
        modules.holders.get(&module).map_or(&[][..], Vec::as_slice)
    }

    /// What the step `key` reaches, each step it needs reached first from
    /// an explicit stack, each once, and what a glob into each module
    /// brings gathered once; a step that needs one still being resolved
    /// closes a cycle.
    pub(super) fn reach(&mut self, key: StepKey<'i>) -> At<'i> {
        let mut stack = vec![key];
        let mut open = BTreeSet::from([key]);
        // What the step last taken off the stack reaches: `key`'s once
        // the stack is empty, as `key` is at its bottom.
        let mut last = At::NOWHERE;
        while let Some(&top) = stack.last() {
            let needs = match self.reached.get(&top) {
                Some(at) => Err(*at),
                None => match self.advance(top) {
                    Advance::Known(at) => Err(at),
                    Advance::Needs { step, cycle } if open.contains(&step) => Err(cycle),
                    Advance::Needs { step, .. } => Ok(step),
                    Advance::Brought(target) => {
                        let brought = self.gather(target);
                        self.gathered += 1;
                        self.brought.insert(target, brought);
                        continue;
                    }
                },
            };
            match needs {
                Ok(step) => {
                    stack.push(step);
                    open.insert(step);
                }
                Err(at) => {
                    last = at;
                    self.reached.insert(top, last);
                    stack.pop();
                    open.remove(&top);
                }
            }
        }
        last
    }

    /// What the step `key` reaches, from what the step before it reached.
    fn advance(&self, (file, at): StepKey<'i>) -> Advance<'i> {
        let Some(step) = self
            .files
            .get(file)
            .and_then(|(_, index)| index.rust.steps.get(at))
        else {
            return Advance::Known(At::NOWHERE);
        };
        let (module, naming) = match step.before {
            Before::Start(scope) => {
                let module = self.modules.of.get(&(file, scope)).copied();
                if let Some(read) = self.first_reads.get(&(file, at)) {
                    return self.by_edition(*read, (file, at), module, &step.segment);
                }
                return match (self.reader, module) {
                    (Reader::Edges, Some(module)) => {
                        self.next(file, module, Naming::Open, &step.segment)
                    }
                    (Reader::Edges, None) => Advance::Known(At::NOWHERE),
                    (Reader::Names(_), _) => self.first((file, at), module, &step.segment),
                };
            }
            Before::Step(before) => {
                let Some(reached) = self.reached.get(&(file, before)) else {
                    let step = (file, before);
                    let cycle = At::NOWHERE;
                    return Advance::Needs { step, cycle };
                };
                match reached.position {
                    Position::Module(module) | Position::ModuleOrItem { child: module, .. } => {
                        (module, reached.naming)
                    }
                    Position::Item { .. } | Position::Unresolved => {
                        return Advance::Known(*reached);
                    }
                }
            }
        };
        self.next(file, module, naming, &step.segment)
    }

    /// What `segment` in `module` reaches, as [`Resolver`] states, in a
    /// path of `file` that names `naming` before it: a path that names a
    /// file or is unknown before a step stays so after it.
    pub(super) fn next(
        &self,
        file: &'i str,
        module: ModuleKey<'i>,
        naming: Naming<'i>,
        segment: &'i str,
    ) -> Advance<'i> {
        let open = |own: Naming<'i>| match naming {
            Naming::Open => own,
            Naming::File(_) | Naming::Outward(_) | Naming::OneOf(_) | Naming::Unknown => naming,
        };
        match self.step_into(file, module, segment) {
            Ok((position, own)) => Advance::Known(At {
                position,
                naming: open(own),
            }),
            Err(binding) => Advance::Needs {
                step: binding,
                cycle: At {
                    position: Position::Unresolved,
                    naming: open(through(file, binding, Naming::Unknown)),
                },
            },
        }
    }

    /// Where `segment` in `module` goes in a path of `file`, and what it
    /// names there; `Err` with the step of a binding not yet reached. A
    /// name one file of the module defines and another binds names one of
    /// the two, `cfg` twins.
    fn step_into(
        &self,
        file: &'i str,
        module: ModuleKey<'i>,
        segment: &'i str,
    ) -> Result<(Position<'i>, Naming<'i>), StepKey<'i>> {
        Ok(match self.meaning(module, segment) {
            Meaning::Led(led) => (Position::Module(led), Naming::Open),
            Meaning::AboveRoot | Meaning::Metavariable | Meaning::Hollow => {
                (Position::Unresolved, Naming::Unknown)
            }
            Meaning::Child(child) => (Position::Module(child), Naming::Open),
            Meaning::ModuleOrItem(child) => {
                let (of, name) = (module, segment);
                (Position::ModuleOrItem { child, of, name }, Naming::Open)
            }
            Meaning::Name(Held::Defined(holder)) => self.defined(module, segment, holder),
            Meaning::Name(Held::Bound(binding)) => {
                let bound = self.reached.get(&binding).ok_or(binding)?;
                (bound.position, through(file, binding, bound.naming))
            }
            Meaning::Name(Held::BoundSeveral(holder)) => {
                let naming = match holder {
                    Some(holder) if holder == file => Naming::Unknown,
                    Some(holder) => Naming::File(holder),
                    None => Naming::OneOf(Candidates::Holders(module)),
                };
                (Position::Unresolved, naming)
            }
            Meaning::Name(Held::Neither) => self.neither(module, segment),
        })
    }

    /// Where `segment`, which `module` neither defines nor binds, goes,
    /// and what it names: in a crate's root module, the file whose
    /// `#[macro_export]` macro of the name puts it there, or one of them
    /// (`Macros::exported`); else what a path that ends in `module` names.
    fn neither(&self, module: ModuleKey<'i>, segment: &'i str) -> (Position<'i>, Naming<'i>) {
        let (root, path) = module;
        let exported = match path == ModulePath::ROOT {
            true => self.names.macros.exported(root, segment),
            false => Vec::new(),
        };
        match exported.as_slice() {
            [] => (Position::Unresolved, self.naming_of(module)),
            [file] => (Position::Item { file, types: false }, Naming::File(file)),
            [_, _, ..] => {
                let candidates = Candidates::Exported {
                    root,
                    name: segment,
                };
                (Position::Unresolved, Naming::OneOf(candidates))
            }
        }
    }

    /// Where `segment`, which `module` defines in its file `holder` or in
    /// several (`None`), goes, and what it names: the item, named by its
    /// file; where several files of the module define or bind it, one of
    /// them, `cfg` twins.
    fn defined(
        &self,
        module: ModuleKey<'i>,
        segment: &'i str,
        holder: Option<&'i str>,
    ) -> (Position<'i>, Naming<'i>) {
        let Some(holder) = holder else {
            return (
                Position::Unresolved,
                Naming::OneOf(Candidates::Holders(module)),
            );
        };
        let types = self.is_type(module, segment);
        let position = Position::Item {
            file: holder,
            types,
        };
        match self.bound_elsewhere(module, segment, holder) {
            true => (position, Naming::OneOf(Candidates::Holders(module))),
            false => (position, Naming::File(holder)),
        }
    }

    /// What `segment` is in `module`, as [`Resolver`] states.
    pub(super) fn meaning(&self, module: ModuleKey<'i>, segment: &'i str) -> Meaning<'i> {
        let (root, path) = module;
        let parent = |(root, path): ModuleKey<'i>| Some((root, self.paths.parent(path)?));
        match lead(segment, module, (root, ModulePath::ROOT), parent) {
            Led::Module(led) => return Meaning::Led(led),
            Led::AboveRoot => return Meaning::AboveRoot,
            Led::Name => {}
        }
        if segment.starts_with('$') {
            return Meaning::Metavariable;
        }
        let child = self.paths.find(path, segment).map(|child| (root, child));
        let child = child.filter(|child| self.modules.holders.contains_key(child));
        // The item a module's name also is waits for the path's end: a
        // segment with more after it is the module, as a `use`'s own first
        // segment is.
        match (child, self.held(module, segment)) {
            (Some(child), Held::Neither) if !self.opaque(module) => Meaning::Child(child),
            (Some(child), _) => Meaning::ModuleOrItem(child),
            (None, Held::Neither) if self.declares(module, segment) => Meaning::Hollow,
            (None, held) => Meaning::Name(held),
        }
    }

    /// Whether a holder of `module` may bind any name, by a glob `use`
    /// into the crate or a macro invocation as an item.
    pub(super) fn opaque(&self, module: ModuleKey<'i>) -> bool {
        let names = &self.names;
        let mut holders = self.holders_of(module).iter();
        holders.any(|holder| names.opaque.contains(holder))
    }

    /// Whether a holder of `module` declares `name` as a module and as
    /// nothing else.
    fn declares(&self, module: ModuleKey<'i>, name: &'i str) -> bool {
        let defined = |&(file, scope): &Holder<'i>| {
            let names = &self.names;
            names.defined.get(&(file, scope, name))
        };
        let mut holders = self.holders_of(module).iter();
        holders.any(|holder| defined(holder) == Some(&false))
    }

    /// Whether a holder of `module` defines `name` as a type.
    pub(super) fn is_type(&self, module: ModuleKey<'i>, name: &'i str) -> bool {
        let types = &self.names.types;
        let mut holders = self.holders_of(module).iter();
        holders.any(|&(file, scope)| types.contains(&(file, scope, name)))
    }

    /// Whether a `use` of a file of `module`'s other than `holder` binds
    /// `name`, which `holder` defines.
    pub(super) fn bound_elsewhere(
        &self,
        module: ModuleKey<'i>,
        name: &'i str,
        holder: &'i str,
    ) -> bool {
        let names = &self.names;
        let mut other = self
            .holders_of(module)
            .iter()
            .filter(|(file, _)| *file != holder);
        other.any(|&(file, scope)| {
            let key = (file, scope, name);
            names.bound.contains_key(&key) || names.bound_by_name.contains_key(&key)
        })
    }

    /// The one file a path that ends at `position` resolves to; `None`
    /// when it resolves to none. A path that ends at a module and an item
    /// of one name resolves where both are in one file.
    fn file_of(&mut self, position: Position<'i>) -> Option<&'i str> {
        match position {
            Position::Item { file, .. } => Some(file),
            Position::Module(module) => self.only_file(module),
            Position::ModuleOrItem { child, of, name } => {
                let module_file = self.only_file(child)?;
                let item_file = match self.held(of, name) {
                    Held::Defined(file) => file,
                    Held::Bound(binding) => match self.reach(binding).position {
                        Position::Item { file, .. } => Some(file),
                        Position::Module(module) => self.only_file(module),
                        Position::ModuleOrItem { .. } | Position::Unresolved => None,
                    },
                    Held::BoundSeveral(_) | Held::Neither => None,
                };
                (item_file == Some(module_file)).then_some(module_file)
            }
            Position::Unresolved => None,
        }
    }

    /// What `module` holds of `name` as an item: the file of the item it
    /// defines, or the `use` into the crate that binds it, a module it
    /// declares alone being neither. A name more than one file defines,
    /// or more than one `use` binds, has no one place.
    pub(super) fn held(&self, module: ModuleKey<'i>, name: &'i str) -> Held<'i> {
        let names = &self.names;
        let holders = self.holders_of(module);
        let key = |&(file, scope): &Holder<'i>| (file, scope, name);
        let defines = |holder: &Holder<'i>| names.defined.get(&key(holder)) == Some(&true);
        let items: Vec<&str> = holders.iter().filter(|h| defines(h)).map(|h| h.0).collect();
        if !items.is_empty() {
            return Held::Defined(only(items.into_iter()));
        }
        let bindings: Vec<StepKey<'i>> = holders
            .iter()
            .flat_map(|holder| {
                let lasts = names.bound.get(&key(holder));
                let lasts = lasts.map_or(&[][..], Vec::as_slice);
                lasts.iter().map(|last| (holder.0, *last))
            })
            .collect();
        match bindings.as_slice() {
            [] => Held::Neither,
            [binding] => Held::Bound(*binding),
            [_, _, ..] => Held::BoundSeveral(only(bindings.iter().map(|(file, _)| *file))),
        }
    }
}

/// What a path of `file` names through `binding`, whose own path names
/// `bound`: a binding of another file is the name as written, the file
/// that holds it; one of `file` is followed as the path is.
pub(super) fn through<'i>(file: &str, binding: StepKey<'i>, bound: Naming<'i>) -> Naming<'i> {
    match binding.0 == file {
        true => bound,
        false => Naming::File(binding.0),
    }
}

/// The one file `files` name, however often; `None` for none or several.
pub(super) fn only<'f>(files: impl Iterator<Item = &'f str>) -> Option<&'f str> {
    let files: BTreeSet<&str> = files.collect();
    let mut files = files.into_iter();
    files.next().filter(|_| files.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::super::tree::CodeTree;
    use crate::code::testing::facts;

    /// The edges of each file of `files`, as the tree spells them.
    fn imports_of(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        CodeTree::of(&facts, []).spelled_imports()
    }

    #[test]
    fn a_pub_use_is_a_re_export_apart_and_a_path_through_it_reaches_the_file_defining_the_item() {
        let files = [
            ("Cargo.toml", "[package]\nedition = \"2021\"\n"),
            (
                "src/lib.rs",
                "mod model;\nmod store;\nmod user;\npub(crate) use store::Store;\n",
            ),
            ("src/model.rs", "pub struct Anchor;\n"),
            (
                "src/store/mod.rs",
                "mod format;\npub(crate) use format::Store;\npub use crate::model::Anchor;\n",
            ),
            ("src/store/format.rs", "pub struct Store;\n"),
            (
                "src/user.rs",
                "use crate::Store;\nfn f(a: crate::store::Anchor) -> crate::store::format::Store { a }\n",
            ),
        ];

        assert_eq!(
            imports_of(&files),
            [
                "src/lib.rs -> src/store/format.rs 0 re-exports 1",
                "src/store/mod.rs -> src/model.rs 0 re-exports 1",
                "src/store/mod.rs -> src/store/format.rs 0 re-exports 1",
                "src/user.rs -> src/model.rs 1",
                "src/user.rs -> src/store/format.rs 2",
            ]
        );
    }

    #[test]
    fn a_variant_or_an_associated_item_past_a_module_is_an_import_of_the_module_s_file() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod model;\nmod user;\n"),
            (
                "src/model.rs",
                "pub enum Kind { A }\nimpl Kind { pub fn new() -> Self { Self::A } }\n",
            ),
            (
                "src/user.rs",
                "fn f() { crate::model::Kind::A; crate::model::Kind::new(); }\n",
            ),
        ];

        assert_eq!(imports_of(&files), ["src/user.rs -> src/model.rs 2"]);
    }

    #[test]
    fn a_last_segment_both_a_child_module_and_an_item_is_unresolved_and_a_middle_one_the_module() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod index;\nmod dispatch;\nmod user;\npub(crate) use dispatch::index;\n",
            ),
            ("src/index.rs", "pub struct Thing;\n"),
            ("src/dispatch.rs", "pub fn index() {}\n"),
            (
                "src/user.rs",
                "fn f() { crate::index(); crate::index::Thing; }\n",
            ),
        ];

        assert_eq!(
            imports_of(&files),
            [
                "src/lib.rs -> src/dispatch.rs 0 re-exports 1",
                "src/user.rs -> ? 1",
                "src/user.rs -> src/index.rs 1",
            ]
        );
    }

    #[test]
    fn a_child_module_whose_name_may_be_bound_anew_is_unresolved() {
        let files = [
            ("Cargo.toml", "[package]\nedition = \"2021\"\n"),
            (
                "src/lib.rs",
                "mod x;\nmod y;\nmod c;\nmod d;\n\
                 pub fn f() { use crate::y::*; x::g(); }\n\
                 pub fn h() { mod x { pub fn g() {} } x::g(); }\n\
                 pub fn k() { use crate::y::x; x(); x::g(); }\n",
            ),
            ("src/x.rs", "pub fn g() {}\n"),
            ("src/y.rs", "pub mod x { pub fn g() {} }\npub fn x() {}\n"),
            (
                "src/c.rs",
                "mod w;\nmod v;\nuse v::*;\npub fn f() { self::w(); self::w::T; }\n",
            ),
            ("src/c/w.rs", "pub struct T;\n"),
            ("src/c/v.rs", "pub fn w() {}\n"),
            (
                "src/d.rs",
                "mod x;\nmake!(x);\npub fn f() { self::x(); self::x::g(); }\n",
            ),
            ("src/d/x.rs", "pub fn g() {}\n"),
        ];

        assert_eq!(
            imports_of(&files),
            [
                "src/c.rs -> ? 1",
                "src/c.rs -> src/c/v.rs 1",
                "src/c.rs -> src/c/w.rs 1",
                "src/d.rs -> ? 1",
                "src/d.rs -> src/d/x.rs 1",
                "src/lib.rs -> ? 3",
                "src/lib.rs -> src/y.rs 2",
            ]
        );
    }

    #[test]
    fn a_path_through_a_macros_metavariable_never_resolves() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod x;\nmacro_rules! reach { ($m:ident) => { crate::$m::g(); crate::x::g() } }\n",
            ),
            ("src/x.rs", "pub fn g() {}\n"),
        ];

        assert_eq!(
            imports_of(&files),
            ["src/lib.rs -> ? 1", "src/lib.rs -> src/x.rs 1"]
        );
    }

    #[test]
    fn a_use_in_a_block_binds_no_name_of_its_module() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod a;\nmod b;\nmod user;\nuse crate::b::*;\nfn f() { use crate::a::X; }\n",
            ),
            ("src/a.rs", "pub struct X;\n"),
            ("src/b.rs", "pub struct X;\n"),
            ("src/user.rs", "use super::X;\n"),
        ];

        assert_eq!(
            imports_of(&files),
            [
                "src/lib.rs -> src/a.rs 1",
                "src/lib.rs -> src/b.rs 1",
                "src/user.rs -> ? 1",
            ]
        );
    }

    #[test]
    fn an_import_that_does_not_resolve_is_kept_as_unresolved() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod made;\nmod glob;\nmod model;\nmod twice;\n#[path = \"twice.rs\"]\nmod again;\n\
                 mod cycle;\nmod user;\nfn f() { super::above(); }\n",
            ),
            ("src/main.rs", "fn main() {}\n"),
            (
                "src/made.rs",
                "macro_rules! make { ($n:ident) => { pub struct $n; } }\nmake!(Made);\n",
            ),
            ("src/glob.rs", "pub use crate::model::*;\n"),
            ("src/model.rs", "pub struct Anchor;\n"),
            ("src/twice.rs", "pub fn x() {}\n"),
            (
                "src/cycle.rs",
                "pub use self::b as c;\npub use self::c as b;\n",
            ),
            (
                "src/user.rs",
                "use super::*;\nfn f() {\n    crate::made::Made;\n    crate::glob::Anchor;\n    \
                 crate::twice::x();\n    crate::cycle::c;\n    crate::model::Anchor;\n}\n",
            ),
            ("src/stray.rs", "use crate::model::Anchor;\n"),
        ];

        assert_eq!(
            imports_of(&files),
            [
                "src/cycle.rs -> ? 0 re-exports 2",
                "src/glob.rs -> src/model.rs 0 re-exports 1",
                "src/lib.rs -> ? 1",
                "src/stray.rs -> ? 1",
                "src/user.rs -> ? 5",
                "src/user.rs -> src/model.rs 1",
            ]
        );
    }

    #[test]
    fn an_import_in_test_code_is_flagged_and_an_edge_is_test_code_when_every_import_behind_it_is() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod a;\nmod b;\nmod c;\n"),
            (
                "src/a.rs",
                "use crate::b::B;\n#[cfg(test)]\nmod tests {\n    use crate::c::C;\n    use crate::b::B;\n}\n",
            ),
            (
                "src/b.rs",
                "pub struct B;\n#[test]\nfn t() { crate::c::C; }\n#[cfg(test)]\nmod tests;\n",
            ),
            ("src/b/tests.rs", "use super::B;\n"),
            ("src/c.rs", "pub struct C;\n"),
        ];

        assert_eq!(
            imports_of(&files),
            [
                "src/a.rs -> src/b.rs 2",
                "src/a.rs -> src/c.rs 1 test",
                "src/b.rs -> src/c.rs 1 test",
                "src/b/tests.rs -> src/b.rs 1 test",
            ]
        );
    }

    #[test]
    fn a_chain_of_reexports_through_every_file_is_followed_once_for_all_its_importers() {
        // Each file re-exports the next one's item and imports it from the
        // first: a walk of the chain per import would be quadratic.
        let count = 10_000;
        let declared: String = (0..=count).map(|n| format!("mod m{n};\n")).collect();
        let texts: Vec<String> = (0..count)
            .map(|n| {
                format!(
                    "pub use crate::m{}::X;\nfn f() {{ crate::m0::X; }}\n",
                    n + 1
                )
            })
            .collect();
        let names: Vec<String> = (0..=count).map(|n| format!("src/m{n}.rs")).collect();
        let mut files = vec![
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", declared.as_str()),
        ];
        files.extend(
            names
                .iter()
                .map(String::as_str)
                .zip(texts.iter().map(String::as_str)),
        );
        files.push((names[count].as_str(), "pub struct X;\n"));

        let imports = imports_of(&files);

        let last = format!(" -> {} 1 re-exports 1", names[count]);
        assert_eq!(imports.len(), count);
        assert!(
            imports.iter().all(|edge| edge.ends_with(&last)),
            "{imports:?}"
        );
    }

    #[test]
    fn a_name_one_file_of_a_module_defines_is_an_edge_to_it_whatever_another_binds() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "pub mod b;\npub struct Config;\n"),
            ("src/main.rs", "mod cli;\nuse cli::Config;\nfn main() {}\n"),
            ("src/cli.rs", "pub struct Config;\n"),
            (
                "src/b.rs",
                "use crate::Config;\npub fn f() -> Config { Config }\n",
            ),
        ];

        assert_eq!(
            imports_of(&files),
            ["src/b.rs -> src/lib.rs 1", "src/main.rs -> src/cli.rs 1"]
        );
    }

    /// A workspace of `kit` and `app`, `app` depending on `kit`, whose
    /// library declares `facade`, `inner` and `user`, holding `facade`
    /// and `user`; `inner` re-exports `kit`'s `x`.
    fn over_kit<'f>(facade: &'f str, user: &'f str) -> [(&'f str, &'f str); 8] {
        [
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\n\
                 [workspace.dependencies]\nkit = { path = \"crates/kit\" }\n",
            ),
            ("crates/kit/Cargo.toml", "[package]\nname = \"kit\"\n"),
            (
                "crates/kit/src/lib.rs",
                "pub fn x() {}\npub fn y() {}\npub mod sub {\n    pub fn f() {}\n}\n",
            ),
            (
                "crates/app/Cargo.toml",
                "[package]\nname = \"app\"\n[dependencies]\nkit = { workspace = true }\n",
            ),
            (
                "crates/app/src/lib.rs",
                "pub mod facade;\npub mod inner;\npub mod user;\n",
            ),
            ("crates/app/src/facade.rs", facade),
            ("crates/app/src/inner.rs", "pub(crate) use kit::x;\n"),
            ("crates/app/src/user.rs", user),
        ]
    }

    #[test]
    fn a_path_through_a_use_of_another_crates_name_is_an_edge_to_that_uses_file() {
        for (facade, user) in [
            ("pub(crate) use kit::x;\n", "use crate::facade::x;\n"),
            ("pub(crate) use kit::{x, y};\n", "use crate::facade::y;\n"),
            ("pub(crate) use kit::x as z;\n", "use crate::facade::z;\n"),
            ("pub(crate) use kit::sub;\n", "use crate::facade::sub::f;\n"),
        ] {
            assert_eq!(
                imports_of(&over_kit(facade, user)),
                ["crates/app/src/user.rs -> crates/app/src/facade.rs 1"],
                "{facade}"
            );
        }
    }

    #[test]
    fn a_child_module_beside_a_use_of_another_crates_name_of_its_name_is_either_at_a_paths_end() {
        let facade = "pub mod x;\npub(crate) use kit::x;\n";
        let user = "use crate::facade::x;\nfn f() {\n    crate::facade::x::g();\n}\n";
        let mut files = over_kit(facade, user).to_vec();
        files.push(("crates/app/src/facade/x.rs", "pub fn g() {}\n"));

        assert_eq!(
            imports_of(&files),
            [
                "crates/app/src/user.rs -> ? 1",
                "crates/app/src/user.rs -> crates/app/src/facade/x.rs 1",
            ]
        );
    }

    #[test]
    fn a_path_through_two_facades_to_another_crates_name_ends_at_the_last_one() {
        let files = over_kit(
            "pub(crate) use crate::inner::x;\n",
            "use crate::facade::x;\n",
        );

        assert_eq!(
            imports_of(&files),
            [
                "crates/app/src/facade.rs -> crates/app/src/inner.rs 0 re-exports 1",
                "crates/app/src/user.rs -> crates/app/src/inner.rs 1",
            ]
        );
    }

    #[test]
    fn a_name_a_glob_of_another_crate_brings_is_unresolved_as_an_in_crate_globs_is() {
        for facade in ["pub use kit::*;\n", "pub use crate::inner::*;\n"] {
            let files = over_kit(facade, "use crate::facade::x;\n");
            let imports = imports_of(&files);
            let user = imports
                .iter()
                .filter(|edge| edge.starts_with("crates/app/src/user.rs"));

            assert_eq!(
                user.collect::<Vec<_>>(),
                ["crates/app/src/user.rs -> ? 1"],
                "{facade}"
            );
        }
    }

    #[test]
    fn a_files_unresolved_imports_are_listed_as_spelled_by_line() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod a;\nmod b;\nmod c;\nmod user;\n"),
            ("src/a.rs", "pub use crate::b::*;\n"),
            ("src/b.rs", "macro_rules! mm {\n    () => {};\n}\n"),
            (
                "src/c.rs",
                "macro_rules! mm {\n    () => {};\n}\npub fn h() {}\n",
            ),
            (
                "src/user.rs",
                "use crate::nowhere::*;\nfn f() {\n    crate::a::x();\n    mm!();\n    crate::c::h();\n}\n",
            ),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        let listed: Vec<String> = tree
            .unresolved_imports("src/user.rs")
            .into_iter()
            .map(|import| format!("{} {}", import.line, import.path))
            .collect();

        assert_eq!(listed, ["1 crate::nowhere::*", "3 crate::a::x", "4 mm!"]);
    }
}
