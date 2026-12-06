//! The collisions of a batch with the graph it joined, which `apply` lists
//! beside what it did: each anchor it gave a decision that another
//! decision holds spelled alike, the likely duplicates of each choice or
//! reason it wrote, each accepted decision whose text it changed, and each
//! anchor it gave on a path git ignores, which no clone and no other
//! worktree holds. The anchors are compared as spelled, never resolved: a
//! write reads no code tree, so two spellings of one symbol never collide.
//! They are looked for in the graph the write left, its lock released:
//! warnings, never refusals.

use std::collections::{BTreeMap, BTreeSet};

use crate::sources::IgnoredPath;
use crate::store::{Anchor, Done, Field, OpKind, ProjectState};
use crate::tools::spec::output::{Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::{Output, Shown};

use super::duplicates::{Duplicates, nearest};

/// The other decisions listed per shared anchor, by name.
pub(crate) const HOLDERS: usize = 3;

/// The collisions of a batch, each list in the order of the ops, and the
/// items the result budget left out of each.
#[derive(Debug, Default)]
pub(crate) struct Collisions {
    pub(crate) accepted_changed: Vec<AcceptedChange>,
    pub(crate) more_accepted_changed: usize,
    pub(crate) shared_anchors: Vec<SharedAnchor>,
    pub(crate) more_shared_anchors: usize,
    pub(crate) likely_duplicates: Vec<Duplicates>,
    pub(crate) more_likely_duplicates: usize,
    pub(crate) ignored_anchors: Vec<IgnoredAnchor>,
    pub(crate) more_ignored_anchors: usize,
}

impl Collisions {
    pub(super) fn is_empty(&self) -> bool {
        self.accepted_changed.is_empty()
            && self.more_accepted_changed == 0
            && self.shared_anchors.is_empty()
            && self.more_shared_anchors == 0
            && self.likely_duplicates.is_empty()
            && self.more_likely_duplicates == 0
            && self.ignored_anchors.is_empty()
            && self.more_ignored_anchors == 0
    }
}

/// A decision the owner accepted, and what the batch did to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AcceptedChange {
    /// Its name after the batch.
    pub(crate) decision: String,
    pub(crate) change: Change,
}

/// What a batch did to an accepted decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    /// Its text changed; the revision waits for the owner beside the text
    /// the owner accepted.
    Revised,
    /// A remove took it out; its file waits with `[removal]` for the
    /// owner's answer.
    Removed,
    /// A merge folded it into another decision; its file waits with
    /// `[removal]` for the owner's answer.
    Merged,
}

impl Change {
    pub(crate) const ALL: [Self; 3] = [Self::Revised, Self::Removed, Self::Merged];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Revised => "revised",
            Self::Removed => "removed",
            Self::Merged => "merged",
        }
    }
}

/// An anchor the batch gave a decision that other decisions hold spelled
/// alike, file and symbol both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SharedAnchor {
    /// Its name after the batch.
    pub(crate) decision: String,
    /// `file` or `file::symbol`.
    pub(crate) anchor: String,
    /// At most [`HOLDERS`] of the others, by name.
    pub(crate) with: Vec<String>,
    /// The others not listed in `with`.
    pub(crate) more_with: usize,
}

/// An anchor the batch gave a decision on a path git ignores in the
/// calling tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IgnoredAnchor {
    /// Its name after the batch.
    pub(crate) decision: String,
    /// `file` or `file::symbol`.
    pub(crate) anchor: String,
    pub(crate) path: IgnoredPath,
}

/// The collisions of the batch whose outcomes are `ops` and that gave the
/// anchors `given` with `state`, the graph it left, `ignored` what git's
/// ignore rules make of those anchors' paths, every one listed.
pub(super) fn found(
    ops: &[Done],
    given: &BTreeMap<String, BTreeSet<Anchor>>,
    state: &ProjectState,
    ignored: &BTreeMap<&str, IgnoredPath>,
) -> Collisions {
    let written = written(ops);
    Collisions {
        accepted_changed: accepted_changed(ops, &written, state),
        shared_anchors: shared_anchors(&written, given, state),
        likely_duplicates: likely_duplicates(&written, state),
        ignored_anchors: ignored_anchors(&written, given, ignored),
        ..Collisions::default()
    }
}

/// A decision a record, a revise, a `remove_proof` or a merge of the batch
/// wrote, by its name after the batch, and what it wrote of its text.
struct Written {
    name: String,
    /// The index of the op that first wrote it.
    at: usize,
    /// Its choice or reason, which likely duplicates compare.
    words: bool,
    /// Its choice, reason, alternatives or proof: the text an owner accepts.
    text: bool,
}

/// The decisions `ops` wrote, in the order of the ops that first wrote
/// them: a rename carries one to its new name, and a remove, or a merge
/// that absorbs it, drops it.
fn written(ops: &[Done]) -> Vec<Written> {
    let mut written: Vec<Written> = Vec::new();
    for (at, done) in ops.iter().enumerate() {
        let name = &done.name;
        match done.op {
            OpKind::Rename => {
                let to = done.to.as_ref();
                if let (Some(held), Some(to)) = (written.iter_mut().find(|w| w.name == *name), to) {
                    to.clone_into(&mut held.name);
                }
            }
            OpKind::Remove => written.retain(|held| held.name != *name),
            OpKind::Merge => {
                written.retain(|held| Some(&held.name) != done.absorbed.as_ref());
                write(&mut written, at, done);
            }
            OpKind::Record | OpKind::Revise | OpKind::RemoveProof => write(&mut written, at, done),
            // A repair keeps its decision's scope, and a component op
            // writes no decision.
            OpKind::RepairAnchors
            | OpKind::AddComponent
            | OpKind::ReviseComponent
            | OpKind::RenameComponent
            | OpKind::RemoveComponent => {}
        }
    }
    written
}

/// Add what `done` wrote of its decision's text, a record all of it, to
/// the decision's entry of `written`, made at its first write, the op at
/// `at`.
fn write(written: &mut Vec<Written>, at: usize, done: &Done) {
    let record = done.op == OpKind::Record;
    let changed = |fields: &[Field]| record || done.changed.iter().any(|f| fields.contains(f));
    let words = changed(&[Field::Choice, Field::Reason]);
    let text = words || changed(&[Field::Alternatives, Field::Proof]);
    match written.iter_mut().find(|held| held.name == done.name) {
        Some(held) => {
            held.words |= words;
            held.text |= text;
        }
        None => written.push(Written {
            // clone: the entry follows the decision past the op that named it.
            name: done.name.clone(),
            at,
            words,
            text,
        }),
    }
}

/// In the order of the ops: each decision of `written` whose text the
/// batch changed and that waits in `state` as a revision of an accepted
/// text, at the op that first wrote it, and each decision a remove or a
/// merge of `ops` left waiting with a removal, which the store writes only
/// of a decision the owner accepted once.
fn accepted_changed(
    ops: &[Done],
    written: &[Written],
    state: &ProjectState,
) -> Vec<AcceptedChange> {
    let revised = |held: &&Written| {
        let decision = state.decisions.get(&held.name);
        held.text && decision.is_some_and(|decision| decision.status.is_revision())
    };
    // clone: every kind of collision names the decision.
    let revised = written
        .iter()
        .filter(revised)
        .map(|held| (held.at, held.name.clone(), Change::Revised));
    // The store gives a removal to a remove or a merge alone.
    let removed = ops.iter().enumerate().filter_map(|(at, done)| {
        done.removal?;
        let (name, change) = match &done.absorbed {
            Some(absorbed) => (absorbed, Change::Merged),
            None => (&done.name, Change::Removed),
        };
        // clone: every kind of collision names the decision.
        Some((at, name.clone(), change))
    });
    let mut changed: Vec<(usize, String, Change)> = revised.chain(removed).collect();
    changed.sort_by_key(|&(at, ..)| at);
    let changed = changed.into_iter();
    changed
        .map(|(_, decision, change)| AcceptedChange { decision, change })
        .collect()
}

/// Each anchor of `given` that the batch gave a decision of `written`,
/// with the decisions of `state` that hold it equal and that the batch did
/// not give it so: decisions it anchored together are its own design.
fn shared_anchors(
    written: &[Written],
    given: &BTreeMap<String, BTreeSet<Anchor>>,
    state: &ProjectState,
) -> Vec<SharedAnchor> {
    let given_to = given_to(written, given);
    let holders = holders(&given_to, state);
    let mut shared = Vec::new();
    for held in written {
        for anchor in given.get(&held.name).into_iter().flatten() {
            let Some(others) = holders.get(anchor) else {
                continue;
            };
            let with = others.iter().take(HOLDERS).map(|&other| other.to_owned());
            shared.push(SharedAnchor {
                // clone: every anchor shared names the decision.
                decision: held.name.clone(),
                anchor: anchor.to_string(),
                with: with.collect(),
                more_with: others.len().saturating_sub(HOLDERS),
            });
        }
    }
    shared
}

/// Each anchor of `given` that the batch gave a decision of `written` on a
/// path of `ignored`, in the order of the ops.
fn ignored_anchors(
    written: &[Written],
    given: &BTreeMap<String, BTreeSet<Anchor>>,
    ignored: &BTreeMap<&str, IgnoredPath>,
) -> Vec<IgnoredAnchor> {
    let mut found = Vec::new();
    for held in written {
        for anchor in given.get(&held.name).into_iter().flatten() {
            let Some(&path) = ignored.get(anchor.file()) else {
                continue;
            };
            found.push(IgnoredAnchor {
                // clone: every anchor ignored names the decision.
                decision: held.name.clone(),
                anchor: anchor.to_string(),
                path,
            });
        }
    }
    found
}

/// Each anchor of `given` that the batch gave a decision of `written`,
/// with the decisions of `written` it gave it to.
fn given_to<'g>(
    written: &'g [Written],
    given: &'g BTreeMap<String, BTreeSet<Anchor>>,
) -> BTreeMap<&'g Anchor, BTreeSet<&'g str>> {
    let mut given_to: BTreeMap<&Anchor, BTreeSet<&str>> = BTreeMap::new();
    for held in written {
        for anchor in given.get(&held.name).into_iter().flatten() {
            given_to.entry(anchor).or_default().insert(&held.name);
        }
    }
    given_to
}

/// Each anchor of `given_to` that decisions of `state` it was not given
/// to hold, with those decisions, by name.
fn holders<'s>(
    given_to: &BTreeMap<&Anchor, BTreeSet<&str>>,
    state: &'s ProjectState,
) -> BTreeMap<&'s Anchor, Vec<&'s str>> {
    let mut holders: BTreeMap<&Anchor, Vec<&str>> = BTreeMap::new();
    for (name, decision) in &state.decisions {
        for anchor in &decision.anchors {
            if given_to
                .get(anchor)
                .is_some_and(|to| !to.contains(name.as_str()))
            {
                holders.entry(anchor).or_default().push(name);
            }
        }
    }
    holders
}

/// The likely duplicates in `state` of each decision of `written` whose
/// choice or reason the batch wrote.
fn likely_duplicates(written: &[Written], state: &ProjectState) -> Vec<Duplicates> {
    let names: Vec<&str> = written
        .iter()
        .filter(|held| held.words)
        .map(|held| held.name.as_str())
        .collect();
    if names.is_empty() {
        return Vec::new();
    }
    names
        .iter()
        .zip(nearest(state, &names))
        .filter(|(_, nearest)| !nearest.is_empty())
        .map(|(decision, nearest)| Duplicates {
            decision: (*decision).to_owned(),
            nearest,
        })
        .collect()
}

impl Output for Collisions {
    fn declare(fields: &mut Shown<'_, Self>) {
        let changed = Items {
            item: Nested::<AcceptedChange>::new(),
        };
        let about = "Each decision the owner accepted once whose choice, reason, alternatives or \
                     proof the batch changed, or that it removed or merged into another, in the \
                     order of the ops. A decision never accepted is none.";
        fields.optional("accepted_changed", about, &changed, |found| {
            (!found.accepted_changed.is_empty()).then_some(&found.accepted_changed)
        });
        let more = "Accepted decisions changed and not listed: `status` with `section: \"queue\"` \
                    lists every revision and removal waiting for the owner.";
        fields.optional("more_accepted_changed", more, &Count, |found| {
            (found.more_accepted_changed > 0).then_some(&found.more_accepted_changed)
        });
        let shared = Items {
            item: Nested::<SharedAnchor>::new(),
        };
        let about = "Each anchor a decision a record, a revise or a merge of the batch wrote \
                     holds after the batch and lacked before it, that decisions the batch did \
                     not give it hold spelled alike, file and symbol both, in the order of the \
                     ops. Anchors are compared as spelled, never resolved: two spellings of one \
                     symbol, or an anchor that only reaches another, as a directory reaches its \
                     files, share none.";
        fields.optional("shared_anchors", about, &shared, |found| {
            (!found.shared_anchors.is_empty()).then_some(&found.shared_anchors)
        });
        let more = "Shared anchors not listed: `brief` with the batch's files lists every \
                    decision on them.";
        fields.optional("more_shared_anchors", more, &Count, |found| {
            (found.more_shared_anchors > 0).then_some(&found.more_shared_anchors)
        });
        declare_duplicates(fields);
        declare_ignored(fields);
    }
}

fn declare_ignored(fields: &mut Shown<'_, Collisions>) {
    let ignored = Items {
        item: Nested::<IgnoredAnchor>::new(),
    };
    let about = "Each anchor a decision a record, a revise or a merge of the batch wrote \
                 holds after the batch and lacked before it, whose path git's ignore rules \
                 keep out of every commit, as the walk of this tree judges them, in the order \
                 of the ops.";
    fields.optional("ignored_anchors", about, &ignored, |found| {
        (!found.ignored_anchors.is_empty()).then_some(&found.ignored_anchors)
    });
    let more = "Anchors on paths git ignores not listed.";
    fields.optional("more_ignored_anchors", more, &Count, |found| {
        (found.more_ignored_anchors > 0).then_some(&found.more_ignored_anchors)
    });
}

fn declare_duplicates(fields: &mut Shown<'_, Collisions>) {
    let duplicates = Items {
        item: Nested::<Duplicates>::new(),
    };
    let about = "Each decision the batch recorded or whose choice or reason it revised that \
                 has likely duplicates, decisions whose choice and reason have a TF-IDF cosine \
                 of 0.5 or more with its own, in the order of the ops.";
    fields.optional("likely_duplicates", about, &duplicates, |found| {
        (!found.likely_duplicates.is_empty()).then_some(&found.likely_duplicates)
    });
    let more = "Decisions with likely duplicates not listed. `status` with `section: \"lint\"` \
                ranks the pairs: the section lists the best pairs; the ones left out rank at or \
                below the last listed, and come into view as the listed ones are settled \
                (merged, or revised apart).";
    fields.optional("more_likely_duplicates", more, &Count, |found| {
        (found.more_likely_duplicates > 0).then_some(&found.more_likely_duplicates)
    });
}

const CHANGE: Tag<Change> = Tag {
    all: &Change::ALL,
    name: Change::as_str,
};

impl Output for AcceptedChange {
    fn declare(fields: &mut Shown<'_, Self>) {
        let decision = "The decision, by its name after the batch.";
        fields.required("decision", decision, &Str, |changed| &changed.decision);
        let change = "`revised`: its text changed, and the revision waits for the owner's \
                      answer beside the text the owner accepted. `removed`: a remove took it \
                      out; `merged`: a merge folded it into the op's survivor; either keeps its \
                      file with `[removal]` until the owner answers.";
        fields.required("change", change, &CHANGE, |changed| &changed.change);
    }
}

impl Output for IgnoredAnchor {
    fn declare(fields: &mut Shown<'_, Self>) {
        let decision = "The decision the batch gave the anchor, by its name after the batch.";
        fields.required("decision", decision, &Str, |ignored| &ignored.decision);
        let anchor = "The anchor, `file` or `file::symbol`.";
        fields.required("anchor", anchor, &Str, |ignored| &ignored.anchor);
        let path = "`file`: its path is a file at or below a place git ignores, which no \
                    clone holds and only the worktree that made it does: `check` in another \
                    worktree calls the anchor pending while one holds the file, and stale once \
                    none does. `directory`: its path is a directory whose files git ignores, so \
                    it holds no file the walk reaches and the anchor resolves in no tree.";
        fields.required("path", path, &IGNORED_PATH, |ignored| &ignored.path);
    }
}

const IGNORED_PATH: Tag<IgnoredPath> = Tag {
    all: &IgnoredPath::ALL,
    name: IgnoredPath::as_str,
};

impl Output for SharedAnchor {
    fn declare(fields: &mut Shown<'_, Self>) {
        let decision = "The decision the batch gave the anchor, by its name after the batch.";
        fields.required("decision", decision, &Str, |shared| &shared.decision);
        let anchor = "The anchor, `file` or `file::symbol`.";
        fields.required("anchor", anchor, &Str, |shared| &shared.anchor);
        let with = "The other decisions that hold it, by name, at most three.";
        fields.required("with", with, &Texts, |shared| &shared.with);
        let more = "The other decisions that hold it and are not listed: `brief` with its \
                    file lists every one.";
        fields.optional("more_with", more, &Count, |shared| {
            (shared.more_with > 0).then_some(&shared.more_with)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::{empty_state, sample_decision};
    use crate::store::{AcceptedText, Pending, Status};

    fn done(op: OpKind, name: &str) -> Done {
        Done {
            op,
            name: name.into(),
            to: None,
            absorbed: None,
            repoint_to: None,
            changed: Vec::new(),
            status: None,
            removal: None,
            rewrote: 0,
            more_warnings: 0,
        }
    }

    fn revise(name: &str, changed: &[Field]) -> Done {
        Done {
            changed: changed.to_vec(),
            ..done(OpKind::Revise, name)
        }
    }

    /// Each of `spelled`, `file` or `file::symbol`, as an anchor.
    fn anchors(spelled: &[&str]) -> BTreeSet<Anchor> {
        let anchor = |spelled: &&str| match spelled.split_once("::") {
            Some((file, symbol)) => Anchor::new(file.into(), Some(symbol.into())),
            None => Anchor::new((*spelled).into(), None),
        };
        spelled.iter().map(anchor).map(Result::unwrap).collect()
    }

    /// Each decision named, with the anchors spelled beside it.
    fn anchored(decisions: &[(&str, &[&str])]) -> BTreeMap<String, BTreeSet<Anchor>> {
        let anchored = decisions
            .iter()
            .map(|&(name, spelled)| (name.into(), anchors(spelled)));
        anchored.collect()
    }

    /// A state of project-wide decisions, each holding the anchors spelled
    /// beside it.
    fn holding(decisions: &[(&str, &[&str])]) -> ProjectState {
        let mut state = empty_state();
        for (name, anchors) in anchored(decisions) {
            let mut decision = sample_decision("project");
            decision.anchors = anchors;
            state.decisions.insert(name, decision);
        }
        state
    }

    /// A record writes the words and the text; a revise what its fields
    /// say, and one of no text its decision alone; a rename carries a
    /// decision to its last name, and a remove or an absorbing merge drops
    /// it, the survivor written; a repair and a component op write none.
    #[test]
    fn the_decisions_written_follow_the_batch_to_their_last_names() {
        let ops = [
            done(OpKind::Record, "new"),
            revise("old", &[Field::DependsOn]),
            revise("worded", &[Field::Reason]),
            revise("listed", &[Field::Alternatives]),
            revise("new", &[Field::Anchors]),
            Done {
                to: Some("renamed".into()),
                ..done(OpKind::Rename, "new")
            },
            done(OpKind::Record, "gone"),
            done(OpKind::Remove, "gone"),
            revise("folded", &[Field::Choice]),
            Done {
                absorbed: Some("folded".into()),
                ..done(OpKind::Merge, "kept")
            },
            done(OpKind::RepairAnchors, "repaired"),
            done(OpKind::RenameComponent, "renamed"),
        ];

        let written = written(&ops);

        let shown: Vec<(&str, bool, bool)> = written
            .iter()
            .map(|held| (held.name.as_str(), held.words, held.text))
            .collect();
        assert_eq!(
            shown,
            [
                ("renamed", true, true),
                ("old", false, false),
                ("worded", true, true),
                ("listed", false, true),
                ("kept", false, false),
            ]
        );
    }

    /// An anchor the batch gave is shared with each other decision holding
    /// it equal, a file's anchor too; never with one whose anchor reaches
    /// it (its file, its directory), never with one the batch wrote and gave
    /// it too, and never by a decision only a repair changed.
    #[test]
    fn a_shared_anchor_is_held_equal_by_a_decision_the_batch_did_not_give_it() {
        let state = holding(&[
            ("new", &["src/a.rs::f", "src/b.rs", "src/c.rs"]),
            ("also", &["src/a.rs::f"]),
            ("same", &["src/a.rs::f"]),
            ("whole", &["src/b.rs", "src/a.rs"]),
            ("above", &["src"]),
            ("repaired", &["src/b.rs"]),
        ]);
        let ops = [
            done(OpKind::Record, "new"),
            done(OpKind::Record, "also"),
            done(OpKind::RepairAnchors, "repaired"),
        ];
        let given = anchored(&[
            ("new", &["src/a.rs::f", "src/b.rs", "src/c.rs"]),
            ("also", &["src/a.rs::f"]),
            ("repaired", &["src/b.rs"]),
        ]);

        let found = found(&ops, &given, &state, &BTreeMap::new());

        let shared = |decision: &str, anchor: &str, with: &[&str]| SharedAnchor {
            decision: decision.into(),
            anchor: anchor.into(),
            with: with.iter().map(|&with| with.into()).collect(),
            more_with: 0,
        };
        assert_eq!(
            found.shared_anchors,
            [
                shared("new", "src/a.rs::f", &["same"]),
                shared("new", "src/b.rs", &["repaired", "whole"]),
                shared("also", "src/a.rs::f", &["same"]),
            ]
        );
    }

    /// A decision the batch took an anchor from and gave it back to was
    /// not given it: it is listed among the holders of the anchor a record
    /// gave, never as sharing it.
    #[test]
    fn an_anchor_taken_and_given_back_is_held_by_a_decision_the_batch_did_not_give_it() {
        let state = holding(&[
            ("y-dec", &["src/a.rs", "src/b.rs"]),
            ("z-dec", &["src/a.rs"]),
            ("x-dec", &["src/a.rs"]),
        ]);
        let ops = [
            revise("y-dec", &[Field::Anchors]),
            revise("y-dec", &[Field::Anchors]),
            done(OpKind::Record, "x-dec"),
        ];
        let given = anchored(&[("x-dec", &["src/a.rs"])]);

        let found = found(&ops, &given, &state, &BTreeMap::new());

        let shared = SharedAnchor {
            decision: "x-dec".into(),
            anchor: "src/a.rs".into(),
            with: vec!["y-dec".into(), "z-dec".into()],
            more_with: 0,
        };
        assert_eq!(found.shared_anchors, [shared]);
    }

    #[test]
    fn the_holders_of_a_shared_anchor_past_three_are_counted() {
        let names = ["a", "b", "c", "d", "e", "new"];
        let decisions: Vec<(&str, &[&str])> = names
            .iter()
            .map(|&name| (name, &["src/a.rs"][..]))
            .collect();
        let ops = [done(OpKind::Record, "new")];
        let given = anchored(&[("new", &["src/a.rs"])]);

        let found = found(&ops, &given, &holding(&decisions), &BTreeMap::new());

        let shared = SharedAnchor {
            decision: "new".into(),
            anchor: "src/a.rs".into(),
            with: vec!["a".into(), "b".into(), "c".into()],
            more_with: 2,
        };
        assert_eq!(found.shared_anchors, [shared]);
    }

    /// A decision whose text the batch wrote is listed while it waits as a
    /// revision of an accepted text; one revised back to it, one never
    /// accepted, and a revision whose anchors alone the batch changed are
    /// not.
    #[test]
    fn an_accepted_decision_is_changed_while_its_revised_text_waits() {
        let mut state = holding(&[
            ("revised", &[]),
            ("back", &[]),
            ("fresh", &[]),
            ("moved", &[]),
        ]);
        let revision = || Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: "Choice of the sample".into(),
                reason: "Reason of the sample decision".into(),
                alternatives: Vec::new(),
                via: None,
                proof: None,
            }),
        };
        let fresh = Status::Proposed {
            accepted_text: None,
        };
        for (name, status) in [
            ("revised", revision()),
            ("fresh", fresh),
            ("moved", revision()),
        ] {
            if let Some(decision) = state.decisions.get_mut(name) {
                decision.status = status;
            }
        }
        let ops = [
            revise("revised", &[Field::Choice]),
            revise("back", &[Field::Choice]),
            done(OpKind::Record, "fresh"),
            revise("moved", &[Field::Anchors]),
        ];

        let found = found(&ops, &BTreeMap::new(), &state, &BTreeMap::new());

        let changed = AcceptedChange {
            decision: "revised".into(),
            change: Change::Revised,
        };
        assert_eq!(found.accepted_changed, [changed]);
    }

    /// A remove or a merge the store gave a removal waiting for the owner
    /// lists the decision it took out, removed or merged, in the order of
    /// the ops among the revisions; one the store took out at once, never
    /// accepted, is none.
    #[test]
    fn an_accepted_decision_removed_or_merged_is_listed_at_its_op() {
        let mut state = holding(&[("revised", &[]), ("kept", &[])]);
        if let Some(decision) = state.decisions.get_mut("revised") {
            decision.status = Status::Proposed {
                accepted_text: Some(AcceptedText {
                    choice: "Choice of the sample".into(),
                    reason: "Reason of the sample decision".into(),
                    alternatives: Vec::new(),
                    via: None,
                    proof: None,
                }),
            };
        }
        let pending = |done: Done, removal: Pending| Done {
            removal: Some(removal),
            ..done
        };
        let merge = |absorbed: &str| Done {
            absorbed: Some(absorbed.into()),
            ..done(OpKind::Merge, "kept")
        };
        let ops = [
            pending(done(OpKind::Remove, "gone"), Pending::Stopped),
            revise("revised", &[Field::Choice]),
            pending(merge("folded"), Pending::Governs),
            done(OpKind::Remove, "fresh"),
            merge("never"),
        ];

        let found = found(&ops, &BTreeMap::new(), &state, &BTreeMap::new());

        let changed = |decision: &str, change: Change| AcceptedChange {
            decision: decision.into(),
            change,
        };
        assert_eq!(
            found.accepted_changed,
            [
                changed("gone", Change::Removed),
                changed("revised", Change::Revised),
                changed("folded", Change::Merged),
            ]
        );
    }
}
