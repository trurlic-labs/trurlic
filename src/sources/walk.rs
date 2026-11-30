//! Which files are the tree's sources, and what is at an anchor's path.
//!
//! The walk goes down from the code root and takes every source file of a
//! language the index reads ([`FileKind::is_code`]) and every
//! `Cargo.toml`: a count of the tree's definitions needs every source
//! file, and a Rust file's role needs its crate's manifest and the module
//! declarations that reach it, so the tree's facts hold all of them. A data or prose file is read when an
//! anchor names it. The walk never leaves the tree the call comes from,
//! and passes over what no one writes source in, each by a stated rule:
//! every entry whose name starts with `.` (`.git`, `.trurlic`, `.venv`,
//! editor and tool state), every directory a language's tools fill by a
//! fixed name ([`SKIPPED_NAMES`]), every directory a marker file names
//! ([`SKIPPED_MARKERS`]: the top of another work tree, whose definitions
//! would count twice, a cache, which cargo tags its target directories,
//! and a Python virtual environment), and every symlink, so a symlink
//! loop cannot hold it. It runs no git, so a tree with no git is
//! walked by the same rule and a call spawns no process. An anchor's own
//! path is looked at wherever it is.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::code::{FileKind, MANIFEST};

/// A file the walk takes: its path from the root and its kind.
pub(crate) type Source = (String, FileKind);

/// The directories the walk passes over by name: each holds what a
/// language's tool installs or compiles, never a file a person wrote
/// (npm's packages, CPython's bytecode, PDM's packages).
const SKIPPED_NAMES: [&str; 3] = ["node_modules", "__pycache__", "__pypackages__"];

/// The marker files of a directory the walk passes over: `.git` at the
/// top of another work tree (a submodule, a nested clone, a linked
/// worktree placed inside this one), `CACHEDIR.TAG` in a cache or build
/// directory (cargo writes it into each target directory), `pyvenv.cfg`
/// at the top of a Python virtual environment (PEP 405), and
/// `conda-meta` at the top of a conda environment.
const SKIPPED_MARKERS: [&str; 4] = [".git", "CACHEDIR.TAG", "pyvenv.cfg", "conda-meta"];

/// The source files and manifests under `root`, by the rule above. A
/// directory that cannot be listed is passed over, as one that vanished.
pub(crate) fn tree_sources(root: &Path) -> Vec<Source> {
    let mut found = Vec::new();
    let mut pending: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, relative)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if is_hidden(&name) {
                continue;
            }
            let kind = tree_wide_kind(&name);
            let path = match relative.is_empty() {
                true => name,
                false => format!("{relative}/{name}"),
            };
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            // A symlink, to a file or a directory, may lead out of the
            // tree, and one to a directory may loop.
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                let inner = entry.path();
                if !is_skipped_dir(&inner, name_of(&path)) {
                    pending.push((inner, path));
                }
            } else if let Some(kind) = kind {
                found.push((path, kind));
            }
        }
    }
    found
}

/// Whether the walk passes over an entry named `name`: one whose name
/// starts with `.`.
fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Whether the walk passes over the directory `dir`, named `name`: by its
/// name, or by a marker file in it.
fn is_skipped_dir(dir: &Path, name: &str) -> bool {
    SKIPPED_NAMES.contains(&name)
        || SKIPPED_MARKERS
            .iter()
            .any(|marker| dir.join(marker).exists())
}

/// Whether the walk reaches `relative`, a path with no symlink in it under
/// `root`: none of its names is hidden or not UTF-8, and no directory on
/// the way is one the walk passes over. The walk's rule, read along one
/// path.
pub(super) fn is_walked_place(root: &Path, relative: &Path) -> bool {
    let mut dir = root.to_path_buf();
    let mut names = relative.components().peekable();
    while let Some(component) = names.next() {
        let Component::Normal(name) = component else {
            return false;
        };
        let Some(name) = name.to_str().filter(|name| !is_hidden(name)) else {
            return false;
        };
        dir.push(name);
        if names.peek().is_some() && is_skipped_dir(&dir, name) {
            return false;
        }
    }
    true
}

/// The kind of a file the tree's facts hold whoever anchors it: source
/// code, and a crate's manifest.
pub(super) fn tree_wide_kind(name: &str) -> Option<FileKind> {
    FileKind::of(name).filter(|kind| kind.is_code() || name == MANIFEST)
}

/// The last segment of `path`.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Each `Cargo.toml` of a directory above `path` under `root`, the root's
/// included: the manifests an anchored Rust file outside the walk takes
/// its crate and workspace from.
pub(super) fn manifests_above(root: &Path, path: &str) -> Vec<Source> {
    let mut found = Vec::new();
    let mut dir = path;
    while let Some((above, _)) = dir.rsplit_once('/') {
        dir = above;
        let manifest = format!("{dir}/{MANIFEST}");
        if fs::metadata(root.join(&manifest)).is_ok_and(|m| m.is_file()) {
            found.push((manifest, FileKind::Toml));
        }
    }
    if fs::metadata(root.join(MANIFEST)).is_ok_and(|m| m.is_file()) {
        found.push((MANIFEST.to_owned(), FileKind::Toml));
    }
    found
}

/// What is at `path` under `root`, symlinks followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Probe {
    Absent,
    Directory,
    /// A file, or anything else that is there: a FIFO, a symlink loop,
    /// a path that cannot be looked at. The read says which.
    Other,
}

pub(super) fn probe(root: &Path, path: &str) -> Probe {
    match fs::metadata(root.join(path)) {
        Ok(metadata) if metadata.is_dir() => Probe::Directory,
        Ok(_) => Probe::Other,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Probe::Absent
        }
        Err(_) => Probe::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(root: &Path, path: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }

    #[test]
    fn the_walk_takes_the_trees_sources_and_manifests_by_its_rule() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        for path in [
            "Cargo.toml",
            "src/lib.rs",
            "src/a/b.rs",
            "crates/x/Cargo.toml",
            "crates/x/pyproject.toml",
            "README.md",
            ".hidden/a.rs",
            "src/.cache.rs",
            "target/CACHEDIR.TAG",
            "target/debug/build/out.rs",
            "nested/.git",
            "nested/src/lib.rs",
            "tools/run.py",
            "tools/types.pyi",
            "tools/tests/test_run.py",
            "tools/__pycache__/run.py",
            "web/node_modules/gyp/build.py",
            "web/node_modules/react/index.js",
            "web/src/app.tsx",
            "web/src/types.d.ts",
            "web/legacy.cjs",
            "venv/pyvenv.cfg",
            "venv/lib/site.py",
            "env/conda-meta/history",
            "env/lib/site.py",
            "__pypackages__/3.12/lib/pkg.py",
            "tools/gui.pyw",
            ".venv/lib/site.py",
            "src/target/mod.rs",
            "build/lib/copied.py",
        ] {
            write(root, path);
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root, root.join("src/loop")).unwrap();
            let outside = TempDir::new().unwrap();
            write(outside.path(), "far.rs");
            std::os::unix::fs::symlink(outside.path().join("far.rs"), root.join("src/linked.rs"))
                .unwrap();
        }

        let mut found = tree_sources(root);
        found.sort();

        assert_eq!(
            found,
            [
                ("Cargo.toml".to_owned(), FileKind::Toml),
                ("build/lib/copied.py".to_owned(), FileKind::Python),
                ("crates/x/Cargo.toml".to_owned(), FileKind::Toml),
                ("src/a/b.rs".to_owned(), FileKind::Rust),
                ("src/lib.rs".to_owned(), FileKind::Rust),
                ("src/target/mod.rs".to_owned(), FileKind::Rust),
                ("tools/gui.pyw".to_owned(), FileKind::Python),
                ("tools/run.py".to_owned(), FileKind::Python),
                ("tools/tests/test_run.py".to_owned(), FileKind::Python),
                ("tools/types.pyi".to_owned(), FileKind::Python),
                ("web/legacy.cjs".to_owned(), FileKind::Tsx),
                ("web/src/app.tsx".to_owned(), FileKind::Tsx),
                (
                    "web/src/types.d.ts".to_owned(),
                    FileKind::TypeScriptDeclarations
                ),
            ]
        );
    }

    #[test]
    fn a_probe_tells_a_directory_from_what_else_is_there() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path(), "src/lib.rs");

        assert_eq!(probe(tmp.path(), "src"), Probe::Directory);
        assert_eq!(probe(tmp.path(), "src/lib.rs"), Probe::Other);
        assert_eq!(probe(tmp.path(), "src/gone.rs"), Probe::Absent);
        assert_eq!(probe(tmp.path(), "src/lib.rs/x"), Probe::Absent);
    }
}
