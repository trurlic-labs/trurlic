//! What a path a file's code writes names, as a rule over the edges reads
//! it: its first segment read once, in the order rustc reads a first
//! segment with segments after it, in the type namespace
//! ([`Resolver::first`]); then each next segment as an edge's is
//! (`imports.rs`). Where the index does not say, the path's node is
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
//! In the crates, a name an `extern crate` at the target's root binds is
//! that crate, and `extern crate self`'s the root. The name a crate's
//! code spells its package's library by is that library, unknown where
//! the walk reads no root of it (`targets.rs`); any other name leads out
//! of the crate, which `names.rs` reads against the
//! package's manifest. What a macro
//! statement binds in a block, and what a function-like macro expands to,
//! are not read.

use std::collections::BTreeSet;

use super::held::Holder;
use super::imports::{
    Advance, At, Candidates, Held, Meaning, Naming, Position, Reader, Resolver, StepKey, only,
    through,
};
use super::modules::ModuleKey;
use super::places::ModulePath;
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
    pub(super) fn named(&mut self, file: &'i str, import: &Import) -> NamedNode<'i> {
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

    /// Whether a crate goes by `name` for the code of `file`
    /// (`packages.rs`).
    pub(super) fn goes_by(&self, file: &str, name: &str) -> bool {
        let dir = self.places.get(file).and_then(|place| place.crate_dir);
        match self.reader {
            Reader::Names(packages) => packages.goes_by(dir, name),
            // An edge reads no name a crate goes by.
            Reader::Edges => false,
        }
    }

    /// Whether the path whose last step is `last` starts at the step
    /// `key`: the `use` that binds is the one being read.
    fn is_own(&self, (file, first): StepKey<'i>, last: usize) -> bool {
        let index = self.files.get(file).map(|(_, index)| index);
        index.is_some_and(|index| index.rust.first_of(last) == first)
    }

    /// What `segment`, a name no scope of the step `key` in `module`
    /// binds, names in the crates: what an `extern crate` at the root of
    /// its target binds it to ([`Resolver::prelude`]); else the library
    /// of its crate where it is the name its code spells that library by,
    /// unknown where the walk reads no root of that library; any
    /// other name out of the crate.
    pub(super) fn crates(
        &self,
        key: StepKey<'i>,
        module: Option<ModuleKey<'i>>,
        segment: &'i str,
    ) -> Advance<'i> {
        if let Some(bound) = self.prelude(key, module, segment) {
            return bound;
        }
        let dir = self.places.get(key.0).and_then(|place| place.crate_dir);
        let library = match (self.reader, dir) {
            (Reader::Names(packages), Some(dir)) => packages.library(dir),
            // A file of no crate has no library, and an edge reads no
            // crate.
            (Reader::Names(_), None) | (Reader::Edges, _) => None,
        };
        let read = |root: &ModuleKey<'i>| self.modules.holders.contains_key(root);
        Advance::Known(match library {
            Some((name, root)) if name == segment => {
                match root.map(|root| (root, ModulePath::ROOT)).filter(read) {
                    Some(root) => At {
                        position: Position::Module(root),
                        naming: Naming::Open,
                    },
                    None => At::NOWHERE,
                }
            }
            Some(_) | None => At {
                position: Position::Unresolved,
                naming: Naming::Outward(segment),
            },
        })
    }

    /// What `segment` reaches where an `extern crate` at the root of the
    /// target of `module` binds it, the step `key` in it, which rustc adds
    /// to every module of the target: what that `extern crate` names. A
    /// path in no one module is unknown where such a root of its crate
    /// may bind it. `None` where none does, and for the `extern crate`'s
    /// own name.
    fn prelude(
        &self,
        key: StepKey<'i>,
        module: Option<ModuleKey<'i>>,
        segment: &'i str,
    ) -> Option<Advance<'i>> {
        let Some((root, _)) = module else {
            let dir = self.places.get(key.0).and_then(|place| place.crate_dir);
            let bound = match (self.reader, dir) {
                (Reader::Names(packages), Some(dir)) => packages.in_prelude(dir, segment),
                // A file of no crate is no target's, and an edge reads no
                // crate.
                (Reader::Names(_), None) | (Reader::Edges, _) => false,
            };
            return bound.then_some(Advance::Known(At::NOWHERE));
        };
        let lasts = self.names.extern_crates.get(&(root, segment))?;
        let mut lasts = lasts.iter().filter(|&&last| (root, last) != key);
        let binding = (root, *lasts.next()?);
        if lasts.next().is_some() {
            return Some(Advance::Known(At::NOWHERE));
        }
        let Some(bound) = self.reached.get(&binding) else {
            let cycle = At::NOWHERE;
            return Some(Advance::Needs {
                step: binding,
                cycle,
            });
        };
        Some(Advance::Known(*bound))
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

#[cfg(test)]
mod tests {
    use super::super::names::NameNode;
    use super::super::tree::CodeTree;
    use crate::code::testing::facts;

    /// A workspace of `kit` and `app`, `app` depending on `kit`, with
    /// `lib`, the text of `app`'s library root, and `other`, more files of
    /// `app`'s.
    fn workspace<'f>(lib: &'f str, other: &[(&'f str, &'f str)]) -> Vec<(&'f str, &'f str)> {
        with_manifest(APP, lib, other)
    }

    /// `app`'s manifest.
    const APP: &str = "[package]\nname = \"app\"\nedition = \"2021\"\n[dependencies]\nkit = { workspace = true }\n";

    /// [`workspace`], `manifest` the text of `app`'s manifest.
    fn with_manifest<'f>(
        manifest: &'f str,
        lib: &'f str,
        other: &[(&'f str, &'f str)],
    ) -> Vec<(&'f str, &'f str)> {
        let mut files = vec![
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\n\
                 [workspace.dependencies]\nkit = { path = \"crates/kit\" }\n",
            ),
            ("crates/kit/Cargo.toml", "[package]\nname = \"kit\"\n"),
            ("crates/kit/src/lib.rs", "pub fn x() {}\n"),
            ("crates/app/Cargo.toml", manifest),
            ("crates/app/src/lib.rs", lib),
        ];
        files.extend(other);
        files
    }

    /// What the files of `app` but its manifest name: each file and line,
    /// and the node or why it is unknown.
    fn app_names(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        let tree = CodeTree::of(&facts, []);
        let names = tree.names();
        let written = names.written.iter();
        let written = written.filter(|(file, _)| file.starts_with("crates/app/"));
        let written = written.filter(|(file, _)| !file.ends_with("Cargo.toml"));
        written
            .flat_map(|(file, names)| {
                let names = names.iter();
                names.map(move |name| format!("{file}:{} {}", name.line, spelled(&name.node)))
            })
            .collect()
    }

    /// What each path the non-test code of `files`, a crate with no
    /// dependency, writes into it names: its file and line, and the file
    /// of its named node, `?` when that is unknown.
    fn named_of(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        let tree = CodeTree::of(&facts, []);
        let names = tree.names();
        names
            .written
            .iter()
            .flat_map(|(file, names)| {
                names.iter().map(move |name| {
                    let to = match &name.node {
                        NameNode::Node(path) => (*path).to_owned(),
                        NameNode::OneOf { files, .. } => files.join(" or "),
                        NameNode::Unknown { .. } => "?".to_owned(),
                    };
                    format!("{file}:{} {to}", name.line)
                })
            })
            .collect()
    }

    /// The edges of each file of `files`, as the tree spells them.
    fn imports_of(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        CodeTree::of(&facts, []).spelled_imports()
    }

    /// What `node` names: its path's `Ok`, or the cause it is unknown by
    /// in an `Err`.
    fn spelled(node: &NameNode<'_>) -> String {
        match node {
            NameNode::Node(path) => format!("Ok({path:?})"),
            NameNode::OneOf { files, .. } => format!("OneOf({files:?})"),
            NameNode::Unknown { cause, .. } => format!("Err({cause:?})"),
        }
    }

    /// `app`'s manifest with a second dependency, `other`.
    const TWO: &str = "[package]\nname = \"app\"\nedition = \"2021\"\n\
                       [dependencies]\nkit = { workspace = true }\n\
                       other = { path = \"../other\" }\n";

    /// [`workspace`] with `other`, a second dependency of `app`'s.
    fn two_crates<'f>(lib: &'f str, more: &[(&'f str, &'f str)]) -> Vec<(&'f str, &'f str)> {
        let mut other = vec![
            ("crates/other/Cargo.toml", "[package]\nname = \"other\"\n"),
            ("crates/other/src/lib.rs", "pub fn x() {}\n"),
        ];
        other.extend(more);
        with_manifest(TWO, lib, &other)
    }

    /// `app`'s library declaring `api`, `store` and `b`, `api` holding
    /// `api` and `b` holding `b`.
    fn modules<'f>(api: &'f str, b: &'f str) -> Vec<(&'f str, &'f str)> {
        two_crates(
            "pub mod api;\npub mod store;\npub mod b;\n",
            &[
                ("crates/app/src/api.rs", api),
                ("crates/app/src/store.rs", "pub fn g() {}\n"),
                ("crates/app/src/b.rs", b),
            ],
        )
    }

    /// The names of `app`'s file at `file` of `files`.
    fn names_in(files: &[(&str, &str)], file: &str) -> Vec<String> {
        let names = app_names(files).into_iter();
        names.filter(|name| name.starts_with(file)).collect()
    }

    #[test]
    fn a_name_a_glob_target_of_a_module_or_a_block_binds_to_a_value_leads_no_path() {
        let users = [
            "use crate::api::*;\nfn f() {\n    kit::x();\n}\n",
            "fn f() {\n    use crate::api::*;\n    kit::x();\n}\n",
        ];

        for user in users {
            let files = modules("pub use crate::store::g as kit;\n", user);
            assert!(
                names_in(&files, "crates/app/src/b.rs")
                    .contains(&"crates/app/src/b.rs:3 Ok(\"crates/kit\")".to_owned()),
                "{user}"
            );
        }
    }

    #[test]
    fn a_use_out_of_the_crate_that_binds_another_dependency_s_name_makes_the_node_unknown() {
        let lib = "use kit::some_fn as other;\nfn f() {\n    other::x();\n}\n";

        assert!(
            app_names(&two_crates(lib, &[]))
                .contains(&"crates/app/src/lib.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_use_out_of_the_crate_that_binds_the_library_s_name_makes_the_node_unknown() {
        let main = "use kit::some_fn as app;\nfn main() {\n    app::x();\n}\n";
        let files = workspace("pub fn x() {}\n", &[("crates/app/src/main.rs", main)]);

        assert!(
            names_in(&files, "crates/app/src/main.rs")
                .contains(&"crates/app/src/main.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_glob_target_s_use_out_of_the_crate_that_binds_a_dependency_s_name_makes_the_node_unknown()
    {
        let files = modules(
            "pub use kit::some_fn as other;\n",
            "use crate::api::*;\nfn f() {\n    other::x();\n}\n",
        );

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Err(UnknownName)".to_owned())
        );
    }

    /// Each `main`, the root of a binary beside the library's in `src`,
    /// binds, defines or declares `kit`, a name the library leads a path
    /// with.
    #[test]
    fn a_name_only_the_binary_binds_defines_or_declares_is_not_seen_by_the_library() {
        let mains = [
            "mod cli;\nuse cli as kit;\nfn main() {}\n",
            "use kit;\nfn main() {}\n",
            "struct kit;\nfn main() {}\n",
            "mod kit;\nfn main() {}\n",
        ];

        for main in mains {
            let files = workspace(
                "pub fn f() {\n    kit::x();\n}\n",
                &[
                    ("crates/app/src/main.rs", main),
                    ("crates/app/src/cli.rs", "pub fn x() {}\n"),
                    ("crates/app/src/kit.rs", "pub fn x() {}\n"),
                ],
            );
            assert_eq!(
                names_in(&files, "crates/app/src/lib.rs"),
                ["crates/app/src/lib.rs:2 Ok(\"crates/kit\")"],
                "{main}"
            );
        }
    }

    #[test]
    fn two_binaries_that_each_define_a_type_of_one_name_name_each_its_own() {
        let bin = "struct Args;\nfn main() {\n    Args::x();\n}\n";
        let files = workspace(
            "\n",
            &[
                ("crates/app/src/bin/a.rs", bin),
                ("crates/app/src/bin/b.rs", bin),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/bin/a.rs"),
            ["crates/app/src/bin/a.rs:3 Ok(\"crates/app/src/bin/a.rs\")"]
        );
    }

    #[test]
    fn two_targets_of_one_kind_that_each_use_one_name_name_each_what_its_use_binds() {
        let user = "use kit::Thing;\nfn main() {\n    Thing::x();\n}\n";
        for dir in ["src/bin", "benches", "examples"] {
            let a = format!("crates/app/{dir}/a.rs");
            let b = format!("crates/app/{dir}/b.rs");
            let files = workspace("\n", &[(a.as_str(), user), (b.as_str(), user)]);

            assert_eq!(
                names_in(&files, &a),
                [
                    format!("{a}:1 Ok(\"crates/kit\")"),
                    format!("{a}:3 Ok(\"crates/kit\")")
                ],
                "{dir}"
            );
        }
    }

    #[test]
    fn a_path_into_a_file_two_targets_declare_names_that_file() {
        let bench = "#[path = \"../tests/support/mod.rs\"]\nmod support;\nuse support::Cell;\n\
                     fn main() {\n    Cell::new();\n}\n";
        let files = workspace(
            "\n",
            &[
                ("crates/app/benches/a.rs", bench),
                ("crates/app/tests/all.rs", "mod support;\n"),
                ("crates/app/tests/support/mod.rs", "pub struct Cell;\n"),
            ],
        );

        assert!(names_in(&files, "crates/app/benches/a.rs").contains(
            &"crates/app/benches/a.rs:5 Ok(\"crates/app/tests/support/mod.rs\")".to_owned()
        ));
    }

    #[test]
    fn a_path_through_another_file_s_binding_the_index_cannot_place_names_that_file() {
        let files = workspace(
            "mod id;\nmod user;\npub use id::Index;\n",
            &[
                ("crates/app/src/id.rs", "identifier!(Index);\n"),
                (
                    "crates/app/src/user.rs",
                    "use crate::Index;\nfn f() {\n    Index::new(1);\n}\n",
                ),
            ],
        );

        assert!(
            names_in(&files, "crates/app/src/user.rs")
                .contains(&"crates/app/src/user.rs:3 Ok(\"crates/app/src/lib.rs\")".to_owned())
        );
    }

    #[test]
    fn a_path_through_another_file_s_binding_out_of_the_crate_names_that_file() {
        let files = workspace(
            "mod replay;\nmod user;\n",
            &[
                ("crates/app/src/replay.rs", "pub use kit::Rec;\n"),
                (
                    "crates/app/src/user.rs",
                    "use crate::replay::Rec;\nfn f() {\n    Rec::A;\n}\n",
                ),
            ],
        );

        assert!(
            names_in(&files, "crates/app/src/user.rs")
                .contains(&"crates/app/src/user.rs:3 Ok(\"crates/app/src/replay.rs\")".to_owned())
        );
    }

    #[test]
    fn a_path_through_another_file_s_binding_of_a_name_a_crate_goes_by_is_unknown() {
        let files = modules(
            "pub use kit::some_fn as other;\n",
            "use crate::api::other;\nfn f() {\n    other::x();\n}\n",
        );

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_binary_s_path_through_the_library_s_name_reads_the_library_s_root_alone() {
        let main = "pub fn main() {}\nfn run() {\n    app::main();\n}\n";
        let files = workspace(
            "mod cli;\npub use cli::x as main;\n",
            &[
                ("crates/app/src/main.rs", main),
                ("crates/app/src/cli.rs", "pub fn x() {}\n"),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/main.rs"),
            ["crates/app/src/main.rs:3 Ok(\"crates/app/src/lib.rs\")"]
        );
    }

    #[test]
    fn a_file_two_targets_reach_names_nothing_the_reading_can_tell() {
        let files = workspace(
            "mod cli;\n",
            &[
                ("crates/app/src/main.rs", "mod cli;\nfn main() {}\n"),
                ("crates/app/src/cli.rs", "fn f() {\n    kit::x();\n}\n"),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/cli.rs"),
            ["crates/app/src/cli.rs:2 Err(UnknownName)"]
        );
    }

    #[test]
    fn a_use_of_a_std_path_that_binds_a_dependency_s_name_hides_that_dependency() {
        let lib = "use std::fmt as kit;\npub fn f(_: &dyn kit::Debug) {}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            ["crates/app/src/lib.rs:2 Err(UnknownName)"]
        );
    }

    #[test]
    fn a_use_of_a_std_path_is_read_before_a_glob_whose_target_may_bring_any_name() {
        let lib = "mod m;\nuse crate::m::*;\nuse std::fmt;\npub fn f(_: &dyn fmt::Display) {}\n";
        let files = workspace(lib, &[("crates/app/src/m.rs", "make!();\n")]);

        assert_eq!(
            app_names(&files),
            ["crates/app/src/lib.rs:2 Ok(\"crates/app/src/m.rs\")",]
        );
    }

    #[test]
    fn a_dependency_named_core_is_the_crate_a_path_core_leads_with_names() {
        let manifest = "[package]\nname = \"app\"\n[dependencies]\n\
                        core = { path = \"../kit\", package = \"kit\" }\n";
        let files = with_manifest(manifest, "pub fn f() {\n    core::x();\n}\n", &[]);

        assert_eq!(
            app_names(&files),
            ["crates/app/src/lib.rs:2 Ok(\"crates/kit\")"]
        );
    }

    #[test]
    fn extern_crate_self_binds_its_alias_to_the_crate_s_root() {
        let lib = "extern crate self as me;\nmod store;\nfn f() {\n    me::store::g();\n}\n";
        let files = workspace(lib, &[("crates/app/src/store.rs", "pub fn g() {}\n")]);

        assert!(
            app_names(&files)
                .contains(&"crates/app/src/lib.rs:4 Ok(\"crates/app/src/store.rs\")".to_owned())
        );
    }

    #[test]
    fn an_extern_crate_at_the_root_names_its_crate_in_every_module() {
        let b = "pub fn f() {\n    k::x();\n}\n";
        let files = workspace(
            "extern crate kit as k;\npub mod b;\n",
            &[("crates/app/src/b.rs", b)],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/b.rs"),
            ["crates/app/src/b.rs:2 Ok(\"crates/kit\")"]
        );
    }

    #[test]
    fn extern_crate_self_at_the_root_binds_the_crate_s_root_in_every_module() {
        let b = "pub fn f() {\n    me::store::g();\n}\n";
        let files = workspace(
            "extern crate self as me;\npub mod b;\npub mod store;\n",
            &[
                ("crates/app/src/b.rs", b),
                ("crates/app/src/store.rs", "pub fn g() {}\n"),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/b.rs"),
            ["crates/app/src/b.rs:2 Ok(\"crates/app/src/store.rs\")"]
        );
    }

    #[test]
    fn an_extern_crate_of_another_module_than_the_root_binds_nothing_in_this_one() {
        let files = workspace(
            "pub mod a;\npub mod b;\n",
            &[
                ("crates/app/src/a.rs", "extern crate kit as k;\n"),
                ("crates/app/src/b.rs", "pub fn f() {\n    k::x();\n}\n"),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/b.rs"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn another_file_s_use_of_a_name_an_extern_crate_at_the_root_binds_is_unknown() {
        let files = two_crates(
            "extern crate other as Thing;\npub mod b;\npub mod facade;\n",
            &[
                (
                    "crates/app/src/facade.rs",
                    "pub use kit::some_fn as Thing;\n",
                ),
                (
                    "crates/app/src/b.rs",
                    "pub fn f() {\n    use crate::facade::Thing;\n    Thing::x();\n}\n",
                ),
            ],
        );

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_glob_target_another_target_reaches_too_brings_what_its_file_defines() {
        let files = workspace(
            "pub mod b;\npub mod util;\n",
            &[
                ("crates/app/src/util.rs", "pub struct kit;\n"),
                (
                    "crates/app/src/b.rs",
                    "use crate::util::*;\npub fn f() {\n    kit::x();\n}\n",
                ),
                (
                    "crates/app/tests/it.rs",
                    "#[path = \"../src/util.rs\"]\nmod util;\n",
                ),
            ],
        );

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Ok(\"crates/app/src/util.rs\")".to_owned())
        );
    }

    #[test]
    fn a_glob_target_s_glob_of_a_sysroot_crate_brings_no_name_a_rule_reads() {
        let b = "use super::*;\npub fn f() {\n    kit::x();\n}\n";
        let lib = "use std::collections::*;\npub mod b;\n";
        let files = workspace(lib, &[("crates/app/src/b.rs", b)]);

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Ok(\"crates/kit\")".to_owned())
        );
    }

    #[test]
    fn a_glob_target_s_glob_of_a_dependency_keyed_std_may_bring_any_name() {
        let manifest = "[package]\nname = \"app\"\n[dependencies]\n\
                        std = { path = \"../kit\", package = \"kit\" }\n";
        let b = "use super::*;\npub fn f() {\n    kit::x();\n}\n";
        let lib = "use std::collections::*;\npub mod b;\n";
        let files = with_manifest(manifest, lib, &[("crates/app/src/b.rs", b)]);

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_file_at_no_module_reads_a_path_led_by_two_colons_and_no_other_first_name() {
        let other = [(
            "crates/app/src/gen.rs",
            "fn f() {\n    ::kit::x();\n    kit::x();\n}\n",
        )];

        assert_eq!(
            app_names(&workspace("\n", &other)),
            [
                "crates/app/src/gen.rs:2 Ok(\"crates/kit\")",
                "crates/app/src/gen.rs:3 Err(UnknownName)",
            ]
        );
    }

    #[test]
    fn a_path_led_by_two_colons_is_read_in_the_crates_alone() {
        let lib = "mod util;\nmod store;\nuse crate::util as kit;\nfn f() {\n    ::kit::x();\n    \
                   ::store::x();\n}\n";
        let other = [
            ("crates/app/src/util.rs", "pub fn x() {}\n"),
            ("crates/app/src/store.rs", "pub fn x() {}\n"),
        ];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:3 Ok(\"crates/app/src/util.rs\")",
                "crates/app/src/lib.rs:5 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_type_or_a_module_of_a_block_or_the_module_names_its_own_file() {
        let libs = [
            "fn f() { struct kit; kit::x(); }\n",
            "fn f() { mod kit {} kit::x(); }\n",
            "pub enum kit { A }\nfn f() { kit::A; }\n",
        ];

        for lib in libs {
            let names = app_names(&workspace(lib, &[]));
            let own = "Ok(\"crates/app/src/lib.rs\")";
            assert!(
                names.iter().all(|name| name.ends_with(own)),
                "{lib}: {names:?}"
            );
        }
    }

    #[test]
    fn a_generic_parameter_names_its_own_file() {
        let lib = "fn f<kit: Default>() { kit::default(); }\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            ["crates/app/src/lib.rs:1 Ok(\"crates/app/src/lib.rs\")"]
        );
    }

    #[test]
    fn a_use_of_a_module_or_a_type_is_followed() {
        let lib = "mod util;\nuse crate::util as kit;\nuse crate::util::Kit as tool;\n\
                   fn f() {\n    kit::x();\n    tool::new();\n}\n";
        let other = [("crates/app/src/util.rs", "pub fn x() {}\npub struct Kit;\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/util.rs\")",
                "crates/app/src/lib.rs:3 Ok(\"crates/app/src/util.rs\")",
                "crates/app/src/lib.rs:5 Ok(\"crates/app/src/util.rs\")",
                "crates/app/src/lib.rs:6 Ok(\"crates/app/src/util.rs\")",
            ]
        );
    }

    #[test]
    fn a_use_of_a_function_binds_no_name_a_path_leads_with_and_the_reading_goes_on() {
        let lib = "mod inner { pub fn kit() {} }\nuse inner::kit;\nfn f() {\n    kit::x();\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/lib.rs\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_use_whose_target_the_index_cannot_tell_makes_the_node_unknown() {
        let lib = "use crate::made::kit;\nfn f() {\n    kit::x();\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:1 Ok(\"crates/app/src/lib.rs\")",
                "crates/app/src/lib.rs:3 Err(UnknownName)",
            ]
        );
    }

    #[test]
    fn a_use_of_a_path_out_of_the_crate_is_followed_to_that_crate() {
        let lib = "use kit::Thing;\nfn f() {\n    Thing::new();\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:1 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:3 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_glob_out_of_the_crate_is_read_past() {
        let lib = "use kit::prelude::*;\nfn f() {\n    kit::y();\n    { use kit::more::*; kit::z(); }\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:1 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:3 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_glob_whose_target_holds_the_name_is_followed() {
        let lib = "mod k;\nuse crate::k::*;\nfn f() {\n    kit::x();\n}\n";
        let other = [("crates/app/src/k.rs", "pub mod kit { pub fn x() {} }\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/k.rs\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/app/src/k.rs\")",
            ]
        );
    }

    #[test]
    fn a_glob_whose_target_may_bring_any_name_makes_the_node_unknown() {
        let lib = "mod m;\nuse crate::m::*;\nfn f() {\n    kit::x();\n}\n";
        let other = [("crates/app/src/m.rs", "pub struct M;\nmake!();\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/m.rs\")",
                "crates/app/src/lib.rs:4 Err(UnknownName)",
            ]
        );
    }

    #[test]
    fn a_name_no_glob_of_its_module_brings_is_read_on_in_the_crates() {
        let lib = "mod m;\nuse crate::m::*;\nfn f() {\n    kit::x();\n}\n";
        let other = [("crates/app/src/m.rs", "pub struct M;\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/m.rs\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_glob_of_a_block_shadows_a_binding_of_its_module() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "pub mod api;\npub mod store;\nmod user;\n"),
            ("src/api.rs", "pub mod store { pub fn g() {} }\n"),
            ("src/store.rs", "pub fn g() {}\n"),
            (
                "src/user.rs",
                "use crate::api::store;\nfn f() {\n    use crate::*;\n    store::g();\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/user.rs:1 src/api.rs",
                "src/user.rs:3 src/lib.rs",
                "src/user.rs:4 src/store.rs",
            ]
        );
    }

    #[test]
    fn a_function_a_const_a_static_or_a_macro_named_like_a_dependency_does_not_hide_it() {
        let libs = [
            "pub fn kit() {}\nfn f() { kit::x(); }\n",
            "pub const kit: u8 = 0;\nfn f() { kit::x(); }\n",
            "pub static kit: u8 = 0;\nfn f() { kit::x(); }\n",
            "macro_rules! kit { () => {} }\nfn f() { kit::x(); }\n",
            "fn g() {}\nfn f() { fn kit() {} kit::x(); }\n",
        ];

        for lib in libs {
            assert_eq!(
                app_names(&workspace(lib, &[])),
                ["crates/app/src/lib.rs:2 Ok(\"crates/kit\")"],
                "{lib}"
            );
        }
    }

    #[test]
    fn a_name_no_scope_binds_names_the_dependency_its_package_spells_so() {
        let lib = "fn f() {\n    kit::x();\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            ["crates/app/src/lib.rs:2 Ok(\"crates/kit\")"]
        );
    }

    #[test]
    fn a_name_nothing_binds_and_no_dependency_spells_names_nothing() {
        let lib = "fn f() {\n    tool::x();\n    serde::y();\n}\n";

        assert_eq!(app_names(&workspace(lib, &[])), Vec::<String>::new());
    }

    #[test]
    fn a_target_leads_into_its_library_by_the_name_lib_name_writes() {
        let manifest = format!("{APP}[lib]\nname = \"core_of_app\"\n");
        let other = [
            ("crates/app/src/store.rs", "pub fn x() {}\n"),
            (
                "crates/app/src/main.rs",
                "fn main() { core_of_app::store::x(); }\n",
            ),
        ];

        assert_eq!(
            app_names(&with_manifest(&manifest, "pub mod store;\n", &other)),
            ["crates/app/src/main.rs:1 Ok(\"crates/app/src/store.rs\")"]
        );
    }

    #[test]
    fn a_target_leads_into_its_library_at_the_root_lib_path_names() {
        let manifest = format!("{APP}[lib]\npath = \"src/root.rs\"\n");
        let other = [
            ("crates/app/src/root.rs", "pub mod store;\n"),
            ("crates/app/src/store.rs", "pub fn x() {}\n"),
            ("crates/app/src/main.rs", "fn main() { app::store::x(); }\n"),
        ];

        assert_eq!(
            app_names(&with_manifest(&manifest, "pub mod store;\n", &other)),
            ["crates/app/src/main.rs:1 Ok(\"crates/app/src/store.rs\")"]
        );
    }

    #[test]
    fn a_use_that_binds_a_dependencys_name_to_itself_names_that_crate() {
        let libs = [
            "use kit::{self, Thing};\nfn f() { kit::x(); }\n",
            "use kit;\nfn f() { kit::x(); }\n",
            "pub use kit;\n",
            "use kit as kit;\n",
            "mod inner { pub use kit::{self}; }\nfn f() { inner::kit::x(); }\n",
        ];

        for lib in libs {
            let names = app_names(&workspace(lib, &[]));
            assert!(
                names.contains(&"crates/app/src/lib.rs:1 Ok(\"crates/kit\")".to_owned()),
                "{lib}: {names:?}"
            );
        }
    }

    #[test]
    fn a_dependencys_name_a_blocks_use_binds_into_the_crate_names_where_that_use_goes() {
        let lib = "mod other;\nfn f() {\n    use crate::other::kit;\n    kit::x();\n}\n";
        let other = [("crates/app/src/other.rs", "pub mod kit { pub fn x() {} }\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:3 Ok(\"crates/app/src/other.rs\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/app/src/other.rs\")",
            ]
        );
    }

    #[test]
    fn an_extern_crate_names_its_crate_at_its_line() {
        let lib = "fn f() {}\nextern crate kit as k;\nfn g() { k::x(); }\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:3 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_path_a_target_leads_with_its_packages_library_name_goes_into_that_library() {
        let other = [
            ("crates/app/src/store.rs", "pub fn x() {}\n"),
            ("crates/app/src/main.rs", "fn main() { app::store::x(); }\n"),
            ("crates/app/benches/speed.rs", "use app::store::x;\n"),
        ];

        assert_eq!(
            app_names(&workspace("pub mod store;\n", &other)),
            [
                "crates/app/benches/speed.rs:1 Ok(\"crates/app/src/store.rs\")",
                "crates/app/src/main.rs:1 Ok(\"crates/app/src/store.rs\")",
            ]
        );
    }

    #[test]
    fn a_path_names_the_file_of_the_module_its_steps_reach_before_a_re_export_is_followed() {
        let files = [
            ("Cargo.toml", "[package]\nedition = \"2021\"\n"),
            (
                "src/lib.rs",
                "mod model;\nmod store;\nmod user;\npub(crate) use store::Store;\n",
            ),
            ("src/model.rs", "pub struct Anchor;\n"),
            (
                "src/store/mod.rs",
                "mod format;\npub(crate) use format::Store;\npub use crate::model::*;\n",
            ),
            ("src/store/format.rs", "pub struct Store;\n"),
            (
                "src/user.rs",
                "use crate::Store;\nuse crate::store::Anchor;\n\
                 fn f() {\n    crate::store::format::Store;\n    crate::store::Missing::x();\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/lib.rs:4 src/store/mod.rs",
                "src/store/mod.rs:2 src/store/format.rs",
                "src/store/mod.rs:3 src/model.rs",
                "src/user.rs:1 src/lib.rs",
                "src/user.rs:2 src/store/mod.rs",
                "src/user.rs:4 src/store/format.rs",
                "src/user.rs:5 src/store/mod.rs",
            ]
        );
        assert_eq!(
            imports_of(&files),
            [
                "src/lib.rs -> src/store/format.rs 0 re-exports 1",
                "src/store/mod.rs -> src/model.rs 0 re-exports 1",
                "src/store/mod.rs -> src/store/format.rs 0 re-exports 1",
                "src/user.rs -> ? 2",
                "src/user.rs -> src/store/format.rs 2",
            ]
        );
    }

    #[test]
    fn a_binding_of_the_importing_file_is_followed_and_one_of_another_file_is_its_node() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod api;\nmod store;\nmod user;\nmod other;\n",
            ),
            ("src/api/mod.rs", "pub mod deep;\n"),
            ("src/api/deep.rs", "pub struct X;\n"),
            ("src/store/mod.rs", "pub mod format;\n"),
            ("src/store/format.rs", "pub struct X;\n"),
            (
                "src/user.rs",
                "use crate as c;\nuse crate::api;\npub use crate::store as s;\n\
                 fn f() {\n    c::store::format::X;\n    api::deep::X;\n    s::format::X;\n}\n",
            ),
            ("src/other.rs", "fn f() { crate::user::s::format::X; }\n"),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/other.rs:1 src/user.rs",
                "src/user.rs:1 src/lib.rs",
                "src/user.rs:2 src/api/mod.rs",
                "src/user.rs:3 src/store/mod.rs",
                "src/user.rs:5 src/store/format.rs",
                "src/user.rs:6 src/api/deep.rs",
                "src/user.rs:7 src/store/format.rs",
            ]
        );
    }

    #[test]
    fn a_last_segment_both_a_module_and_an_item_names_the_module_above_and_a_glob_the_child() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod index;\nmod dispatch;\nmod user;\npub(crate) use dispatch::index;\n",
            ),
            ("src/dispatch.rs", "pub fn index() {}\n"),
            ("src/index.rs", "pub struct Thing;\n"),
            (
                "src/user.rs",
                "use crate::index::*;\nfn f() {\n    crate::index();\n    crate::index::Thing;\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/lib.rs:4 src/dispatch.rs",
                "src/user.rs:1 src/index.rs",
                "src/user.rs:3 src/lib.rs",
                "src/user.rs:4 src/index.rs",
            ]
        );
    }

    /// A crate whose module `m` two files hold, `cfg` twins: `m.rs`
    /// holding `m`, `twin.rs` holding `twin`, and `user.rs` its path.
    fn twins<'f>(m: &'f str, twin: &'f str, user: &'f str) -> [(&'f str, &'f str); 6] {
        [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "#[cfg(unix)]\nmod m;\n#[cfg(not(unix))]\n#[path = \"twin.rs\"]\nmod m;\n\
                 mod user;\nmod cli;\n",
            ),
            ("src/m.rs", m),
            ("src/twin.rs", twin),
            ("src/cli.rs", "pub struct A;\n"),
            ("src/user.rs", user),
        ]
    }

    #[test]
    fn a_name_one_file_of_a_module_defines_and_another_binds_names_one_of_the_two() {
        let files = twins(
            "pub struct A;\n",
            "pub use crate::cli::A;\n",
            "fn f() {\n    crate::m::A;\n}\n",
        );

        assert!(named_of(&files).contains(&"src/user.rs:2 src/m.rs or src/twin.rs".to_owned()));
    }

    #[test]
    fn a_module_two_files_hold_names_the_one_that_defines_the_name() {
        let files = twins("pub struct A;\n", "\n", "fn f() {\n    crate::m::A;\n}\n");

        assert!(named_of(&files).contains(&"src/user.rs:2 src/m.rs".to_owned()));
    }

    #[test]
    fn a_name_only_the_other_file_of_a_module_binds_is_unknown_in_this_one() {
        let files = twins(
            "fn f() {\n    kit::x();\n}\n",
            "use crate::cli as kit;\n",
            "\n",
        );

        assert!(named_of(&files).contains(&"src/m.rs:2 ?".to_owned()));
    }

    #[test]
    fn a_type_only_the_other_file_of_a_module_defines_is_unknown_in_this_one() {
        let files = twins("fn f() {\n    kit::x();\n}\n", "pub struct kit;\n", "\n");

        assert!(named_of(&files).contains(&"src/m.rs:2 ?".to_owned()));
    }

    #[test]
    fn a_name_each_file_of_a_module_binds_is_read_in_the_path_s_own_file_alone() {
        let files = twins(
            "use crate::cli as kit;\nfn f() {\n    kit::x();\n}\n",
            "use crate::user as kit;\n",
            "\n",
        );

        assert!(named_of(&files).contains(&"src/m.rs:3 src/cli.rs".to_owned()));
    }

    #[test]
    fn a_name_neither_file_of_a_module_holds_names_one_of_the_two() {
        let files = twins("\n", "\n", "fn f() {\n    crate::m::C;\n}\n");

        assert!(named_of(&files).contains(&"src/user.rs:2 src/m.rs or src/twin.rs".to_owned()));
    }

    #[test]
    fn a_name_only_another_target_sharing_the_root_defines_is_not_seen() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod user;\n"),
            ("src/main.rs", "fn main() {}\npub struct B;\n"),
            ("src/user.rs", "fn f() {\n    crate::B;\n}\n"),
        ];

        assert_eq!(named_of(&files), ["src/user.rs:2 src/lib.rs"]);
    }

    #[test]
    fn a_path_only_a_macro_may_bind_anew_is_read_as_written() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod x;\nmod user;\nfn e() { m!(); { x::g(); } }\n",
            ),
            ("src/x.rs", "pub fn g() {}\n"),
            (
                "src/user.rs",
                "use crate::x as y;\nfn a() { m!(); y::g(); }\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/lib.rs:3 src/x.rs",
                "src/user.rs:1 src/x.rs",
                "src/user.rs:2 src/x.rs",
            ]
        );
    }

    #[test]
    fn a_child_modules_name_an_item_or_a_generic_parameter_binds_anew_names_its_own_file() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod x;\nfn f<x>() { x::g(); }\nfn h() { mod x {} x::g(); }\n",
            ),
            ("src/x.rs", "pub fn g() {}\n"),
        ];

        assert_eq!(
            named_of(&files),
            ["src/lib.rs:2 src/lib.rs", "src/lib.rs:3 src/lib.rs"]
        );
    }

    #[test]
    fn a_path_led_by_a_name_a_blocks_use_binds_names_where_that_use_goes_on() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod x;\nmod store;\nmod user;\n"),
            ("src/x.rs", "pub fn g() {}\n"),
            ("src/store.rs", "pub mod format;\n"),
            ("src/store/format.rs", "pub struct X;\n"),
            (
                "src/user.rs",
                "use crate::x as y;\n\
                 fn a() {\n    use crate as c;\n    c::store::format::X;\n}\n\
                 fn b() {\n    use crate::store;\n    store::format::X;\n}\n\
                 fn d() {\n    use crate::store as y;\n    { y::format::X; }\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/user.rs:1 src/x.rs",
                "src/user.rs:3 src/lib.rs",
                "src/user.rs:4 src/store/format.rs",
                "src/user.rs:7 src/store.rs",
                "src/user.rs:8 src/store/format.rs",
                "src/user.rs:11 src/store.rs",
                "src/user.rs:12 src/store/format.rs",
            ]
        );
    }

    #[test]
    fn a_path_led_by_a_name_a_glob_of_its_module_brings_names_where_the_globs_target_goes_on() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod store;\nmod tools;\nmod b;\nmod c;\n"),
            ("src/store.rs", "pub mod format;\n"),
            ("src/store/format.rs", "pub struct X;\n"),
            ("src/tools/mod.rs", "mod x;\nmod child;\n"),
            ("src/tools/child.rs", "pub mod deep;\n"),
            ("src/tools/child/deep.rs", "pub struct Z;\n"),
            (
                "src/tools/x.rs",
                "use super::*;\nfn f() { child::deep::Z; }\n",
            ),
            ("src/b.rs", "use crate::store::*;\nfn f() { format::X; }\n"),
            ("src/c.rs", "use crate::*;\nfn f() { store::format::X; }\n"),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/b.rs:1 src/store.rs",
                "src/b.rs:2 src/store/format.rs",
                "src/c.rs:1 src/lib.rs",
                "src/c.rs:2 src/store/format.rs",
                "src/tools/x.rs:1 src/tools/mod.rs",
                "src/tools/x.rs:2 src/tools/child/deep.rs",
            ]
        );
    }

    #[test]
    fn a_name_two_globs_bring_or_an_opaque_target_may_bring_is_unknown() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod a;\nmod b;\nmod made;\nmod two;\nmod one;\n",
            ),
            ("src/a.rs", "pub mod x;\n"),
            ("src/a/x.rs", "pub struct Y;\n"),
            ("src/b.rs", "pub mod x;\n"),
            ("src/b/x.rs", "pub struct Y;\n"),
            ("src/made.rs", "make!();\n"),
            (
                "src/two.rs",
                "use crate::a::*;\nuse crate::b::*;\nfn f() { x::Y; }\n",
            ),
            ("src/one.rs", "use crate::made::*;\nfn f() { x::Y; }\n"),
        ];
        assert_eq!(
            named_of(&files),
            [
                "src/one.rs:1 src/made.rs",
                "src/one.rs:2 ?",
                "src/two.rs:1 src/a.rs",
                "src/two.rs:2 src/b.rs",
                "src/two.rs:3 ?",
            ]
        );
    }

    #[test]
    fn a_child_module_the_module_above_holds_as_nothing_else_is_named_by_a_path_ending_at_it() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod store;\nmod p;\nmod b;\npub use p::*;\nsome_macro!();\n",
            ),
            ("src/store.rs", "pub struct X;\n"),
            ("src/p.rs", "pub struct P;\n"),
            (
                "src/b.rs",
                "pub use crate::store;\npub(crate) use crate::store as s2;\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/b.rs:1 src/store.rs",
                "src/b.rs:2 src/store.rs",
                "src/lib.rs:4 src/p.rs",
            ]
        );
    }

    #[test]
    fn a_module_declared_where_no_file_of_the_tree_holds_it_is_an_unknown_named_node() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "#[path = \"../../outside/gen.rs\"]\npub mod gen;\n\
                 pub mod missing;\npub mod twice;\nmod b;\n",
            ),
            ("src/twice.rs", "pub struct X;\n"),
            ("src/twice/mod.rs", "pub struct X;\n"),
            (
                "src/b.rs",
                "fn f() {\n    crate::gen::X;\n    crate::missing::X;\n    crate::twice::X;\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            ["src/b.rs:2 ?", "src/b.rs:3 ?", "src/b.rs:4 ?"]
        );
    }

    #[test]
    fn a_named_node_is_unknown_only_where_the_resolver_cannot_tell_it() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod made;\nmod glob;\nmod model;\nmod cycle;\nmod user;\n\
                 fn f() { super::above(); }\n",
            ),
            (
                "src/made.rs",
                "macro_rules! make { ($n:ident) => { pub struct $n; } }\nmake!(Made);\n",
            ),
            ("src/glob.rs", "pub use crate::model::*;\n"),
            ("src/model.rs", "pub struct Anchor;\n"),
            (
                "src/cycle.rs",
                "pub use self::b as c;\npub use self::c as b;\nfn f() { c::x(); }\n",
            ),
            (
                "src/user.rs",
                "fn f() {\n    crate::made::Made;\n    crate::glob::Anchor;\n    \
                 crate::cycle::c;\n}\n\
                 macro_rules! m { ($m:ident) => { crate::$m::g() }; }\n",
            ),
            ("src/stray.rs", "use crate::model::Anchor;\n"),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/cycle.rs:1 ?",
                "src/cycle.rs:2 ?",
                "src/cycle.rs:3 ?",
                "src/glob.rs:1 src/model.rs",
                "src/lib.rs:6 ?",
                "src/stray.rs:1 ?",
                "src/user.rs:2 src/made.rs",
                "src/user.rs:3 src/glob.rs",
                "src/user.rs:4 src/cycle.rs",
                "src/user.rs:6 ?",
            ]
        );
    }
}
