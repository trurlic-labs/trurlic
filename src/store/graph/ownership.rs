//! Which decisions ask the owner first. No key of a decision states it;
//! [`ProjectState::asks_first`] is the one place the condition is
//! written.

use super::state::ProjectState;
use crate::store::model::Decision;

impl ProjectState {
    /// Whether `decision` asks the owner first: its component is one
    /// `[ownership] ask_first` lists, `project` for a project-wide rule.
    #[must_use]
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "no surface shows or gates the owner's level until the queue of `status` \
                      orders by it"
        )
    )]
    pub(crate) fn asks_first(&self, decision: &Decision) -> bool {
        self.project
            .ownership
            .ask_first
            .contains(&decision.component)
    }
}

#[cfg(test)]
mod tests {
    use crate::store::model::PROJECT_COMPONENT;
    use crate::store::testing::{empty_state, sample_decision};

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
}
