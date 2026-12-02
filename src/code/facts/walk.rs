//! The `mod` walk over a tree's Rust files, which carries a state from
//! each target's root down the declarations that reach each file.
//!
//! The walk goes forward from each crate's targets as cargo finds them
//! without a manifest table: `src/lib.rs`, `src/main.rs`, `build.rs`, and
//! each `src/bin/`, `tests/`, `benches/` and `examples/` file (`x.rs` or
//! `x/main.rs`); a target a manifest's `path =` names elsewhere is not
//! read. From each file it follows the `mod name;` declarations the file
//! records, to `name.rs` or `name/mod.rs` in the module's directory, or
//! to the file a relative `#[path]` names (an absolute one names no file
//! of the tree); the module's directory takes a segment for each inline
//! `mod` around the declaration, none for a function or any other item
//! it stands in. With both `name.rs` and `name/mod.rs` present it follows
//! `name.rs`, and names the other to the state, which rustc refuses. A
//! module's directory is its file's own for a target's root, a `mod.rs`
//! and a file a `#[path]` names, which rustc reads as a `mod.rs`, and
//! `name/` beside any other `name.rs`.
//!
//! A file an anchor brings in from outside the walk is a root or a
//! module like any other, but the walk does not follow its own
//! declarations: what it declares is read for no other file.

use std::collections::{BTreeMap, BTreeSet, btree_map};

use super::crates::{Crates, Files};
use super::path::{file_name, join, parent, resolve};
use crate::code::index::{DefinitionKind, FileIndex, FileKind, ModuleFile, Role, ScopeId, Segment};

/// The root file of a crate's library, from the crate's directory.
pub(super) const LIBRARY_ROOT: &str = "src/lib.rs";

/// The files of a target's root in a crate, by their path from the
/// crate's directory, with the target each is the root of.
const ROOT_FILES: [(&str, TargetRoot); 3] = [
    (LIBRARY_ROOT, TargetRoot::Lib),
    ("src/main.rs", TargetRoot::Bin),
    ("build.rs", TargetRoot::Build),
];

/// The directories each of whose files is a target's root, with the
/// target each is the root of.
const ROOT_DIRS: [(&str, TargetRoot); 4] = [
    ("src/bin", TargetRoot::Bin),
    ("tests", TargetRoot::Test),
    ("benches", TargetRoot::Bench),
    ("examples", TargetRoot::Example),
];

/// The kind of cargo target a Rust file is the root of, as cargo finds
/// targets without a manifest table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TargetRoot {
    Lib,
    Bin,
    Build,
    Test,
    Bench,
    Example,
}

impl TargetRoot {
    /// Whether cargo gives a target of this kind its package's library:
    /// every kind but the library itself and the build script.
    pub(super) const fn uses_library(self) -> bool {
        match self {
            Self::Bin | Self::Test | Self::Bench | Self::Example => true,
            Self::Lib | Self::Build => false,
        }
    }
}

/// What the walk carries to each file: a state that only rises, so a file
/// is followed again only when the state it is reached with rises, and
/// then with what rose alone. Each implementor but the targets of a file
/// (`modules.rs`) rises at most once, so a file is followed at most twice
/// each way it is reached, by a `#[path]` or not, four times in all, and
/// the walk is linear in the tree. The targets of a file rise once for
/// each target that reaches it, each carried on alone, so that walk is
/// linear in the pairs of a file and a target that reaches it.
pub(super) trait Reach<'i>: Sized + Clone {
    /// What every state of one walk builds on.
    type Shared;

    /// The state the target's root at `root` starts with.
    fn root(root: &'i str, crates: &Crates<'i>) -> Self;

    /// The state the file `declared` names is reached with from a file
    /// reached with this one.
    fn through(&self, declared: &Declared<'i>, shared: &mut Self::Shared) -> Self;

    /// The state the second file of `declared` is reached with, when it
    /// has one; `None` leaves that file to other declarations.
    fn second_file(&self, declared: &Declared<'i>, shared: &mut Self::Shared) -> Option<Self>;

    /// Join `other` into this state: what of it this state lacked, which
    /// the walk carries on; `None` where it did not rise.
    fn join(&mut self, other: Self) -> Option<Self>;
}

/// A `mod name;` declaration the walk follows.
pub(super) struct Declared<'i> {
    /// The file it names.
    pub(super) file: &'i str,
    /// `name/mod.rs` when `file` is `name.rs` and both are present.
    pub(super) second_file: Option<&'i str>,
    /// Test code when the declaration is.
    pub(super) role: Role,
    /// The names of the inline modules around it, outermost first, and
    /// its own; `None` when a function or another item that is no module
    /// encloses it, as such a block's module has no path.
    pub(super) segments: Option<Vec<&'i str>>,
    /// Whether a `#[path]` names its file, which then holds its own `mod`
    /// declarations' files beside it, as a `mod.rs` does.
    pub(super) by_path: bool,
}

/// What a walk found: the state each reached file is reached with, and
/// the files a `#[path]` is the only way into.
pub(super) struct Walked<'i, R> {
    pub(super) reached: BTreeMap<&'i str, R>,
    pub(super) path_only: BTreeSet<&'i str>,
}

/// The state each Rust file of `files` and `outside` that a target's walk
/// reaches is reached with, joined over every declaration that reaches
/// it, and the files a `#[path]` is the only way into; `crates` is of the
/// same files. The
/// declarations of `outside`'s files are not followed. A file is followed
/// apart as a `#[path]` names it and as a plain declaration does, as rustc
/// reads its declarations from another directory in each, each way with
/// the state of the declarations that reach it that way alone: at most
/// four times.
pub(super) fn walk<'i, R: Reach<'i>>(
    files: &Files<'i>,
    outside: &Files<'i>,
    crates: &Crates<'i>,
    shared: &mut R::Shared,
) -> Walked<'i, R> {
    let roots = roots(files, outside, crates);
    let find = |candidate: &str| {
        files
            .get_key_value(candidate)
            .or_else(|| outside.get_key_value(candidate))
            .map(|(&found, _)| found)
    };
    let mut states: BTreeMap<(&str, bool), R> = BTreeMap::new();
    let mut pending: Vec<(&str, R, bool)> = roots
        .iter()
        .map(|&root| (root, R::root(root, crates), false))
        .collect();
    while let Some((path, state, named_by_path)) = pending.pop() {
        let Some(state) = carried(&mut states, (path, named_by_path), state) else {
            continue;
        };
        let Some((_, index)) = files.get(path) else {
            continue;
        };
        let declaring = Declaring::of(path, named_by_path || roots.contains(path), index);
        for module in &index.rust.module_files {
            let Some(declared) = declaring.declared(module, find) else {
                continue;
            };
            if let Some(second) = declared.second_file
                && let Some(reached) = state.second_file(&declared, shared)
            {
                pending.push((second, reached, false));
            }
            let reached = state.through(&declared, shared);
            pending.push((declared.file, reached, declared.by_path));
        }
    }
    walked(states)
}

/// What the walk carries on from `state` joined into the state at `key`
/// of `states`: all of it where it is new, what rose where it rose;
/// `None` where it did not, and its file is not followed again.
fn carried<'i, R: Reach<'i>>(
    states: &mut BTreeMap<(&'i str, bool), R>,
    key: (&'i str, bool),
    state: R,
) -> Option<R> {
    match states.entry(key) {
        btree_map::Entry::Vacant(vacant) => Some(vacant.insert(state).clone()),
        btree_map::Entry::Occupied(mut occupied) => occupied.get_mut().join(state),
    }
}

/// What `states`, each file's state by whether a `#[path]` names it,
/// give: the two states of a file joined, and the files a `#[path]` names.
fn walked<'i, R: Reach<'i>>(states: BTreeMap<(&'i str, bool), R>) -> Walked<'i, R> {
    let path_only = states
        .keys()
        .filter(|&&(path, by)| by && !states.contains_key(&(path, false)));
    let path_only = path_only.map(|(path, _)| *path).collect();
    let mut reached: BTreeMap<&str, R> = BTreeMap::new();
    for ((path, _), state) in states {
        match reached.entry(path) {
            btree_map::Entry::Vacant(vacant) => {
                vacant.insert(state);
            }
            btree_map::Entry::Occupied(mut occupied) => {
                // What rose is carried nowhere: the walk is over.
                occupied.get_mut().join(state);
            }
        }
    }
    Walked { reached, path_only }
}

/// The Rust files of `files` and `outside` that are a target's root.
fn roots<'i>(files: &Files<'i>, outside: &Files<'i>, crates: &Crates<'i>) -> BTreeSet<&'i str> {
    files
        .iter()
        .chain(outside)
        .filter(|(_, (kind, _))| *kind == FileKind::Rust)
        .map(|(&path, _)| path)
        .filter(|path| relative_to_crate(path, crates).is_some_and(|r| target_root(r).is_some()))
        .collect()
}

/// The target whose root `relative`, a Rust file's path from its crate's
/// directory, is; `None` for a file that is no target's root.
pub(super) fn target_root(relative: &str) -> Option<TargetRoot> {
    let file = ROOT_FILES.iter().find(|(root, _)| *root == relative);
    let in_dir = || {
        ROOT_DIRS.iter().find(|(dir, _)| {
            let rest = relative
                .strip_prefix(dir)
                .and_then(|rest| rest.strip_prefix('/'));
            rest.is_some_and(|rest| match rest.split_once('/') {
                None => rest.ends_with(".rs"),
                Some((_, file)) => file == "main.rs",
            })
        })
    };
    file.or_else(in_dir).map(|(_, target)| *target)
}

/// The directory whose files the `mod` declarations of the Rust file at
/// `file` name: a file that owns its directory, a target's root or one a
/// `#[path]` names, and a `mod.rs` hold their modules beside them, any
/// other `x.rs` holds them in `x/`, as rustc reads them. `None` for a file
/// whose name does not end in `.rs`.
pub(super) fn children_directory(file: &str, owns_directory: bool) -> Option<String> {
    let dir = parent(file);
    match owns_directory || file_name(file) == "mod.rs" {
        true => Some(dir.to_owned()),
        false => Some(join(dir, file_name(file).strip_suffix(".rs")?)),
    }
}

/// `path` from its crate's directory; `None` outside every crate.
pub(super) fn relative_to_crate<'p>(path: &'p str, crates: &Crates<'_>) -> Option<&'p str> {
    match crates.crate_of(path)? {
        "" => Some(path),
        root => path
            .strip_prefix(root)
            .and_then(|rest| rest.strip_prefix('/')),
    }
}

/// A file whose module declarations are followed.
struct Declaring<'i> {
    path: &'i str,
    /// Whether its `mod` declarations name files beside it.
    owns_directory: bool,
    index: &'i FileIndex,
    /// Its scopes that are modules: the directories of a module file
    /// declared inside them.
    modules: BTreeSet<ScopeId>,
}

impl<'i> Declaring<'i> {
    fn of(path: &'i str, owns_directory: bool, index: &'i FileIndex) -> Self {
        let modules = index
            .definitions
            .iter()
            .filter(|definition| definition.kind == DefinitionKind::Module)
            .map(|definition| definition.scope)
            .collect();
        Self {
            path,
            owns_directory,
            index,
            modules,
        }
    }

    /// The declaration `module`, declared here, with the file it names as
    /// `find` finds it by its path; `None` when there is none.
    fn declared(
        &self,
        module: &ModuleFile,
        find: impl Fn(&str) -> Option<&'i str>,
    ) -> Option<Declared<'i>> {
        let name = self.name_of(module.scope)?;
        let inline_names = self.inline_modules(module.scope);
        let dir = children_directory(self.path, self.owns_directory)?;
        let inline = inline_names
            .iter()
            .fold(dir, |dir, module| join(&dir, module));
        let candidates = match &module.path {
            Some(named) if inline_names.is_empty() => vec![resolve(parent(self.path), named)],
            Some(named) => vec![resolve(&inline, named)],
            None => vec![
                resolve(&inline, &format!("{name}.rs")),
                resolve(&inline, &format!("{name}/mod.rs")),
            ],
        };
        let mut found = candidates
            .into_iter()
            .filter_map(|candidate| find(&candidate?));
        let file = found.next()?;
        let segments = (!self.is_in_item(module.scope)).then(|| {
            let mut segments = inline_names;
            segments.push(name);
            segments
        });
        Some(Declared {
            file,
            second_file: found.next(),
            role: module.role,
            segments,
            by_path: module.path.is_some(),
        })
    }

    /// Whether a scope around the scope `id` is an item that is no module.
    fn is_in_item(&self, id: ScopeId) -> bool {
        let parent_of = |id: ScopeId| {
            let parent = self.index.scopes.get(id.at())?.parent;
            parent.filter(|parent| *parent < id)
        };
        std::iter::successors(parent_of(id), |current| parent_of(*current))
            .any(|current| !self.modules.contains(&current))
    }

    /// The last name of the scope `id`.
    fn name_of(&self, id: ScopeId) -> Option<&'i str> {
        match self.index.scopes.get(id.at())?.name.last()? {
            Segment::Name(name) | Segment::Impl { name, .. } => Some(name),
        }
    }

    /// The names of the inline modules around the scope `id`, outermost
    /// first. A parent's id is below its child's, so the walk ends.
    fn inline_modules(&self, id: ScopeId) -> Vec<&'i str> {
        let mut names = Vec::new();
        let mut next = self
            .index
            .scopes
            .get(id.at())
            .and_then(|scope| scope.parent);
        while let Some(current) = next.filter(|current| *current < id) {
            if self.modules.contains(&current) {
                names.extend(self.name_of(current));
            }
            next = self
                .index
                .scopes
                .get(current.at())
                .and_then(|scope| scope.parent)
                .filter(|parent| *parent < current);
        }
        names.reverse();
        names
    }
}
