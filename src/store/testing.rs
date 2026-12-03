//! Test helpers of the store: stores on disk, sample nodes and states,
//! and the graph's own git as a test reads it.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::store::Store;
use crate::store::apply::{
    AnchorInput, Applied, Batch, ListEdit, Op, Record, Refusal, Rename, Revise,
};
use crate::store::format::{Canonical, canonical};
use crate::store::graph::{NodeFile, ProjectState};
use crate::store::model::{
    Anchor, COMPONENTS_DIR, Component, DECISIONS_DIR, Decision, FORMAT_VERSION, Hooks, Ownership,
    PROJECT_COMPONENT, PROJECT_FILE, Placement, Project, Proof, ProofInput, Quality, RuleInput,
    STATE_DIR, STORE_DIR, Status, TestInput, Timestamp,
};
use crate::{Error, Result};

pub(crate) fn setup_store(dir: &Path) -> Store {
    setup_store_with_version(dir, &FORMAT_VERSION.to_string())
}

/// An empty store whose `project.toml` states `version` as its
/// `format_version`, whatever the text, beside the fields of format 0.6.
pub(super) fn setup_store_with_version(dir: &Path, version: &str) -> Store {
    let root = dir.join(STORE_DIR);
    fs::create_dir_all(root.join(COMPONENTS_DIR)).unwrap();
    fs::create_dir_all(root.join(DECISIONS_DIR)).unwrap();
    fs::create_dir_all(root.join(STATE_DIR)).unwrap();
    let project = format!(
        "format_version = \"{version}\"\nname = \"test-project\"\nplacement = \"tracked\"\n"
    );
    fs::write(root.join(PROJECT_FILE), project).unwrap();
    Store::at(root)
}

/// An empty `shared` store, whose repository holds the `init` commit.
pub(crate) fn shared_store(dir: &Path) -> Store {
    Store::create(dir, "test-project", Placement::Shared).unwrap()
}

/// `git <args>` in the graph directory of `store`, as a person with no
/// user or system configuration; it must succeed.
pub(crate) fn graph_git(store: &Store, args: &[&str]) -> String {
    let output = crate::git::testing::isolated(store.root())
        .args([
            "-c",
            "user.name=someone",
            "-c",
            "user.email=someone@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// The messages of the graph's history, newest first, each trimmed of
/// the line breaks around it.
pub(crate) fn graph_log(store: &Store) -> Vec<String> {
    graph_git(store, &["log", "--format=%B%x00"])
        .split('\0')
        .map(|message| message.trim_matches('\n').to_owned())
        .filter(|message| !message.is_empty())
        .collect()
}

/// The files the commit `rev` changed, sorted.
pub(super) fn changed_in(store: &Store, rev: &str) -> Vec<String> {
    let names = graph_git(
        store,
        &["show", "--name-only", "--format=", "--no-renames", rev],
    );
    let mut names: Vec<String> = names.lines().map(str::to_owned).collect();
    names.sort();
    names
}

/// `value` written to `file` in its canonical form, outside any commit.
pub(super) fn write_node<T: Canonical>(store: &Store, file: &NodeFile, value: &T) {
    fs::write(store.path_of(file), canonical(value)).unwrap();
}

pub(super) fn ts() -> Timestamp {
    "2025-06-01T10:00:00Z".parse().unwrap()
}

pub(crate) fn sample_component() -> Component {
    Component {
        description: "A sample component".into(),
    }
}

/// An accepted decision of `component` with no sets and no origin.
pub(crate) fn sample_decision(component: &str) -> Decision {
    Decision {
        component: component.into(),
        choice: "Choice of the sample".into(),
        reason: "Reason of the sample decision".into(),
        alternatives: vec![],
        status: Status::Accepted { via: None },
        origin: None,
        created: ts(),
        anchors: std::collections::BTreeSet::new(),
        depends_on: std::collections::BTreeSet::new(),
        proof: None,
        removal: None,
    }
}

/// A rule as a batch states it: `nodes` judged, a set, which may name
/// `names_only` besides.
pub(crate) fn rule_input(nodes: &[&str], names_only: &[&str]) -> RuleInput {
    let entries = |given: &[&str]| given.iter().map(|&entry| entry.to_owned()).collect();
    RuleInput {
        nodes: entries(nodes),
        names_only: entries(names_only),
        ordered: false,
    }
}

/// The proof of `rule`, a valid one.
pub(crate) fn proof(rule: RuleInput) -> Proof {
    Proof::try_from(ProofInput::Rule(rule)).unwrap()
}

/// The proof of [`rule_input`].
pub(crate) fn rule(nodes: &[&str], names_only: &[&str]) -> Proof {
    proof(rule_input(nodes, names_only))
}

/// The proof of the test `symbol` of `file`.
pub(crate) fn test_proof(file: &str, symbol: &str) -> Proof {
    Proof::try_from(ProofInput::Test(TestInput {
        file: file.to_owned(),
        symbol: symbol.to_owned(),
    }))
    .unwrap()
}

/// A `[quality]` pattern no cache holds over [`coin_flips`]: its lazy
/// DFA tracks where the last twenty-one letters hold an `a`.
pub(crate) const OUTGROWS_ITS_CACHE: &str = "(?:a|b)*a(?:a|b){20}$";

/// `len` letters `a` and `b` in an order fixed by `seed`, with no
/// pattern to them a short window repeats.
pub(crate) fn coin_flips(len: usize, seed: u64) -> String {
    let mut state = seed;
    (0..len)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            if state >> 63 == 0 { 'a' } else { 'b' }
        })
        .collect()
}

/// [`sample_decision`] anchored at each of `files`.
pub(crate) fn anchored(component: &str, files: &[&str]) -> Decision {
    let mut decision = sample_decision(component);
    decision.anchors = files
        .iter()
        .map(|&file| Anchor::new(file.into(), None).unwrap())
        .collect();
    decision
}

/// A decision of `store` anchored at `src/lib.rs` and at 100 files of
/// about 450 bytes each, more than a tool result holds.
pub(crate) fn wide() -> Decision {
    let wide = (0..100).map(|n| format!("src/{}/{n}.rs", "d".repeat(440)));
    let files: Vec<String> = ["src/lib.rs".to_owned()].into_iter().chain(wide).collect();
    anchored(
        "store",
        &files.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

/// A state with no node.
pub(crate) fn empty_state() -> ProjectState {
    let project = Project {
        format_version: FORMAT_VERSION,
        name: "test".into(),
        placement: Placement::Tracked,
        quality: Quality::default(),
        ownership: Ownership::default(),
        hooks: Hooks::default(),
    };
    ProjectState::new(project, BTreeMap::new(), BTreeMap::new(), Vec::new())
}

/// Project-wide decisions joined by `depends_on` edges in the given
/// order: a graph whose only issues are the ones the edges make.
pub(super) fn depends_on_state(edges: &[(&str, &str)]) -> ProjectState {
    let mut state = empty_state();
    for &(from, to) in edges {
        for name in [from, to] {
            state
                .decisions
                .entry(name.to_owned())
                .or_insert_with(|| sample_decision(PROJECT_COMPONENT));
        }
        if let Some(decision) = state.decisions.get_mut(from) {
            decision.depends_on.insert(to.to_owned());
        }
    }
    state
}

// -- Batches ----------------------------------------------------------------

/// `auth` and `billing`; `sign` and `rotate` of `auth`, `rotate`
/// depending on `sign`; `audit`, project-wide, depending on `rotate`.
pub(super) fn graph(dir: &Path) -> Store {
    filled(setup_store(dir))
}

/// [`graph`] placed `shared`, the nodes a hand edit of its history.
pub(super) fn shared_graph(dir: &Path) -> Store {
    filled(shared_store(dir))
}

/// `store` with the nodes of [`graph`] written.
fn filled(store: Store) -> Store {
    for name in ["auth", "billing"] {
        write_node(
            &store,
            &NodeFile::Component(name.into()),
            &sample_component(),
        );
    }
    let mut rotate = sample_decision("auth");
    rotate.depends_on.insert("sign".into());
    let mut audit = sample_decision("project");
    audit.depends_on.insert("rotate".into());
    for (name, decision) in [
        ("sign", sample_decision("auth")),
        ("rotate", rotate),
        ("audit", audit),
    ] {
        write_node(&store, &NodeFile::Decision(name.into()), &decision);
    }
    store
}

/// [`graph`] with each decision proposed, never accepted: a merge or a
/// remove takes one out at once.
pub(super) fn proposed_graph(dir: &Path) -> Store {
    let store = graph(dir);
    for (name, mut decision) in store.load_state().unwrap().decisions {
        decision.status = Status::Proposed {
            accepted_text: None,
        };
        write_node(&store, &NodeFile::Decision(name), &decision);
    }
    store
}

/// `project.toml` of `store` rewritten with `[ownership] ask_first`
/// listing `names`.
pub(super) fn ask_first(store: &Store, names: &[&str]) {
    let mut project = store.load_state().unwrap().project;
    project.ownership.ask_first = names.iter().map(|&name| name.to_owned()).collect();
    write_node(store, &NodeFile::Project, &project);
}

pub(super) fn batch(ops: Vec<Op>) -> Batch {
    batch_under(Some("signing keys"), ops)
}

/// `ops` as a batch of `origin`.
pub(super) fn batch_under(origin: Option<&str>, ops: Vec<Op>) -> Batch {
    Batch {
        ops,
        origin: origin.map(str::to_owned),
    }
}

pub(super) fn apply(store: &Store, ops: Vec<Op>) -> Result<Applied> {
    apply_batch(store, batch(ops))
}

/// `batch` written as the `apply` tool writes it: the bar compiled before
/// the lock.
pub(super) fn apply_batch(store: &Store, batch: Batch) -> Result<Applied> {
    let bar = store.prepare_bar()?;
    store.begin_write()?.apply(batch, &bar)
}

/// The refusal of `ops`, after checking that it wrote nothing.
pub(super) fn refused(store: &Store, ops: Vec<Op>) -> Refusal {
    let before = files(store);
    let err = apply(store, ops).unwrap_err();
    assert_eq!(files(store), before, "a refused batch wrote");
    match err {
        Error::Refused(refusal) => *refusal,
        other => panic!("not a refusal: {other}"),
    }
}

/// Every graph file below the store, by path, `project.toml` included.
pub(super) fn files(store: &Store) -> BTreeMap<String, String> {
    let project = fs::read_to_string(store.project_path()).unwrap();
    let mut files = BTreeMap::from([(PROJECT_FILE.to_owned(), project)]);
    for dir in ["components", "decisions"] {
        for entry in fs::read_dir(store.root().join(dir)).unwrap() {
            let path = entry.unwrap().path();
            let key = format!("{dir}/{}", path.file_name().unwrap().to_str().unwrap());
            files.insert(key, fs::read_to_string(&path).unwrap());
        }
    }
    files
}

pub(super) fn decision(store: &Store, name: &str) -> Decision {
    store.load_state().unwrap().decisions.remove(name).unwrap()
}

pub(super) fn record(name: &str, component: &str) -> Record {
    Record {
        name: name.into(),
        component: component.into(),
        choice: format!("Choice of {name}"),
        reason: "The reason this choice holds".into(),
        alternatives: vec!["Another way: rejected".into()],
        anchors: vec![anchor("src/lib.rs", None)],
        depends_on: Vec::new(),
        proof: None,
    }
}

pub(super) fn anchor(file: &str, symbol: Option<&str>) -> AnchorInput {
    AnchorInput {
        file: file.into(),
        symbol: symbol.map(str::to_owned),
    }
}

pub(super) fn revise(name: &str) -> Revise {
    Revise {
        name: name.into(),
        component: None,
        choice: None,
        reason: None,
        alternatives: ListEdit::keep(),
        anchors: ListEdit::keep(),
        depends_on: ListEdit::keep(),
        proof: None,
        expects: None,
    }
}

pub(super) fn add(elements: &[&str]) -> ListEdit<String> {
    ListEdit {
        add: Some(elements.iter().map(|&e| e.to_owned()).collect()),
        ..ListEdit::keep()
    }
}

pub(super) fn rename(name: &str, to: &str) -> Rename {
    Rename {
        name: name.into(),
        to: to.into(),
    }
}

/// The rule name, the path and the message of `refusal`.
pub(super) fn named(refusal: &Refusal) -> (&'static str, String, String) {
    (refusal.rule.as_str(), refusal.path(), refusal.to_string())
}

/// `mkfifo <path>`: std makes no FIFO.
pub(crate) fn fifo(path: &Path) {
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success(), "mkfifo {}", path.display());
}

/// What `read` returns, run on a thread of its own: a read that waits on
/// a FIFO fails the test at the bound instead of holding it.
pub(crate) fn within_bound<T: Send + 'static>(read: impl FnOnce() -> T + Send + 'static) -> T {
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || sent.send(read()));
    let bound = std::time::Duration::from_secs(10);
    received
        .recv_timeout(bound)
        .expect("the read waited past the bound")
}
