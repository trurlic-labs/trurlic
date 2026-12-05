//! The ops that take a decision out of the graph, merge and remove, and
//! what each does once the owner confirms the removal it waits with.
//!
//! A decision the owner never accepted goes at once: it is the agent's own
//! proposal. One the owner accepted once keeps its file, which gains
//! `[removal]` and waits for the owner's answer (`answer.rs`). One that asks
//! the owner first goes on governing, and nothing else changes until the
//! owner confirms; the op is refused unless the owner could confirm it,
//! its confirmation tried on a copy of the graph. Any other stops
//! governing at once: its effects run, the merge's survivor taking its
//! anchors and edges, its dependents pointed at the heir, and its file
//! stays as the text the owner may keep. `[removal] stopped` records which
//! of the two it is, once, so the confirmation reads it from the file.

use std::collections::BTreeSet;

use super::applied::{Done, Pending};
use super::check::{self, Fault, Sources};
use super::context::Context;
use super::decision::{
    changeable, check_read, closes_no_cycle, dependents, existing, not_pending, repoint_dependents,
};
use super::edit::Edit;
use super::ops::{Field, Merge, OpKind, Remove};
use super::refusal::Rule;
use crate::store::graph::ProjectState;
use crate::store::model::{Anchor, Decision, DecisionField, Removal, RemovalKind};

/// A merge is held to the bar in the survivor's anchors, when the
/// absorbed decision brings it ones it lacks. It is refused when it would
/// drop a check: the proof that governs the absorbed decision does not
/// govern the survivor, or one it proposes is not the survivor's.
pub(super) fn merge(
    edit: &mut Edit<'_>,
    op: Merge,
    batch: &mut Context<'_>,
) -> Result<Done, Fault> {
    let (survivor, absorbed) = merged(edit, &op)?;
    keeps_proofs(survivor, absorbed)?;
    let pending = pending(edit.state(), absorbed);
    // clone: the absorbed decision stays where it is for a pending merge.
    let brought = (absorbed.anchors.clone(), absorbed.depends_on.clone());
    let (survivor, absorbed) = (op.survivor.as_str(), op.absorbed.as_str());
    let folded = match pending {
        None => {
            edit.take_decision(absorbed);
            edit.carry(absorbed, survivor);
            fold(edit, survivor, absorbed, brought)?
        }
        Some(Pending::Stopped) => fold(edit, survivor, absorbed, brought)?,
        Some(Pending::Governs) => Folded::default(),
    };
    if folded.grown
        && let Some(survivor) = edit.state().decisions.get(survivor)
    {
        survivor_bar(batch, survivor)?;
    }
    if let Some(pending) = pending {
        let into = survivor.to_owned();
        pend(
            edit,
            absorbed,
            batch.origin,
            pending,
            RemovalKind::Merge { into },
        );
        if let Some(grown) = confirmable(edit, absorbed, pending)? {
            survivor_bar(batch, &grown)?;
        }
    }
    Ok(Done {
        absorbed: Some(op.absorbed),
        rewrote: folded.rewrote,
        removal: pending,
        ..Done::of(OpKind::Merge, op.survivor)
    })
}

/// Refused when the survivor of a merge, its anchors grown by it, breaks
/// the bar in them.
fn survivor_bar(batch: &mut Context<'_>, survivor: &Decision) -> Result<(), Fault> {
    // A merge brings no argument's elements: a fault names the field.
    let held = [DecisionField::Anchors];
    check::bar(batch, survivor, &held, &Sources::default())
}

/// What folding a decision into its survivor did.
#[derive(Default)]
struct Folded {
    /// Whether the survivor gained an anchor.
    grown: bool,
    /// The decisions whose edges to the absorbed one now point at the
    /// survivor.
    rewrote: usize,
}

/// The survivor and the absorbed decision of `op`: two decisions that
/// govern, each of which held the choice `op` expects of it when the batch
/// began, and neither with a removal of its own waiting.
fn merged<'e>(edit: &'e Edit<'_>, op: &Merge) -> Result<(&'e Decision, &'e Decision), Fault> {
    let survivor = existing(edit, &op.survivor, Field::Survivor)?;
    if op.absorbed == op.survivor {
        return Err(Fault::at(Field::Absorbed, Rule::SameNode));
    }
    let absorbed = existing(edit, &op.absorbed, Field::Absorbed)?;
    if let Some(read) = &op.expects {
        let path = |field: Field| format!("{}.{}", Field::Expects.as_str(), field.as_str());
        check_read(edit, &op.survivor, &read.survivor, path(Field::Survivor))?;
        check_read(edit, &op.absorbed, &read.absorbed, path(Field::Absorbed))?;
    }
    not_pending(&op.survivor, survivor, Field::Survivor)?;
    not_pending(&op.absorbed, absorbed, Field::Absorbed)?;
    Ok((survivor, absorbed))
}

/// Refused when merging `absorbed` into `survivor` would drop the proof
/// that governs it, or one it proposes that the survivor does not hold.
fn keeps_proofs(survivor: &Decision, absorbed: &Decision) -> Result<(), Fault> {
    let (kept, held) = (absorbed.proofs(), survivor.proofs());
    let governs = kept
        .governing
        .is_none_or(|proof| held.governing == Some(proof));
    let proposes = kept
        .proposed
        .is_none_or(|proof| held.held().any(|own| own == proof));
    match governs && proposes {
        true => Ok(()),
        false => Err(Fault::at(Field::Absorbed, Rule::DropsProof)),
    }
}

/// The anchors and edges of the decision `absorbed` brought, `brought`,
/// given to `survivor`, and the edges that named `absorbed` pointed at
/// it; refused when that closes a cycle at the survivor.
fn fold(
    edit: &mut Edit<'_>,
    survivor: &str,
    absorbed: &str,
    (anchors, depends_on): (BTreeSet<Anchor>, BTreeSet<String>),
) -> Result<Folded, Fault> {
    let mut folded = Folded::default();
    if let Some(held) = edit.decision_mut(survivor) {
        folded.grown = !anchors.is_subset(&held.anchors);
        held.anchors.extend(anchors);
        held.depends_on.extend(depends_on);
        held.depends_on.remove(survivor);
        held.depends_on.remove(absorbed);
    }
    folded.rewrote = repoint_dependents(edit, absorbed, Some(survivor));
    closes_no_cycle(edit, survivor, Field::Absorbed)?;
    Ok(folded)
}

pub(super) fn remove(
    edit: &mut Edit<'_>,
    op: Remove,
    batch: &mut Context<'_>,
) -> Result<Done, Fault> {
    let held = changeable(edit, &op.name, op.expects.as_deref())?;
    let pending = pending(edit.state(), held);
    check_heir(edit, &op.name, op.repoint_to.as_deref())?;
    let heir = op.repoint_to.as_deref();
    let rewrote = match pending {
        None => {
            edit.take_decision(&op.name);
            edit.end(&op.name);
            repoint_away(edit, &op.name, heir)?
        }
        Some(Pending::Stopped) => repoint_away(edit, &op.name, heir)?,
        Some(Pending::Governs) => 0,
    };
    if let Some(pending) = pending {
        // clone: the record and the result each name the heir.
        let kind = RemovalKind::Remove {
            repoint_to: op.repoint_to.clone(),
        };
        pend(edit, &op.name, batch.origin, pending, kind);
        // A remove grows no survivor: no bar is judged.
        confirmable(edit, &op.name, pending)?;
    }
    Ok(Done {
        repoint_to: op.repoint_to,
        rewrote,
        removal: pending,
        ..Done::of(OpKind::Remove, op.name)
    })
}

/// Refused unless the decision `name` may go with its edges pointed at
/// `heir`: an heir that governs, is not `name` and waits for no removal,
/// or with none, no decision that names `name`.
fn check_heir(edit: &Edit<'_>, name: &str, heir: Option<&str>) -> Result<(), Fault> {
    match heir {
        Some(heir) if heir == name => Err(Fault::at(Field::RepointTo, Rule::SameNode)),
        Some(heir) => not_pending(
            heir,
            existing(edit, heir, Field::RepointTo)?,
            Field::RepointTo,
        ),
        None => {
            let names = dependents(edit, name);
            match names.is_empty() {
                true => Ok(()),
                false => Err(Fault::op(Rule::Dependents { names })),
            }
        }
    }
}

/// Point the edges that name `name` at `heir`, or drop them for none, and
/// count the decisions rewritten; refused when that closes a cycle at the
/// heir.
fn repoint_away(edit: &mut Edit<'_>, name: &str, heir: Option<&str>) -> Result<usize, Fault> {
    let rewrote = repoint_dependents(edit, name, heir);
    if let Some(heir) = heir
        && rewrote > 0
    {
        closes_no_cycle(edit, heir, Field::RepointTo)?;
    }
    Ok(rewrote)
}

/// How the removal of `decision` waits for the owner: `None` for one the
/// owner never accepted, which goes at once.
fn pending(state: &ProjectState, decision: &Decision) -> Option<Pending> {
    if !decision.status.ever_accepted() {
        return None;
    }
    Some(match state.asks_first(decision) {
        true => Pending::Governs,
        false => Pending::Stopped,
    })
}

/// Give the decision `name` its `[removal]` of `kind`, written by the
/// batch of `origin` and waiting as `pending` says, which places it.
fn pend(
    edit: &mut Edit<'_>,
    name: &str,
    origin: Option<&str>,
    pending: Pending,
    kind: RemovalKind,
) {
    if let Some(mut decision) = edit.take_decision(name) {
        decision.removal = Some(Removal {
            origin: origin.map(str::to_owned),
            stopped: pending == Pending::Stopped,
            kind,
        });
        edit.put_decision(name.to_owned(), decision);
    }
}

/// Refused with the fault the owner's confirmation of the removal of
/// `name`, waiting as `pending` says, would meet: for one that governs,
/// the confirmation is run on a copy of the graph `edit` holds, so `apply`
/// writes no removal its confirmation would refuse on the graph as it then
/// is; a later write can still close a cycle through it, and the answer is
/// then refused by name. The survivor of a merge as
/// the confirmation leaves it, where it gains an anchor, for the caller to
/// hold to the bar.
fn confirmable(edit: &Edit<'_>, name: &str, pending: Pending) -> Result<Option<Decision>, Fault> {
    let removal = edit
        .state()
        .decision_file(name)
        .and_then(|d| d.removal.as_ref());
    let (Pending::Governs, Some(removal)) = (pending, removal) else {
        return Ok(None);
    };
    // clone: the trial runs on a copy, which the batch's graph must not
    // see, and reads the removal past the copy's changes.
    let (mut trial, removal) = (edit.state().clone(), removal.clone());
    let mut copy = Edit::new(&mut trial);
    let grown = confirm(&mut copy, name, &removal)?;
    let survivor = removal.kind.target().filter(|_| grown);
    // clone: the survivor outlives the copy it was folded in.
    Ok(survivor.and_then(|into| copy.state().decisions.get(into).cloned()))
}

/// The removal of `name`, a decision with `removal` waiting, confirmed by
/// the owner: its file deleted and, where the removal left it governing,
/// its effects run as the merge or remove that wrote it would. A removal
/// that stopped its decision ran its effects then, and its confirmation
/// deletes the file alone. Whether the survivor of a merge gained an
/// anchor; the bar is not judged: the owner's answer writes no text, and
/// the op that wrote the removal held the survivor to it.
pub(super) fn confirm(edit: &mut Edit<'_>, name: &str, removal: &Removal) -> Result<bool, Fault> {
    if removal.stopped {
        edit.take_decision(name);
        edit.end(name);
        return Ok(false);
    }
    match &removal.kind {
        RemovalKind::Remove { repoint_to } => {
            check_heir(edit, name, repoint_to.as_deref())?;
            edit.take_decision(name);
            edit.end(name);
            repoint_away(edit, name, repoint_to.as_deref())?;
            Ok(false)
        }
        RemovalKind::Merge { into } => {
            let absorbed = existing(edit, name, Field::Absorbed)?;
            let survivor = existing(edit, into, Field::Survivor)?;
            not_pending(into, survivor, Field::Survivor)?;
            keeps_proofs(survivor, absorbed)?;
            // clone: the absorbed decision is taken out past this borrow.
            let brought = (absorbed.anchors.clone(), absorbed.depends_on.clone());
            edit.take_decision(name);
            edit.carry(name, into);
            Ok(fold(edit, into, name, brought)?.grown)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::store::Store;
    use crate::store::apply::RemoveProof;
    use crate::store::apply::{Op, Rule};
    use crate::store::model::Status;
    use crate::store::testing::{
        apply, ask_first, graph, graph_log, record, refused, rename, revise, shared_graph,
    };

    fn remove(name: &str, repoint_to: Option<&str>) -> Op {
        Op::Remove(Remove {
            name: name.into(),
            repoint_to: repoint_to.map(str::to_owned),
            expects: None,
        })
    }

    fn merge(survivor: &str, absorbed: &str) -> Op {
        Op::Merge(Merge {
            survivor: survivor.into(),
            absorbed: absorbed.into(),
            expects: None,
        })
    }

    /// The commits of `apply` in the shared graph's history.
    fn applies(store: &Store) -> usize {
        let log = graph_log(store);
        log.iter()
            .filter(|message| message.starts_with("apply"))
            .count()
    }

    /// The text of the decision file `name` of `store`.
    fn text(store: &Store, name: &str) -> String {
        let path = store.root().join("decisions").join(format!("{name}.toml"));
        fs::read_to_string(path).unwrap()
    }

    /// `audit` asks the owner first: its remove keeps it governing with
    /// `[removal]`, nothing else written, under either placement, the
    /// shared one in one commit of `apply`.
    #[test]
    fn a_remove_of_an_accepted_decision_that_asks_first_waits_and_it_governs() {
        for shared in [false, true] {
            let tmp = TempDir::new().unwrap();
            let store = match shared {
                true => shared_graph(tmp.path()),
                false => graph(tmp.path()),
            };
            let commits = shared.then(|| applies(&store));

            let applied = apply(&store, vec![remove("audit", None)]).unwrap();

            assert_eq!(applied.ops[0].removal, Some(Pending::Governs));
            assert_eq!((applied.written, applied.removed), (1, 0));
            let state = store.load_state().unwrap();
            let audit = &state.decisions["audit"];
            assert_eq!(audit.depends_on, ["rotate".to_owned()].into());
            let waiting = Removal {
                origin: Some("signing keys".into()),
                stopped: false,
                kind: RemovalKind::Remove { repoint_to: None },
            };
            assert_eq!(audit.removal.as_ref(), Some(&waiting));
            assert!(state.removed.is_empty());
            let written = text(&store, "audit");
            assert!(
                written.ends_with("\n[removal]\norigin = \"signing keys\"\n"),
                "{written}"
            );
            assert_eq!(state.validate(), []);
            if let Some(before) = commits {
                assert_eq!(applies(&store), before + 1);
            }
        }
    }

    /// `rotate` asks no one first: its remove stops it governing at once,
    /// its dependent pointed at the heir, and its file stays for the owner.
    #[test]
    fn a_local_remove_stops_governing_at_once_and_its_effects_run() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());

        let applied = apply(&store, vec![remove("rotate", Some("sign"))]).unwrap();

        let done = &applied.ops[0];
        assert_eq!((done.removal, done.rewrote), (Some(Pending::Stopped), 1));
        let state = store.load_state().unwrap();
        assert!(!state.decisions.contains_key("rotate"));
        let heir = ["sign".to_owned()].into();
        assert_eq!(state.decisions["audit"].depends_on, heir);
        let kind = RemovalKind::Remove {
            repoint_to: Some("sign".into()),
        };
        let rotate = &state.removed["rotate"];
        assert_eq!(rotate.removal.as_ref().map(|r| &r.kind), Some(&kind));
        assert_eq!(state.validate(), []);
    }

    /// A local merge folds the absorbed decision into the survivor at once;
    /// one that asks first only waits, the survivor unchanged.
    #[test]
    fn a_merge_runs_at_once_where_it_asks_no_one_and_waits_where_it_asks_first() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());

        let applied = apply(&store, vec![merge("rotate", "sign")]).unwrap();

        assert_eq!(applied.ops[0].removal, Some(Pending::Stopped));
        let state = store.load_state().unwrap();
        assert!(state.decisions["rotate"].depends_on.is_empty());
        let into = RemovalKind::Merge {
            into: "rotate".into(),
        };
        let sign = &state.removed["sign"];
        assert_eq!(sign.removal.as_ref().map(|r| &r.kind), Some(&into));
        assert_eq!(state.validate(), []);

        let applied = apply(&store, vec![merge("rotate", "audit")]).unwrap();

        assert_eq!(applied.ops[0].removal, Some(Pending::Governs));
        let state = store.load_state().unwrap();
        let edge = ["rotate".to_owned()].into();
        assert_eq!(state.decisions["audit"].depends_on, edge);
        assert!(state.decisions["rotate"].depends_on.is_empty());
    }

    /// No op changes a decision whose removal waits, removes it again,
    /// merges it either way or points an edge at it; a name a removed file
    /// holds is taken.
    #[test]
    fn the_ops_on_a_decision_whose_removal_waits_are_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let ops = vec![remove("audit", None), remove("rotate", Some("sign"))];
        apply(&store, ops).unwrap();
        let pending = |name: &str| Rule::PendingRemoval { name: name.into() };
        let mut edge = record("new", "auth");
        edge.depends_on = vec!["audit".into()];
        let mut revised = revise("audit");
        revised.choice = Some("Another choice".into());
        let cases: Vec<(Op, &str, Rule)> = vec![
            (Op::Revise(revised), "ops[0].name", pending("audit")),
            (
                Op::Revise(revise("rotate")),
                "ops[0].name",
                pending("rotate"),
            ),
            (
                Op::Rename(rename("audit", "audits")),
                "ops[0].name",
                pending("audit"),
            ),
            (remove("audit", None), "ops[0].name", pending("audit")),
            (merge("audit", "sign"), "ops[0].survivor", pending("audit")),
            (merge("sign", "audit"), "ops[0].absorbed", pending("audit")),
            (
                remove("sign", Some("audit")),
                "ops[0].repoint_to",
                pending("audit"),
            ),
            (Op::Record(edge), "ops[0].depends_on[0]", pending("audit")),
            (
                Op::RemoveProof(RemoveProof {
                    name: "audit".into(),
                }),
                "ops[0].name",
                pending("audit"),
            ),
        ];
        for (op, path, rule) in cases {
            let refusal = refused(&store, vec![op]);
            assert_eq!((refusal.path(), refusal.rule), (path.to_owned(), rule));
        }
        let taken = refused(&store, vec![Op::Record(record("rotate", "auth"))]);
        assert_eq!(taken.rule.as_str(), "name_taken");
    }

    /// A waiting merge is a dependent of its survivor: a remove of the
    /// survivor with no heir is refused, naming it, so no write leaves
    /// `merge_into` naming a decision that is gone.
    #[test]
    fn a_remove_with_no_heir_of_a_waiting_merge_s_survivor_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let keys = crate::store::testing::sample_decision("project");
        let file = crate::store::graph::NodeFile::Decision("keys".into());
        crate::store::testing::write_node(&store, &file, &keys);
        let waits = apply(&store, vec![merge("sign", "keys")]).unwrap();
        assert_eq!(waits.ops[0].removal, Some(Pending::Governs));

        let refusal = refused(&store, vec![remove("sign", None)]);

        let names = vec!["keys".to_owned(), "rotate".to_owned()];
        assert_eq!(refusal.rule, Rule::Dependents { names });
    }

    /// An accepted decision whose revision is proposed was accepted once:
    /// its remove waits for the owner, and its file keeps the accepted
    /// text.
    #[test]
    fn a_remove_of_a_proposed_revision_waits_with_its_accepted_text() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut revised = revise("rotate");
        revised.choice = Some("Another choice".into());

        let applied = apply(
            &store,
            vec![Op::Revise(revised), remove("rotate", Some("sign"))],
        );

        assert_eq!(applied.unwrap().ops[1].removal, Some(Pending::Stopped));
        let state = store.load_state().unwrap();
        let rotate = &state.removed["rotate"];
        let Status::Proposed {
            accepted_text: Some(accepted),
        } = &rotate.status
        else {
            panic!("{rotate:?}");
        };
        assert_eq!(accepted.choice, "Choice of the sample");
    }

    /// A merge that waits follows its survivor: a rename of the survivor
    /// renames its `merge_into`, and a merge of the survivor into another
    /// points it at that one.
    #[test]
    fn a_waiting_merge_follows_its_survivor_through_a_rename_and_a_merge() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        apply(&store, vec![merge("rotate", "audit")]).unwrap();
        let into = |store: &Store| {
            let state = store.load_state().unwrap();
            let removal = state.decisions["audit"].removal.clone();
            removal.map(|removal| removal.kind)
        };

        apply(&store, vec![Op::Rename(rename("rotate", "rotator"))]).unwrap();
        let renamed = into(&store);
        apply(&store, vec![merge("sign", "rotator")]).unwrap();
        let merged = into(&store);

        let merging = |into: &str| Some(RemovalKind::Merge { into: into.into() });
        assert_eq!((renamed, merged), (merging("rotator"), merging("sign")));
    }

    /// A removal left governing is refused at the op with the fault its
    /// confirmation would meet, so the owner is never asked one that
    /// cannot be confirmed: `audit` depends on `rotate`, which depends on
    /// `sign`, so folding `audit` into `sign` or pointing `rotate` at
    /// `audit` closes a cycle.
    #[test]
    fn a_removal_the_owner_could_not_confirm_is_refused_at_the_op() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        ask_first(&store, &["auth", "project"]);
        let cycle = |members: [&str; 2]| Rule::Cycle {
            members: members.map(str::to_owned).to_vec(),
        };

        let merged = refused(&store, vec![merge("sign", "audit")]);
        let removed = refused(&store, vec![remove("sign", Some("audit"))]);

        let merged = (merged.path(), merged.rule);
        assert_eq!(
            merged,
            ("ops[0].absorbed".into(), cycle(["rotate", "sign"]))
        );
        let removed = (removed.path(), removed.rule);
        assert_eq!(
            removed,
            ("ops[0].repoint_to".into(), cycle(["audit", "rotate"]))
        );
    }
}
