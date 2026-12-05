//! The owner's answers ([`Writer::answer`]): the one write that accepts a
//! decision, beside `apply`, whose ops accept nothing.
//!
//! Each answer names a decision and the key of the text the owner was
//! shown ([`TextKey`]). Under the exclusive lock, which the write then
//! holds to its commit, each answer is first judged against the graph as
//! loaded, before any answer of the call is applied: one to a decision that
//! is gone, that waits for no answer, or whose text is no longer the one
//! shown, and the reject of a proposal a pending removal goes to, are
//! refused by name, in that order, so what an earlier answer of the same
//! call does to a decision never reads as a change, nor lets a confirmed
//! merge fold into a proposal the call then deletes. Then one that
//! an accept finds with an anchor or a proof's test that does not resolve
//! is refused, and one whose
//! effect would break a rule of the graph, found by running the answers in
//! order on a copy of the graph. The others are written in one
//! commit, or none is: refusing an answer by name decides which answers
//! the commit holds before it is made.

use std::collections::BTreeSet;

use super::decision::dependents;
use super::edit::Edit;
use super::refusal::{Rule, refused};
use super::removal::confirm;
use crate::Result;
use crate::store::format::TextKey;
use crate::store::graph::ProjectState;
use crate::store::model::{AcceptedVia, Decision, Removal, Status};
use crate::store::write::{CommitMessage, Tool, Writer};

/// The owner's answer to one decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) name: String,
    /// The key of the text the owner was shown.
    pub(crate) key: TextKey,
    pub(crate) verdict: Verdict,
}

/// What the owner answered: to accept what waits, or to reject it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Accept,
    Reject,
}

/// What the write did with each answer, in the order given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Answered {
    pub(crate) effects: Vec<Effect>,
    /// The `depends_on` edges dropped with the rejected proposals they
    /// named.
    pub(crate) dropped_edges: usize,
}

/// What became of one answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Effect {
    /// A proposal or a revision, accepted.
    Accepted,
    /// A proposal, rejected: its file is deleted.
    Removed,
    /// A revision, rejected: the text and proof the owner accepted are its
    /// own again, and it is accepted as it was.
    Restored,
    /// A removal, confirmed: the file is deleted.
    Confirmed,
    /// A removal, rejected: the decision stands again. `effects_stand`
    /// when it had stopped governing by a merge, or by a remove with
    /// `repoint_to`: what that did to other decisions stands, the
    /// survivor's anchors and edges gained or the dependents' edges moved to
    /// the heir, since no file records what was gained to undo it.
    Kept { effects_stand: bool },
    /// Nothing written of it.
    Unanswered(Unanswered),
}

/// Why an answer wrote nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unanswered {
    /// No decision file has the name.
    Gone,
    /// Its text is not the one the key was taken of.
    Changed,
    /// It waits for no answer: accepted, with no removal waiting.
    NotWaiting,
    /// An accept of a decision with an anchor or a proof's test that does
    /// not resolve in the calling tree.
    Unresolved,
    /// What the answer does would break the rule.
    Breaks(Rule),
}

impl Writer<'_> {
    /// Write `answers`, the owner's, given `via`, in one commit whose
    /// history subject is `accept`, and say what became of each. `unresolved`
    /// names the decisions with an anchor or a proof's test that does not
    /// resolve, which the caller reads from the code: the store reads none. Refused whole,
    /// writing nothing, when the answers would leave the graph an issue it
    /// lacks; nothing to write makes no commit.
    pub(crate) fn answer(
        &mut self,
        answers: &[Answer],
        via: AcceptedVia,
        unresolved: &BTreeSet<&str>,
    ) -> Result<Answered> {
        let tried = tried(&self.state, answers, via, unresolved);
        let mut edit = Edit::new(&mut self.state);
        let answered = match applied(&mut edit, answers, tried, via, unresolved) {
            Ok(answered) => answered,
            Err(refusal) => {
                edit.undo();
                return Err(refusal);
            }
        };
        if let Some((index, issue)) = edit.first_introduced() {
            edit.undo();
            return Err(refused(None, Some(argument(index)), Rule::Issue(issue)));
        }
        let (before, _) = edit.finish();
        self.land(before, &|_| None, &CommitMessage::of(Tool::Accept))?;
        Ok(answered)
    }
}

/// Why each of `answers` is refused, `None` for each written: judged first
/// against `state`, the graph as loaded ([`unshown`]), then by running the
/// rest in order on a copy of it, an answer that fails undone there.
fn tried(
    state: &ProjectState,
    answers: &[Answer],
    via: AcceptedVia,
    unresolved: &BTreeSet<&str>,
) -> Vec<Option<Unanswered>> {
    // clone: the trial runs each answer on a copy, which the write's graph
    // must not see.
    let mut trial = state.clone();
    let tried = answers.iter().map(|answer| {
        if let Some(why) = unshown(state, answer) {
            return Some(why);
        }
        let mut edit = Edit::new(&mut trial);
        let why = written(&mut edit, answer, via, unresolved).err();
        if why.is_some() {
            edit.undo();
        }
        why
    });
    tried.collect()
}

/// `answers` written on the graph `edit` holds, each `tried` refused
/// passed over as unanswered; refused whole, `edit` left part done, when
/// one the trial passed fails here.
fn applied(
    edit: &mut Edit<'_>,
    answers: &[Answer],
    tried: Vec<Option<Unanswered>>,
    via: AcceptedVia,
    unresolved: &BTreeSet<&str>,
) -> Result<Answered> {
    let mut answered = Answered {
        effects: Vec::with_capacity(answers.len()),
        dropped_edges: 0,
    };
    for (index, (answer, tried)) in answers.iter().zip(tried).enumerate() {
        if let Some(why) = tried {
            answered.effects.push(Effect::Unanswered(why));
            continue;
        }
        edit.begin(index);
        // The trial ran this answer on the graph the same earlier answers
        // left, but with an `Edit` of its own: a cycle was new there against
        // that graph, and is new here against the graph as loaded. So what
        // passed there and fails here is a cycle that graph already held,
        // one an earlier answer brought back by keeping a decision: an issue
        // the call lacked at its start, which refuses it whole as
        // `first_introduced` would.
        let (outcome, dropped) = written(edit, answer, via, unresolved).map_err(|why| {
            let rule = match why {
                Unanswered::Breaks(rule) => rule,
                Unanswered::Gone
                | Unanswered::Changed
                | Unanswered::NotWaiting
                | Unanswered::Unresolved => Rule::NoChange,
            };
            refused(None, Some(argument(index)), rule)
        })?;
        answered.effects.push(outcome);
        answered.dropped_edges += dropped;
    }
    Ok(answered)
}

/// The answer at `index`, as a refusal names it.
fn argument(index: usize) -> String {
    format!("answers[{index}]")
}

/// Why `answer` is refused against `state`, the graph as loaded under the
/// lock before any answer of the call: its decision gone, waiting for no
/// answer, or shown with another text, or a proposal it rejects that a
/// pending removal goes to, which the owner answers first; `None` when it
/// is answerable.
fn unshown(state: &ProjectState, answer: &Answer) -> Option<Unanswered> {
    let name = answer.name.as_str();
    let Some(decision) = state.decision_file(name) else {
        return Some(Unanswered::Gone);
    };
    if state.waiting(decision).is_none() {
        return Some(Unanswered::NotWaiting);
    }
    if state.text_key(name, decision) != answer.key {
        return Some(Unanswered::Changed);
    }
    let proposal = matches!(
        decision.status,
        Status::Proposed {
            accepted_text: None
        }
    );
    if answer.verdict != Verdict::Reject || decision.removal.is_some() || !proposal {
        return None;
    }
    pending_to(state, name)
}

/// The refusal of a reject of the proposal `name` that a pending removal
/// of `state` goes to, naming that removal's decision; `None` when none
/// goes to it.
fn pending_to(state: &ProjectState, name: &str) -> Option<Unanswered> {
    let goes_here =
        |other: &Decision| other.removal.as_ref().and_then(|r| r.kind.target()) == Some(name);
    let (pending, _) = state.decision_files().find(|(_, other)| goes_here(other))?;
    // clone: the refusal names the decision whose removal waits.
    let name = pending.clone();
    Some(Unanswered::Breaks(Rule::PendingRemoval { name }))
}

/// `answer` written on the graph `edit` holds, and the edges it dropped;
/// or why it wrote nothing, which may leave `edit` part done. Its key was
/// judged before the call's first answer; an earlier answer of the call may
/// still have removed or accepted its decision.
fn written(
    edit: &mut Edit<'_>,
    answer: &Answer,
    via: AcceptedVia,
    unresolved: &BTreeSet<&str>,
) -> std::result::Result<(Effect, usize), Unanswered> {
    let name = answer.name.as_str();
    let Some(decision) = edit.state().decision_file(name) else {
        return Err(Unanswered::Gone);
    };
    if let Some(removal) = &decision.removal {
        // clone: the removal is read after the decision is changed.
        let removal = removal.clone();
        let effect = removal_answered(edit, name, &removal, answer.verdict)?;
        return Ok((effect, 0));
    }
    let revision = match (&decision.status, answer.verdict) {
        (Status::Accepted { .. }, _) => return Err(Unanswered::NotWaiting),
        (Status::Proposed { .. }, Verdict::Accept) if unresolved.contains(name) => {
            return Err(Unanswered::Unresolved);
        }
        (Status::Proposed { .. }, Verdict::Accept) => {
            if let Some(accepted) = edit.decision_mut(name) {
                accepted.status = Status::Accepted { via: Some(via) };
            }
            return Ok((Effect::Accepted, 0));
        }
        (Status::Proposed { accepted_text }, Verdict::Reject) => accepted_text.is_some(),
    };
    match revision {
        true => {
            restore(edit, name);
            Ok((Effect::Restored, 0))
        }
        false => Ok((Effect::Removed, reject_proposal(edit, name))),
    }
}

/// The pending `removal` of `name` answered `verdict`: confirmed by
/// running it, or kept, the decision standing again.
fn removal_answered(
    edit: &mut Edit<'_>,
    name: &str,
    removal: &Removal,
    verdict: Verdict,
) -> std::result::Result<Effect, Unanswered> {
    match verdict {
        Verdict::Accept => {
            confirm(edit, name, removal).map_err(|fault| Unanswered::Breaks(fault.rule))?;
            Ok(Effect::Confirmed)
        }
        Verdict::Reject => {
            let effects_stand = removal.stopped && removal.kind.target().is_some();
            if let Some(mut kept) = edit.take_decision(name) {
                kept.removal = None;
                edit.put_decision(name.to_owned(), kept);
            }
            Ok(Effect::Kept { effects_stand })
        }
    }
}

/// The revision `name` rejected: the text and proof the owner accepted
/// are its own again, accepted as they were.
fn restore(edit: &mut Edit<'_>, name: &str) {
    let Some(decision) = edit.decision_mut(name) else {
        return;
    };
    let accepted = Status::Accepted { via: None };
    if let Status::Proposed {
        accepted_text: Some(text),
    } = std::mem::replace(&mut decision.status, accepted)
    {
        decision.choice = text.choice;
        decision.reason = text.reason;
        decision.alternatives = text.alternatives;
        decision.proof = text.proof;
        decision.status = Status::Accepted { via: text.via };
    }
}

/// The proposal `name` rejected: its file deleted and each edge that named
/// it dropped, counted. No pending removal goes to it: one that did as the
/// graph was loaded refused the answer then.
fn reject_proposal(edit: &mut Edit<'_>, name: &str) -> usize {
    let named_by = dependents(edit, name);
    for other in &named_by {
        if let Some(dependent) = edit.decision_mut(other) {
            dependent.depends_on.remove(name);
        }
    }
    edit.take_decision(name);
    edit.end(name);
    named_by.len()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::store::Store;
    use crate::store::apply::{ListEdit, Merge, Op, Remove, RemoveProof};
    use crate::store::graph::NodeFile;
    use crate::store::model::{Anchor, RemovalKind};
    use crate::store::testing::{
        add, anchor, apply, ask_first, decision, files, graph, graph_log, record, revise,
        sample_decision, shared_graph, test_proof, write_node,
    };

    /// The owner's answer to `name` with the key of its text in `store`
    /// now.
    fn shown(store: &Store, name: &str, verdict: Verdict) -> Answer {
        let state = store.load_state().unwrap();
        let sample = sample_decision("auth");
        let decision = state.decision_file(name).unwrap_or(&sample);
        let key = state.text_key(name, decision);
        Answer {
            name: name.into(),
            key,
            verdict,
        }
    }

    /// `answers` written as the page writes them, nothing unresolved but
    /// `unresolved`.
    fn answer(store: &Store, answers: &[Answer], unresolved: &[&str]) -> Answered {
        let unresolved = unresolved.iter().copied().collect();
        let mut writer = store.begin_write().unwrap();
        writer
            .answer(answers, AcceptedVia::Ui, &unresolved)
            .unwrap()
    }

    /// `p1` and `p2` proposed by `signing keys`, `p2` depending on `p1`, and
    /// `rotate`, accepted, depending on `p1` too.
    fn proposals(store: &Store) {
        let mut second = record("p2", "auth");
        second.depends_on = vec!["p1".into()];
        let mut rotate = revise("rotate");
        rotate.depends_on = add(&["p1"]);
        let ops = vec![
            Op::Record(record("p1", "auth")),
            Op::Record(second),
            Op::Revise(rotate),
        ];
        apply(store, ops).unwrap();
    }

    /// Accepted through the answer, each proposal states `accepted_via =
    /// "ui"`, in one commit of `accept`.
    #[test]
    fn an_accepted_proposal_is_accepted_via_the_page_in_one_commit_of_accept() {
        let tmp = TempDir::new().unwrap();
        let store = shared_graph(tmp.path());
        proposals(&store);
        let before = graph_log(&store).len();
        let answers = ["p1", "p2"].map(|name| shown(&store, name, Verdict::Accept));

        let answered = answer(&store, &answers, &[]);

        assert_eq!(answered.effects, [Effect::Accepted, Effect::Accepted]);
        let ui = Status::Accepted {
            via: Some(AcceptedVia::Ui),
        };
        assert_eq!(decision(&store, "p1").status, ui);
        let text = fs::read_to_string(store.path_of(&NodeFile::Decision("p2".into()))).unwrap();
        assert!(text.contains("\naccepted_via = \"ui\"\n"), "{text}");
        let log = graph_log(&store);
        assert_eq!((log.len(), log[0].as_str()), (before + 1, "accept"));
    }

    /// Rejecting every proposal of an origin deletes each file and the
    /// edges that named them, in one commit.
    #[test]
    fn rejecting_every_proposal_of_an_origin_is_one_write() {
        let tmp = TempDir::new().unwrap();
        let store = shared_graph(tmp.path());
        proposals(&store);
        let before = graph_log(&store).len();
        let answers = ["p1", "p2"].map(|name| shown(&store, name, Verdict::Reject));

        let answered = answer(&store, &answers, &[]);

        assert_eq!(answered.effects, [Effect::Removed, Effect::Removed]);
        assert_eq!(answered.dropped_edges, 2);
        let state = store.load_state().unwrap();
        assert!(!state.decisions.contains_key("p1") && !state.decisions.contains_key("p2"));
        assert_eq!(state.decisions["rotate"].depends_on, ["sign".into()].into());
        assert_eq!(state.validate(), []);
        assert_eq!(graph_log(&store).len(), before + 1);
    }

    /// A rejected revision is the text the owner accepted again, its proof
    /// of either form and how it was accepted included.
    #[test]
    fn a_rejected_revision_restores_the_accepted_text_and_its_proof() {
        for proof in [
            crate::store::testing::rule(&["src"], &[]),
            test_proof("tests/sign.rs", "signs"),
        ] {
            let tmp = TempDir::new().unwrap();
            let store = graph(tmp.path());
            let mut sign = decision(&store, "sign");
            sign.proof = Some(proof);
            sign.status = Status::Accepted {
                via: Some(AcceptedVia::Cli),
            };
            write_node(&store, &NodeFile::Decision("sign".into()), &sign);
            let mut revised = revise("sign");
            revised.choice = Some("Sign with Ed25519".into());
            let dropped = Op::RemoveProof(RemoveProof {
                name: "sign".into(),
            });
            apply(&store, vec![Op::Revise(revised), dropped]).unwrap();

            let answers = [shown(&store, "sign", Verdict::Reject)];
            let answered = answer(&store, &answers, &[]);

            assert_eq!(answered.effects, [Effect::Restored]);
            let restored = decision(&store, "sign");
            assert_eq!(
                (restored.choice, restored.proof, restored.status),
                (sign.choice.clone(), sign.proof.clone(), sign.status.clone())
            );
        }
    }

    /// An answer to a text that changed since it was shown, to a decision
    /// that is gone or waits for nothing, or that accepts one with an
    /// anchor or a proof's test that does not resolve, is refused by name; the others are
    /// written.
    #[test]
    fn an_answer_the_graph_no_longer_fits_is_refused_by_name_and_the_rest_written() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        proposals(&store);
        let stale = shown(&store, "p1", Verdict::Accept);
        let mut changed = revise("p1");
        changed.choice = Some("Another choice of p1".into());
        apply(&store, vec![Op::Revise(changed)]).unwrap();
        let answers = [
            stale,
            shown(&store, "gone", Verdict::Accept),
            shown(&store, "sign", Verdict::Accept),
            shown(&store, "p2", Verdict::Accept),
            shown(&store, "p2", Verdict::Reject),
        ];

        let answered = answer(&store, &answers[..4], &["p2"]);

        assert_eq!(
            answered.effects,
            [
                Effect::Unanswered(Unanswered::Changed),
                Effect::Unanswered(Unanswered::Gone),
                Effect::Unanswered(Unanswered::NotWaiting),
                Effect::Unanswered(Unanswered::Unresolved),
            ]
        );
        let p1 = decision(&store, "p1");
        assert!(matches!(p1.status, Status::Proposed { .. }));
        let rejected = answer(&store, &answers[4..], &["p2"]);
        assert_eq!(rejected.effects, [Effect::Removed]);
    }

    /// A removal that asks first is confirmed by running it, one that
    /// stopped its decision by deleting the file; a removal kept stands the
    /// decision again with what the removal's effects left, and says so.
    #[test]
    fn a_removal_is_confirmed_or_kept_by_the_answer() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        // `audit` depends on `rotate`, which depends on `sign`: the merge
        // is confirmable once `rotate`'s remove points `audit` at `sign`.
        let ops = vec![
            Op::Remove(Remove {
                name: "rotate".into(),
                repoint_to: Some("sign".into()),
                expects: None,
            }),
            Op::Merge(Merge {
                survivor: "sign".into(),
                absorbed: "audit".into(),
                expects: None,
            }),
        ];
        apply(&store, ops).unwrap();
        let answers = [
            shown(&store, "audit", Verdict::Accept),
            shown(&store, "rotate", Verdict::Reject),
        ];

        let answered = answer(&store, &answers, &[]);

        let kept = Effect::Kept {
            effects_stand: true,
        };
        assert_eq!(answered.effects, [Effect::Confirmed, kept]);
        let state = store.load_state().unwrap();
        assert!(state.decision_file("audit").is_none());
        let rotate = &state.decisions["rotate"];
        assert_eq!(rotate.removal, None);
        assert_eq!(rotate.depends_on, ["sign".into()].into());
        assert_eq!(state.decisions["sign"].depends_on, BTreeSet::new());
        assert!(state.removed.is_empty());
        assert_eq!(state.validate(), []);
    }

    /// `name` of `store` written with an anchor on `file` added.
    fn anchored(store: &Store, name: &str, file: &str) {
        let mut decision = decision(store, name);
        decision
            .anchors
            .insert(Anchor::new(file.into(), None).unwrap());
        write_node(store, &NodeFile::Decision(name.into()), &decision);
    }

    /// A merge left governing folds at its confirmation, read from its
    /// file: a hand edit of `ask_first` since it was made moves nothing,
    /// and the survivor gains the absorbed decision's anchor.
    #[test]
    fn a_merge_left_governing_folds_at_its_confirmation_though_ask_first_changed() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        anchored(&store, "audit", "src/audit.rs");
        let merge = Op::Merge(Merge {
            survivor: "rotate".into(),
            absorbed: "audit".into(),
            expects: None,
        });
        apply(&store, vec![merge]).unwrap();
        ask_first(&store, &[]);
        assert!(store.load_state().unwrap().decisions.contains_key("audit"));

        let answered = answer(&store, &[shown(&store, "audit", Verdict::Accept)], &[]);

        assert_eq!(answered.effects, [Effect::Confirmed]);
        let state = store.load_state().unwrap();
        assert!(state.decision_file("audit").is_none());
        let gained = Anchor::new("src/audit.rs".into(), None).unwrap();
        assert!(state.decisions["rotate"].anchors.contains(&gained));
        assert_eq!(state.validate(), []);
    }

    /// A merge that stopped its decision folded it then: its confirmation
    /// deletes the file alone, though `ask_first` now lists its component,
    /// and an anchor dropped from the survivor since stays dropped.
    #[test]
    fn a_merge_that_stopped_its_decision_folds_nothing_again_though_ask_first_changed() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        anchored(&store, "sign", "src/sign.rs");
        anchored(&store, "rotate", "src/rotate.rs");
        let merge = Op::Merge(Merge {
            survivor: "rotate".into(),
            absorbed: "sign".into(),
            expects: None,
        });
        let mut dropped = revise("rotate");
        dropped.anchors = ListEdit {
            remove: Some(vec![anchor("src/sign.rs", None)]),
            ..ListEdit::keep()
        };
        apply(&store, vec![merge, Op::Revise(dropped)]).unwrap();
        ask_first(&store, &["auth", "project"]);
        assert!(store.load_state().unwrap().removed.contains_key("sign"));

        let answered = answer(&store, &[shown(&store, "sign", Verdict::Accept)], &[]);

        assert_eq!(answered.effects, [Effect::Confirmed]);
        let state = store.load_state().unwrap();
        assert!(state.decision_file("sign").is_none());
        let own = Anchor::new("src/rotate.rs".into(), None).unwrap();
        assert_eq!(state.decisions["rotate"].anchors, [own].into());
    }

    /// An answer whose trial fails part done leaves the trial's graph as
    /// it was: the confirmation of `audit`, which would point `rotate` at
    /// `p1` and so close a cycle, takes `audit` out before it fails, and
    /// the next answer, which keeps `audit`, still finds it. The first is
    /// refused by name and the second written.
    #[test]
    fn an_answer_whose_trial_fails_part_done_leaves_the_next_answers_trial_alone() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut audit = decision(&store, "audit");
        audit.depends_on.clear();
        audit.removal = Some(Removal {
            origin: None,
            stopped: false,
            kind: RemovalKind::Remove {
                repoint_to: Some("p1".into()),
            },
        });
        let mut rotate = decision(&store, "rotate");
        rotate.depends_on.insert("audit".into());
        let mut p1 = sample_decision("auth");
        p1.status = Status::Proposed {
            accepted_text: None,
        };
        p1.depends_on.insert("rotate".into());
        for (name, decision) in [("audit", audit), ("rotate", rotate), ("p1", p1)] {
            write_node(&store, &NodeFile::Decision(name.into()), &decision);
        }
        let answers = [
            shown(&store, "audit", Verdict::Accept),
            shown(&store, "audit", Verdict::Reject),
        ];

        let answered = answer(&store, &answers, &[]);

        let cycle = Rule::Cycle {
            members: vec!["p1".into(), "rotate".into()],
        };
        let kept = Effect::Kept {
            effects_stand: false,
        };
        assert_eq!(
            answered.effects,
            [Effect::Unanswered(Unanswered::Breaks(cycle)), kept]
        );
        assert_eq!(store.load_state().unwrap().decisions["audit"].removal, None);
    }

    /// Answers that each pass their own checks but leave the graph an
    /// issue it lacked are refused whole, writing nothing. By hand, `sign`
    /// stopped by its remove and depending on `rotate`, which depends on
    /// it: keeping `sign` closes the cycle, which the graph lacked while
    /// `sign` did not govern.
    #[test]
    fn answers_that_leave_the_graph_an_issue_it_lacked_are_refused_whole() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut sign = decision(&store, "sign");
        sign.depends_on.insert("rotate".into());
        sign.removal = Some(Removal {
            origin: None,
            stopped: true,
            kind: RemovalKind::Remove { repoint_to: None },
        });
        write_node(&store, &NodeFile::Decision("sign".into()), &sign);
        let before = files(&store);

        let kept = [shown(&store, "sign", Verdict::Reject)];
        let mut writer = store.begin_write().unwrap();
        let refused = writer.answer(&kept, AcceptedVia::Ui, &BTreeSet::new());

        let Err(crate::Error::Refused(refusal)) = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(refusal.rule.as_str(), "depends_on_cycle");
        drop(writer);
        assert_eq!(files(&store), before);
    }

    /// Every key is judged against the graph as loaded, before any answer
    /// of the call: confirming a merge into a proposal grows the
    /// proposal's anchors, and the proposal's own answer in the same call
    /// is still written, not refused as changed.
    #[test]
    fn an_answer_s_key_is_judged_before_the_call_s_earlier_answers_change_its_decision() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        anchored(&store, "audit", "src/audit.rs");
        let merge = Op::Merge(Merge {
            survivor: "b".into(),
            absorbed: "audit".into(),
            expects: None,
        });
        apply(&store, vec![Op::Record(record("b", "auth")), merge]).unwrap();
        let answers = [
            shown(&store, "audit", Verdict::Accept),
            shown(&store, "b", Verdict::Accept),
        ];

        let answered = answer(&store, &answers, &[]);

        assert_eq!(answered.effects, [Effect::Confirmed, Effect::Accepted]);
        let state = store.load_state().unwrap();
        let gained = Anchor::new("src/audit.rs".into(), None).unwrap();
        assert!(state.decisions["b"].anchors.contains(&gained));
    }

    /// A decision another call answered since the key was read waits for
    /// nothing, and is refused as such before its key is compared; one
    /// answered twice in one call likewise the second time.
    #[test]
    fn an_answer_to_a_decision_answered_already_is_refused_as_waiting_for_nothing() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        proposals(&store);
        let read = shown(&store, "p1", Verdict::Accept);
        let twice = [
            read.clone(),
            shown(&store, "p2", Verdict::Accept),
            shown(&store, "p2", Verdict::Reject),
        ];

        let first = answer(&store, &twice, &[]);
        let second = answer(&store, &[read], &[]);

        let waiting_for_nothing = Effect::Unanswered(Unanswered::NotWaiting);
        assert_eq!(
            first.effects,
            [
                Effect::Accepted,
                Effect::Accepted,
                waiting_for_nothing.clone()
            ]
        );
        assert_eq!(second.effects, [waiting_for_nothing]);
    }

    /// The reject of a proposal a pending merge goes to is refused against
    /// the graph as loaded, in either order with the answer that confirms
    /// the merge, of a merge left governing (`audit`'s component asks
    /// first) or of one that stopped its decision (`sign`'s does not): the
    /// accepted text the merge folds in is never deleted with the proposal.
    #[test]
    fn a_proposal_a_pending_merge_goes_to_is_not_rejected_in_either_order() {
        for absorbed in ["audit", "sign"] {
            for confirmed_first in [true, false] {
                let tmp = TempDir::new().unwrap();
                let store = graph(tmp.path());
                let merge = Op::Merge(Merge {
                    survivor: "pq".into(),
                    absorbed: absorbed.into(),
                    expects: None,
                });
                apply(&store, vec![Op::Record(record("pq", "auth")), merge]).unwrap();
                let confirm = shown(&store, absorbed, Verdict::Accept);
                let reject = shown(&store, "pq", Verdict::Reject);
                let pending = Effect::Unanswered(Unanswered::Breaks(Rule::PendingRemoval {
                    name: absorbed.into(),
                }));
                let (answers, effects) = match confirmed_first {
                    true => ([confirm, reject], [Effect::Confirmed, pending]),
                    false => ([reject, confirm], [pending, Effect::Confirmed]),
                };

                let answered = answer(&store, &answers, &[]);

                assert_eq!(answered.effects, effects, "{absorbed}, {confirmed_first}");
                let state = store.load_state().unwrap();
                assert!(
                    state.decisions.contains_key("pq"),
                    "{absorbed}, {confirmed_first}"
                );
            }
        }
    }
}
