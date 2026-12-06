//! Which files are the tree's sources, and what is at an anchor's path.
//!
//! The walk goes down from the code root and takes every source file of a
//! language the index reads ([`FileKind::is_code`]) and every
//! `Cargo.toml`: a count of the tree's definitions needs every source
//! file, and a Rust file's role needs its crate's manifest and the module
//! declarations that reach it, so the tree's facts hold all of them. A
//! data or prose file is read when an anchor names it. A file the walk
//! reaches and does not take, data, prose or of no kind the index reads,
//! only `map` and the change stamp list, by its path alone
//! ([`reached_files`], [`tree_files`]). The walk never
//! leaves the tree the call comes from,
//! and passes over what no one writes source in, each by a stated rule:
//! every place the repository that holds the code root ignores, asked of
//! git once a walk ([`ignored`]); every entry whose name starts with `.`
//! (`.git`, `.trurlic`, `.venv`, editor and tool state); every directory
//! a language's tools fill by a fixed name ([`SKIPPED_NAMES`]); every
//! directory a marker file names ([`SKIPPED_MARKERS`]: the top of another
//! work tree, whose definitions would count twice, a cache, which cargo
//! tags its target directories, and a Python virtual environment); and
//! every symlink, so a symlink loop cannot hold it. The fixed rules hold
//! where git is not asked, in no repository or where it fails, and where
//! no ignore rule names a tool's directory yet. A nested repository is
//! passed over whole by its `.git`, so its own ignore rules are never
//! read. An anchor's own path is looked at wherever it is, ignored or
//! not, and it alone: the rest of an ignored directory stays unread.
//!
//! A file named as a private key ([`KEY_NAMES`], [`KEY_EXTENSIONS`]) is
//! of no kind the walk takes, and [`is_walked_place`] refuses its name
//! too, so no anchor brings its text to the page. A directory so named is
//! walked as any other.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};

use crate::code::{FileKind, MANIFEST};
use crate::console::diag;
use crate::git::{self, DotGit, Held};

/// A file the walk takes: its path from the root and its kind.
pub(crate) type Source = (String, FileKind);

/// The directories the walk passes over by name: each holds what a
/// language's tool installs or compiles, never a file a person wrote
/// (npm's packages, CPython's bytecode, PDM's packages).
const SKIPPED_NAMES: [&str; 3] = ["node_modules", "__pycache__", "__pypackages__"];

/// The names of a private key's file, ASCII case aside: OpenSSH's own for
/// a private key (ssh(1), `-i`).
const KEY_NAMES: [&str; 6] = [
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ecdsa_sk",
    "id_ed25519",
    "id_ed25519_sk",
];

/// The extensions of a private key's file, ASCII case aside: those a
/// PEM-encoded key is given.
const KEY_EXTENSIONS: [&str; 2] = ["pem", "key"];

/// The marker files of a directory the walk passes over: `.git` at the
/// top of another work tree (a submodule, a nested clone, a linked
/// worktree placed inside this one), `CACHEDIR.TAG` in a cache or build
/// directory (cargo writes it into each target directory), `pyvenv.cfg`
/// at the top of a Python virtual environment (PEP 405), and
/// `conda-meta` at the top of a conda environment.
const SKIPPED_MARKERS: [&str; 4] = [".git", "CACHEDIR.TAG", "pyvenv.cfg", "conda-meta"];

/// Hand `on_file` the path of each file under `root` the walk reaches, by
/// the rule above, git asked what it ignores there ([`ignored`]), with the
/// kind it takes the file as, `None` for one it does not take.
pub(crate) fn tree_files(root: &Path, on_file: impl FnMut(String, Option<FileKind>)) {
    reached_files(root, &ignored(root), on_file);
}

/// Hand `on_file` the path of each file under `root` the walk reaches, by
/// the rule above, `ignored` the places git ignores there, with the kind
/// it takes the file as, `None` for one it does not take.
pub(super) fn reached_files(
    root: &Path,
    ignored: &BTreeSet<String>,
    mut on_file: impl FnMut(String, Option<FileKind>),
) {
    // The visitor never breaks.
    let _ = walk(root, "", ignored, |path| {
        let kind = tree_wide_kind(name_of(&path));
        on_file(path, kind);
        ControlFlow::Continue(())
    });
}

/// The source files and manifests under `root`, by the rule above,
/// `ignored` the places git ignores there.
pub(super) fn walked_sources(root: &Path, ignored: &BTreeSet<String>) -> Vec<Source> {
    let mut found = Vec::new();
    reached_files(root, ignored, |path, kind| {
        if let Some(kind) = kind {
            found.push((path, kind));
        }
    });
    found
}

/// Whether the directory `dir` under `root` holds on disk, at or below
/// it, a file the walk reaches from it, of any kind, `ignored` the places
/// git ignores there: none where git ignores `dir` or a directory above
/// it. So a directory empty, or one that only what the walk passes over or
/// git ignores keeps on disk, which no clone holds, reaches none.
pub(super) fn reaches_file(root: &Path, dir: &str, ignored: &BTreeSet<String>) -> bool {
    if is_ignored(ignored, dir) {
        return false;
    }
    walk(root, dir, ignored, |_| ControlFlow::Break(())).is_break()
}

/// Whether `held`, a side git holds, lists below the directory `dir`
/// under `root` a file the walk reaches from it ([`reaches_along`]), a
/// symbolic link or a submodule's gitlink none ([`Held::holds_file`]):
/// [`reaches_file`] read in what the side holds in place of the disk,
/// which holds no file git ignores.
pub(super) fn holds_reached_file(root: &Path, dir: &str, held: &Held) -> bool {
    let below = format!("{dir}/");
    let start = root.join(dir);
    // clone: a range of `String`s is bounded by one.
    let listed = held.tracked.range(below.clone()..);
    let listed = listed.take_while(|path| path.starts_with(below.as_str()));
    listed
        .filter(|path| held.holds_file(path))
        .filter_map(|path| path.strip_prefix(below.as_str()))
        .any(|path| reaches_along(&start, path.split('/')))
}

/// Hand `on_file` the path from `root` of each file below `start` the walk
/// reaches, by the rule above, `ignored` the places git ignores there,
/// until it breaks; whether it broke. A directory that cannot be listed is
/// passed over, as one that vanished.
fn walk(
    root: &Path,
    start: &str,
    ignored: &BTreeSet<String>,
    mut on_file: impl FnMut(String) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let mut pending: Vec<(PathBuf, String)> = vec![(root.join(start), start.to_owned())];
    while let Some((dir, relative)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let path = match relative.is_empty() {
                true => name,
                false => format!("{relative}/{name}"),
            };
            if ignored.contains(&path) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            // A symlink, to a file or a directory, may lead out of the
            // tree, and one to a directory may loop.
            if file_type.is_symlink() {
                continue;
            }
            let inner = entry.path();
            if !file_type.is_dir() {
                if takes_file(name_of(&path)) {
                    on_file(path)?;
                }
            } else if takes_dir(&inner, name_of(&path)) {
                pending.push((inner, path));
            }
        }
    }
    ControlFlow::Continue(())
}

/// Whether `path`, or a directory above it, is one of `ignored`.
pub(super) fn is_ignored(ignored: &BTreeSet<String>, path: &str) -> bool {
    let mut above = path.match_indices('/').filter_map(|(at, _)| path.get(..at));
    ignored.contains(path) || above.any(|dir| ignored.contains(dir))
}

/// The paths from `root` of the places git ignores there
/// ([`git::ignored_places`]), from one `git` process. None where no `.git`
/// is at or above `root` or `root` cannot be looked at, with no process,
/// where git ignores `root` itself, whose repository then holds none of
/// the tree, or where git fails, which is reported: the walk then takes
/// what git would ignore.
pub(super) fn ignored(root: &Path) -> BTreeSet<String> {
    match git::dot_git(root) {
        Ok(DotGit::Directory | DotGit::File) => {}
        // No repository holds the tree, or its root cannot be looked at,
        // which the walk then finds empty.
        Ok(DotGit::Absent) | Err(_) => return BTreeSet::new(),
    }
    let places = git::ignored_places(root).unwrap_or_else(|error| {
        diag!("warning: the walk passes over nothing git ignores, as git failed: {error}");
        Vec::new()
    });
    let places = places.iter().filter_map(|place| place.to_str());
    let places = places.map(|place| place.trim_end_matches('/'));
    places
        .filter(|&place| place != ".")
        .map(str::to_owned)
        .collect()
}

/// What git's ignore rules make of a path an anchor names, as the walk
/// judges them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IgnoredPath {
    /// A file at or below a place git ignores: no commit holds it, and only
    /// the work tree that made it does.
    File,
    /// A directory that holds files, none of which the walk reaches past
    /// what git ignores: it resolves in no tree.
    Directory,
}

impl IgnoredPath {
    pub(crate) const ALL: [Self; 2] = [Self::File, Self::Directory];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Directory => "directory",
        }
    }
}

/// Each of `paths`, from `root`, that git's ignore rules keep out of every
/// commit, by the walk's own judgement ([`ignored`], one `git` process):
/// a directory on disk that holds files and reaches none past what git
/// ignores ([`reaches_file`]), and any other path at or below a place git
/// ignores. A path that does not exist below a directory that does not
/// either is none: git ignores nothing there yet.
pub(crate) fn ignored_paths<'p>(
    root: &Path,
    paths: &BTreeSet<&'p str>,
) -> BTreeMap<&'p str, IgnoredPath> {
    if paths.is_empty() {
        return BTreeMap::new();
    }
    let ignored = ignored(root);
    let judged = paths.iter().filter_map(|&path| {
        let found = match probe(root, path) {
            Probe::Directory => {
                let holds_files = reaches_file(root, path, &BTreeSet::new());
                let reached = reaches_file(root, path, &ignored);
                (holds_files && !reached).then_some(IgnoredPath::Directory)
            }
            Probe::Absent | Probe::Unreached | Probe::Other => {
                is_ignored(&ignored, path).then_some(IgnoredPath::File)
            }
        };
        Some((path, found?))
    });
    judged.collect()
}

/// Whether the walk passes over an entry named `name`: one whose name
/// starts with `.`.
fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Whether a file named `name` is a private key's, by [`KEY_NAMES`] or
/// [`KEY_EXTENSIONS`], ASCII case aside.
fn is_private_key(name: &str) -> bool {
    let is_key_extension = |extension: &str| {
        KEY_EXTENSIONS
            .iter()
            .any(|key| extension.eq_ignore_ascii_case(key))
    };
    KEY_NAMES.iter().any(|key| name.eq_ignore_ascii_case(key))
        || name
            .rsplit_once('.')
            .is_some_and(|(_, extension)| is_key_extension(extension))
}

/// Whether the walk passes over the directory `dir`, named `name`: by its
/// name, or by a marker file in it.
fn is_skipped_dir(dir: &Path, name: &str) -> bool {
    SKIPPED_NAMES.contains(&name)
        || SKIPPED_MARKERS
            .iter()
            .any(|marker| dir.join(marker).exists())
}

/// Whether the walk goes into the directory `dir`, named `name`: no hidden
/// name, and not one it passes over. One rule with [`takes_file`], which
/// the walk on disk and every reading of it along a path apply alike.
fn takes_dir(dir: &Path, name: &str) -> bool {
    !is_hidden(name) && !is_skipped_dir(dir, name)
}

/// Whether the walk reaches a file named `name` in a directory it goes
/// into: no hidden name, and no private key's.
fn takes_file(name: &str) -> bool {
    !is_hidden(name) && !is_private_key(name)
}

/// Whether the walk from the directory `start` reaches the file whose
/// names below it are `names`: each directory on the way one it goes into
/// ([`takes_dir`]), judged on disk below `start`, and the last name one
/// it takes ([`takes_file`]). The walk's fixed rules, read along one path.
fn reaches_along<'n>(start: &Path, names: impl IntoIterator<Item = &'n str>) -> bool {
    let mut dir = start.to_path_buf();
    let mut names = names.into_iter().peekable();
    while let Some(name) = names.next() {
        dir.push(name);
        let taken = match names.peek() {
            Some(_) => takes_dir(&dir, name),
            None => takes_file(name),
        };
        if !taken {
            return false;
        }
    }
    true
}

/// Whether the walk reaches `relative`, a path with no symlink in it under
/// `root`: none of its names is hidden or not UTF-8, no directory on the
/// way is one the walk passes over, and its last name is no private
/// key's ([`reaches_along`] from `root`): git is not asked what it
/// ignores.
pub(in crate::sources) fn is_walked_place(root: &Path, relative: &Path) -> bool {
    let names = relative.components().map(|component| match component {
        Component::Normal(name) => name.to_str(),
        // A root, a prefix, `.` or `..`: no name the walk meets.
        Component::Prefix(_) | Component::RootDir | Component::CurDir | Component::ParentDir => {
            None
        }
    });
    let names: Option<Vec<&str>> = names.collect();
    names.is_some_and(|names| reaches_along(root, names))
}

/// Whether the walk takes a file at `path` under `root`, what is on disk
/// there aside: a place it reaches with a name of a kind it takes.
pub(super) fn takes(root: &Path, path: &str) -> bool {
    tree_wide_kind(name_of(path)).is_some() && is_walked_place(root, Path::new(path))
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
    /// A directory that holds no file the walk reaches from it, as a read
    /// judges a directory ([`reaches_file`], [`holds_reached_file`]);
    /// [`probe`] never gives it.
    Unreached,
    /// A file, or anything else that is there: a FIFO, a symlink loop,
    /// a path that cannot be looked at. The read says which.
    Other,
}

/// Whether nothing the walk could reach is at `path` under `root`: nothing
/// is there, symlinks followed, nor anything [`probe`] cannot look at; or
/// the path runs through a symlink, at its last segment or one before it,
/// which the walk follows none of, so no anchor lies there.
pub(crate) fn is_missing(root: &Path, path: &str) -> bool {
    if probe(root, path) == Probe::Absent {
        return true;
    }
    let mut at = root.to_path_buf();
    path.split('/').any(|segment| {
        at.push(segment);
        fs::symlink_metadata(&at).is_ok_and(|metadata| metadata.file_type().is_symlink())
    })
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
    use crate::git::testing::isolated;
    use tempfile::TempDir;

    fn write(root: &Path, path: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }

    #[test]
    fn the_walk_reaches_every_file_by_its_rule_and_takes_its_sources_and_manifests() {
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
        // In no repository, no ignore file is read.
        fs::write(root.join(".gitignore"), "build/\n").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root, root.join("src/loop")).unwrap();
            let outside = TempDir::new().unwrap();
            write(outside.path(), "far.rs");
            std::os::unix::fs::symlink(outside.path().join("far.rs"), root.join("src/linked.rs"))
                .unwrap();
        }

        let mut found = Vec::new();
        reached_files(root, &ignored(root), |path, kind| found.push((path, kind)));
        found.sort();

        let found: Vec<(&str, Option<FileKind>)> = found
            .iter()
            .map(|(path, kind)| (path.as_str(), *kind))
            .collect();
        assert_eq!(
            found,
            [
                ("Cargo.toml", Some(FileKind::Toml)),
                ("README.md", None),
                ("build/lib/copied.py", Some(FileKind::Python)),
                ("crates/x/Cargo.toml", Some(FileKind::Toml)),
                ("crates/x/pyproject.toml", None),
                ("src/a/b.rs", Some(FileKind::Rust)),
                ("src/lib.rs", Some(FileKind::Rust)),
                ("src/target/mod.rs", Some(FileKind::Rust)),
                ("tools/gui.pyw", Some(FileKind::Python)),
                ("tools/run.py", Some(FileKind::Python)),
                ("tools/tests/test_run.py", Some(FileKind::Python)),
                ("tools/types.pyi", Some(FileKind::Python)),
                ("web/legacy.cjs", Some(FileKind::Tsx)),
                ("web/src/app.tsx", Some(FileKind::Tsx)),
                ("web/src/types.d.ts", Some(FileKind::TypeScriptDeclarations)),
            ]
        );
    }

    /// The paths of the sources the walk takes under `root`, sorted.
    fn walked(root: &Path) -> Vec<String> {
        let mut walked: Vec<String> = walked_sources(root, &ignored(root))
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        walked.sort();
        walked
    }

    /// `git <args>` in `dir`, isolated from the user's configuration.
    fn git(dir: &Path, args: &[&str]) {
        let status = isolated(dir).args(args).status().unwrap();
        assert!(status.success(), "git {args:?}");
    }

    #[test]
    fn the_walk_passes_over_what_git_ignores_and_takes_what_its_index_tracks() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("app");
        for path in [
            "src/lib.rs",
            "src/out.gen.rs",
            "dist/bundle.js",
            "dist/chunks/a.js",
            "build/kept.rs",
            "build/junk.rs",
        ] {
            write(&root, path);
        }
        let rules = "app/dist/\napp/build/\n*.gen.rs\n";
        fs::write(tmp.path().join(".gitignore"), rules).unwrap();
        git(tmp.path(), &["init", "--quiet"]);
        git(tmp.path(), &["add", "--force", "app/build/kept.rs"]);

        assert_eq!(walked(&root), ["build/kept.rs", "src/lib.rs"]);
    }

    /// A directory reaches a file where one the walk takes from it lies
    /// below it, of any kind and under a name the walk would pass over
    /// above it. One empty, or holding only what the walk passes over or
    /// git ignores, reaches none, as a clone holds none of it, and neither
    /// does an ignored one whose file an anchor names.
    #[test]
    fn a_directory_reaches_a_file_only_where_the_walk_would_take_one_below_it() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        for path in [
            "data/fixture.toml",
            ".github/workflows/ci.yml",
            "pyc/__pycache__/a.pyc",
            "keep/.gitkeep",
            "logs/run.log",
            "dist/bundle.js",
            "keys/id_rsa",
        ] {
            write(root, path);
        }
        fs::create_dir(root.join("empty")).unwrap();
        fs::write(root.join(".gitignore"), "dist/\n*.log\n").unwrap();
        git(root, &["init", "--quiet"]);
        let ignored = ignored(root);
        let dirs = [
            "data",
            ".github/workflows",
            "pyc",
            "keep",
            "logs",
            "dist",
            "keys",
            "empty",
        ];

        let reached: Vec<&str> = dirs
            .into_iter()
            .filter(|dir| reaches_file(root, dir, &ignored))
            .collect();

        assert_eq!(reached, ["data", ".github/workflows"]);
    }

    /// The batch's warning judges an anchor's path as the walk does: a
    /// directory whose files git ignores, and a file at or below a place
    /// git ignores, whether it is there yet or not. A path through a
    /// symlink, one that starts with `:`, one below a directory that is not
    /// there yet and one git tracks are none, and none fails the rest.
    #[test]
    fn ignored_paths_are_those_the_walk_passes_over_or_reaches_nothing_in() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        for path in ["src/lib.rs", "logs/run.log", "ign/i.rs", ":colon/a.rs"] {
            write(root, path);
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("src"), root.join("lnk")).unwrap();
        fs::write(root.join(".gitignore"), "*.log\nign/\n").unwrap();
        git(root, &["init", "--quiet"]);
        let asked = [
            "logs",
            "ign/i.rs",
            "ign/new.rs",
            "lnk/lib.rs",
            ":colon/a.rs",
            "new/x.rs",
            "src",
            "src/lib.rs",
        ];

        let found = ignored_paths(root, &asked.into_iter().collect());

        let expected = BTreeMap::from([
            ("ign/i.rs", IgnoredPath::File),
            ("ign/new.rs", IgnoredPath::File),
            ("logs", IgnoredPath::Directory),
        ]);
        assert_eq!(found, expected);
    }

    /// A code root its repository ignores, whose own ignore file git
    /// then never reads, is walked as one in no repository.
    #[test]
    fn a_code_root_git_ignores_is_walked_as_outside_a_repository() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("app");
        write(&root, "dist/bundle.js");
        fs::write(root.join(".gitignore"), "dist/\n").unwrap();
        fs::write(tmp.path().join(".gitignore"), "app/\n").unwrap();
        git(tmp.path(), &["init", "--quiet"]);

        assert_eq!(walked(&root), ["dist/bundle.js"]);
    }

    #[test]
    fn where_git_fails_the_walk_takes_what_an_ignore_file_names() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path(), "dist/bundle.js");
        fs::write(tmp.path().join(".gitignore"), "dist/\n").unwrap();
        fs::write(tmp.path().join(".git"), "no git directory\n").unwrap();

        assert_eq!(walked(tmp.path()), ["dist/bundle.js"]);
    }

    #[test]
    fn a_private_keys_name_in_any_case_is_no_walked_place_wherever_it_lies() {
        let tmp = TempDir::new().unwrap();
        let names = KEY_NAMES.iter().map(|name| (*name).to_owned());
        let named = KEY_EXTENSIONS
            .iter()
            .map(|extension| format!("server.{extension}"));

        for name in names.chain(named) {
            for name in [name.clone(), name.to_ascii_uppercase()] {
                for path in [name.clone(), format!("deploy/{name}")] {
                    assert!(!is_walked_place(tmp.path(), Path::new(&path)), "{path}");
                }
            }
        }
    }

    #[test]
    fn a_source_under_a_directory_named_as_a_key_is_walked() {
        let tmp = TempDir::new().unwrap();
        let sources = [
            "certs.key/index.ts",
            "id_rsa/lib.rs",
            "src/keys.pem/inner.rs",
        ];
        for path in sources {
            write(tmp.path(), path);
        }

        let walked: Vec<String> = walked_sources(tmp.path(), &ignored(tmp.path()))
            .into_iter()
            .map(|(path, _)| path)
            .collect();

        for path in sources {
            assert!(walked.iter().any(|walked| walked == path), "{path}");
            assert!(is_walked_place(tmp.path(), Path::new(path)), "{path}");
        }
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

    /// The walk follows no symlink, so no anchor lies through one: a path
    /// through a symlinked directory, or at a symlink, is missing, as is
    /// one where nothing is.
    #[cfg(unix)]
    #[test]
    fn a_path_through_a_symlink_or_to_nothing_is_missing() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path(), "src/a.rs");
        std::os::unix::fs::symlink("src", tmp.path().join("srclink")).unwrap();
        std::os::unix::fs::symlink("a.rs", tmp.path().join("src/linked.rs")).unwrap();
        let paths = [
            "src",
            "src/a.rs",
            "srclink/a.rs",
            "src/linked.rs",
            "src/b.rs",
        ];

        let missing = paths.map(|path| is_missing(tmp.path(), path));

        assert_eq!(missing, [false, false, true, true, true]);
    }
}
