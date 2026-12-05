//! What the holders of a tree's modules define and bind, by name: each
//! name a holder defines, whether it is anything but a module and whether
//! a type, each `use` leaf that binds one, each glob `use`, the holders a
//! glob or a macro may bind any name in, and the macros of each crate
//! (`macros.rs`). The resolver (`resolver.rs`, `reading.rs`) reads a
//! path's names in them. What an edge does not read is gathered only for
//! a reading of names.

use std::collections::{BTreeMap, BTreeSet};

use super::macros::Macros;
use super::resolver::StepKey;
use crate::code::index::{
    Before, Binds, DefinitionKind, FileIndex, Import, ImportKind, Lead, ScopeId, Segment,
};

/// What holds a module: a file, and the scope of the inline module in
/// it, `None` for the file's own.
pub(super) type Holder<'i> = (&'i str, Option<ScopeId>);

/// A name in a holder of a module: the file, the inline module's scope or
/// `None` for the file's own, and the name.
pub(super) type HeldName<'i> = (&'i str, Option<ScopeId>, &'i str);

/// What a path's first segment is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::code::facts) enum Reads {
    /// Where an edge goes: as any next segment, in the module it stands
    /// in.
    Edges,
    /// What it names: in rustc's order (`reading.rs`).
    Names,
}

/// What the holders of a tree's modules define and bind: for an edge,
/// what each defines, the `use`s into the crate and what may bind any
/// name; for a reading of names, the rest too.
#[derive(Debug)]
pub(in crate::code::facts) struct HeldNames<'i> {
    /// What they are gathered for.
    reads: Reads,
    /// Each name a holder defines: whether anything but a module. For an
    /// edge, a name a `use` leaf or an `extern crate` that leads out of the
    /// crate binds is one, and anything but a module: the edge reads no
    /// path out of the crate, so a path through the binding ends at its
    /// file, the facade it goes through, and a child module of the name is
    /// a module or an item.
    pub(super) defined: BTreeMap<HeldName<'i>, bool>,
    /// Each name a holder defines as a type: a struct, a union, an enum,
    /// a trait or a type alias.
    pub(super) types: BTreeSet<HeldName<'i>>,
    /// The last step of each `use` leaf into the crate that binds a name
    /// in a holder.
    pub(super) bound: BTreeMap<HeldName<'i>, Vec<usize>>,
    /// For a reading of names, the last step of each `use` leaf or `extern
    /// crate` that binds a name in a holder and leads out of the crate or
    /// may.
    pub(super) bound_by_name: BTreeMap<HeldName<'i>, Vec<usize>>,
    /// Each name a `use` leaf or an `extern crate` binds in a holder, as
    /// `bound` and `bound_by_name` hold it whatever the reading: what a
    /// macro's path may end at in a module but its crate's root.
    pub(super) used: BTreeSet<HeldName<'i>>,
    /// The last step of each glob `use` into the crate of a holder.
    pub(super) globs: BTreeMap<Holder<'i>, Vec<usize>>,
    /// The holders a glob `use` into the crate, or a macro invocation as
    /// an item, may bind any name in.
    pub(super) opaque: BTreeSet<Holder<'i>>,
    /// The first name of each glob `use` out of the crate, by its holder.
    pub(super) globbed_by_name: BTreeMap<Holder<'i>, BTreeSet<&'i str>>,
    /// The first step of each `use` and `extern crate` of a holder, a
    /// path rustc refuses where a glob brings a name a crate goes by.
    pub(super) use_firsts: BTreeSet<(&'i str, usize)>,
    /// The last step of each `extern crate` of a file's own module, by
    /// the file and the name it binds: at a target's root, a name of
    /// every module of the target.
    pub(in crate::code::facts) extern_crates: BTreeMap<(&'i str, &'i str), Vec<usize>>,
    /// The macros the files of each crate define outside test code.
    pub(in crate::code::facts) macros: Macros<'i>,
    /// How each first step the edition of its crate reads apart leads
    /// (`editions.rs`).
    leads: BTreeMap<StepKey<'i>, Lead>,
}

impl<'i> HeldNames<'i> {
    /// What `holders`, the files that hold a module, define and bind, as
    /// `reads` reads it, `macros` those of their crates and `leads` how
    /// the first steps their crates' editions read apart lead.
    pub(super) fn of(
        holders: impl Iterator<Item = (&'i str, &'i FileIndex)>,
        reads: Reads,
        (macros, leads): (Macros<'i>, BTreeMap<StepKey<'i>, Lead>),
    ) -> Self {
        let mut names = Self {
            reads,
            defined: BTreeMap::new(),
            types: BTreeSet::new(),
            bound: BTreeMap::new(),
            bound_by_name: BTreeMap::new(),
            used: BTreeSet::new(),
            globs: BTreeMap::new(),
            opaque: BTreeSet::new(),
            globbed_by_name: BTreeMap::new(),
            use_firsts: BTreeSet::new(),
            extern_crates: BTreeMap::new(),
            macros,
            leads,
        };
        for (file, index) in holders {
            names.add(file, index);
        }
        names
    }

    /// How a path of a file whose first step is `first` leads: as `stated`,
    /// its index's lead, but where its crate's edition reads that step
    /// apart, as the edition leads it. The one reading of a first step's
    /// lead, of what a holder binds and of an edge alike.
    pub(super) fn lead(&self, first: StepKey<'i>, stated: Lead) -> Lead {
        self.leads.get(&first).copied().unwrap_or(stated)
    }

    /// Add what `index`, the file at `file`, defines and binds.
    fn add(&mut self, file: &'i str, index: &'i FileIndex) {
        for definition in &index.definitions {
            let Some(scope) = index.scopes.get(definition.scope.at()) else {
                continue;
            };
            let [Segment::Name(name)] = scope.name.as_slice() else {
                continue;
            };
            if definition.kind != DefinitionKind::Reexport {
                let item = definition.kind != DefinitionKind::Module;
                *self.defined.entry((file, scope.parent, name)).or_default() |= item;
            }
            if self.reads == Reads::Names && is_type(definition.kind) {
                self.types.insert((file, scope.parent, name));
            }
        }
        for module in index.rust.macro_modules() {
            self.opaque.insert((file, *module));
        }
        for import in &index.rust.imports {
            self.add_use(file, index, import);
        }
    }

    /// Add what `import`, of `index`, the file at `file`, binds where it
    /// is a `use` leaf or an `extern crate` of a module, or the glob it is.
    fn add_use(&mut self, file: &'i str, index: &'i FileIndex, import: &'i Import) {
        let (ImportKind::Use(binds) | ImportKind::Reexport(binds) | ImportKind::ExternCrate(binds)) =
            &import.kind
        else {
            return;
        };
        let first = index.rust.first_of(import.last);
        let Some((scope, first_name)) = start(index, first) else {
            return;
        };
        let lead = self.lead((file, first), import.lead);
        if self.reads == Reads::Names {
            self.use_firsts.insert((file, first));
        }
        let last = index.rust.steps.get(import.last);
        let name = match binds {
            Binds::Last => last.map(|step| step.segment.as_str()),
            Binds::Alias(name) => Some(name.as_str()),
            Binds::Glob => {
                self.add_glob((file, scope), (lead, first_name), import.last);
                None
            }
            Binds::Nothing => None,
        };
        let Some(name) = name else {
            return;
        };
        let bound = self.bind((file, scope, name), lead, import.last);
        if let (true, Reads::Names, ImportKind::ExternCrate(_), None) =
            (bound, self.reads, &import.kind, scope)
        {
            let crates = self.extern_crates.entry((file, name));
            crates.or_default().push(import.last);
        }
    }

    /// Add `key`, the name a `use` leaf or an `extern crate` of a holder
    /// whose last step is `last` binds, by `lead`, how it leads; whether
    /// any binding holds it.
    fn bind(&mut self, key: HeldName<'i>, lead: Lead, last: usize) -> bool {
        match (lead, self.reads) {
            (Lead::Crate, _) => self.bound.entry(key).or_default().push(last),
            (Lead::Name | Lead::Unresolvable, Reads::Names) => {
                self.bound_by_name.entry(key).or_default().push(last);
            }
            (Lead::Name, Reads::Edges) => {
                self.defined.insert(key, true);
            }
            (Lead::Unresolvable, Reads::Edges) => return false,
        }
        self.used.insert(key);
        true
    }

    /// Add the glob `use` of `holder` whose last step is `last`, led by
    /// `lead`, whose first name is `first`: one that leads into the crate,
    /// or may, may bind any name.
    fn add_glob(&mut self, holder: Holder<'i>, (lead, first): (Lead, &'i str), last: usize) {
        match (lead, self.reads) {
            (Lead::Crate | Lead::Unresolvable, Reads::Edges) => {
                self.opaque.insert(holder);
            }
            (Lead::Crate | Lead::Unresolvable, Reads::Names) => {
                self.opaque.insert(holder);
                self.globs.entry(holder).or_default().push(last);
            }
            (Lead::Name, Reads::Names) => {
                self.globbed_by_name
                    .entry(holder)
                    .or_default()
                    .insert(first);
            }
            (Lead::Name, Reads::Edges) => {}
        }
    }
}

/// The inline module the path whose first step is at `first` of `index`
/// stands in, `None` for the file's own, and its first name.
fn start(index: &FileIndex, first: usize) -> Option<(Option<ScopeId>, &str)> {
    let step = index.rust.steps.get(first)?;
    let scope = match step.before {
        Before::Start(scope) => scope,
        // A first step is a path's start: no other step comes before it.
        Before::Step(_) => None,
    };
    Some((scope, &step.segment))
}

/// Whether an item of `kind` is a type: in the type namespace, where a
/// path's first segment with segments after it is read, but a module.
const fn is_type(kind: DefinitionKind) -> bool {
    match kind {
        DefinitionKind::Struct
        | DefinitionKind::Union
        | DefinitionKind::Enum
        | DefinitionKind::Trait
        | DefinitionKind::TypeAlias
        | DefinitionKind::Class
        | DefinitionKind::Interface => true,
        DefinitionKind::Module
        | DefinitionKind::Impl
        | DefinitionKind::Function
        | DefinitionKind::Method
        | DefinitionKind::Field
        | DefinitionKind::Variant
        | DefinitionKind::Constant
        | DefinitionKind::Static
        | DefinitionKind::AssociatedType
        | DefinitionKind::Macro
        | DefinitionKind::Reexport
        | DefinitionKind::Key
        | DefinitionKind::Target
        | DefinitionKind::Heading
        | DefinitionKind::Variable
        | DefinitionKind::Test => false,
    }
}
