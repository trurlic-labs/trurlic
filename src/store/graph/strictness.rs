//! What of `project.toml` sets how strictly a commit is judged: the mode
//! of the commit gate and the components whose decisions ask the owner
//! first. [`ProjectState::hold_to`] is the one place a change's side after
//! is held to its side before's, so no change lowers the bar it is judged
//! by.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::state::ProjectState;
use crate::store::model::{CommitGate, Hooks, Ownership, PROJECT_COMPONENT};

/// What a `project.toml` states of how strictly a commit is judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Strictness {
    /// `[hooks] commit`.
    pub(crate) commit: CommitGate,
    /// `[ownership] ask_first`.
    pub(crate) ask_first: BTreeSet<String>,
}

impl Default for Strictness {
    /// What no file states: each table's default, as a load reads an
    /// absent one.
    fn default() -> Self {
        Self::of(Hooks::default(), Ownership::default())
    }
}

impl Strictness {
    /// What `project`, the bytes of a `project.toml` of any format, states,
    /// read past every other key. Bytes that are no TOML, and a table that
    /// does not read as its type, state what an absent table states, its
    /// default, as the gate cannot read a bar there.
    #[must_use]
    pub(crate) fn stated_in(project: &[u8]) -> Self {
        /// `project.toml` with every key but the two tables passed over.
        #[derive(Default, Deserialize)]
        struct Stated {
            hooks: Option<toml::Value>,
            ownership: Option<toml::Value>,
        }
        let stated: Stated = toml::from_slice(project).unwrap_or_default();
        let hooks = stated.hooks.and_then(|table| table.try_into().ok());
        let ownership = stated.ownership.and_then(|table| table.try_into().ok());
        Self::of(hooks.unwrap_or_default(), ownership.unwrap_or_default())
    }

    /// What the two tables state.
    fn of(hooks: Hooks, ownership: Ownership) -> Self {
        Self {
            commit: hooks.commit,
            ask_first: ownership.ask_first,
        }
    }
}

impl ProjectState {
    /// What the graph's `project.toml` states, or [`hold_to`](Self::hold_to)
    /// raised it to.
    #[must_use]
    pub(crate) fn strictness(&self) -> Strictness {
        Strictness {
            commit: self.project.hooks.commit,
            // clone: the strictness outlives the graph it is read from.
            ask_first: self.project.ownership.ask_first.clone(),
        }
    }

    /// Hold the graph, a change's side after, to `before`, what its side
    /// before states: the stricter of the two modes, and every component
    /// either side lists asks the owner first. A name `before` lists that
    /// is neither `project` nor a component of this graph is left out: no
    /// decision of it can ask, and validation would report it.
    pub(crate) fn hold_to(&mut self, before: &Strictness) {
        let hooks = &mut self.project.hooks;
        hooks.commit = hooks.commit.max(before.commit);
        let named = before.ask_first.iter().filter(|name| {
            name.as_str() == PROJECT_COMPONENT || self.components.contains_key(name.as_str())
        });
        // clone: the graph's list owns its names.
        let named: Vec<String> = named.cloned().collect();
        self.project.ownership.ask_first.extend(named);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::{empty_state, sample_component, sample_decision};

    fn listing(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_project_toml_states_its_tables_past_keys_of_any_format() {
        let project = b"version = \"0.4.0\"\nother = 1\n[hooks]\ncommit = \"block\"\n\
                        [ownership]\nask_first = [\"store\"]\n";

        let stated = Strictness::stated_in(project);

        assert_eq!(stated.commit, CommitGate::Block);
        assert_eq!(stated.ask_first, listing(&["store"]));
    }

    /// An absent table states the default a load reads: `project` asks
    /// first.
    #[test]
    fn a_project_toml_without_the_tables_states_their_defaults() {
        let stated = Strictness::stated_in(b"name = \"x\"\n");

        assert_eq!(stated.commit, CommitGate::Report);
        assert_eq!(stated.ask_first, listing(&[PROJECT_COMPONENT]));
    }

    /// Bytes that are no TOML, a table that does not read as its type, and
    /// no file at all each state what a file without the tables states,
    /// never a lower bar.
    #[test]
    fn a_project_toml_that_does_not_read_states_what_an_absent_table_states() {
        let absent = Strictness::stated_in(b"name = \"x\"\n");
        let wrong = b"[hooks]\ncommit = \"never\"\n[ownership]\nask_first = 3\n";

        assert_eq!(Strictness::stated_in(b"not TOML ["), absent);
        assert_eq!(Strictness::stated_in(wrong), absent);
        assert_eq!(Strictness::default(), absent);
    }

    #[test]
    fn a_graph_held_to_a_stricter_side_takes_its_mode_and_its_components() {
        let mut state = empty_state();
        state.project.ownership.ask_first = BTreeSet::new();
        state
            .components
            .insert("store".to_owned(), sample_component());
        let before = Strictness {
            commit: CommitGate::Block,
            ask_first: listing(&["store"]),
        };

        state.hold_to(&before);

        assert_eq!(state.strictness(), before);
        assert!(state.asks_first(&sample_decision("store")));
    }

    /// The side before's names hold the side after only where its graph
    /// has them, so a commit that removes a component and its listing
    /// raises no issue.
    #[test]
    fn a_name_the_graph_does_not_hold_is_not_held_to() {
        let mut state = empty_state();
        state.project.ownership.ask_first = BTreeSet::new();
        let before = Strictness {
            commit: CommitGate::Report,
            ask_first: listing(&["gone", PROJECT_COMPONENT]),
        };

        state.hold_to(&before);

        assert_eq!(
            state.project.ownership.ask_first,
            listing(&[PROJECT_COMPONENT])
        );
        assert!(state.validate().is_empty());
    }

    /// A side before that reports and lists nothing lowers nothing.
    #[test]
    fn a_graph_held_to_a_laxer_side_keeps_its_own() {
        let mut state = empty_state();
        state.project.hooks.commit = CommitGate::Block;
        let own = state.strictness();
        let laxer = Strictness {
            commit: CommitGate::Report,
            ask_first: BTreeSet::new(),
        };

        state.hold_to(&laxer);

        assert_eq!(state.strictness(), own);
    }
}
