//! What the tests of other modules and of more than one part read through
//! the shell: the facts of this repository's own tree, and its graph with
//! the facts its anchors add, each read once per test process; the
//! fixture corpus's tree, a tree of given files, and their facts.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use tempfile::TempDir;

use super::read::{Reads, Scope, read_tree};
use crate::code::CodeFacts;
use crate::store::testing::setup_store;
use crate::store::{Anchor, ProjectState, Store};

/// The facts of this repository's tree, as a command reads them with an
/// empty cache, and the paths the walk took.
pub(crate) fn this_repository() -> &'static (CodeFacts, BTreeSet<String>) {
    static READ: OnceLock<(CodeFacts, BTreeSet<String>)> = OnceLock::new();
    READ.get_or_init(|| {
        let tmp = TempDir::new().unwrap();
        let cache = setup_store(tmp.path());
        let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let store = Store::reached_from(cache.root().to_path_buf(), repository);
        let mut reads = Reads::of_tree(&store);
        let anchored = std::iter::empty();
        let (entries, walked) =
            read_tree(&store, store.code_root(), Scope::Tree, anchored, &mut reads);
        // clone: the facts own the walked set, which the tests iterate too.
        (CodeFacts::new(entries, walked.clone()), walked)
    })
}

/// This repository's own graph, and the facts of its tree as `map` reads
/// them, with an empty cache: every source the walk takes, every path an
/// anchor of the graph names and every file the walk reaches.
pub(crate) fn this_graph() -> &'static (ProjectState, CodeFacts) {
    static READ: OnceLock<(ProjectState, CodeFacts)> = OnceLock::new();
    READ.get_or_init(|| {
        let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let state = crate::discovery::discover(&repository)
            .unwrap()
            .load_state()
            .unwrap();
        let tmp = TempDir::new().unwrap();
        let cache = setup_store(tmp.path());
        let store = Store::reached_from(cache.root().to_path_buf(), repository);
        let mut reads = Reads::of_map(&store);
        let anchored = super::anchors::anchor_paths(&state);
        let (entries, walked) =
            read_tree(&store, store.code_root(), Scope::Tree, anchored, &mut reads);
        let facts = CodeFacts::new(entries, walked).reaching(reads.take_untaken());
        (state, facts)
    })
}

/// The per-construct fixture corpus, `tests/fixtures/code/`. Its manifests
/// are named `Cargo.toml.fixture`, so cargo takes no directory of the
/// repository for a package of its own; the copy names them `Cargo.toml`.
pub(super) fn fixture_tree() -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code");
    let mut pending = vec![source.clone()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(&source).unwrap().to_str().unwrap();
            let target = tmp.path().join(relative.trim_end_matches(".fixture"));
            if path.is_dir() {
                fs::create_dir_all(&target).unwrap();
                pending.push(path);
            } else {
                fs::copy(&path, &target).unwrap();
            }
        }
    }
    let store = setup_store(tmp.path());
    (tmp, store)
}

pub(super) const LEDGER: &str = "crates/ledger/src/lib.rs";

pub(super) fn anchor(file: &str, symbol: &str) -> Anchor {
    Anchor::new(
        file.to_owned(),
        (!symbol.is_empty()).then(|| symbol.to_owned()),
    )
    .unwrap()
}

/// The facts of the tree at `store`'s code root: every source the walk
/// takes and what is at each of `anchored`, the cache filled as a call
/// fills it.
pub(super) fn gather<'a>(store: &Store, anchored: impl Iterator<Item = &'a str>) -> CodeFacts {
    let mut reads = Reads::of_tree(store);
    let (entries, walked) = read_tree(store, store.code_root(), Scope::Tree, anchored, &mut reads);
    reads.write(store);
    CodeFacts::new(entries, walked)
}

/// A tree of `files`, each a path under the code root and its text, and
/// its store.
pub(super) fn tree_of(files: &[(&str, &str)]) -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    for (path, text) in files {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let store = setup_store(tmp.path());
    (tmp, store)
}
