//! The crates a tree's code may lead a path out of its own crate with, as
//! a reading of names reads them (`reading.rs`, `names.rs`): by each
//! crate's directory, what each name its package's normal and build
//! dependencies go by names, the name its code spells its library by and
//! where the library's root is, and the names an `extern crate` at a
//! target's root adds to every module of the target.

use std::collections::{BTreeMap, BTreeSet};

use super::crate_graph::{Crate, Endpoint, Required};
use super::crates::{Files, MANIFEST};
use super::path::{file_name, join, parent};
use super::walk::LIBRARY_ROOT;
use crate::code::index::DependencyKind;

/// A package's library as its targets' code reads it: the name it spells
/// it by, and its root's path from the package's directory as `[lib]
/// path` writes it, `None` where it writes none.
#[derive(Debug)]
struct Library<'i> {
    name: String,
    path: Option<&'i str>,
}

/// The crates of a tree as its code names them, by each crate's
/// directory.
#[derive(Debug)]
pub(super) struct Packages<'i> {
    /// Where each judged dependency a read manifest states is, by the
    /// name its package's code spells it by: none for one of the registry
    /// or a git repository.
    by_name: BTreeMap<&'i str, BTreeMap<String, Vec<Endpoint<'i>>>>,
    /// The name each package's code spells its library by, and its root
    /// file; `None` where `[lib] path` puts it elsewhere than the walk
    /// reads a library's root.
    libraries: BTreeMap<&'i str, (String, Option<&'i str>)>,
    /// The names an `extern crate` at a root of a target of each crate
    /// binds.
    prelude: BTreeMap<&'i str, BTreeSet<&'i str>>,
    /// The crates whose manifest has no index.
    unread: BTreeSet<&'i str>,
}

impl<'i> Packages<'i> {
    /// The packages of `files`, whose crates are `crates` and whose
    /// manifests state `required`.
    pub(super) fn of(
        files: &Files<'i>,
        crates: &BTreeMap<&'i str, Crate<'i>>,
        required: &BTreeMap<&'i str, Vec<Required<'i>>>,
    ) -> Self {
        let unread = crates.iter().filter_map(|(&dir, found)| match found {
            Crate::Unread => Some(dir),
            Crate::Read { .. } => None,
        });
        let mut by_name: BTreeMap<&str, BTreeMap<String, Vec<Endpoint<'i>>>> = BTreeMap::new();
        for (&dir, required) in required {
            let names = by_name.entry(dir).or_default();
            for required in required.iter().filter(|required| is_judged(required.kind)) {
                let nodes = names.entry(spelled(required.name)).or_default();
                if let Some(to) = required.to
                    && !nodes.contains(&to)
                {
                    nodes.push(to);
                }
            }
        }
        let libraries = libraries(files).into_iter().map(|(dir, library)| {
            let root = join(dir, LIBRARY_ROOT);
            let at = library.path.map(|path| path.trim_start_matches("./"));
            let read = at.is_none_or(|path| path == LIBRARY_ROOT);
            let root = files.get_key_value(root.as_str()).filter(|_| read);
            (dir, (library.name, root.map(|(root, _)| *root)))
        });
        Self {
            by_name,
            libraries: libraries.collect(),
            prelude: BTreeMap::new(),
            unread: unread.collect(),
        }
    }

    /// Add `name` to the names an `extern crate` at a target's root of
    /// the crate at `dir` binds.
    pub(super) fn add_prelude(&mut self, dir: &'i str, name: &'i str) {
        self.prelude.entry(dir).or_default().insert(name);
    }

    /// Whether a crate goes by `name` for the code of the crate at `dir`:
    /// `std`, `core`, a judged dependency, its library, or a name an
    /// `extern crate` at the root of one of its targets binds.
    pub(super) fn goes_by(&self, dir: Option<&str>, name: &str) -> bool {
        let Some(dir) = dir else {
            return name == "std" || name == "core";
        };
        let library = self.libraries.get(dir);
        name == "std"
            || name == "core"
            || self.is_keyed(dir, name)
            || library.is_some_and(|(library, _)| library == name)
            || self.in_prelude(dir, name)
    }

    /// Whether an `extern crate` at the root of a target of the crate at
    /// `dir` binds `name`.
    pub(super) fn in_prelude(&self, dir: &str, name: &str) -> bool {
        self.prelude
            .get(dir)
            .is_some_and(|names| names.contains(name))
    }

    /// Whether a judged dependency of the package at `dir` goes by `name`.
    pub(super) fn is_keyed(&self, dir: &str, name: &str) -> bool {
        let names = self.by_name.get(dir);
        names.is_some_and(|names| names.contains_key(name))
    }

    /// The name the code of the crate at `dir` spells its library by, and
    /// the library's root file, `None` where the walk does not read it.
    pub(super) fn library(&self, dir: &str) -> Option<(&str, Option<&'i str>)> {
        let (name, root) = self.libraries.get(dir)?;
        Some((name, *root))
    }

    /// Where the judged dependencies the package at `dir` spells `name`
    /// are; `None` where its manifest has no index.
    pub(super) fn nodes(&self, dir: &str, name: &str) -> Option<&[Endpoint<'i>]> {
        if self.unread.contains(dir) {
            return None;
        }
        let nodes = self.by_name.get(dir).and_then(|names| names.get(name));
        Some(nodes.map_or(&[][..], Vec::as_slice))
    }
}

/// Whether a rule judges a dependency of this kind: a normal or build
/// one, not one of the tests'.
pub(super) const fn is_judged(kind: DependencyKind) -> bool {
    match kind {
        DependencyKind::Normal | DependencyKind::Build => true,
        DependencyKind::Dev => false,
    }
}

/// The library of each package of `files`' manifests, by the package's
/// directory: named by `[lib] name` as written, else by the package's name
/// ([`spelled`]).
fn libraries<'i>(files: &Files<'i>) -> BTreeMap<&'i str, Library<'i>> {
    let manifests = files.iter().filter(|(path, _)| file_name(path) == MANIFEST);
    let packages = manifests.filter_map(|(&path, (_, index))| {
        let package = index.manifest.as_deref()?.package.as_ref()?;
        Some((parent(path), package))
    });
    let libraries = packages.filter_map(|(dir, package)| {
        let name = match &package.library_name {
            // clone: the library's name outlives the borrow of its index.
            Some(name) => name.clone(),
            None => spelled(package.name.as_deref()?),
        };
        let path = package.library_path.as_deref();
        Some((dir, Library { name, path }))
    });
    libraries.collect()
}

/// A package's or a dependency's name as code spells it, each `-` as `_`.
fn spelled(name: &str) -> String {
    name.replace('-', "_")
}
