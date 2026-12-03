//! The decision ops that keep the decision: record, revise, the removal of
//! a proof and rename, each checked against the graph the earlier ops of
//! its batch left, and the lookups and edge rewrites the ops that remove
//! one share (`removal.rs`).

use std::collections::BTreeSet;

use super::applied::Done;
use super::check::{self, Fault, Sources, anchor_edit, edit_list, new_name};
use super::context::Context;
use super::edit::Edit;
use super::ops::{Field, ListEdit, OpKind, Record, RemoveProof, Rename, Revise};
use super::refusal::{NodeKind, Rule};
use crate::store::graph::ProjectState;
use crate::store::model::DecisionField;
use crate::store::model::{
    AcceptedText, AcceptedVia, Anchor, Decision, PROJECT_COMPONENT, Proof, ProofInput,
};
use crate::store::model::{RemovalKind, Status};

pub(super) fn record(
    edit: &mut Edit<'_>,
    op: Record,
    batch: &mut Context<'_>,
) -> Result<Done, Fault> {
    new_name(edit, &op.name, Field::Name)?;
    component(edit, &op.component)?;
    let anchors = check::anchors(Field::Anchors, op.anchors)?;
    let proof = op.proof.map(proof).transpose()?;
    let mut depends_on = BTreeSet::new();
    let whole = ListEdit {
        whole: Some(op.depends_on),
        add: None,
        remove: None,
    };
    edit_list(&mut depends_on, whole, Field::DependsOn, |target| {
        dependency(edit, &op.name, target)
    })?;
    let gains_edges = !depends_on.is_empty();
    let sources = record_sources(&op.alternatives, &anchors);
    let decision = Decision {
        component: op.component,
        choice: op.choice,
        reason: op.reason,
        alternatives: op.alternatives,
        status: Status::Proposed {
            accepted_text: None,
        },
        origin: batch.origin.map(str::to_owned),
        created: batch.created,
        anchors: anchors.into_iter().collect(),
        depends_on,
        proof,
        removal: None,
    };
    check::bar(batch, &decision, &DecisionField::IN_FILE_ORDER, &sources)?;
    batch.unproved = batch.bar.expects_proof(&decision);
    // clone: the graph keys the node by its name, and the result names it.
    edit.put_decision(op.name.clone(), decision);
    edit.recorded(&op.name);
    // A dangling edge a hand edit left can point at the new name.
    if gains_edges {
        closes_no_cycle(edit, &op.name, Field::DependsOn)?;
    }
    Ok(Done::of(OpKind::Record, op.name))
}

/// A record's lists in the caller's order, for a verdict of the bar to
/// name.
fn record_sources(alternatives: &[String], anchors: &[Anchor]) -> Sources {
    let mut sources = Sources::default();
    let rendered = anchors.iter().map(ToString::to_string).collect();
    sources.add(DecisionField::Anchors, Field::Anchors, rendered);
    // clone: the decision owns its list, and the sources keep it beside it.
    let alternatives = alternatives.to_vec();
    sources.add(
        DecisionField::Alternatives,
        Field::Alternatives,
        alternatives,
    );
    sources
}

/// A revise is held to the bar in the fields whose values it changes: a
/// field it leaves as it is keeps what it held, below the bar or not.
pub(super) fn revise(
    edit: &mut Edit<'_>,
    op: Revise,
    batch: &mut Context<'_>,
) -> Result<Done, Fault> {
    // clone: the op is consumed by its revision, and the result names it.
    let name = op.name.clone();
    let dropped = match op.anchors.whole {
        Some(_) => Field::Anchors,
        None => Field::RemoveAnchors,
    };
    let (mut after, sources) = revised(edit, op)?;
    let before = existing(edit, &name, Field::Name)?;
    if after == *before {
        return Err(Fault::op(Rule::NoChange));
    }
    let changed = changed(before, &after);
    check::bar(batch, &after, &check::judged(&changed), &sources)?;
    restatus(before, &mut after, batch.origin);
    keeps_scope(edit.state(), before, &after, dropped)?;
    let gains_edges = !after.depends_on.is_subset(&before.depends_on);
    let status = (after.status.kind() != before.status.kind()).then(|| after.status.kind());
    batch.unproved = batch.bar.expects_proof(&after);
    // clone: the graph keys the node by its name, and the result names it.
    edit.put_decision(name.clone(), after);
    if gains_edges {
        closes_no_cycle(edit, &name, Field::DependsOn)?;
    }
    Ok(Done {
        changed,
        status,
        ..Done::of(OpKind::Revise, name)
    })
}

/// The decision `op` names, still holding the choice `op` expects, with
/// each field `op` gives, its names and lists checked, its status the old
/// one; and the lists of `op` that bring elements into it, as the bar
/// reads them.
fn revised(edit: &Edit<'_>, op: Revise) -> Result<(Decision, Sources), Fault> {
    let held = changeable(edit, &op.name, op.expects.as_deref())?;
    // clone: the revision is built beside the value it is judged against.
    let mut after = held.clone();
    if let Some(component) = op.component
        && component != after.component
    {
        self::component(edit, &component)?;
        after.component = component;
    }
    if let Some(choice) = op.choice {
        after.choice = choice;
    }
    if let Some(reason) = op.reason {
        after.reason = reason;
    }
    let mut sources = Sources::default();
    // clone: the sources keep the caller's text beside the revision.
    let (field, render) = (DecisionField::Alternatives, String::clone);
    sources.add_edit(field, Field::Alternatives, &op.alternatives, render);
    edit_list(
        &mut after.alternatives,
        op.alternatives,
        Field::Alternatives,
        |_| None,
    )?;
    let anchors = anchor_edit(op.anchors)?;
    let (field, render) = (DecisionField::Anchors, Anchor::to_string);
    sources.add_edit(field, Field::Anchors, &anchors, render);
    edit_list(&mut after.anchors, anchors, Field::Anchors, |_| None)?;
    edit_list(
        &mut after.depends_on,
        op.depends_on,
        Field::DependsOn,
        |target| dependency(edit, &op.name, target),
    )?;
    if let Some(input) = op.proof {
        after.proof = Some(proof(input)?);
    }
    Ok((after, sources))
}

/// The decision's proof taken out, its text changed as a revise's is.
pub(super) fn remove_proof(
    edit: &mut Edit<'_>,
    op: RemoveProof,
    batch: &mut Context<'_>,
) -> Result<Done, Fault> {
    let before = existing(edit, &op.name, Field::Name)?;
    not_pending(&op.name, before, Field::Name)?;
    if before.proof.is_none() {
        return Err(Fault::op(Rule::NoChange));
    }
    // clone: the revision is built beside the value it is judged against.
    let mut after = before.clone();
    after.proof = None;
    restatus(before, &mut after, batch.origin);
    let status = (after.status.kind() != before.status.kind()).then(|| after.status.kind());
    batch.unproved = batch.bar.expects_proof(&after);
    // clone: the graph keys the node by its name, and the result names it.
    edit.put_decision(op.name.clone(), after);
    Ok(Done {
        changed: vec![Field::Proof],
        status,
        ..Done::of(OpKind::RemoveProof, op.name)
    })
}

/// `input`, given as `proof`, as a proof.
fn proof(input: ProofInput) -> Result<Proof, Fault> {
    Proof::try_from(input).map_err(|fault| Fault::at(Field::Proof, Rule::Proof(fault)))
}

pub(super) fn rename(edit: &mut Edit<'_>, op: Rename) -> Result<Done, Fault> {
    let held = existing(edit, &op.name, Field::Name)?;
    not_pending(&op.name, held, Field::Name)?;
    if op.to == op.name {
        return Err(Fault::op(Rule::NoChange));
    }
    new_name(edit, &op.to, Field::To)?;
    if let Some(mut decision) = edit.take_decision(&op.name) {
        repoint(&mut decision.depends_on, &op.name, Some(&op.to));
        // clone: the graph keys the node by its name, and the result names it.
        edit.put_decision(op.to.clone(), decision);
    }
    edit.rename_decision(&op.name, &op.to);
    let rewrote = repoint_dependents(edit, &op.name, Some(&op.to));
    Ok(Done {
        to: Some(op.to),
        rewrote,
        ..Done::of(OpKind::Rename, op.name)
    })
}

/// The decision `name`, given as `field`, among those that govern now;
/// one whose removal stopped it governing is refused as pending.
pub(super) fn existing<'e>(
    edit: &'e Edit<'_>,
    name: &str,
    field: Field,
) -> Result<&'e Decision, Fault> {
    let state = edit.state();
    if let Some(decision) = state.decisions.get(name) {
        return Ok(decision);
    }
    let rule = match state.removed.contains_key(name) {
        true => Rule::PendingRemoval {
            name: name.to_owned(),
        },
        false => Rule::NotFound {
            name: name.to_owned(),
            kind: NodeKind::Decision,
        },
    };
    Err(Fault::at(field, rule))
}

/// The decision named `name` that an op changes, removes or merges: it
/// exists, held the choice `expects` where the op gives one, and carries
/// no removal that waits for the owner.
pub(super) fn changeable<'e>(
    edit: &'e Edit<'_>,
    name: &str,
    expects: Option<&str>,
) -> Result<&'e Decision, Fault> {
    let held = existing(edit, name, Field::Name)?;
    if let Some(read) = expects {
        check_read(edit, name, read, Field::Expects.as_str().to_owned())?;
    }
    not_pending(name, held, Field::Name)?;
    Ok(held)
}

/// Refused at `field` when `decision`, named `name`, carries a removal
/// that waits for the owner: no op changes it, removes it again or merges
/// into it meanwhile.
pub(super) fn not_pending(name: &str, decision: &Decision, field: Field) -> Result<(), Fault> {
    match decision.removal {
        Some(_) => Err(Fault::at(
            field,
            Rule::PendingRemoval {
                name: name.to_owned(),
            },
        )),
        None => Ok(()),
    }
}

/// Refused when `after`, the revision of `before`, narrows what an
/// accepted decision that asks the owner first governs: it drops an anchor,
/// refused at `dropped`, the argument that would, or it leaves for a
/// component where it would not ask first. Added anchors widen it, and a
/// move into an `ask_first` component keeps it asking.
fn keeps_scope(
    state: &ProjectState,
    before: &Decision,
    after: &Decision,
    dropped: Field,
) -> Result<(), Fault> {
    if !(before.status.ever_accepted() && state.asks_first(before)) {
        return Ok(());
    }
    let anchors: Vec<String> = before
        .anchors
        .difference(&after.anchors)
        .map(ToString::to_string)
        .collect();
    if !anchors.is_empty() {
        return Err(Fault::at(dropped, Rule::NarrowsArchitecture { anchors }));
    }
    if !state.asks_first(after) {
        // clone: the refusal outlives the revision.
        let component = after.component.clone();
        return Err(Fault::at(
            Field::Component,
            Rule::LeavesAskFirst { component },
        ));
    }
    Ok(())
}

/// Refused at the argument `path` unless the decision now named `name`
/// held `read`, the choice its caller read, when the batch began: as
/// `not_read` for a decision the batch recorded, and as
/// `changed_since_read`, naming its name and its origin then, for one that
/// held another choice. The batch began on the graph the writer loaded under its
/// exclusive lock, so no other write lands between this comparison and
/// the batch's commit.
pub(super) fn check_read(
    edit: &Edit<'_>,
    name: &str,
    read: &str,
    path: String,
) -> Result<(), Fault> {
    let Some((start, held)) = edit.at_start(name) else {
        let name = name.to_owned();
        return Err(Fault::named(path, Rule::NotRead { name }));
    };
    if held.choice == read {
        return Ok(());
    }
    let rule = Rule::ChangedSinceRead {
        name: start.to_owned(),
        // clone: the refusal outlives the graph it was judged on.
        origin: held.origin.clone(),
    };
    Err(Fault::named(path, rule))
}

/// `component` names the project or a component.
fn component(edit: &Edit<'_>, component: &str) -> Result<(), Fault> {
    if component == PROJECT_COMPONENT || edit.state().components.contains_key(component) {
        return Ok(());
    }
    Err(Fault::at(
        Field::Component,
        Rule::ComponentMissing {
            component: component.to_owned(),
        },
    ))
}

/// Why `from` may not depend on `target`, if it may not: a decision whose
/// removal waits for the owner takes no new edge.
fn dependency(edit: &Edit<'_>, from: &str, target: &str) -> Option<Rule> {
    if target == from {
        return Some(Rule::SelfEdge);
    }
    match edit.state().decision_file(target) {
        Some(decision) if decision.removal.is_some() => Some(Rule::PendingRemoval {
            name: target.to_owned(),
        }),
        Some(_) => None,
        None => Some(Rule::DependencyMissing {
            target: target.to_owned(),
        }),
    }
}

/// Refused when the edges the op added at `pivot` closed a cycle the batch
/// began without; `field` is the argument that added them.
pub(super) fn closes_no_cycle(edit: &mut Edit<'_>, pivot: &str, field: Field) -> Result<(), Fault> {
    match edit.new_cycle(pivot) {
        Some(members) => Err(Fault::at(field, Rule::Cycle { members })),
        None => Ok(()),
    }
}

/// The decision files other than `name` that name it, governing or
/// removed, by name: in `depends_on`, or as the decision a pending
/// removal goes to.
pub(super) fn dependents(edit: &Edit<'_>, name: &str) -> Vec<String> {
    let names_it = |decision: &Decision| {
        let target = decision.removal.as_ref().and_then(|r| r.kind.target());
        decision.depends_on.contains(name) || target == Some(name)
    };
    edit.state()
        .decision_files()
        .filter(|(other, decision)| *other != name && names_it(decision))
        .map(|(other, _)| other.to_owned())
        .collect()
}

/// Point every edge at `from` at `to` instead, or drop it for `None`, and
/// count the decisions rewritten; a pending removal that goes to `from`
/// goes to `to`. An edge that would point at the decision it leaves is
/// dropped: the heir held what it depended on.
pub(super) fn repoint_dependents(edit: &mut Edit<'_>, from: &str, to: Option<&str>) -> usize {
    let names = dependents(edit, from);
    for name in &names {
        let heir = to.filter(|heir| heir != name);
        if let Some(decision) = edit.decision_mut(name) {
            repoint(&mut decision.depends_on, from, heir);
            if let Some(removal) = &mut decision.removal {
                retarget(&mut removal.kind, from, to);
            }
        }
    }
    names.len()
}

/// The decision `kind` goes to, `to` in place of `from`: a remove whose
/// heir is gone repoints to none.
fn retarget(kind: &mut RemovalKind, from: &str, to: Option<&str>) {
    match kind {
        RemovalKind::Merge { into } if into == from => {
            if let Some(to) = to {
                to.clone_into(into);
            }
        }
        RemovalKind::Remove { repoint_to } if repoint_to.as_deref() == Some(from) => {
            *repoint_to = to.map(str::to_owned);
        }
        // A removal that goes elsewhere.
        RemovalKind::Merge { .. } | RemovalKind::Remove { .. } => {}
    }
}

fn repoint(depends_on: &mut BTreeSet<String>, from: &str, to: Option<&str>) {
    if depends_on.remove(from)
        && let Some(to) = to
    {
        depends_on.insert(to.to_owned());
    }
}

/// Give a revision that changes the text the batch's `origin`, none for a
/// batch with none: a decision's origin names the change that last wrote
/// its text, its proof included. A change of an accepted decision's text
/// keeps that text in `accepted_text` and proposes the new one; a later
/// change keeps the first `accepted_text`, and a change back to it accepts
/// the decision again with its `accepted_via`. Anchors, edges and the
/// component leave the origin and the status alone.
fn restatus(before: &Decision, after: &mut Decision, origin: Option<&str>) {
    let same_text = |choice: &str, reason: &str, alternatives: &[String], proof: Option<&Proof>| {
        after.choice == choice
            && after.reason == reason
            && after.alternatives == alternatives
            && after.proof.as_ref() == proof
    };
    if same_text(
        &before.choice,
        &before.reason,
        &before.alternatives,
        before.proof.as_ref(),
    ) {
        return;
    }
    let status = match &before.status {
        Status::Accepted { via } => Some(Status::Proposed {
            accepted_text: Some(accepted_text(before, *via)),
        }),
        Status::Proposed {
            accepted_text: Some(text),
        } if same_text(
            &text.choice,
            &text.reason,
            &text.alternatives,
            text.proof.as_ref(),
        ) =>
        {
            Some(Status::Accepted { via: text.via })
        }
        Status::Proposed { .. } => None,
    };
    after.origin = origin.map(str::to_owned);
    if let Some(status) = status {
        after.status = status;
    }
}

/// The text of `decision`, which the owner accepted `via`, as a revision of
/// it keeps it.
fn accepted_text(decision: &Decision, via: Option<AcceptedVia>) -> AcceptedText {
    // clone: the accepted text stays beside its revision.
    AcceptedText {
        choice: decision.choice.clone(),
        reason: decision.reason.clone(),
        alternatives: decision.alternatives.clone(),
        via,
        proof: decision.proof.clone(),
    }
}

/// The fields whose values differ, in the order of the file's keys.
fn changed(before: &Decision, after: &Decision) -> Vec<Field> {
    [
        (Field::Component, before.component != after.component),
        (Field::Choice, before.choice != after.choice),
        (Field::Reason, before.reason != after.reason),
        (
            Field::Alternatives,
            before.alternatives != after.alternatives,
        ),
        (Field::Anchors, before.anchors != after.anchors),
        (Field::DependsOn, before.depends_on != after.depends_on),
        (Field::Proof, before.proof != after.proof),
    ]
    .into_iter()
    .filter_map(|(field, differs)| differs.then_some(field))
    .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::store::apply::*;
    use crate::store::format::canonical;
    use crate::store::graph::NodeFile;
    use crate::store::model::{
        AcceptedText, AcceptedVia, Anchor, ProofInput, Status, StatusName, TestInput,
    };
    use crate::store::testing::{
        add, anchor, apply, apply_batch, ask_first, batch_under, decision, graph, proposed_graph,
        record, refused, rename, revise, rule, rule_input, sample_component, sample_decision,
        test_proof, write_node,
    };
    use crate::store::{Field, Store};

    #[test]
    fn a_record_writes_a_proposed_decision_with_the_batch_origin() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut op = record("expire", "auth");
        op.depends_on = vec!["sign".into()];

        let applied = apply(&store, vec![Op::Record(op)]).unwrap();

        assert_eq!(applied.ops, [Done::of(OpKind::Record, "expire".into())]);
        assert_eq!((applied.written, applied.removed), (1, 0));
        let written = decision(&store, "expire");
        assert_eq!(
            written.status,
            Status::Proposed {
                accepted_text: None
            }
        );
        assert_eq!(written.origin.as_deref(), Some("signing keys"));
        assert_eq!(written.depends_on, ["sign"].map(String::from).into());
        let text = fs::read_to_string(store.decision_path("expire")).unwrap();
        assert_eq!(text, canonical(&written));
    }

    #[test]
    fn each_fault_of_a_record_is_refused_naming_its_argument() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let with = |change: fn(&mut Record)| {
            let mut op = record("expire", "auth");
            change(&mut op);
            vec![Op::Record(op)]
        };
        let cases: Vec<(Vec<Op>, &str, &str)> = vec![
            (
                with(|op| op.name = "Expire".into()),
                "name_invalid",
                "ops[0].name",
            ),
            (
                with(|op| op.name = "project".into()),
                "name_reserved",
                "ops[0].name",
            ),
            (
                with(|op| op.name = "sign".into()),
                "name_taken",
                "ops[0].name",
            ),
            (
                with(|op| op.name = "billing".into()),
                "name_taken",
                "ops[0].name",
            ),
            (
                with(|op| op.component = "ledger".into()),
                "component_missing",
                "ops[0].component",
            ),
            (
                with(|op| op.choice = "One\ntwo".into()),
                "invalid_text",
                "ops[0].choice",
            ),
            (
                with(|op| op.anchors.push(anchor("../x.rs", None))),
                "invalid_anchor",
                "ops[0].anchors[1]",
            ),
            (
                with(|op| op.depends_on = vec!["sign".into(), "gone".into()]),
                "dependency_missing",
                "ops[0].depends_on[1]",
            ),
            (
                with(|op| op.depends_on = vec!["expire".into()]),
                "self_edge",
                "ops[0].depends_on[0]",
            ),
        ];
        for (ops, rule, path) in cases {
            let refusal = refused(&store, ops);
            assert_eq!(
                (refusal.rule.as_str(), refusal.path().as_str()),
                (rule, path)
            );
            let at = refusal.op.as_ref().unwrap();
            assert_eq!((at.index, at.kind), (0, OpKind::Record));
        }
    }

    #[test]
    fn a_revise_sets_whole_lists_and_edits_others_by_element() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut op = revise("rotate");
        op.choice = Some("Rotate keys daily".into());
        op.alternatives = ListEdit {
            whole: Some(vec!["Rotate weekly".into()]),
            ..ListEdit::keep()
        };
        op.anchors = ListEdit {
            add: Some(vec![
                anchor("src/a.rs", Some("f")),
                anchor("src/a.rs", Some("f")),
            ]),
            ..ListEdit::keep()
        };
        op.depends_on = ListEdit {
            remove: Some(vec!["sign".into()]),
            add: Some(vec!["keys".into()]),
            ..ListEdit::keep()
        };

        let applied = apply(
            &store,
            vec![Op::Record(record("keys", "auth")), Op::Revise(op)],
        )
        .unwrap();

        let done = &applied.ops[1];
        assert_eq!(
            done.changed,
            [
                Field::Choice,
                Field::Alternatives,
                Field::Anchors,
                Field::DependsOn
            ]
        );
        let rotate = decision(&store, "rotate");
        assert_eq!(rotate.alternatives, ["Rotate weekly"]);
        assert_eq!(rotate.anchors.len(), 1);
        assert_eq!(rotate.depends_on, ["keys"].map(String::from).into());
    }

    #[test]
    fn a_revise_that_changes_nothing_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        // A hand edit out of canonical form, which only `fmt` rewrites.
        let text = fs::read_to_string(store.decision_path("sign")).unwrap();
        fs::write(store.decision_path("sign"), text.replace(" = ", "=")).unwrap();
        let mut same = revise("sign");
        same.choice = Some(sample_decision("auth").choice);
        same.alternatives = add(&[]);
        let mut back = revise("rotate");
        back.depends_on = ListEdit {
            remove: Some(vec!["sign".into()]),
            add: Some(vec!["sign".into()]),
            ..ListEdit::keep()
        };

        for op in [same, back] {
            let refusal = refused(&store, vec![Op::Revise(op)]);
            assert_eq!(refusal.rule, Rule::NoChange);
            assert_eq!(refusal.path(), "ops[0]");
        }
    }

    fn accepted_via(store: &Store, name: &str, via: Option<AcceptedVia>) {
        let mut decision = decision(store, name);
        decision.status = Status::Accepted { via };
        write_node(store, &NodeFile::Decision(name.into()), &decision);
    }

    /// A text change proposes the revision and keeps the accepted text; a
    /// second keeps the first accepted text; a change back accepts it again,
    /// as it was accepted. A change of anchors leaves the status alone.
    #[test]
    fn a_revision_of_an_accepted_text_is_proposed_until_it_returns() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        accepted_via(&store, "sign", Some(AcceptedVia::Cli));
        let accepted = decision(&store, "sign");
        let choose = |choice: &str| {
            let mut op = revise("sign");
            op.choice = Some(choice.into());
            vec![Op::Revise(op)]
        };
        let kept = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: accepted.choice.clone(),
                reason: accepted.reason.clone(),
                alternatives: accepted.alternatives.clone(),
                via: Some(AcceptedVia::Cli),
                proof: None,
            }),
        };

        let first = apply(&store, choose("Sign with Ed25519")).unwrap();
        assert_eq!(first.ops[0].status, Some(StatusName::Proposed));
        assert_eq!(decision(&store, "sign").status, kept);

        let second = apply(&store, choose("Sign with Ed448")).unwrap();
        assert_eq!(second.ops[0].status, None);
        assert_eq!(decision(&store, "sign").status, kept);

        let mut anchors = revise("sign");
        anchors.anchors = ListEdit {
            add: Some(vec![anchor("src/sign.rs", None)]),
            ..ListEdit::keep()
        };
        apply(&store, vec![Op::Revise(anchors)]).unwrap();
        assert_eq!(decision(&store, "sign").status, kept);

        let back = apply(&store, choose(&accepted.choice)).unwrap();
        assert_eq!(back.ops[0].status, Some(StatusName::Accepted));
        assert_eq!(
            decision(&store, "sign").status,
            Status::Accepted {
                via: Some(AcceptedVia::Cli)
            }
        );
    }

    fn proof_of(nodes: &[&str]) -> Option<ProofInput> {
        Some(ProofInput::Rule(rule_input(nodes, &[])))
    }

    #[test]
    fn a_record_with_a_proof_writes_it_and_one_out_of_its_grammar_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut held = record("held", "auth");
        held.proof = proof_of(&["src/b", "src/a"]);
        let mut bad = record("bad", "auth");
        bad.proof = proof_of(&["src/a", "../b"]);

        apply(&store, vec![Op::Record(held)]).unwrap();
        let refusal = refused(&store, vec![Op::Record(bad)]);

        let expected = rule(&["src/a", "src/b"], &[]);
        assert_eq!(decision(&store, "held").proof, Some(expected));
        assert_eq!(
            (refusal.rule.as_str(), refusal.path()),
            ("invalid_proof", "ops[0].proof".to_owned())
        );
        assert_eq!(
            refusal.to_string(),
            "ops[0] (record `bad`), `proof`: `rule.nodes[1]` must not hold a `..` segment"
        );
    }

    /// The proof is text of the decision: a revise of an accepted one's
    /// proof proposes it and keeps the accepted proof, and a revise back
    /// to the accepted text and proof accepts it again.
    #[test]
    fn a_revision_of_an_accepted_proof_is_proposed_until_it_returns() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut sign = decision(&store, "sign");
        sign.proof = Some(rule(&["src/sign"], &[]));
        write_node(&store, &NodeFile::Decision("sign".into()), &sign);
        let to = |nodes: &[&str]| {
            let mut op = revise("sign");
            op.proof = proof_of(nodes);
            vec![Op::Revise(op)]
        };

        let first = apply(&store, to(&["src/keys"])).unwrap();
        let proposed = decision(&store, "sign");
        let back = apply(&store, to(&["src/sign"])).unwrap();

        assert_eq!(
            (first.ops[0].changed.as_slice(), first.ops[0].status),
            ([Field::Proof].as_slice(), Some(StatusName::Proposed))
        );
        let Status::Proposed {
            accepted_text: Some(accepted),
        } = proposed.status
        else {
            panic!("{:?}", proposed.status);
        };
        assert_eq!(accepted.proof, sign.proof);
        assert_eq!(proposed.proof, Some(rule(&["src/keys"], &[])));
        assert_eq!(back.ops[0].status, Some(StatusName::Accepted));
        let returned = decision(&store, "sign");
        assert_eq!((returned.status, returned.proof), (sign.status, sign.proof));
    }

    /// Of an accepted decision, the removal proposes it with the accepted
    /// proof kept; of a decision with no proof, it changes nothing.
    #[test]
    fn a_removal_of_a_proof_is_a_revision_and_of_none_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut sign = decision(&store, "sign");
        sign.proof = Some(rule(&["src/sign"], &[]));
        write_node(&store, &NodeFile::Decision("sign".into()), &sign);
        let remove = |name: &str| vec![Op::RemoveProof(RemoveProof { name: name.into() })];

        let applied = apply(&store, remove("sign")).unwrap();
        let refusal = refused(&store, remove("rotate"));

        let done = &applied.ops[0];
        assert_eq!(
            (done.changed.as_slice(), done.status),
            ([Field::Proof].as_slice(), Some(StatusName::Proposed))
        );
        let removed = decision(&store, "sign");
        assert_eq!(removed.proof, None);
        assert_eq!(removed.origin.as_deref(), Some("signing keys"));
        let Status::Proposed {
            accepted_text: Some(accepted),
        } = removed.status
        else {
            panic!("{:?}", removed.status);
        };
        assert_eq!(accepted.proof, sign.proof);
        assert_eq!(
            (refusal.path(), refusal.rule),
            ("ops[0]".into(), Rule::NoChange)
        );
    }

    /// A merge would drop the proof that governs the absorbed decision
    /// unless it governs the survivor too: the same proof proposed by a
    /// revision of the accepted survivor governs nothing yet.
    #[test]
    fn a_merge_that_would_drop_a_governing_proof_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let held = Some(rule(&["src/rotate"], &[]));
        let mut rotate = decision(&store, "rotate");
        rotate.proof.clone_from(&held);
        write_node(&store, &NodeFile::Decision("rotate".into()), &rotate);
        let merge = Op::Merge(Merge {
            survivor: "sign".into(),
            absorbed: "rotate".into(),
            expects: None,
        });
        let mut same = revise("sign");
        same.proof = proof_of(&["src/rotate"]);

        let alone = refused(&store, vec![merge.clone()]);
        let proposed = refused(&store, vec![Op::Revise(same), merge.clone()]);
        let mut sign = decision(&store, "sign");
        sign.proof = held;
        write_node(&store, &NodeFile::Decision("sign".into()), &sign);
        let governed = apply(&store, vec![merge]);

        assert_eq!(
            [(alone.path(), alone.rule), (proposed.path(), proposed.rule)],
            [
                ("ops[0].absorbed".into(), Rule::DropsProof),
                ("ops[1].absorbed".into(), Rule::DropsProof),
            ]
        );
        governed.expect("a survivor the same proof governs absorbs it");
    }

    fn test_of(symbol: &str) -> Option<ProofInput> {
        Some(ProofInput::Test(TestInput {
            file: "tests/sign.rs".into(),
            symbol: symbol.into(),
        }))
    }

    /// A test is text of the decision as a rule is: a record writes it, a
    /// revise of an accepted one's test proposes the new one with the
    /// accepted test kept, and a removal proposes no proof with it kept.
    #[test]
    fn a_test_as_a_proof_is_recorded_revised_and_removed_as_proposed_text() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut held = record("held", "auth");
        held.proof = test_of("signs");
        let mut sign = decision(&store, "sign");
        sign.proof = Some(test_proof("tests/sign.rs", "signs"));
        write_node(&store, &NodeFile::Decision("sign".into()), &sign);
        let accepted = |name: &str| {
            let decision = decision(&store, name);
            let Status::Proposed {
                accepted_text: Some(accepted),
            } = decision.status
            else {
                panic!("{:?}", decision.status);
            };
            (decision.proof, accepted.proof)
        };
        let mut other = revise("sign");
        other.proof = test_of("rotates");
        let remove = Op::RemoveProof(RemoveProof {
            name: "sign".into(),
        });

        apply(&store, vec![Op::Record(held)]).unwrap();
        let revised = apply(&store, vec![Op::Revise(other)]).unwrap();
        let proposed = accepted("sign");
        apply(&store, vec![remove]).unwrap();
        let removed = accepted("sign");

        let signs = Some(test_proof("tests/sign.rs", "signs"));
        assert_eq!(decision(&store, "held").proof, signs);
        assert_eq!(revised.ops[0].status, Some(StatusName::Proposed));
        let rotates = Some(test_proof("tests/sign.rs", "rotates"));
        assert_eq!(proposed, (rotates, signs.clone()));
        assert_eq!(removed, (None, signs));
    }

    /// A merge keeps the survivor's test and absorbs a decision whose
    /// governing test the survivor's governs too; one it would drop is
    /// refused, as a rule is.
    #[test]
    fn a_merge_keeps_the_survivor_s_test_and_refuses_to_drop_the_absorbed_one_s() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let held = |name: &str, symbol: &str| {
            let mut decision = decision(&store, name);
            decision.proof = Some(test_proof("tests/sign.rs", symbol));
            write_node(&store, &NodeFile::Decision(name.into()), &decision);
        };
        let merge = || {
            vec![Op::Merge(Merge {
                survivor: "sign".into(),
                absorbed: "rotate".into(),
                expects: None,
            })]
        };
        held("sign", "signs");
        held("rotate", "rotates");

        let dropped = refused(&store, merge());
        held("rotate", "signs");
        apply(&store, merge()).unwrap();

        assert_eq!(
            (dropped.path(), dropped.rule),
            ("ops[0].absorbed".into(), Rule::DropsProof)
        );
        let survivor = decision(&store, "sign").proof;
        assert_eq!(survivor, Some(test_proof("tests/sign.rs", "signs")));
    }

    /// `billing` asks first too, so the move keeps `audit` asking first.
    #[test]
    fn an_anchor_edge_or_component_change_keeps_the_status_and_the_origin() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        ask_first(&store, &["billing", "project"]);
        let mut op = revise("audit");
        op.depends_on = add(&["sign"]);
        op.component = Some("billing".into());
        op.anchors = ListEdit {
            add: Some(vec![anchor("src/audit.rs", None)]),
            ..ListEdit::keep()
        };

        let applied = apply(&store, vec![Op::Revise(op)]).unwrap();

        assert_eq!(applied.ops[0].status, None);
        let audit = decision(&store, "audit");
        assert_eq!(
            (audit.status, audit.origin),
            (Status::Accepted { via: None }, None)
        );
    }

    /// The second batch, with no origin, clears the first's.
    #[test]
    fn a_text_revision_takes_its_batch_origin() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        for (index, origin) in [Some("a later change"), None].into_iter().enumerate() {
            let mut op = revise("sign");
            op.choice = Some(format!("Sign with key {index}"));

            apply_batch(&store, batch_under(origin, vec![Op::Revise(op)])).unwrap();

            assert_eq!(decision(&store, "sign").origin.as_deref(), origin);
        }
    }

    /// The graph of `graph`, each decision's choice `Choice of <name>`.
    fn distinct(dir: &std::path::Path) -> Store {
        let store = proposed_graph(dir);
        for name in ["sign", "rotate", "audit"] {
            let mut held = decision(&store, name);
            held.choice = format!("Choice of {name}");
            write_node(&store, &NodeFile::Decision(name.into()), &held);
        }
        store
    }

    /// A merge of `absorbed` into `survivor` that expects each choice of
    /// [`distinct`].
    fn merge_expecting(survivor: &str, absorbed: &str) -> Op {
        Op::Merge(Merge {
            survivor: survivor.into(),
            absorbed: absorbed.into(),
            expects: Some(MergeExpects {
                survivor: format!("Choice of {survivor}"),
                absorbed: format!("Choice of {absorbed}"),
            }),
        })
    }

    /// A remove of `name` that expects its choice of [`distinct`].
    fn remove_expecting(name: &str) -> Op {
        Op::Remove(Remove {
            name: name.into(),
            repoint_to: None,
            expects: Some(format!("Choice of {name}")),
        })
    }

    /// A revise of `name` to `choice` that expects its choice of
    /// [`distinct`].
    fn revise_expecting(name: &str, choice: &str) -> Op {
        revise_reading(name, choice, &format!("Choice of {name}"))
    }

    /// A revise of `name` to `choice` that expects `read`.
    fn revise_reading(name: &str, choice: &str, read: &str) -> Op {
        let mut op = revise(name);
        op.choice = Some(choice.into());
        op.expects = Some(read.into());
        Op::Revise(op)
    }

    /// `sign` revised by the change `rotation` after the caller read its
    /// choice: each op that expects the choice read is refused at the
    /// argument that gives it, before the op's other rules, naming `sign`,
    /// its name when the batch began, and that origin.
    #[test]
    fn an_op_expecting_a_choice_another_write_changed_is_refused_naming_its_origin() {
        let tmp = TempDir::new().unwrap();
        let store = distinct(tmp.path());
        let other = revise_expecting("sign", "Sign with Ed25519");
        apply_batch(&store, batch_under(Some("rotation"), vec![other])).unwrap();
        let renamed = revise_reading("signing", "Sign tokens", "Choice of sign");
        let cases = [
            (
                vec![revise_expecting("sign", "Sign tokens")],
                "ops[0].expects",
            ),
            (vec![remove_expecting("sign")], "ops[0].expects"),
            (
                vec![merge_expecting("sign", "audit")],
                "ops[0].expects.survivor",
            ),
            (
                vec![merge_expecting("audit", "sign")],
                "ops[0].expects.absorbed",
            ),
            (
                vec![Op::Rename(rename("sign", "signing")), renamed],
                "ops[1].expects",
            ),
        ];

        for (ops, path) in cases {
            let refusal = refused(&store, ops);

            assert_eq!(
                (refusal.path(), refusal.rule),
                (
                    path.to_owned(),
                    Rule::ChangedSinceRead {
                        name: "sign".into(),
                        origin: Some("rotation".into()),
                    }
                )
            );
        }
    }

    /// Each op's `expects` is the choice its decision holds, a merge's
    /// each its own decision's, so each runs.
    #[test]
    fn an_op_expecting_the_choice_held_applies() {
        let tmp = TempDir::new().unwrap();
        let store = distinct(tmp.path());
        let ops = vec![
            revise_expecting("sign", "Sign with Ed25519"),
            merge_expecting("audit", "rotate"),
            remove_expecting("audit"),
        ];

        apply(&store, ops).unwrap();

        let state = store.load_state().unwrap();
        assert_eq!(state.decisions.keys().collect::<Vec<_>>(), ["sign"]);
        assert_eq!(state.decisions["sign"].choice, "Sign with Ed25519");
    }

    /// `expects` is compared with the choice the batch began with, so the
    /// batch's own revisions refuse none of its later ops, and a rename
    /// earlier in the batch is followed to the decision it was.
    #[test]
    fn an_op_expects_the_choice_its_decision_held_when_the_batch_began() {
        let tmp = TempDir::new().unwrap();
        let store = distinct(tmp.path());
        let ops = vec![
            revise_expecting("sign", "Sign with Ed25519"),
            Op::Rename(rename("sign", "signing")),
            Op::Merge(Merge {
                survivor: "signing".into(),
                absorbed: "rotate".into(),
                expects: Some(MergeExpects {
                    survivor: "Choice of sign".into(),
                    absorbed: "Choice of rotate".into(),
                }),
            }),
            revise_expecting("audit", "Audit every write"),
            remove_expecting("audit"),
        ];

        apply(&store, ops).unwrap();

        let state = store.load_state().unwrap();
        assert_eq!(state.decisions.keys().collect::<Vec<_>>(), ["signing"]);
        assert_eq!(state.decisions["signing"].choice, "Sign with Ed25519");
    }

    /// A decision the batch recorded, under a new name or one another
    /// decision left, and renamed since or not, holds no choice a caller
    /// read.
    #[test]
    fn an_op_expecting_a_choice_of_a_decision_the_batch_recorded_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = distinct(tmp.path());
        let read = |name: &str| revise_reading(name, "Another choice", "Choice of audit");
        let cases = [
            vec![Op::Record(record("new", "auth")), read("new")],
            vec![
                remove_expecting("audit"),
                Op::Record(record("audit", "auth")),
                read("audit"),
            ],
            vec![
                remove_expecting("audit"),
                Op::Record(record("audit", "auth")),
                Op::Rename(rename("audit", "auditing")),
                read("auditing"),
            ],
            vec![
                Op::Rename(rename("audit", "auditing")),
                Op::Record(record("audit", "auth")),
                Op::Rename(rename("audit", "audit-two")),
                read("audit-two"),
            ],
        ];

        for ops in cases {
            let last = ops.len() - 1;
            let name = ops[last].target().to_owned();

            let refusal = refused(&store, ops);

            assert_eq!(
                (refusal.path(), refusal.rule),
                (format!("ops[{last}].expects"), Rule::NotRead { name })
            );
        }
    }

    /// A component of a decision's name, which a hand edit left, removed or
    /// renamed before the decision's revise, leaves the decision one the
    /// batch began with.
    #[test]
    fn a_component_op_on_a_decision_s_name_leaves_its_choice_read() {
        let component_ops = [
            Op::RemoveComponent(RemoveComponent {
                name: "audit".into(),
            }),
            Op::RenameComponent(rename("audit", "auditing")),
        ];
        for op in component_ops {
            let tmp = TempDir::new().unwrap();
            let store = distinct(tmp.path());
            let component = NodeFile::Component("audit".into());
            write_node(&store, &component, &sample_component());

            apply(
                &store,
                vec![op, revise_expecting("audit", "Audit every write")],
            )
            .unwrap();

            assert_eq!(decision(&store, "audit").choice, "Audit every write");
        }
    }

    #[test]
    fn a_rename_moves_the_file_and_rewrites_every_edge_to_it() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());

        let applied = apply(&store, vec![Op::Rename(rename("rotate", "rotate-keys"))]).unwrap();

        assert_eq!(applied.ops[0].to.as_deref(), Some("rotate-keys"));
        assert_eq!(applied.ops[0].rewrote, 1);
        assert_eq!((applied.written, applied.removed), (2, 1));
        assert!(!store.decision_path("rotate").exists());
        let state = store.load_state().unwrap();
        assert_eq!(state.validate(), []);
        assert!(state.decisions["audit"].depends_on.contains("rotate-keys"));
        assert_eq!(
            state.decisions["rotate-keys"].status,
            Status::Accepted { via: None }
        );
    }

    #[test]
    fn a_rename_to_its_own_name_or_a_taken_one_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let cases = [
            (rename("rotate", "rotate"), "no_change", "ops[0]"),
            (rename("rotate", "sign"), "name_taken", "ops[0].to"),
            (rename("rotate", "auth"), "name_taken", "ops[0].to"),
            (rename("gone", "new"), "not_found", "ops[0].name"),
        ];
        for (op, rule, path) in cases {
            let refusal = refused(&store, vec![Op::Rename(op)]);
            assert_eq!(
                (refusal.rule.as_str(), refusal.path().as_str()),
                (rule, path)
            );
        }
    }

    /// The survivor keeps its text and status and takes the absorbed
    /// decision's anchors and edges; edges to the absorbed one point at the
    /// survivor.
    #[test]
    fn a_merge_repoints_edges_and_unions_anchors() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut rotate = decision(&store, "rotate");
        rotate
            .anchors
            .insert(Anchor::new("src/rotate.rs".into(), None).unwrap());
        rotate.status = Status::Proposed {
            accepted_text: None,
        };
        write_node(&store, &NodeFile::Decision("rotate".into()), &rotate);
        let sign = decision(&store, "sign");

        let applied = apply(
            &store,
            vec![Op::Merge(Merge {
                survivor: "sign".into(),
                absorbed: "rotate".into(),
                expects: None,
            })],
        )
        .unwrap();

        assert_eq!(applied.ops[0].absorbed.as_deref(), Some("rotate"));
        assert_eq!(applied.ops[0].rewrote, 1);
        let state = store.load_state().unwrap();
        assert!(!state.decisions.contains_key("rotate"));
        let merged = &state.decisions["sign"];
        assert_eq!(
            (&merged.choice, &merged.status),
            (&sign.choice, &sign.status)
        );
        assert_eq!(merged.anchors, rotate.anchors);
        assert!(
            merged.depends_on.is_empty(),
            "the edge to itself is dropped"
        );
        assert_eq!(
            state.decisions["audit"].depends_on,
            ["sign"].map(String::from).into()
        );
        assert_eq!(state.validate(), []);
    }

    /// The anchors a batch gave a decision are the ones it holds at the
    /// batch's end, under its last name, and lacked when the batch began:
    /// one an op took and a later op put back is not given, nor one the
    /// survivor dropped and a merge brought back; a decision the batch
    /// recorded began with none.
    #[test]
    fn the_anchors_given_are_a_decisions_at_the_end_less_its_at_the_start() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let files = |files: &[&str]| -> BTreeSet<Anchor> {
            let anchors = files.iter().map(|&file| Anchor::new(file.into(), None));
            anchors.map(Result::unwrap).collect()
        };
        for (name, held) in [
            ("sign", ["src/a.rs", "src/b.rs"]),
            ("rotate", ["src/b.rs", "src/c.rs"]),
        ] {
            let mut anchored = decision(&store, name);
            anchored.anchors = files(&held);
            write_node(&store, &NodeFile::Decision(name.into()), &anchored);
        }
        let anchors = |add: &[&str], remove: &[&str]| {
            let inputs = |files: &[&str]| {
                let inputs = files.iter().map(|&file| anchor(file, None));
                Some(inputs.collect()).filter(|inputs: &Vec<_>| !inputs.is_empty())
            };
            let mut revised = revise("sign");
            revised.anchors = ListEdit {
                whole: None,
                add: inputs(add),
                remove: inputs(remove),
            };
            Op::Revise(revised)
        };
        let merge = Merge {
            survivor: "sign".into(),
            absorbed: "rotate".into(),
            expects: None,
        };
        let ops = vec![
            anchors(&[], &["src/a.rs"]),
            anchors(&["src/a.rs", "src/d.rs"], &[]),
            anchors(&[], &["src/b.rs"]),
            Op::Merge(merge),
            Op::Rename(rename("sign", "signing")),
            Op::Record(record("expire", "auth")),
        ];

        let applied = apply(&store, ops).unwrap();

        let expected = BTreeMap::from([
            ("expire".to_owned(), files(&["src/lib.rs"])),
            ("signing".to_owned(), files(&["src/c.rs", "src/d.rs"])),
        ]);
        assert_eq!(applied.given, expected);
    }

    #[test]
    fn a_merge_into_itself_or_one_that_closes_a_cycle_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let merge = |survivor: &str, absorbed: &str| {
            vec![Op::Merge(Merge {
                survivor: survivor.into(),
                absorbed: absorbed.into(),
                expects: None,
            })]
        };
        let refusal = refused(&store, merge("sign", "sign"));
        assert_eq!(
            (refusal.path(), refusal.rule),
            ("ops[0].absorbed".into(), Rule::SameNode)
        );

        // `audit` takes `rotate`'s edge to `sign`, and `sign` would then
        // depend on `audit` through `x`.
        let mut x = record("x", "auth");
        x.depends_on = vec!["audit".into()];
        let mut sign = revise("sign");
        sign.depends_on = add(&["x"]);
        let mut ops = vec![Op::Record(x)];
        ops.extend(merge("audit", "rotate"));
        ops.push(Op::Revise(sign));
        let refusal = refused(&store, ops);
        assert_eq!(refusal.op.as_ref().unwrap().index, 2);
        assert_eq!(
            refusal.rule,
            Rule::Cycle {
                members: ["audit", "sign", "x"].map(String::from).into()
            }
        );
    }

    #[test]
    fn a_remove_with_dependents_is_refused_unless_it_repoints_them() {
        let tmp = TempDir::new().unwrap();
        let store = proposed_graph(tmp.path());
        let remove = |name: &str, repoint_to: Option<&str>| {
            vec![Op::Remove(Remove {
                name: name.into(),
                repoint_to: repoint_to.map(str::to_owned),
                expects: None,
            })]
        };

        let refusal = refused(&store, remove("sign", None));
        assert_eq!(
            refusal.rule,
            Rule::Dependents {
                names: vec!["rotate".into()]
            }
        );
        let refusal = refused(&store, remove("sign", Some("sign")));
        assert_eq!(refusal.path(), "ops[0].repoint_to");

        let applied = apply(&store, remove("rotate", Some("sign"))).unwrap();
        assert_eq!(applied.ops[0].rewrote, 1);
        assert_eq!((applied.written, applied.removed), (1, 1));
        let state = store.load_state().unwrap();
        assert_eq!(
            state.decisions["audit"].depends_on,
            ["sign"].map(String::from).into()
        );
        assert_eq!(state.validate(), []);
    }

    #[test]
    fn a_repoint_that_closes_a_cycle_is_refused_and_an_heir_drops_its_own_edge() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut sign = revise("sign");
        sign.depends_on = add(&["billing-rule"]);
        let ops = vec![
            Op::Record(record("billing-rule", "billing")),
            Op::Revise(sign),
            Op::Remove(Remove {
                name: "billing-rule".into(),
                repoint_to: Some("audit".into()),
                expects: None,
            }),
        ];
        let refusal = refused(&store, ops);
        assert_eq!(
            (refusal.op.as_ref().unwrap().index, refusal.path()),
            (2, "ops[2].repoint_to".into())
        );
        assert_eq!(refusal.rule.as_str(), "depends_on_cycle");

        apply(
            &store,
            vec![Op::Remove(Remove {
                name: "sign".into(),
                repoint_to: Some("rotate".into()),
                expects: None,
            })],
        )
        .unwrap();
        assert!(decision(&store, "rotate").depends_on.is_empty());
    }

    /// `audit`, accepted and asking first, governs `src/audit.rs` and
    /// `src/log.rs`: a revise that drops one, in either form, or moves it
    /// where it would not ask first is refused; one that adds an anchor is
    /// written. A decision that asks no one first narrows as it will.
    #[test]
    fn a_revise_that_narrows_an_accepted_decision_that_asks_first_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let mut audit = decision(&store, "audit");
        audit.anchors = ["src/audit.rs", "src/log.rs"]
            .map(|file| Anchor::new(file.into(), None).unwrap())
            .into();
        write_node(&store, &NodeFile::Decision("audit".into()), &audit);
        let anchors = |edit: ListEdit<AnchorInput>| {
            let mut op = revise("audit");
            op.anchors = edit;
            Op::Revise(op)
        };
        let dropped = Rule::NarrowsArchitecture {
            anchors: vec!["src/log.rs".into()],
        };
        let mut moved = revise("audit");
        moved.component = Some("billing".into());
        let cases = [
            (
                anchors(ListEdit {
                    remove: Some(vec![anchor("src/log.rs", None)]),
                    ..ListEdit::keep()
                }),
                "ops[0].remove_anchors",
                dropped.clone(),
            ),
            (
                anchors(ListEdit {
                    whole: Some(vec![anchor("src/audit.rs", None)]),
                    ..ListEdit::keep()
                }),
                "ops[0].anchors",
                dropped,
            ),
            (
                Op::Revise(moved),
                "ops[0].component",
                Rule::LeavesAskFirst {
                    component: "billing".into(),
                },
            ),
        ];
        for (op, path, rule) in cases {
            let refusal = refused(&store, vec![op]);
            assert_eq!((refusal.path(), refusal.rule), (path.to_owned(), rule));
        }

        let wider = ListEdit {
            add: Some(vec![anchor("src/trail.rs", None)]),
            ..ListEdit::keep()
        };
        apply(&store, vec![anchors(wider)]).unwrap();
        let mut local = revise("sign");
        local.component = Some("billing".into());
        apply(&store, vec![Op::Revise(local)]).unwrap();
    }
}
