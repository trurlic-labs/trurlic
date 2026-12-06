//! The roots of the targets of a tree's packages, as cargo finds them.
//!
//! A package's manifest states targets and turns the discovery of a kind
//! on or off ([`Package`]). A stated target's root is the file its `path`
//! names from the manifest's directory. One with no `path` is the file
//! discovery finds for it: for the library and the build script the one
//! file of their kind, for any other kind the one file of its name, none
//! where two are. Where discovery of a kind is on, each file it finds is
//! a root as well, unless a stated target of the kind takes its name or
//! its path, and for the library and the build script, one a package,
//! unless one is stated. Discovery finds `src/lib.rs`, `build.rs`,
//! `src/main.rs` named as the package, and each `x.rs` and `x/main.rs`
//! named `x` in `src/bin/`, `tests/`, `benches/` and `examples/`. A kind's
//! discovery the manifest does not state is on, but in edition 2015 beside
//! a target of the kind it states, as cargo reads it; a package whose
//! edition is unknown is read by the newest rules. Edition 2015's legacy
//! places, `src/<name>.rs` for a stated binary among them, are not
//! searched.
//!
//! Cargo builds the targets of a package alone, so a manifest with no
//! `[package]`, a virtual workspace's root or one with neither table,
//! roots no target. One with no index, a syntax error mid-edit, roots
//! what discovery finds with nothing stated, so an edit moves no file out
//! of its module. A root is a walked Rust file: an anchored file outside
//! the walk is read through no target of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use super::layout::{Crates, Files, MANIFEST};
use crate::code::facts::path::{join, resolve};
use crate::code::index::{Edition, FileKind, Manifest, Package, Target, TargetKind};

/// The root of a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::code::facts) struct Root<'i> {
    pub(in crate::code::facts) file: &'i str,
    pub(in crate::code::facts) kind: TargetKind,
    /// The directory of its package's manifest.
    pub(in crate::code::facts) package: &'i str,
}

/// The roots of the targets of a tree's packages.
#[derive(Debug, Default)]
pub(in crate::code::facts) struct Roots<'i> {
    /// By file, then kind: a file can be the root of several targets.
    roots: BTreeSet<Root<'i>>,
    /// The root of each package's library, by the package's directory.
    libraries: BTreeMap<&'i str, &'i str>,
}

impl<'i> Roots<'i> {
    /// The roots of the targets of the packages whose manifests `crates`
    /// holds as walked, among `files`, the walked files, each package of
    /// its edition in `editions`. A manifest that `files` lacks or `unread`
    /// holds has no index.
    pub(in crate::code::facts) fn of(
        files: &Files<'i>,
        crates: &Crates<'i>,
        unread: &BTreeSet<&str>,
        editions: &BTreeMap<&str, Edition>,
    ) -> Self {
        let mut roots = BTreeSet::new();
        for &dir in crates.walked() {
            let path = join(dir, MANIFEST);
            let index = files
                .get(path.as_str())
                .filter(|_| !unread.contains(path.as_str()));
            let package = match index {
                None => None,
                Some((_, index)) => match index.manifest.as_deref() {
                    Some(Manifest {
                        package: Some(package),
                        ..
                    }) => Some(package),
                    // A manifest with no package, or one cargo refuses.
                    Some(Manifest { package: None, .. }) | None => continue,
                },
            };
            let discovery = Discovery {
                dir,
                files,
                package,
                edition: editions.get(dir).copied(),
            };
            for kind in TargetKind::ALL {
                let found = discovery.roots(kind).into_iter();
                roots.extend(found.map(|file| Root {
                    file,
                    kind,
                    package: dir,
                }));
            }
        }
        let libraries = roots
            .iter()
            .filter(|root| root.kind == TargetKind::Lib)
            .map(|root| (root.package, root.file))
            .collect();
        Self { roots, libraries }
    }

    /// Each root, by file and then kind.
    pub(in crate::code::facts) fn iter(&self) -> impl Iterator<Item = &Root<'i>> {
        self.roots.iter()
    }

    /// The kind of the target whose root `file` is, the first of
    /// [`TargetKind::ALL`] where it is the root of several; `None` for a
    /// file that is no target's root.
    pub(in crate::code::facts) fn kind_of(&self, file: &str) -> Option<TargetKind> {
        let first = Root {
            file,
            kind: TargetKind::Lib,
            package: "",
        };
        // A set of roots is one of shorter-lived roots too, which `first` is.
        let roots: &BTreeSet<Root<'_>> = &self.roots;
        let root = roots.range(first..).next()?;
        (root.file == file).then_some(root.kind)
    }

    /// The root of the library of the package at `dir`.
    pub(in crate::code::facts) fn library(&self, dir: &str) -> Option<&'i str> {
        self.libraries.get(dir).copied()
    }
}

/// What a package's targets are found among: its directory, the walked
/// files, what its manifest states, `None` where it states nothing that
/// reads, and its edition, `None` where it is unknown.
struct Discovery<'f, 'i> {
    dir: &'i str,
    files: &'f Files<'i>,
    package: Option<&'i Package>,
    edition: Option<Edition>,
}

/// A file discovery finds: its target's name, `None` for the library, the
/// build script and the binary of a package with no name, and its path.
type Found<'i> = (Option<&'i str>, &'i str);

impl<'i> Discovery<'_, 'i> {
    /// The roots of the package's targets of `kind`, as the module's doc
    /// reads them.
    fn roots(&self, kind: TargetKind) -> Vec<&'i str> {
        let stated: Vec<&'i Target> = self
            .package
            .map(|package| package.targets_of(kind).collect())
            .unwrap_or_default();
        let found = self.found(kind);
        let paths: Vec<Option<&'i str>> = stated
            .iter()
            .map(|target| self.rust_file(&resolve(self.dir, target.path.as_deref()?)?))
            .collect();
        let mut roots: Vec<&'i str> = stated
            .iter()
            .zip(&paths)
            .filter_map(|(target, path)| match &target.path {
                Some(_) => *path,
                None => named(&found, kind, target.name.as_deref()),
            })
            .collect();
        let stated_discovery = self.package.and_then(|package| package.discovery_of(kind));
        let discovers = match stated_discovery {
            Some(on) => on,
            None => self.edition != Some(Edition::Rust2015) || stated.is_empty(),
        };
        if discovers && (has_many(kind) || stated.is_empty()) {
            let taken = |(name, file): &Found<'i>| {
                stated
                    .iter()
                    .any(|target| name.is_some() && target.name.as_deref() == *name)
                    || paths.contains(&Some(*file))
            };
            roots.extend(
                found
                    .iter()
                    .filter(|found| !taken(found))
                    .map(|(_, file)| *file),
            );
        }
        roots
    }

    /// The files discovery finds for targets of `kind`.
    fn found(&self, kind: TargetKind) -> Vec<Found<'i>> {
        let one = |file: &str| {
            let found = self.rust_file(&join(self.dir, file));
            found.map(|found| (None, found)).into_iter().collect()
        };
        match kind {
            TargetKind::Lib => one("src/lib.rs"),
            TargetKind::Build => one("build.rs"),
            TargetKind::Bin => {
                let name = self.package.and_then(|package| package.name.as_deref());
                let main = self.rust_file(&join(self.dir, "src/main.rs"));
                main.map(|main| (name, main))
                    .into_iter()
                    .chain(self.in_directory("src/bin"))
                    .collect()
            }
            TargetKind::Test => self.in_directory("tests"),
            TargetKind::Bench => self.in_directory("benches"),
            TargetKind::Example => self.in_directory("examples"),
        }
    }

    /// Each Rust file `x.rs` and `x/main.rs` in the directory `directory`
    /// of the package, named `x`.
    fn in_directory(&self, directory: &str) -> Vec<Found<'i>> {
        let prefix = format!("{}/", join(self.dir, directory));
        let from = (Bound::Included(prefix.as_str()), Bound::Unbounded);
        let below = self.files.range::<str, _>(from);
        let below = below.take_while(|(path, _)| path.starts_with(&prefix));
        let rust = below.filter(|(_, (kind, _))| *kind == FileKind::Rust);
        rust.filter_map(|(&path, _)| {
            let rest = path.get(prefix.len()..)?;
            let name = match rest.split_once('/') {
                None => rest.strip_suffix(".rs")?,
                Some((name, "main.rs")) => name,
                Some(_) => return None,
            };
            Some((Some(name), path))
        })
        .collect()
    }

    /// The walked Rust file at `path`.
    fn rust_file(&self, path: &str) -> Option<&'i str> {
        let (&file, (kind, _)) = self.files.get_key_value(path)?;
        (*kind == FileKind::Rust).then_some(file)
    }
}

/// The file of `found` a stated target of `kind` with no `path` and
/// `name` is: the one file of the library or the build script, else the
/// one of its name; `None` where none is, or where two are, which cargo
/// refuses.
fn named<'i>(found: &[Found<'i>], kind: TargetKind, name: Option<&str>) -> Option<&'i str> {
    let mut matching = found
        .iter()
        .filter(|(each, _)| !has_many(kind) || (each.is_some() && *each == name));
    match (matching.next(), matching.next()) {
        (Some((_, file)), None) => Some(file),
        (None, _) | (Some(_), Some(_)) => None,
    }
}

/// Whether a package may have more than one target of `kind`: of every
/// kind but the library and the build script.
const fn has_many(kind: TargetKind) -> bool {
    match kind {
        TargetKind::Bin | TargetKind::Test | TargetKind::Bench | TargetKind::Example => true,
        TargetKind::Lib | TargetKind::Build => false,
    }
}
