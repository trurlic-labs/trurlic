//! The counts of the `status` report: the graph's nodes, edges and issues,
//! what holds its decisions, the changes of accepted decisions that wait
//! for the owner, the findings of each section that counts
//! them, and what `[quality]` adds to the built-in write rules. Each is
//! read from the graph alone.

use crate::store::{
    Level, PROJECT_COMPONENT, ProjectState, Proof, Quality, RemovalKind, Status, Waiting, Waits,
};
use crate::tools::spec::output::{Count, Nested};
use crate::tools::spec::{Output, Shown};

use super::anchors::AnchorCounts;
use super::lint::LintCounts;
use super::queue::QueueCounts;
use super::rules::RuleCounts;

pub(crate) struct Counts {
    pub(crate) components: usize,
    pub(crate) decisions: usize,
    pub(crate) project_wide: usize,
    pub(crate) proposed: usize,
    /// What waits for the owner's answer: every item of the queue.
    pub(crate) waiting: usize,
    /// Decisions whose governing proof is a rule.
    pub(crate) by_rule: usize,
    /// Decisions whose governing proof names a test.
    pub(crate) by_test: usize,
    /// Of the decisions, those no proof holds.
    pub(crate) on_trust: usize,
    pub(crate) edges: usize,
    /// What waits for the owner of the accepted decisions.
    pub(crate) accepted_changes: AcceptedChanges,
    issues: usize,
    pub(crate) non_canonical: usize,
    pub(crate) lint: Option<LintCounts>,
    /// The anchor findings by kind, when the report has the section.
    pub(crate) anchors: Option<AnchorCounts>,
    /// The queue's totals, when the report has the section.
    pub(crate) queue: Option<QueueCounts>,
    /// The decisions that hold a rule by result, when the report has the
    /// section.
    pub(crate) rules: Option<RuleCounts>,
}

/// The decisions the owner accepted that a change waits on the owner's
/// answer for, by the change: a revision, a removal, a merge.
#[derive(Default)]
pub(crate) struct AcceptedChanges {
    pub(crate) revised: usize,
    pub(crate) removed: usize,
    pub(crate) merged: usize,
}

impl AcceptedChanges {
    /// The changes of accepted decisions among what `waiting` waits for.
    fn of(waiting: &[Waiting<'_>]) -> Self {
        let mut changes = Self::default();
        for waiting in waiting {
            match waiting.waits {
                Waits::Removal(removal) => match removal.kind {
                    RemovalKind::Remove { .. } => changes.removed += 1,
                    RemovalKind::Merge { .. } => changes.merged += 1,
                },
                Waits::Revision(_) => changes.revised += 1,
                Waits::Proposal => {}
            }
        }
        changes
    }
}

/// What `[quality]` adds to the built-in rules, counted.
pub(crate) struct QualityCounts {
    /// The limits set, `require_origin` among them.
    pub(crate) limits: usize,
    pub(crate) refusing: usize,
    pub(crate) warning: usize,
}

pub(super) fn counts(state: &ProjectState, origin: Option<&str>, issues: usize) -> Counts {
    let decisions: Vec<_> = state
        .decisions
        .values()
        .filter(|decision| origin.is_none_or(|origin| decision.origin.as_deref() == Some(origin)))
        .collect();
    let (mut by_rule, mut by_test, mut on_trust) = (0, 0, 0);
    for decision in &decisions {
        match decision.proofs().governing {
            Some(Proof::Rule(_)) => by_rule += 1,
            Some(Proof::Test(_)) => by_test += 1,
            None => on_trust += 1,
        }
    }
    let waiting = waiting(state, origin);
    Counts {
        components: state.components.len(),
        decisions: decisions.len(),
        project_wide: decisions
            .iter()
            .filter(|decision| decision.component == PROJECT_COMPONENT)
            .count(),
        proposed: decisions
            .iter()
            .filter(|decision| matches!(decision.status, Status::Proposed { .. }))
            .count(),
        waiting: waiting.len(),
        by_rule,
        by_test,
        on_trust,
        edges: state.decisions.values().map(|d| d.depends_on.len()).sum(),
        accepted_changes: AcceptedChanges::of(&waiting),
        issues,
        non_canonical: state.non_canonical.len(),
        lint: None,
        anchors: None,
        queue: None,
        rules: None,
    }
}

/// What waits for the owner in `state` under `origin`, or all of it.
fn waiting<'s>(state: &'s ProjectState, origin: Option<&str>) -> Vec<Waiting<'s>> {
    state
        .decision_files()
        .filter_map(|(_, decision)| state.waiting(decision))
        .filter(|waiting| origin.is_none_or(|origin| waiting.origin == Some(origin)))
        .collect()
}

pub(super) fn quality_counts(quality: &Quality) -> QualityCounts {
    let limits = [
        quality.reason_words.min,
        quality.reason_words.max,
        quality.alternatives_max,
        quality.alternative_words_max,
        quality.anchors_max,
    ]
    .iter()
    .filter(|limit| limit.is_some())
    .count()
        + usize::from(quality.require_origin);
    let at = |level| {
        quality
            .patterns
            .iter()
            .filter(|pattern| pattern.level == level)
            .count()
    };
    QualityCounts {
        limits,
        refusing: at(Level::Refuse),
        warning: at(Level::Warn) + usize::from(quality.expect_proof),
    }
}

impl Output for Counts {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("components", "Components.", &Count, |counts| {
            &counts.components
        });
        declare_decisions(fields);
        fields.required("edges", "`depends_on` edges.", &Count, |counts| {
            &counts.edges
        });
        let changes = "The accepted decisions a change waits on the owner's answer for, under \
                       `origin`, the change's, when given: revised, removed, merged.";
        let kind = Nested::<AcceptedChanges>::new();
        fields.required("accepted_changes", changes, &kind, |counts| {
            &counts.accepted_changes
        });
        fields.required("issues", "Validation issues.", &Count, |counts| {
            &counts.issues
        });
        fields.required(
            "non_canonical",
            "Files `trurlic fmt` would rewrite.",
            &Count,
            |counts| &counts.non_canonical,
        );
        declare_sections(fields);
    }
}

/// The counts of [`Counts`] over the decisions: how many, what of them
/// waits for the owner and what holds them.
fn declare_decisions(fields: &mut Shown<'_, Counts>) {
    fields.required(
        "decisions",
        "Decisions, under `origin` when given.",
        &Count,
        |counts| &counts.decisions,
    );
    fields.required(
        "project_wide",
        "Of them, the project-wide.",
        &Count,
        |counts| &counts.project_wide,
    );
    fields.required("proposed", "Of them, the proposed.", &Count, |counts| {
        &counts.proposed
    });
    let waiting = "What waits for the owner's answer, every item of the queue: each \
                   proposed decision and each accepted one whose removal or merge waits, \
                   under `origin`, the change that put it there, when given.";
    fields.required("waiting", waiting, &Count, |counts| &counts.waiting);
    let by_rule = "Decisions with a rule as their governing proof, even if broken. A revision \
                   counts by its accepted proof.";
    fields.required("by_rule", by_rule, &Count, |counts| &counts.by_rule);
    let by_test = "Decisions whose governing proof names a test, even if unverified. Trurlic \
                   never runs the test.";
    fields.required("by_test", by_test, &Count, |counts| &counts.by_test);
    let on_trust = "Of them, those no proof holds.";
    fields.required("on_trust", on_trust, &Count, |counts| &counts.on_trust);
}

/// The counts of [`Counts`] that a section asked for brings.
fn declare_sections(fields: &mut Shown<'_, Counts>) {
    let lint = "The `lint` findings of each kind, when the section is asked for.";
    let kind = Nested::<LintCounts>::new();
    fields.optional("lint", lint, &kind, |counts| counts.lint.as_ref());
    let anchors = "The anchor findings by kind, under `origin` when given, when the report \
                   has the `anchors` section.";
    let kind = Nested::<AnchorCounts>::new();
    fields.optional("anchors", anchors, &kind, |counts| counts.anchors.as_ref());
    let queue = "The queue's totals under `origin` when given, when the report has the \
                 `queue` section.";
    let kind = Nested::<QueueCounts>::new();
    fields.optional("queue", queue, &kind, |counts| counts.queue.as_ref());
    let rules = "The decisions that hold a rule by the result of the rule that governs each, \
                 under `origin` when given, when the report has the `rules` section.";
    let kind = Nested::<RuleCounts>::new();
    fields.optional("rules", rules, &kind, |counts| counts.rules.as_ref());
}

impl Output for AcceptedChanges {
    fn declare(fields: &mut Shown<'_, Self>) {
        let revised = "Revised: the proposed text waits beside the accepted one.";
        fields.required("revised", revised, &Count, |c| &c.revised);
        let removed = "Removed: the removal waits; one that stopped its decision when it was \
                       made no longer governs, and is not among `decisions`.";
        fields.required("removed", removed, &Count, |c| &c.removed);
        let merged = "Merged into another, waiting as a removal is.";
        fields.required("merged", merged, &Count, |c| &c.merged);
    }
}

impl Output for QualityCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        let limits = "Limits set: `reason_words` bounds, the maxima, `require_origin`.";
        fields.required("limits", limits, &Count, |counts| &counts.limits);
        let refusing = "Patterns that refuse a write.";
        fields.required("refusing", refusing, &Count, |counts| &counts.refusing);
        let warning = "Patterns that warn in the result, and `expect_proof` when set.";
        fields.required("warning", warning, &Count, |counts| &counts.warning);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The limits set, `require_origin` among them, and the patterns by
    /// level, `expect_proof` among those that warn.
    #[test]
    fn the_quality_counts_follow_the_table() {
        use crate::store::{DecisionField, Pattern};

        let pattern = |level| Pattern {
            pattern: "x".into(),
            fields: [DecisionField::Choice].into(),
            level,
            message: "M".into(),
        };
        let mut quality = Quality::default();
        let none = quality_counts(&quality);
        assert_eq!((none.limits, none.refusing, none.warning), (0, 0, 0));
        quality.reason_words.max = Some(9);
        quality.anchors_max = Some(8);
        quality.require_origin = true;
        quality.patterns = vec![
            pattern(Level::Warn),
            pattern(Level::Refuse),
            pattern(Level::Warn),
        ];
        let some = quality_counts(&quality);
        quality.expect_proof = true;
        let expecting = quality_counts(&quality);
        assert_eq!((some.limits, some.refusing, some.warning), (3, 1, 2));
        assert_eq!(expecting.warning, 3);
    }

    /// A decision is counted by the proof that governs it: a revision
    /// that only proposes a rule stays on trust until the owner accepts
    /// it, one whose accepted rule it would remove stays held, and one
    /// accepted with a test is counted by that test whatever it proposes.
    #[test]
    fn a_revision_is_counted_by_the_proof_it_was_accepted_with() {
        use crate::store::AcceptedText;
        use crate::store::testing::{empty_state, rule, sample_decision, test_proof};

        let revision = |accepted: Option<Proof>, own: Option<Proof>| {
            let mut decision = sample_decision("project");
            decision.proof = own;
            decision.status = Status::Proposed {
                accepted_text: Some(AcceptedText {
                    choice: decision.choice.clone(),
                    reason: decision.reason.clone(),
                    alternatives: decision.alternatives.clone(),
                    via: None,
                    proof: accepted,
                }),
            };
            decision
        };
        let mut state = empty_state();
        let adds = revision(None, Some(rule(&["src"], &[])));
        let removes = revision(Some(rule(&["src"], &[])), None);
        let tested = test_proof("tests/a.rs", "holds");
        let swaps = revision(Some(tested.clone()), Some(rule(&["src"], &[])));
        let keeps = revision(Some(tested.clone()), Some(tested));
        state.decisions.insert("adds".into(), adds);
        state.decisions.insert("removes".into(), removes);
        state.decisions.insert("swaps".into(), swaps);
        state.decisions.insert("keeps".into(), keeps);

        let counts = counts(&state, None, 0);

        let held = (counts.by_rule, counts.by_test, counts.on_trust);
        assert_eq!(held, (1, 2, 1));
    }

    /// The accepted decisions an answer waits for are counted by what
    /// waits: a revision, a remove or a merge, a removal of a revision
    /// counted as the removal, whether it stopped the decision or not.
    #[test]
    fn the_accepted_changes_are_counted_by_what_waits() {
        use crate::store::testing::{empty_state, sample_decision};
        use crate::store::{AcceptedText, Decision, Removal, RemovalKind};

        let revised = || {
            let mut decision = sample_decision("store");
            decision.status = Status::Proposed {
                accepted_text: Some(AcceptedText {
                    choice: "Before".into(),
                    reason: decision.reason.clone(),
                    alternatives: Vec::new(),
                    via: None,
                    proof: None,
                }),
            };
            decision
        };
        let removed = |mut decision: Decision, stopped: bool, kind: RemovalKind| {
            decision.removal = Some(Removal {
                origin: None,
                stopped,
                kind,
            });
            decision
        };
        let remove = || RemovalKind::Remove { repoint_to: None };
        let merge = || RemovalKind::Merge { into: "r1".into() };
        let mut state = empty_state();
        let decisions = [
            ("r1", revised()),
            ("x1", removed(sample_decision("store"), false, remove())),
            ("x2", removed(revised(), true, remove())),
            ("m1", removed(sample_decision("store"), false, merge())),
            ("m2", removed(sample_decision("store"), true, merge())),
            ("m3", removed(revised(), false, merge())),
        ];
        for (name, decision) in decisions {
            state.place(name.into(), decision);
        }

        let changes = counts(&state, None, 0).accepted_changes;

        let counted = (changes.revised, changes.removed, changes.merged);
        assert_eq!(counted, (1, 2, 3));
    }

    /// What waits for the owner is every item of the queue: a proposal and
    /// the removal of an accepted decision, not an accepted decision with
    /// nothing waiting; under an origin, what that origin put there.
    #[test]
    fn the_decisions_waiting_are_the_queue_s_items() {
        use crate::store::testing::{empty_state, sample_decision};
        use crate::store::{Removal, RemovalKind};
        use crate::tools::status::queue::ranked;

        let mut state = empty_state();
        let mut proposal = sample_decision("store");
        proposal.status = Status::Proposed {
            accepted_text: None,
        };
        proposal.origin = Some("written".into());
        let mut removed = sample_decision("store");
        removed.removal = Some(Removal {
            origin: Some("removed".into()),
            stopped: false,
            kind: RemovalKind::Remove { repoint_to: None },
        });
        state.place("proposal".into(), proposal);
        state.place("removed".into(), removed);
        state.place("accepted".into(), sample_decision("store"));

        for origin in [None, Some("written"), Some("removed")] {
            let waiting = counts(&state, origin, 0).waiting;
            assert_eq!(waiting, ranked(&state, origin).0.len(), "{origin:?}");
        }
        assert_eq!(counts(&state, None, 0).waiting, 2);
    }
}
