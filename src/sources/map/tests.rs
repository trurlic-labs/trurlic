use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;

use crate::code::CodeTree;
use crate::sources::anchors::{anchor_paths, with_code_tree};
use crate::sources::read::{is_text_given, served_bytes};
use crate::store::testing::{empty_state, sample_decision, setup_store};
use crate::store::{Anchor, ProjectState, Store};

/// For every node of every level of `tree`, the tree of `store`'s code
/// root with the anchors of `state`, the door the page takes answers: a
/// level for a directory or a missing node, a frame for a file, and the
/// text exactly where the frame says it is given; and a file's frame lists
/// each decision the level counts on the file. How many nodes.
fn assert_every_door_answers(tree: &CodeTree<'_>, store: &Store, state: &ProjectState) -> usize {
    let mut nodes = 0;
    let mut pending: Vec<Option<String>> = vec![None];
    while let Some(holder) = pending.pop() {
        let level = super::level_in(tree, state, holder.as_deref()).unwrap();
        for child in level.children() {
            nodes += 1;
            if child.roles.kind != super::NodeKind::File {
                pending.push(Some(child.address));
                continue;
            }
            let address = child.address.as_str();
            let given = is_text_given(store, anchor_paths(state), address);
            let frame = super::frame_in(tree, state, address, given).unwrap();
            let at_or_below = |anchor: &Anchor| {
                let rest = anchor.file().strip_prefix(address);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            };
            let listed = frame.decisions.iter().filter(|listed| {
                let anchors = &state.decisions[&listed.decision].anchors;
                anchors.iter().any(at_or_below)
            });
            assert_eq!(listed.count(), child.decisions.total, "{address}");
            let bytes = served_bytes(store, anchor_paths(state), address);
            assert_eq!(bytes.is_ok(), frame.text_given, "{address}: {bytes:?}");
            assert!(super::decisions_in(tree, state, Some(address)).is_err());
        }
    }
    nodes
}

/// A shared graph's decisions anchored on `anchors`, one each.
fn anchored_state(anchors: &[&str]) -> ProjectState {
    let mut state = empty_state();
    for (at, anchor) in anchors.iter().enumerate() {
        let mut decision = sample_decision("store");
        let (file, symbol) = match anchor.split_once("::") {
            Some((file, symbol)) => (file, Some(symbol.to_owned())),
            None => (*anchor, None),
        };
        decision.anchors = BTreeSet::from([Anchor::new(file.to_owned(), symbol).unwrap()]);
        state.decisions.insert(format!("d{at}"), decision);
    }
    state
}

/// A project with anchors on a hidden file, on files the walk does not
/// take, on paths where nothing is, below a file among them, and on a
/// walked file's symbol.
#[test]
fn every_node_s_door_answers_on_a_project_of_files_the_walk_passes_over() {
    let tmp = TempDir::new().unwrap();
    let store = setup_store(tmp.path());
    for (path, text) in [
        ("Cargo.toml", "[package]\nname = 'app'\n"),
        ("src/lib.rs", "pub fn f() {}\n"),
        ("src/main.rs", "fn main() {}\n"),
        (".gitignore", "target\n"),
        ("README.md", "# App\n"),
        ("Makefile", "all:\n"),
        (".hidden/a.rs", "fn a() {}\n"),
    ] {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let state = anchored_state(&[
        ".gitignore",
        "README.md",
        "Makefile",
        ".hidden/a.rs",
        "src/main.rs/below",
        "docs/gone.md",
        "src/lib.rs::f",
    ]);

    let nodes = with_code_tree(&store, &state, |tree| {
        assert_every_door_answers(tree, &store, &state)
    });

    assert_eq!(nodes, 11);
}

#[test]
fn every_node_s_door_answers_on_this_repository() {
    let (state, facts) = crate::sources::testing::this_graph();
    let tmp = TempDir::new().unwrap();
    let cache = setup_store(tmp.path());
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store = Store::reached_from(cache.root().to_path_buf(), repository);
    let tree = CodeTree::of(facts, anchor_paths(state));

    let nodes = assert_every_door_answers(&tree, &store, state);

    assert!(nodes > 500, "{nodes}");
}
