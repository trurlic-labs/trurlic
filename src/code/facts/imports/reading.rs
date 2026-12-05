//! What a path a file's code writes names, as a rule over the edges reads
//! it: its first segment read once, in the order rustc reads a first
//! segment with segments after it, in the type namespace
//! ([`Resolver::first`]); then each next segment as an edge's is
//! (`resolver.rs`). Where the index does not say, the path's node is
//! unknown.
//!
//! Each target is read apart, as rustc builds it: a module is the one of
//! the target that reaches its file (`modules.rs`). What only another
//! target declares, defines or binds is not seen, and the node of a path
//! in a file that several targets reach is unknown.
//!
//! A path led by `::` is read in the crates alone. Any other is read in
//! each local scope over it, from the innermost out (`parse/rust/
//! locals.rs`), then in the module it stands in, then in the crates. In
//! an edition 2015 crate a `use` path and one led by `::` are read in the
//! crate's root module instead, or in the crates where their first name
//! leads out of the crate (`editions.rs`). In each scope:
//!
//! - a type, a module or a generic parameter of the file's own is that
//!   item: the path names its own file;
//! - a `use` is followed where it binds a module or a type; where it
//!   binds a function, a `const`, a `static` or a macro, it binds no name
//!   of the type namespace and the reading goes on; where the index
//!   cannot tell what it binds, the node is unknown;
//! - a `use` of a path out of the crate binds what the index does not
//!   read, and is followed to that crate; where the path has more than
//!   one segment and binds another name a crate of the package goes by,
//!   rustc would read that crate were it a value, and the node is unknown;
//!   where it binds a value and a glob of the scope or an outer scope
//!   binds the name as a type, rustc reads that type: the one false hold
//!   of this reading, as the index cannot tell a value out of the crate,
//!   nor one another file binds where it cannot tell what it binds;
//! - the globs into the crate are read together (`globs.rs`): a target
//!   that holds the name as a module or a type, or binds it to one, is
//!   followed, and two such targets make the node unknown, as does a
//!   target the index cannot read or one that may bind any name by a glob
//!   or a macro of its own, a glob led by `std`, `core` or `alloc` but
//!   one a dependency is keyed as bringing none a rule reads;
//! - what a glob out of the crate brings is of a crate its own path names,
//!   and the reading goes on past it;
//! - a function, a `const`, a `static` or a `macro_rules!` is no item of
//!   the type namespace, and the reading goes on outward.
//!
//! A scope's own items and `use`s are read before its globs, but for the
//! first segment of a `use` that a crate goes by, which rustc refuses
//! where a glob brings it too: that one is read in the crates. Of a module
//! several files hold, `cfg` twins, a path reads what its own file holds,
//! and a name only another holds is unknown (`twins.rs`). A path that
//! ends in such a module, or at a name several of its files define or
//! bind, or none, names one of them: the one a build holds, a file only a
//! test's build holds none (`modules.rs`). So does a path to a macro
//! several files export to the crate's root. A path that invokes a macro
//! reads its last segment as a macro's name, which no module, type or
//! function is (`macros.rs`).
//!
//! What a first name reads in the crates is `extern_prelude.rs`'s. What a
//! macro statement binds in a block, and what a function-like macro
//! expands to, are not read.

use std::collections::BTreeSet;

use super::held::Holder;
use super::modules::ModuleKey;
use super::resolver::{
    Advance, At, Candidates, Held, Meaning, Naming, Position, Resolver, StepKey, only, through,
};
use crate::code::index::{FileIndex, Import, LocalBinding, LocalBound, ReadFrom};

/// A path a file's code writes, outside its test code, as a rule over the
/// edges reads it: the line of its last segment, and what it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named<'i> {
    pub(crate) line: usize,
    pub(crate) node: NamedNode<'i>,
}

/// What a path names, as the reading states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NamedNode<'i> {
    /// The file of its named node.
    File(&'i str),
    /// A crate other than its own, by the name the path leads with, if a
    /// crate is so named: the facts read the name against the file's
    /// manifest.
    Outward(&'i str),
    /// One of these files, sorted, which the reading cannot choose
    /// between: `cfg` twins of one module, or the files that export one
    /// macro.
    OneOf(Vec<&'i str>),
    /// Nothing it can tell.
    Unknown,
    /// Nothing it can tell, as the edition of its crate, which says where
    /// its first name is read, is unknown.
    UnknownEdition,
}

/// What a binding gives a first segment: what it reaches, nothing of the
/// type namespace, or nothing the index can tell.
enum Hit<'i> {
    Found(At<'i>),
    Value,
    Unknown,
}

impl<'i> Resolver<'_, 'i> {
    /// What `import`, an import of `file`, names, as the reading states.
    pub(in crate::code::facts) fn named(
        &mut self,
        file: &'i str,
        import: &Import,
    ) -> NamedNode<'i> {
        let glob = import.kind.is_glob();
        let at = self.reach_import(file, import);
        let naming = match (at.naming, at.position) {
            (Naming::Open, Position::Module(module)) => self.naming_of(module),
            (Naming::Open, Position::ModuleOrItem { child, of, name }) => {
                match (glob, self.held(of, name)) {
                    // A glob's path is the module, and so is a name the
                    // module above holds as nothing but the module.
                    (true, _) | (false, Held::Neither) => self.naming_of(child),
                    (false, _) => match self.naming_of(of) {
                        naming @ Naming::OneOf(_) => {
                            self.holder(of, name).map_or(naming, Naming::File)
                        }
                        // One file, or none.
                        naming => naming,
                    },
                }
            }
            // An item or nowhere is never open (`At`).
            (Naming::Open, Position::Item { file, .. }) => Naming::File(file),
            (Naming::Open, Position::Unresolved) => Naming::Unknown,
            (
                naming
                @ (Naming::File(_) | Naming::Outward(_) | Naming::OneOf(_) | Naming::Unknown),
                _,
            ) => naming,
        };
        match naming {
            Naming::File(file) => NamedNode::File(file),
            Naming::Outward(name) => NamedNode::Outward(name),
            Naming::OneOf(candidates) => NamedNode::OneOf(self.candidates(candidates)),
            Naming::Open | Naming::Unknown => match self.edition_unknown(file, import) {
                true => NamedNode::UnknownEdition,
                false => NamedNode::Unknown,
            },
        }
    }

    /// The files `candidates` stand for, sorted, each once.
    fn candidates(&self, candidates: Candidates<'i>) -> Vec<&'i str> {
        match candidates {
            Candidates::Holders(module) => {
                let files = self.holders_of(module).iter().map(|(file, _)| *file);
                let files: BTreeSet<&'i str> = files.collect();
                files.into_iter().collect()
            }
            Candidates::Exported { root, name } => self.names.macros.exported(root, name),
        }
    }

    /// The one file of `module`'s that defines or binds `name`.
    fn holder(&self, module: ModuleKey<'i>, name: &'i str) -> Option<&'i str> {
        let names = &self.names;
        let holds = |&&(file, scope): &&(&'i str, _)| {
            let key = (file, scope, name);
            names.defined.get(&key) == Some(&true) || names.bound.contains_key(&key)
        };
        let holders = self.holders_of(module).iter().filter(holds);
        only(holders.map(|(file, _)| *file))
    }

    /// What `segment`, the first segment of a path, at the step `key` in
    /// `module`, reaches and names, read in rustc's order (the module's
    /// doc). Where the step stands in no one module, `module` is `None`:
    /// a path led by `::` is read in the crates, any other is unknown, as
    /// the local scopes around a module in a block are not its own.
    pub(super) fn first(
        &self,
        key: StepKey<'i>,
        module: Option<ModuleKey<'i>>,
        segment: &'i str,
    ) -> Advance<'i> {
        let (file, step) = key;
        let index = self.files.get(file).map(|(_, index)| *index);
        let from = index.and_then(|index| read_from(index, step));
        if let Some(ReadFrom::Crates) = from {
            return self.crates(key, module, segment);
        }
        let Some(module) = module else {
            return Advance::Known(At::NOWHERE);
        };
        if let (Some(ReadFrom::Local(scope)), Some(index)) = (from, index)
            && let Some(found) = self.local(key, index, scope, segment)
        {
            return found;
        }
        self.in_module(key, module, segment)
    }

    /// What `segment` reaches in the local scope at `scope` of `index`,
    /// the index of the file of `key`, or one it stands in; `None` where
    /// none binds it.
    fn local(
        &self,
        key: StepKey<'i>,
        index: &'i FileIndex,
        scope: usize,
        segment: &'i str,
    ) -> Option<Advance<'i>> {
        let bindings = index.rust.local_bindings();
        let mut at = Some(scope);
        while let Some(scope) = at {
            let start = bindings.partition_point(|binding| binding.scope < scope);
            let own = bindings.iter().skip(start);
            let own = own.take_while(|binding| binding.scope == scope);
            if let Some(found) = self.in_scope(key, own, segment) {
                return Some(found);
            }
            at = index.rust.local_scopes().get(scope).copied().flatten();
        }
        None
    }

    /// What `segment` reaches by `bindings`, those of one local scope of
    /// the file of `key`, in order: its own item, else a `use`, else what
    /// its globs bring; `None` where none binds it.
    fn in_scope(
        &self,
        key: StepKey<'i>,
        bindings: impl Iterator<Item = &'i LocalBinding>,
        segment: &'i str,
    ) -> Option<Advance<'i>> {
        let file = key.0;
        let mut globs = Vec::new();
        for binding in bindings {
            let found = match &binding.bound {
                LocalBound::Own(name) if name == segment => Some(Advance::Known(At {
                    position: Position::Unresolved,
                    naming: Naming::File(file),
                })),
                LocalBound::Use { name, last } if name == segment && !self.is_own(key, *last) => {
                    self.by_use(file, (file, *last), name)
                }
                LocalBound::Glob { last } if !self.is_own(key, *last) => {
                    globs.push((file, *last));
                    None
                }
                LocalBound::Own(_) | LocalBound::Use { .. } | LocalBound::Glob { .. } => None,
            };
            if found.is_some() {
                return found;
            }
        }
        self.through_globs(key, globs, segment)
    }

    /// What `segment` reaches in `module`, the module of the step `key`,
    /// as its file reads it ([`Resolver::seen`]): what the module holds of
    /// it ([`Resolver::own`]), else what its globs bring, else the crates.
    pub(super) fn in_module(
        &self,
        key: StepKey<'i>,
        module: ModuleKey<'i>,
        segment: &'i str,
    ) -> Advance<'i> {
        let holders = match self.seen(key, module, segment) {
            Ok(Some(holders)) => holders,
            Ok(None) => return Advance::Known(At::NOWHERE),
            Err(pending) => return pending.into(),
        };
        if let Some(own) = self.own(key, (module, &holders), segment) {
            return own;
        }
        let globs = self.globs_of(&holders);
        let through = self.through_globs(key, globs, segment);
        through.unwrap_or_else(|| self.crates(key, Some(module), segment))
    }

    /// What `module` holds of `segment` for a path whose first step is
    /// `key`, in the type namespace, read in `holders`, those of its
    /// holders the path sees: a name an edge reads in it alike, a child
    /// module or a name `crate`, `self` or `super` leads with; else a type
    /// one file of them defines; else what the `use`s that bind it give.
    /// `None` where they hold none of these.
    pub(super) fn own(
        &self,
        key: StepKey<'i>,
        (module, holders): (ModuleKey<'i>, &[Holder<'i>]),
        segment: &'i str,
    ) -> Option<Advance<'i>> {
        let Meaning::Name(_) = self.meaning(module, segment) else {
            return Some(self.next(key.0, module, Naming::Open, segment));
        };
        if let Some(at) = self.defined_type(holders, segment) {
            return Some(Advance::Known(at));
        }
        match self.bound(key, holders, segment) {
            Ok(found) => found.map(Advance::Known),
            Err(step) => Some(needs(step)),
        }
    }

    /// What `segment` reaches as a type `holders` define: the item of the
    /// one file of them that defines it, unknown where several do or
    /// another binds it; `None` where none defines it.
    fn defined_type(&self, holders: &[Holder<'i>], segment: &'i str) -> Option<At<'i>> {
        let names = &self.names;
        let types = holders
            .iter()
            .filter(|&&(at, scope)| names.types.contains(&(at, scope, segment)));
        let types: BTreeSet<&str> = types.map(|(at, _)| *at).collect();
        let mut types = types.into_iter();
        let holder = types.next()?;
        let bound_elsewhere =
            holders
                .iter()
                .filter(|(file, _)| *file != holder)
                .any(|&(file, scope)| {
                    let key = (file, scope, segment);
                    names.bound.contains_key(&key) || names.bound_by_name.contains_key(&key)
                });
        let several = types.next().is_some() || bound_elsewhere;
        Some(match several {
            true => At::NOWHERE,
            false => At {
                position: Position::Item {
                    file: holder,
                    types: true,
                },
                naming: Naming::File(holder),
            },
        })
    }

    /// What the `use`s of `holders` that bind `segment` give the step
    /// `key`, its own left out: `Ok(None)` where none binds it as a
    /// module, a type or a crate, `Err` with the step to reach first.
    fn bound(
        &self,
        key: StepKey<'i>,
        holders: &[Holder<'i>],
        segment: &'i str,
    ) -> Result<Option<At<'i>>, StepKey<'i>> {
        let names = &self.names;
        let mut found: Option<At<'i>> = None;
        for &(file, scope) in holders {
            let held = (file, scope, segment);
            let into = names.bound.get(&held).into_iter().flatten();
            let by_name = names.bound_by_name.get(&held).into_iter().flatten();
            for &last in into.chain(by_name) {
                if file == key.0 && self.is_own(key, last) {
                    continue;
                }
                match self.through_use(key.0, (file, last), segment)? {
                    Hit::Found(at) if found.is_some_and(|found| found != at) => {
                        return Ok(Some(At::NOWHERE));
                    }
                    Hit::Found(at) => found = Some(at),
                    Hit::Unknown => return Ok(Some(At::NOWHERE)),
                    Hit::Value => {}
                }
            }
        }
        Ok(found)
    }

    /// What the `use` whose last step is `binding`, binding `name`, gives
    /// the reading of a first segment of a path of `file`: what it
    /// reaches, nothing to read on from (`None`), or the step to reach
    /// first.
    fn by_use(&self, file: &'i str, binding: StepKey<'i>, name: &str) -> Option<Advance<'i>> {
        match self.through_use(file, binding, name) {
            Ok(Hit::Found(at)) => Some(Advance::Known(at)),
            Ok(Hit::Unknown) => Some(Advance::Known(At::NOWHERE)),
            Ok(Hit::Value) => None,
            Err(step) => Some(needs(step)),
        }
    }

    /// What the `use` whose last step is `binding`, binding `name`, gives
    /// a first segment of a path of `file`: a module or a type it binds,
    /// followed; a function, a `const`, a `static` or a macro, none; what
    /// the index cannot tell, unknown. A `use` of a path out of the crate
    /// binds what the index does not read: it is followed to that crate
    /// but where `name` is another name a crate goes by
    /// ([`Resolver::hides_a_crate`]). So is one that reaches another
    /// file's binding of what the index cannot tell, to that file, but
    /// where `name` is a name a crate goes by. `Err` with the step to reach
    /// first.
    fn through_use(
        &self,
        file: &'i str,
        binding: StepKey<'i>,
        name: &str,
    ) -> Result<Hit<'i>, StepKey<'i>> {
        let bound = self.reached.get(&binding).ok_or(binding)?;
        let at = At {
            position: bound.position,
            naming: through(file, binding, bound.naming),
        };
        Ok(match (bound.position, at.naming) {
            (Position::Module(_) | Position::ModuleOrItem { .. }, _) => Hit::Found(at),
            (Position::Item { types, .. }, _) => match types {
                true => Hit::Found(at),
                false => Hit::Value,
            },
            (Position::Unresolved, Naming::Outward(out)) => {
                match self.hides_a_crate(binding, out, name) {
                    true => Hit::Unknown,
                    false => Hit::Found(at),
                }
            }
            // Another file's binding: the path names that file whatever
            // the binding reaches, unless it binds a name a crate goes by.
            (Position::Unresolved, Naming::File(_)) => match self.goes_by(file, name) {
                true => Hit::Unknown,
                false => Hit::Found(at),
            },
            // A binding of this file that reaches nothing the index can
            // tell, or one of several files it cannot tell a type of from
            // a value: the steps after it would name the node.
            (Position::Unresolved, Naming::Open | Naming::OneOf(_) | Naming::Unknown) => {
                Hit::Unknown
            }
        })
    }

    /// Whether the `use` whose last step is `binding`, a path out of the
    /// crate `out` of more than one segment, binds `name`, another name a
    /// crate goes by for the code of its file: were it a value, rustc
    /// would read that crate.
    fn hides_a_crate(&self, binding: StepKey<'i>, out: &str, name: &str) -> bool {
        let (file, last) = binding;
        let first = self
            .files
            .get(file)
            .map(|(_, index)| index.rust.first_of(last));
        let alone = first == Some(last);
        !alone && name != out && self.goes_by(file, name)
    }

    /// Whether the path whose last step is `last` starts at the step
    /// `key`: the `use` that binds is the one being read.
    fn is_own(&self, (file, first): StepKey<'i>, last: usize) -> bool {
        let index = self.files.get(file).map(|(_, index)| index);
        index.is_some_and(|index| index.rust.first_of(last) == first)
    }
}

/// What a step that needs `step` reached first gives.
const fn needs(step: StepKey<'_>) -> Advance<'_> {
    Advance::Needs {
        step,
        cycle: At::NOWHERE,
    }
}

/// Where the first step at `step` of `index` is read from first; `None`
/// for its module.
fn read_from(index: &FileIndex, step: usize) -> Option<ReadFrom> {
    let firsts = index.rust.first_steps();
    let at = firsts
        .binary_search_by_key(&step, |first| first.step)
        .ok()?;
    firsts.get(at).map(|first| first.from)
}
