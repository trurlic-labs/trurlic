//! The anchor findings of `check` and `status`: the decisions that hold an
//! anchor or whose proof names a test, judged in the calling tree, and for `check` in the repository's
//! other worktrees and git's history; the rules the decisions hold, judged
//! in the code tree of the calling tree's walk, for `check` from the read
//! the anchors take; and the code tree of the walk and the anchored paths,
//! which `map` reads and judges its rules in. The judge knows only the
//! nodes the walk took a file at or under, so each tree judges a rule
//! alike. What each tree holds is read through one [`Reads`] (`read/reads.rs`).

use std::collections::{BTreeMap, BTreeSet};

use crate::code::{CodeFacts, CodeTree, Entry, Judge};
use crate::git::renames::at_revision;
use crate::lint::anchors::{self, Asked, Checked, Decisions, Elsewhere, Finding, Here, Unasked};
use crate::lint::rules::{self, DecisionRules, holds_rule};
use crate::sources::read::{Blobs, Reads, Scope, read_paths, read_tree};
use crate::store::{Anchor, Decision, ProjectState, Store};

use super::repair;
use super::worktrees::{self, UnreadWorktree};

/// The anchor findings `check` reports, and the other worktrees git
/// could not say enough of to read.
#[derive(Debug, Default)]
pub(crate) struct CheckedFindings<'s> {
    pub(crate) findings: Vec<Finding<'s, Checked>>,
    pub(crate) unread: Vec<UnreadWorktree>,
    /// The commit `HEAD` named when git's history was read for repairs.
    pub(crate) head: Option<String>,
}

/// What `check` reports of the calling tree: the anchor findings, and
/// the rules the decisions hold, judged.
#[derive(Debug, Default)]
pub(crate) struct CheckedTree<'s> {
    pub(crate) anchors: CheckedFindings<'s>,
    pub(crate) rules: Vec<DecisionRules<'s>>,
}

/// The anchor findings of `decisions` that `check` reports, judged in the
/// tree at `store`'s code root and, for an anchor of a decision ever
/// accepted that is missing there, in the repository's other worktrees
/// that changed its file since their line forked from the calling tree's;
/// for one of a decision never accepted with nothing at its path, git's
/// history alone is asked what removed the file there. Decisions with no anchor read no file.
pub(crate) fn checked_findings<'s>(
    store: &Store,
    decisions: impl IntoIterator<Item = (&'s String, &'s Decision)>,
) -> CheckedFindings<'s> {
    let decisions = anchored(decisions);
    if decisions.is_empty() {
        return CheckedFindings::default();
    }
    let mut reads = Reads::of_tree(store);
    let facts = calling_tree(store, &decisions, &mut reads);
    let found = anchor_findings(store, &decisions, &facts, &mut reads);
    reads.write(store);
    found
}

/// Everything `check` reports of the calling tree for `state`'s
/// decisions, from one read of it: the anchor findings
/// [`checked_findings`] gives, and each rule judged once in the code tree
/// of the walk. The code tree is built only when a decision holds a rule,
/// and no file is read when no decision holds an anchor or a rule.
pub(crate) fn checked_tree<'s>(store: &Store, state: &'s ProjectState) -> CheckedTree<'s> {
    let anchored = anchored(&state.decisions);
    if anchored.is_empty() && !state.decisions.values().any(holds_rule) {
        return CheckedTree::default();
    }
    let mut reads = Reads::of_tree(store);
    let facts = calling_tree(store, &anchored, &mut reads);
    let found = checked_in(store, state, &facts, &mut reads, true);
    reads.write(store);
    found
}

/// What `check` reports of `facts`, a tree's code read through `reads`,
/// for `state`'s decisions: the anchor findings, a missing anchor looked
/// for in the other worktrees and git's history where `ask`
/// ([`side_findings`]), and each rule judged once in its code tree.
pub(in crate::sources) fn checked_in<'s>(
    store: &Store,
    state: &'s ProjectState,
    facts: &CodeFacts,
    reads: &mut Reads,
    ask: bool,
) -> CheckedTree<'s> {
    CheckedTree {
        anchors: side_findings(store, &anchored(&state.decisions), facts, reads, ask),
        rules: rules_in(&named(&state.decisions), facts),
    }
}

/// The rules `decisions` hold, each judged once in the code tree of
/// `facts`; none, and no tree built, when none of them holds a rule.
fn rules_in<'s>(decisions: &Decisions<'s>, facts: &CodeFacts) -> Vec<DecisionRules<'s>> {
    match decisions.iter().any(|(_, decision)| holds_rule(decision)) {
        true => rules::judged(decisions, &mut Judge::of(&CodeTree::of_rules(facts))),
        false => Vec::new(),
    }
}

/// The anchor findings of `decisions`, each of which holds an anchor,
/// judged in `facts`, the calling tree's, then in the other worktrees and
/// git's history, each read through `reads`.
fn anchor_findings<'s>(
    store: &Store,
    decisions: &Decisions<'s>,
    facts: &CodeFacts,
    reads: &mut Reads,
) -> CheckedFindings<'s> {
    let here = Here::of(decisions, facts);
    let mut asked = Asked::new(&here, decisions);
    let unread = elsewhere(store, facts, &mut asked, reads);
    let (asked, head) = repair::with_history(store, facts, &here, asked, reads);
    CheckedFindings {
        findings: anchors::findings(decisions, &here, &asked),
        unread,
        head,
    }
}

/// The anchor findings of `decisions` in `facts`, a review's side after,
/// read through `reads`: where `ask`, the side is this worktree's, its disk
/// or its index, and a missing anchor is looked for in the other worktrees
/// and git's history, as `check` does; else in no other tree. Decisions with no anchor have
/// none.
pub(in crate::sources) fn side_findings<'s>(
    store: &Store,
    decisions: &Decisions<'s>,
    facts: &CodeFacts,
    reads: &mut Reads,
    ask: bool,
) -> CheckedFindings<'s> {
    let mut decisions = decisions.to_vec();
    decisions.retain(|(_, decision)| anchors::named(decision).next().is_some());
    match (decisions.is_empty(), ask) {
        (true, _) => CheckedFindings::default(),
        (false, true) => anchor_findings(store, &decisions, facts, reads),
        (false, false) => {
            let here = Here::of(&decisions, facts);
            let asked = Asked::new(&here, &decisions);
            CheckedFindings {
                findings: anchors::findings(&decisions, &here, &asked),
                unread: Vec::new(),
                head: None,
            }
        }
    }
}

/// The anchor findings of `decisions` that `status` reports, judged in
/// the tree at `store`'s code root alone: the project's git is asked
/// nothing. Decisions with no anchor read no file.
pub(crate) fn tree_findings<'s>(
    store: &Store,
    decisions: impl IntoIterator<Item = (&'s String, &'s Decision)>,
) -> Vec<Finding<'s, Unasked>> {
    let decisions = anchored(decisions);
    if decisions.is_empty() {
        return Vec::new();
    }
    let facts = calling_facts(store, &decisions);
    anchors::unasked(&decisions, &Here::of(&decisions, &facts))
}

/// The names of `decisions` with an anchor or a proof's test of their own
/// text missing, judged in the tree at `store`'s code root alone, no other
/// worktree or history read: what `accept` hands the store, which reads no
/// code.
/// Decisions with no anchor and no test read no file.
pub(crate) fn unresolved<'s>(
    store: &Store,
    decisions: impl IntoIterator<Item = (&'s String, &'s Decision)>,
) -> BTreeSet<&'s str> {
    let decisions = anchored(decisions);
    if decisions.is_empty() {
        return BTreeSet::new();
    }
    let facts = calling_facts(store, &decisions);
    anchors::unresolved(&decisions, &Here::of(&decisions, &facts))
}

/// The rules `decisions` hold, judged in the code tree of the walk of the
/// tree at `store`'s code root: what `status` lists. No file is read when
/// none of them holds a rule.
pub(crate) fn tree_rules<'s>(
    store: &Store,
    decisions: impl IntoIterator<Item = (&'s String, &'s Decision)>,
) -> Vec<DecisionRules<'s>> {
    let decisions = named(decisions);
    if !decisions.iter().any(|(_, decision)| holds_rule(decision)) {
        return Vec::new();
    }
    rules_in(&decisions, &calling_facts(store, &Vec::new()))
}

/// The facts of the calling tree for `decisions` ([`calling_tree`]), the
/// misses of the index's cache written: what `status` and `map` judge
/// anchors against, no other worktree or history read.
pub(crate) fn calling_facts(store: &Store, decisions: &Decisions<'_>) -> CodeFacts {
    let mut reads = Reads::of_tree(store);
    let facts = calling_tree(store, decisions, &mut reads);
    reads.write(store);
    facts
}

/// What `read` makes of the code tree of the tree at `store`'s code root,
/// whose nodes are the files its walk reaches and every path an anchor of
/// `state` names: the one tree every unit of `map` reads, so a node one
/// names is a node of every other. It reads every source file the walk
/// takes and every file an anchor names, and fills the index's cache.
pub(crate) fn with_code_tree<R>(
    store: &Store,
    state: &ProjectState,
    read: impl FnOnce(&CodeTree<'_>) -> R,
) -> R {
    let mut reads = Reads::of_map(store);
    let facts = calling_tree(store, &anchored(&state.decisions), &mut reads);
    reads.write(store);
    read(&CodeTree::of(&facts, anchor_paths(state)))
}

/// The path of every anchor of `state`'s decisions, the code tree's
/// anchored paths.
pub(crate) fn anchor_paths(state: &ProjectState) -> impl Iterator<Item = &str> {
    let anchors = state
        .decisions
        .values()
        .flat_map(|decision| &decision.anchors);
    anchors.map(Anchor::file)
}

/// The decisions of `decisions` that hold an anchor, or whose proof
/// names a test, by name.
pub(super) fn anchored<'s>(
    decisions: impl IntoIterator<Item = (&'s String, &'s Decision)>,
) -> Vec<(&'s str, &'s Decision)> {
    let mut named = named(decisions);
    named.retain(|(_, decision)| anchors::named(decision).next().is_some());
    named
}

/// `decisions`, by name.
pub(in crate::sources) fn named<'s>(
    decisions: impl IntoIterator<Item = (&'s String, &'s Decision)>,
) -> Vec<(&'s str, &'s Decision)> {
    let named = decisions.into_iter();
    named
        .map(|(name, decision)| (name.as_str(), decision))
        .collect()
}

/// The facts of the calling tree: every source the walk takes, the paths
/// `decisions` anchor, the files of the tests their proofs name among
/// them, and the files the walk reaches and does not take that `reads`
/// holds.
pub(super) fn calling_tree(
    store: &Store,
    decisions: &Decisions<'_>,
    reads: &mut Reads,
) -> CodeFacts {
    let anchored = decisions
        .iter()
        .flat_map(|(_, decision)| anchors::named(decision))
        .map(|named| named.anchor.file());
    let (entries, walked) = read_tree(store, store.code_root(), Scope::Tree, anchored, reads);
    CodeFacts::new(entries, walked).reaching(reads.take_untaken())
}

/// Read the other worktrees into `asked` for its stale anchors, those of
/// decisions ever accepted missing in the calling tree, whose facts `here`
/// are, and give those git could not say enough of; none is asked when
/// nothing is missing. Each worktree, in git's order, is read for the
/// anchors no earlier one holds at the paths its work tree changed since
/// the fork, and no further worktree is read once every one is held. Those
/// files alone are read, never a walk of the tree, against the calling
/// tree's crates and module declarations, there and as the fork held them,
/// and its blank set.
fn elsewhere(
    store: &Store,
    here: &CodeFacts,
    asked: &mut Asked<'_>,
    reads: &mut Reads,
) -> Vec<UnreadWorktree> {
    if asked.stale().is_empty() {
        return Vec::new();
    }
    let others = worktrees::others(store.code_root());
    let mut unread = others.unread;
    for forked in others.trees {
        if asked.stale().is_empty() {
            break;
        }
        let paths: BTreeSet<&str> = asked.stale().iter().map(|&anchor| anchor.file()).collect();
        let paths: Vec<&str> = paths.into_iter().collect();
        let changed = match forked.changed(&paths) {
            Ok(changed) if changed.is_empty() => continue,
            Ok(changed) => changed,
            Err(error) => {
                unread.push(UnreadWorktree {
                    worktree: Some(forked.top),
                    cause: error.into(),
                });
                continue;
            }
        };
        let fork = forked.base().map(|base| {
            let blobs = Blobs {
                root: &forked.top,
                store,
            };
            at_fork(here, &blobs, reads, base, &changed)
        });
        let facts = here.beside(&read_paths(store, &forked.top, changed, reads));
        asked.read(Elsewhere {
            worktree: forked.worktree,
            facts,
            fork,
        });
    }
    unread
}

/// The facts of `paths` at commit `base`, read from git beside `here`, the
/// calling tree's.
fn at_fork(
    here: &CodeFacts,
    blobs: &Blobs<'_>,
    reads: &mut Reads,
    base: &str,
    paths: &BTreeSet<String>,
) -> CodeFacts {
    let asked: Vec<(String, String)> = paths
        .iter()
        // clone: each read names its blob and path.
        .map(|path| (at_revision(base, path), path.clone()))
        .collect();
    // Every path holds nothing at the fork until git gives its blob, so the
    // calling tree's file there is masked either way.
    let mut read: BTreeMap<String, Option<Entry>> = paths
        .iter()
        // clone: the facts at the fork key each path the calling tree's do.
        .map(|path| (path.clone(), None))
        .collect();
    for (_, path, entry) in blobs.read(reads, &asked) {
        read.insert(path, Some(entry));
    }
    here.beside(&read)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::sources::testing::{LEDGER, fixture_tree};

    /// The anchors of the graph are judged against the code root: `check`
    /// and `status`, which reads no other worktree, both name a missing
    /// anchor of a proposed decision unresolved and a symbol on a directory
    /// malformed,
    /// and neither a field and its getter, which resolve to one place.
    #[test]
    fn the_anchors_of_the_graph_are_judged_against_the_code_root() {
        let (tmp, store) = fixture_tree();
        let decision = r#"component = "project"
    choice = "Books keep their pages"
    reason = "A reason."
    alternatives = ["None: rejected"]
    status = "proposed"
    created = "2026-01-01T00:00:00Z"
    anchors = [
        { file = "crates/ledger/src/lib.rs", symbol = "Book::pages" },
        { file = "crates/ledger/src/lib.rs", symbol = "Book::torn" },
        { file = "docs" },
        { file = "docs", symbol = "intro" },
    ]
    "#;
        fs::write(tmp.path().join(".trurlic/decisions/pages.toml"), decision).unwrap();
        let state = store.load_state().unwrap();

        let checked: Vec<String> = checked_findings(&store, &state.decisions)
            .findings
            .iter()
            .map(ToString::to_string)
            .collect();
        let unasked = tree_findings(&store, &state.decisions);

        let malformed =
            "anchor `docs::intro` of `pages` is malformed: its symbol is on a directory".to_owned();
        let torn = format!(
            "anchor `{LEDGER}::Book::torn` of `pages` is unresolved: its file defines nothing its \
             symbol names"
        );
        assert_eq!(checked, [torn.clone(), malformed.clone()]);
        let unasked: Vec<String> = unasked.iter().map(ToString::to_string).collect();
        assert_eq!(unasked, [format!("{torn} in this tree"), malformed]);
    }
}
