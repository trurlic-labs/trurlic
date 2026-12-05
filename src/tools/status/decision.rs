//! The `decision` section of `status`: one decision whole, by name, as
//! the owner reads it from the queue or the map. Its text, a proof
//! included, and, beside a proposed revision, the text the owner accepted,
//! each alternative marked when one text holds it and the other does not;
//! the key of its text, the removal that waits for the owner and whether it
//! governs, a removed decision's file read as one that does;
//! whether it asks first ([`ProjectState::asks_first`]); its edges both
//! ways; each anchor with what the calling tree says of it, no other
//! worktree or history read;
//! what its rules find there, as the `rules` section lists it, with
//! whether it is broken; the tests its proofs name, each read as an anchor
//! and held to being a test; and its likely duplicates, the ones `apply`
//! lists, through the same lookup.
//!
//! Its dependents, which no file bounds, are fitted to the room the rest
//! of the result leaves, and a twelfth of the result at the least, and
//! say where the rest are. Past the budget the result is cut as any tool
//! result is, `truncated` naming each cut: the decision's file holds every
//! text and list a cut can leave out.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::lint::rules::{self, RuleJudgment};
use crate::sources::{self, AnchorReading, TestReadings};
use crate::store::{
    Decision, Label, ProjectState, Proof, ProofKind, Removal, Status, StatusName, Store,
};
use crate::tools::apply::{Nearest, nearest};
use crate::tools::result::ToolError;
use crate::tools::spec::to_value;
use crate::tools::spec::tool::Outcome;
use crate::tools::truncate::json_len;

use super::rules::RulesItem;
use super::section::Section;
use crate::tools::part::{Listed, Part};

/// The least room the dependents keep, whatever the rest of the result
/// takes: a twelfth of it, so a decision whose texts the cut shortens
/// still lists dependents, and the cut, which shortens each of the
/// decision's six longer texts and lists to the same length, leaves them
/// whole.
const MIN_DEPENDENTS_BYTES: usize = MAX_TOOL_RESULT_BYTES / 12;

/// One decision whole.
pub(crate) struct WholeDecision {
    pub(crate) decision: String,
    /// The key of its text, which the owner's answer names.
    pub(crate) key: String,
    pub(crate) component: String,
    pub(crate) status: StatusName,
    pub(crate) revised: bool,
    pub(crate) origin: Option<String>,
    pub(crate) created: String,
    pub(crate) asks_first: bool,
    /// [`RuleJudgment::breaks`] of the rule that governs it.
    pub(crate) broken: bool,
    pub(crate) choice: String,
    pub(crate) reason: String,
    pub(crate) alternatives: Vec<Alternative>,
    pub(crate) proof: Option<StatedProof>,
    /// The form of the proof that governs it, as its [`Label`] gives it.
    pub(crate) held_by: Option<ProofKind>,
    /// The proof that governs it ([`Decision::proofs`]): `proof`, or on a
    /// revision the accepted text's.
    pub(crate) governing_proof: Option<StatedProof>,
    /// Whether it is a revision whose own proof is not the one that
    /// governs: another rule, or none.
    pub(crate) proposes_other_proof: bool,
    /// Beside a proposed revision of an accepted decision alone.
    pub(crate) accepted_text: Option<AcceptedText>,
    /// The removal or merge that waits for the owner.
    pub(crate) removal: Option<Removal>,
    /// Whether it governs: false once a removal stopped it.
    pub(crate) governs: bool,
    pub(crate) depends_on: Vec<String>,
    /// The decisions whose `depends_on` names it, by name.
    pub(crate) dependents: Part<String>,
    pub(crate) anchors: Vec<AnchorReading>,
    /// Of `anchors`, those that do not resolve in this tree.
    pub(crate) anchors_not_resolving: usize,
    /// The entries of the rule that binds it that name no node of this
    /// tree.
    pub(crate) entries_not_resolving: usize,
    /// What its rules find, where it holds one.
    pub(crate) rules: Option<RulesItem>,
    /// The tests its proofs name, read here, where one does.
    pub(crate) tests: Option<TestReadings>,
    pub(crate) duplicates: Vec<Nearest>,
}

/// An alternative of the decision, and whether the accepted text lacks it.
pub(crate) struct Alternative {
    pub(crate) text: String,
    pub(crate) added: bool,
}

/// The text the owner accepted.
pub(crate) struct AcceptedText {
    pub(crate) choice: String,
    pub(crate) reason: String,
    pub(crate) alternatives: Vec<AcceptedAlternative>,
    pub(crate) proof: Option<StatedProof>,
}

/// A proof as the decision's file states it.
pub(crate) enum StatedProof {
    Rule(RuleLists),
    Test(TestName),
}

/// A test as a proof names it.
pub(crate) struct TestName {
    pub(crate) file: String,
    pub(crate) symbol: String,
}

/// The lists of a rule, in the order its file writes them.
pub(crate) struct RuleLists {
    pub(crate) nodes: Vec<String>,
    pub(crate) names_only: Vec<String>,
    pub(crate) ordered: bool,
}

impl StatedProof {
    fn of(proof: &Proof) -> Self {
        match proof {
            Proof::Rule(rule) => Self::Rule(RuleLists {
                nodes: rule.nodes().map(str::to_owned).collect(),
                names_only: rule.names_only().map(str::to_owned).collect(),
                ordered: rule.is_ordered(),
            }),
            Proof::Test(test) => Self::Test(TestName {
                file: test.file().to_owned(),
                symbol: test.symbol().to_owned(),
            }),
        }
    }
}

/// An accepted alternative, and whether the revision dropped it.
pub(crate) struct AcceptedAlternative {
    pub(crate) text: String,
    pub(crate) removed: bool,
}

/// The decision of `state` named `name` whole, its anchors read in the
/// tree at `store`'s code root, every dependent listed. Refused when no
/// decision has the name.
pub(super) fn whole(store: &Store, state: &ProjectState, name: &str) -> Outcome<WholeDecision> {
    let (name, decision) = named(state, "name", name)?;
    let duplicates = nearest(state, &[name])
        .into_iter()
        .next()
        .unwrap_or_default();
    let (alternatives, accepted_text) = texts(decision);
    let readings = sources::anchor_readings(store, name, decision);
    let (broken, entries_not_resolving, rules) = ruled(store, (name, decision));
    let proofs = decision.proofs();
    let label = Label::of(decision, state.asks_first(decision));
    // clone: the report outlives the state it reads.
    Ok(WholeDecision {
        decision: name.clone(),
        key: state.text_key(name, decision).to_string(),
        component: decision.component.clone(),
        status: decision.status.kind(),
        revised: decision.status.is_revision(),
        origin: decision.origin.clone(),
        created: decision.created.to_string(),
        asks_first: label.asks_first,
        broken,
        choice: decision.choice.clone(),
        reason: decision.reason.clone(),
        alternatives,
        proof: decision.proof.as_ref().map(StatedProof::of),
        held_by: label.held_by,
        governing_proof: proofs.governing.map(StatedProof::of),
        proposes_other_proof: decision.status.is_revision()
            && proofs.governing != decision.proof.as_ref(),
        accepted_text,
        removal: decision.removal.clone(),
        governs: ProjectState::governs(decision),
        depends_on: decision.depends_on.iter().cloned().collect(),
        dependents: dependents(state, name),
        anchors: readings.anchors,
        anchors_not_resolving: readings.not_resolving,
        entries_not_resolving,
        rules,
        tests: readings.tests,
        duplicates,
    })
}

/// What the rules of `decision`, named `name`, find in the tree at
/// `store`'s code root: whether it is broken, how many entries of the
/// rule that binds it name no node, and its item, where it holds a rule.
fn ruled(
    store: &Store,
    (name, decision): (&String, &Decision),
) -> (bool, usize, Option<RulesItem>) {
    let judged = sources::tree_rules(store, [(name, decision)])
        .into_iter()
        .next();
    let governing = judged.as_ref().and_then(|rules| rules.governing.as_ref());
    let broken = governing.is_some_and(RuleJudgment::breaks);
    let entries_not_resolving = governing
        .filter(|_| rules::binds(decision))
        .map_or(0, RuleJudgment::unknown_entries);
    let item = judged.map(|rules| RulesItem::of(rules, decision));
    (broken, entries_not_resolving, item)
}

/// The decision file of `state` named `name`, governing or removed, by its
/// name as the graph holds it; refused, naming `argument`, the argument
/// that gave it, when no decision has the name.
pub(in crate::tools) fn named<'s>(
    state: &'s ProjectState,
    argument: &str,
    name: &str,
) -> Outcome<(&'s String, &'s Decision)> {
    let held = state.decisions.get_key_value(name);
    held.or_else(|| state.removed.get_key_value(name))
        .ok_or_else(|| {
            let message = format!(
                "no decision is named `{name}`: a name is a file stem of .trurlic/decisions/, as \
             the queue and the map list it"
            );
            ToolError::invalid(argument, message)
        })
}

/// Every decision whose `depends_on` names `name`, by name.
fn dependents(state: &ProjectState, name: &str) -> Part<String> {
    let mut dependents = state.dependents();
    let items: Vec<String> = dependents
        .remove(name)
        .unwrap_or_default()
        .into_iter()
        .map(str::to_owned)
        .collect();
    Part {
        total: items.len(),
        items,
        omitted: 0,
        more: None,
    }
}

/// The alternatives of `decision`, each marked when the accepted text
/// lacks it, and, beside a proposed revision, the text the owner accepted,
/// each of its alternatives marked when the revision lacks it.
fn texts(decision: &Decision) -> (Vec<Alternative>, Option<AcceptedText>) {
    let accepted = match &decision.status {
        Status::Proposed { accepted_text } => accepted_text.as_ref(),
        Status::Accepted { .. } => None,
    };
    let alternatives = match accepted {
        Some(accepted) => unmatched(&decision.alternatives, &accepted.alternatives)
            .map(|(text, added)| Alternative { text, added })
            .collect(),
        None => decision
            .alternatives
            .iter()
            .map(|text| Alternative {
                // clone: the report outlives the state it reads.
                text: text.clone(),
                added: false,
            })
            .collect(),
    };
    // clone: the report outlives the state it reads.
    let accepted = accepted.map(|accepted| AcceptedText {
        choice: accepted.choice.clone(),
        reason: accepted.reason.clone(),
        alternatives: unmatched(&accepted.alternatives, &decision.alternatives)
            .map(|(text, removed)| AcceptedAlternative { text, removed })
            .collect(),
        proof: accepted.proof.as_ref().map(StatedProof::of),
    });
    (alternatives, accepted)
}

/// Each of `texts` with whether `other` lacks it, compared as multisets:
/// a text `texts` holds twice and `other` once is lacking once, the later.
fn unmatched<'t>(
    texts: &'t [String],
    other: &'t [String],
) -> impl Iterator<Item = (String, bool)> + 't {
    let mut held: BTreeMap<&str, usize> = BTreeMap::new();
    for text in other {
        *held.entry(text.as_str()).or_default() += 1;
    }
    texts.iter().map(move |text| {
        let left = held.get_mut(text.as_str()).filter(|left| **left > 0);
        let lacking = left.is_none();
        if let Some(left) = left {
            *left -= 1;
        }
        // clone: the report outlives the state it reads.
        (text.clone(), lacking)
    })
}

impl WholeDecision {
    /// Keep the dependents that fit the room the rest of a result of
    /// `fixed` bytes beside this decision leaves, [`MIN_DEPENDENTS_BYTES`]
    /// at the least, and say where the rest are.
    pub(super) fn fit_dependents(&mut self, fixed: usize) {
        let Part { total, items, .. } = std::mem::replace(&mut self.dependents, empty());
        let rest = fixed.saturating_add(json_len(&to_value(self)));
        let room = MAX_TOOL_RESULT_BYTES
            .saturating_sub(rest)
            .saturating_sub(dependents_note())
            .max(MIN_DEPENDENTS_BYTES);
        let mut used = 0;
        let keep = items.iter().position(|name| {
            used += json_len(&Value::from(name.as_str())) + 1;
            used > room
        });
        self.dependents = Listed { total, items }.cut(keep, Section::Decision.more());
    }
}

/// No dependent, none counted.
const fn empty() -> Part<String> {
    Part {
        total: 0,
        items: Vec::new(),
        omitted: 0,
        more: None,
    }
}

/// The most bytes the note of a cut of the dependents takes:
/// `,"omitted":N,"more":"..."`, N at most 20 digits.
fn dependents_note() -> usize {
    41 + Section::Decision.more().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|&text| text.to_owned()).collect()
    }

    #[test]
    fn one_of_two_equal_alternatives_dropped_is_one_removed() {
        let accepted = texts(&["Same", "Same", "Kept"]);
        let proposed = texts(&["Kept", "Same", "New"]);

        let removed: Vec<bool> = unmatched(&accepted, &proposed)
            .map(|(_, lacks)| lacks)
            .collect();
        let added: Vec<bool> = unmatched(&proposed, &accepted)
            .map(|(_, lacks)| lacks)
            .collect();

        assert_eq!(removed, [false, true, false]);
        assert_eq!(added, [false, false, true]);
    }
}
