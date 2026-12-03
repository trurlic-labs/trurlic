//! Which decisions ask the owner first. No key of a decision states it;
//! [`ProjectState::asks_first`] is the one place the condition is
//! written, and [`ASKS_FIRST`] the one text that states it.

use super::state::ProjectState;
use crate::store::model::{Decision, Proof};

/// What `asks_first` means wherever a result carries it, the condition
/// [`ProjectState::asks_first`] holds.
pub(crate) const ASKS_FIRST: &str = "Whether it asks the owner first: its component is one \
                                     `[ownership] ask_first` lists, or a rule is its proof or \
                                     the proof the owner accepted; a test as its proof asks \
                                     nothing.";

impl ProjectState {
    /// Whether `decision` asks the owner first: its component is one
    /// `[ownership] ask_first` lists, `project` for a project-wide rule, or
    /// a rule is a proof it holds, its own or the one its accepted text
    /// keeps. A test as its proof asks nothing: it holds a local choice as
    /// well as an architecture one.
    #[must_use]
    pub(crate) fn asks_first(&self, decision: &Decision) -> bool {
        let rule = |proof: &Proof| match proof {
            Proof::Rule(_) => true,
            Proof::Test(_) => false,
        };
        let listed = self
            .project
            .ownership
            .ask_first
            .contains(&decision.component);
        listed || decision.proofs().held().any(rule)
    }
}

#[cfg(test)]
mod tests {
    use crate::store::model::{AcceptedText, PROJECT_COMPONENT, Status};
    use crate::store::testing::{empty_state, rule, sample_decision, test_proof};

    #[test]
    fn by_default_a_project_wide_decision_asks_first_and_a_component_s_does_not() {
        let state = empty_state();

        assert!(state.asks_first(&sample_decision(PROJECT_COMPONENT)));
        assert!(!state.asks_first(&sample_decision("store")));
    }

    #[test]
    fn a_decision_asks_first_exactly_when_its_component_is_listed() {
        let mut state = empty_state();
        state.project.ownership.ask_first = ["store".to_owned()].into();

        assert!(state.asks_first(&sample_decision("store")));
        assert!(!state.asks_first(&sample_decision(PROJECT_COMPONENT)));
    }

    /// A rule asks first whatever the component, as the decision's own
    /// proof or as the one the accepted text keeps while a revision drops
    /// it.
    #[test]
    fn a_decision_a_rule_holds_asks_first_from_its_text_or_its_accepted_text() {
        let state = empty_state();
        let mut own = sample_decision("store");
        own.proof = Some(rule(&["src/store"], &[]));
        let mut accepted = sample_decision("store");
        accepted.status = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: accepted.choice.clone(),
                reason: accepted.reason.clone(),
                alternatives: Vec::new(),
                via: None,
                proof: Some(rule(&["src/store"], &[])),
            }),
        };

        assert!(state.asks_first(&own));
        assert!(state.asks_first(&accepted));
    }

    #[test]
    fn a_decision_a_test_holds_asks_first_by_its_component_alone() {
        let state = empty_state();
        let mut held = sample_decision("store");
        held.proof = Some(test_proof("tests/store.rs", "opens"));

        assert!(!state.asks_first(&held));
    }
}
