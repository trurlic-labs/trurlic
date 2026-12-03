//! The `decision` section of `status`: one decision whole, by name, as
//! the owner reads it from the queue or the map. Its text, a proof
//! included, and, beside a proposed revision, the text the owner accepted,
//! each alternative marked when one text holds it and the other does not;
//! the key of its text, the removal that waits for the owner and whether it
//! governs, a removed decision's file read as one that does;
//! whether it asks first ([`ProjectState::asks_first`]); its edges both
//! ways; each anchor with what the calling tree says of it, git not asked;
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
use crate::lint::anchors::{AnchorFinding, Unasked};
use crate::lint::rules::{self, RuleJudgment};
use crate::sources::{
    self, AnchorDefinition, AnchorReading, DEFINITION_KINDS, Reading, Resolved, TargetKind,
    TestReadings,
};
use crate::store::{
    ASKS_FIRST, Decision, HELD_BY, Label, ProjectState, Proof, ProofKind, Removal, RemovalKind,
    Status, StatusName, Store,
};
use crate::tools::apply::{Nearest, nearest};
use crate::tools::result::ToolError;
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::tool::Outcome;
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::json_len;

use super::part::{Listed, Part};
use super::rules::RulesItem;
use super::section::Section;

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

// The schema states the bound in words.
const _: () = assert!(
    sources::MAX_LISTED_DEFINITIONS == 16,
    "the `definitions` description names 16"
);

impl Output for WholeDecision {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "Its name.", &Str, |d| &d.decision);
        let key = "The key of its text: the owner's answer names it, and is refused once the \
                   text changed.";
        fields.required("key", key, &Str, |d| &d.key);
        let component = "Its component, or `project`.";
        fields.required("component", component, &Str, |d| &d.component);
        let status = Tag {
            all: &StatusName::ALL,
            name: StatusName::as_str,
        };
        fields.required("status", "Its status.", &status, |d| &d.status);
        let revised = "Whether it is a proposed revision of an accepted decision.";
        fields.required("revised", revised, &Bool, |d| &d.revised);
        let origin = "The change that last wrote its text, as `apply` was given it.";
        fields.optional("origin", origin, &Str, |d| d.origin.as_deref());
        let created = "When it was first recorded, RFC 3339 in UTC; a revision keeps it.";
        fields.required("created", created, &Str, |d| &d.created);
        fields.required("asks_first", ASKS_FIRST, &Bool, |d| &d.asks_first);
        let broken = "Whether it is broken: ever accepted, and a name breaks the rule that \
                      governs it, which `trurlic check` fails on; `rules` says where.";
        fields.required("broken", broken, &Bool, |d| &d.broken);
        fields.required("choice", "Its choice.", &Str, |d| &d.choice);
        fields.required("reason", "Its reason.", &Str, |d| &d.reason);
        let alternatives = "Its alternatives, in its file's order.";
        let kind = Items {
            item: Nested::<Alternative>::new(),
        };
        fields.required("alternatives", alternatives, &kind, |d| &d.alternatives);
        declare_proofs(fields);
        declare_edges(fields);
    }
}

/// The fields of a [`WholeDecision`]'s proofs: its own, the one that
/// governs, whether it proposes another, and the text the owner accepted.
fn declare_proofs(fields: &mut Shown<'_, WholeDecision>) {
    let proof = "What holds it beyond its text, as its file states it.";
    let kind = Nested::<StatedProof>::new();
    fields.optional("proof", proof, &kind, |d| d.proof.as_ref());
    let held_by = Tag {
        all: &ProofKind::ALL,
        name: ProofKind::as_str,
    };
    fields.optional("held_by", HELD_BY, &held_by, |d| d.held_by.as_ref());
    let governing = "The proof that governs it, whose form `held_by` names: `proof`, or on a \
                     revision of an accepted decision the accepted text's, which governs until \
                     the owner answers. Absent when nothing but its text holds it.";
    fields.optional("governing_proof", governing, &kind, |d| {
        d.governing_proof.as_ref()
    });
    let proposes = "Whether it is a revision whose own `proof`, another one or none, is not \
                    the one that governs: `rules.revised` says what a rule it proposes finds, \
                    `tests.revised` what a test it proposes names.";
    fields.required("proposes_other_proof", proposes, &Bool, |d| {
        &d.proposes_other_proof
    });
    let accepted = "With `revised`: the text the owner accepted.";
    let kind = Nested::<AcceptedText>::new();
    fields.optional("accepted_text", accepted, &kind, |d| {
        d.accepted_text.as_ref()
    });
    let removal = "The removal or merge of it that waits for the owner, who confirms it or \
                   keeps the decision.";
    let kind = Nested::<Removal>::new();
    fields.optional("removal", removal, &kind, |d| d.removal.as_ref());
    let governs = "Whether it governs: false once a removal of it stopped it when it was \
                   made (`removal.stopped`), its effects run; its file stays until the owner \
                   answers.";
    fields.required("governs", governs, &Bool, |d| &d.governs);
}

/// The fields of a [`WholeDecision`] that reach past its text: its edges,
/// its anchors and its likely duplicates.
fn declare_edges(fields: &mut Shown<'_, WholeDecision>) {
    let depends_on = "The decisions it depends on, by name.";
    fields.required("depends_on", depends_on, &Texts, |d| &d.depends_on);
    let dependents = "The decisions whose `depends_on` names it, by name, as many as the room \
                      the rest of the result leaves holds.";
    let kind = Nested::<Part<String>>::new();
    fields.required("dependents", dependents, &kind, |d| &d.dependents);
    let anchors = "Each anchor, in its file's order, with what this tree says of it; what git \
                   tells (stale or pending, a repair, weak) is `trurlic check --json`'s.";
    let kind = Items {
        item: Nested::<AnchorReading>::new(),
    };
    fields.required("anchors", anchors, &kind, |d| &d.anchors);
    let not_resolving = "Of its anchors, those that do not resolve in this tree: missing on a \
                      decision ever accepted, malformed or ambiguous, counted as a `map` list \
                      counts them.";
    fields.required("anchors_not_resolving", not_resolving, &Count, |d| {
        &d.anchors_not_resolving
    });
    let entries = "The entries of the rule that governs it, where it was ever accepted, that \
                   name no node of this tree, counted as a `map` list counts them.";
    fields.required("entries_not_resolving", entries, &Count, |d| {
        &d.entries_not_resolving
    });
    let rules = "Present when it holds a rule, governing or proposed: what each finds in this \
                 tree, as `section: \"rules\"` lists it, the rule a revision proposes apart \
                 from the one the owner accepted, and the fix prompt when it is broken.";
    let kind = Nested::<RulesItem>::new();
    fields.optional("rules", rules, &kind, |d| d.rules.as_ref());
    let tests = "Present when a proof of it names a test, governing or proposed: each read \
                 here as an anchor is and held to being a test, the test a revision proposes \
                 apart from the one the owner accepted.";
    let kind = Nested::<TestReadings>::new();
    fields.optional("tests", tests, &kind, |d| d.tests.as_ref());
    let duplicates = "Its likely duplicates, the ones `apply` lists, best first, at most three: \
                      its own nearest, whichever decisions name it among theirs.";
    let kind = Items {
        item: Nested::<Nearest>::new(),
    };
    fields.required("duplicates", duplicates, &kind, |d| &d.duplicates);
}

impl Output for Alternative {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("text", "The alternative.", &Str, |a| &a.text);
        let added = "Whether the accepted text lacks it: false on a decision with no accepted \
                     text. Texts are compared whole, each as often as it is written.";
        fields.required("added", added, &Bool, |a| &a.added);
    }
}

impl Output for AcceptedText {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("choice", "The accepted choice.", &Str, |a| &a.choice);
        fields.required("reason", "The accepted reason.", &Str, |a| &a.reason);
        let alternatives = "The accepted alternatives, in their order.";
        let kind = Items {
            item: Nested::<AcceptedAlternative>::new(),
        };
        fields.required("alternatives", alternatives, &kind, |a| &a.alternatives);
        let proof = "The accepted proof, which governs until the owner answers.";
        let kind = Nested::<StatedProof>::new();
        fields.optional("proof", proof, &kind, |a| a.proof.as_ref());
    }
}

/// A removal or merge as its decision's `[removal]` states it.
impl Output for Removal {
    fn declare(fields: &mut Shown<'_, Self>) {
        let origin = "The change that proposed it, as `apply` was given it.";
        fields.optional("origin", origin, &Str, |r| r.origin.as_deref());
        let stopped = "Whether it stopped the decision governing when it was made and ran its \
                       effects then, as for one that asked no one first; else the decision \
                       governs until the owner answers and the confirmation runs them.";
        fields.required("stopped", stopped, &Bool, |r| &r.stopped);
        let into = "On a merge: the decision it merges into.";
        fields.optional("merge_into", into, &Str, |r| match &r.kind {
            RemovalKind::Merge { into } => Some(into.as_str()),
            RemovalKind::Remove { .. } => None,
        });
        let heir = "On a remove: the decision the edges that named it point to, when one does.";
        fields.optional("repoint_to", heir, &Str, |r| match &r.kind {
            RemovalKind::Remove { repoint_to } => repoint_to.as_deref(),
            RemovalKind::Merge { .. } => None,
        });
    }
}

impl Output for StatedProof {
    fn declare(fields: &mut Shown<'_, Self>) {
        let rule = "A rule over the code tree's edges.";
        let kind = Nested::<RuleLists>::new();
        fields.optional("rule", rule, &kind, |proof| match proof {
            Self::Rule(rule) => Some(rule),
            Self::Test(_) => None,
        });
        let test = "A test of the project, named as an anchor names a definition. Trurlic \
                    never runs it.";
        let kind = Nested::<TestName>::new();
        fields.optional("test", test, &kind, |proof| match proof {
            Self::Test(test) => Some(test),
            Self::Rule(_) => None,
        });
        fields.one_of(&["rule", "test"]);
    }
}

impl Output for TestName {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("file", "The test's file.", &Str, |test| &test.file);
        let symbol = "The test's symbol, as an anchor's.";
        fields.required("symbol", symbol, &Str, |test| &test.symbol);
    }
}

impl Output for TestReadings {
    fn declare(fields: &mut Shown<'_, Self>) {
        let governing = "The test the proof that governs it names, as `anchors` reads an \
                         anchor, a finding `not_test` when it names no test.";
        let kind = Nested::<AnchorReading>::new();
        fields.optional("governing", governing, &kind, |t| t.governing.as_ref());
        let revised = "The test a revision proposes in its stead, read as a decision never \
                       accepted's: `planned` while it is not written.";
        fields.optional("revised", revised, &kind, |t| t.revised.as_ref());
    }
}

impl Output for RuleLists {
    fn declare(fields: &mut Shown<'_, Self>) {
        let nodes = "The nodes judged, sorted, or in the stated order when `ordered`.";
        fields.required("nodes", nodes, &Texts, |rule| &rule.nodes);
        let names_only = "The nodes they may name besides themselves, sorted.";
        fields.required("names_only", names_only, &Texts, |rule| &rule.names_only);
        let ordered = "Whether each node may also name the nodes before it.";
        fields.required("ordered", ordered, &Bool, |rule| &rule.ordered);
    }
}

impl Output for AcceptedAlternative {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("text", "The accepted alternative.", &Str, |a| &a.text);
        let removed = "Whether the revision lacks it. Texts are compared whole, each as often \
                       as it is written.";
        fields.required("removed", removed, &Bool, |a| &a.removed);
    }
}

impl Output for AnchorReading {
    fn declare(fields: &mut Shown<'_, Self>) {
        let anchor = "The anchor, `file` or `file::symbol`.";
        fields.required("anchor", anchor, &Str, |a| &a.anchor);
        let resolved = "When it resolves here: what it names.";
        let kind = Nested::<Resolved>::new();
        fields.optional("resolved", resolved, &kind, |a| match &a.reading {
            Reading::Resolved(resolved) => Some(resolved),
            Reading::Finding(_) => None,
        });
        let finding = "When it does not resolve here: why.";
        let kind = Nested::<AnchorFinding<Unasked>>::new();
        fields.optional("finding", finding, &kind, |a| match &a.reading {
            Reading::Finding(finding) => Some(finding),
            Reading::Resolved(_) => None,
        });
        fields.one_of(&["resolved", "finding"]);
    }
}

impl Output for Resolved {
    fn declare(fields: &mut Shown<'_, Self>) {
        let target = Tag {
            all: &TargetKind::ALL,
            name: TargetKind::as_str,
        };
        let about = "The `file` or the `directory` it names whole, or the `definitions` of the \
                     one path its symbol names.";
        fields.required("target", about, &target, |r| &r.target);
        let file = "The address of the file it names or names definitions in, as \
                    `map --frame` and the text route take it; absent for a directory, and for \
                    a file under a hidden name or a directory the walk passes over, whose \
                    text is not given.";
        fields.optional("file", file, &Str, |r| r.file.as_deref());
        let definitions = "With `target: \"definitions\"`: the first 16, in file order.";
        let kind = Items {
            item: Nested::<AnchorDefinition>::new(),
        };
        fields.optional("definitions", definitions, &kind, |r| {
            (r.target == TargetKind::Definitions).then_some(&r.definitions)
        });
        let omitted = "The definitions left out of `definitions`; `trurlic map --frame` of its \
                       file lists every one.";
        fields.optional("definitions_omitted", omitted, &Count, |r| {
            (r.omitted > 0).then_some(&r.omitted)
        });
        let files = "For a symbol that is one plain name resolved through a suffix: the walked \
                     files of its file's kind that define that name, its own among them.";
        fields.optional("files_defining_name", files, &Count, |r| {
            r.files_defining_name.as_ref()
        });
    }
}

impl Output for AnchorDefinition {
    fn declare(fields: &mut Shown<'_, Self>) {
        let kind = Tag {
            all: DEFINITION_KINDS.as_slice(),
            name: std::convert::identity,
        };
        fields.required("kind", "What it is.", &kind, |d| &d.kind);
        let test = "Whether it is test code, by its own mark or its file's.";
        fields.required("test", test, &Bool, |d| &d.test);
        let first = "The first line of its span, its attributes and doc comments included.";
        fields.required("first_line", first, &Count, |d| &d.first_line);
        fields.required("last_line", "The last line of its span.", &Count, |d| {
            &d.last_line
        });
    }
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
