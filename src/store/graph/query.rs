//! The reads the tools make of a loaded graph: a component's decisions,
//! the dependents of each decision, and the decisions that reach a set of
//! paths in the order a brief lists them. Each answer is in a fixed
//! order.

use std::collections::BTreeMap;

use super::state::ProjectState;
use super::waiting::{Waits, waits};
use crate::store::model::{Anchor, Decision, PathFault, Proof, ProofKind, Reach, Removal, Status};
use crate::store::model::{StatusName, path_fault};

/// A decision as a query answers it: its name and its file.
pub(crate) type Named<'a> = (&'a str, &'a Decision);

/// A decision with an anchor that reaches a path, and the anchor of it
/// that reaches one of the paths asked nearest.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reached<'s> {
    pub(crate) name: &'s str,
    pub(crate) decision: &'s Decision,
    /// [`ProjectState::asks_first`] of the decision.
    pub(crate) asks_first: bool,
    pub(crate) anchor: &'s Anchor,
    /// The path the anchor reaches, one of those asked.
    pub(crate) path: &'s str,
    pub(crate) reach: Reach,
}

impl<'s> Reached<'s> {
    /// What the decisions on a set of paths are listed by, the least
    /// first: those that ask the owner first first, then by reach, then by
    /// name.
    pub(crate) fn rank(&self) -> (bool, Reach, &'s str) {
        (!self.asks_first, self.reach, self.name)
    }
}

/// What `held_by` means wherever a result carries it, the field
/// [`Label::held_by`] holds.
pub(crate) const HELD_BY: &str = "What holds it beyond its text: the form of the proof that \
                                  governs it, on a revision the one the owner accepted; absent \
                                  when nothing does.";

/// What a read of the decisions says of one besides its text: its status,
/// whether it asks the owner first, whether it is a proposed revision of
/// accepted text, what holds it, the `origin` of a proposed one, and, for
/// every proposed revision, the accepted choice, which binds until the
/// owner answers where the decision asks first, and the removal that waits
/// for the owner: the marks a brief and a review show. Each is a fact of
/// the file, a revision under a waiting removal included; what the owner's
/// answer is about is [`ProjectState::waiting`]'s, whose removal this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Label<'s> {
    pub(crate) status: StatusName,
    pub(crate) asks_first: bool,
    pub(crate) revised: bool,
    /// The form of the proof that governs it ([`Decision::proofs`]);
    /// `None` when nothing but its text holds it.
    pub(crate) held_by: Option<ProofKind>,
    /// On a proposed decision alone.
    pub(crate) origin: Option<&'s str>,
    /// On a proposed revision alone: the choice the owner accepted, which
    /// binds until the owner answers where the decision asks first.
    pub(crate) accepted_choice: Option<&'s str>,
    /// The removal or merge that waits for the owner: a decision that
    /// governs with one asks the owner first and binds until the owner
    /// confirms it.
    pub(crate) removal: Option<&'s Removal>,
}

impl<'s> Label<'s> {
    /// The marks of `decision`, which asks the owner first when
    /// `asks_first` ([`ProjectState::asks_first`]).
    pub(crate) fn of(decision: &'s Decision, asks_first: bool) -> Self {
        let accepted_text = match &decision.status {
            Status::Proposed { accepted_text } => Some(accepted_text),
            Status::Accepted { .. } => None,
        };
        let accepted = accepted_text.and_then(Option::as_ref);
        let accepted_choice = accepted.map(|accepted| accepted.choice.as_str());
        Self {
            status: decision.status.kind(),
            asks_first,
            revised: decision.status.is_revision(),
            held_by: decision.proofs().governing.map(Proof::kind),
            origin: accepted_text.and(decision.origin.as_deref()),
            accepted_choice,
            removal: match waits(decision) {
                Some((Waits::Removal(removal), _)) => Some(removal),
                Some((Waits::Proposal | Waits::Revision(_), _)) | None => None,
            },
        }
    }
}

impl ProjectState {
    /// The decisions of `component`, by name.
    #[must_use]
    pub fn decisions_of(&self, component: &str) -> Vec<Named<'_>> {
        self.decisions
            .iter()
            .filter(|(_, decision)| decision.component == component)
            .map(|(name, decision)| (name.as_str(), decision))
            .collect()
    }

    /// The decisions that depend on each decision directly, by name: each
    /// name a `depends_on` holds, a missing decision's included, with the
    /// decisions whose `depends_on` holds it, by name. A decision no edge
    /// names is absent.
    #[must_use]
    pub(crate) fn dependents(&self) -> BTreeMap<&str, Vec<&str>> {
        let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (name, decision) in &self.decisions {
            for target in &decision.depends_on {
                dependents.entry(target).or_default().push(name);
            }
        }
        dependents
    }

    /// The decisions with an anchor that reaches one of `paths`, each in
    /// an anchor's spelling ([`normalize_path`]) and none read from disk,
    /// in the order a brief lists them. Those that ask the owner
    /// first come first, then by their nearest [`Reach`] (a symbol in a
    /// path, the path, a directory above, the nearer first), then by name.
    /// A decision's nearest reach breaks its ties by path, then by anchor,
    /// so the order is a function of the set of paths.
    #[must_use]
    pub(crate) fn decisions_on<'s>(&'s self, paths: &'s [String]) -> Vec<Reached<'s>> {
        let mut reached: Vec<Reached<'s>> = self
            .decisions
            .iter()
            .filter_map(|(name, decision)| {
                let nearest = paths
                    .iter()
                    .flat_map(|path| {
                        let anchors = decision.anchors.iter();
                        anchors.filter_map(move |anchor| Some((anchor.reach(path)?, path, anchor)))
                    })
                    .min()?;
                let (reach, path, anchor) = nearest;
                Some(Reached {
                    name,
                    decision,
                    asks_first: self.asks_first(decision),
                    anchor,
                    path,
                    reach,
                })
            })
            .collect();
        reached.sort_by_key(Reached::rank);
        reached
    }
}

/// `path` in the one spelling an anchor holds: a leading `./`, runs of `/`
/// and a trailing `/` dropped. Refused like an anchor's file when it could
/// name a place outside the code root.
pub(crate) fn normalize_path(path: &str) -> Result<String, PathFault> {
    let trimmed = path.strip_prefix("./").unwrap_or(path);
    let normalized = trimmed
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let normalized = if trimmed.starts_with('/') {
        format!("/{normalized}")
    } else {
        normalized
    };
    path_fault(&normalized).map_or(Ok(normalized), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::PROJECT_COMPONENT;
    use crate::store::testing::{depends_on_state, empty_state, sample_component, sample_decision};

    fn names(found: &[Named<'_>]) -> Vec<String> {
        found.iter().map(|(name, _)| (*name).to_owned()).collect()
    }

    #[test]
    fn a_component_has_its_own_decisions_by_name() {
        let mut state = empty_state();
        for name in ["auth", "gateway", "store"] {
            state.components.insert(name.into(), sample_component());
            for index in [2, 1] {
                state
                    .decisions
                    .insert(format!("{name}-{index}"), sample_decision(name));
            }
        }
        state
            .decisions
            .insert("rule".into(), sample_decision(PROJECT_COMPONENT));

        assert_eq!(names(&state.decisions_of("auth")), ["auth-1", "auth-2"]);
        assert_eq!(names(&state.decisions_of(PROJECT_COMPONENT)), ["rule"]);
        assert!(state.decisions_of("nothing").is_empty());
    }

    #[test]
    fn a_decision_s_dependents_are_those_naming_it_directly() {
        let state = depends_on_state(&[("b", "a"), ("c", "b"), ("d", "a"), ("d", "gone")]);

        let dependents = state.dependents();

        let expected = [("a", vec!["b", "d"]), ("b", vec!["c"]), ("gone", vec!["d"])];
        assert_eq!(dependents, BTreeMap::from(expected));
    }

    /// `name` of `component`, anchored at each of `anchors`, `file` or
    /// `file::symbol`.
    fn anchored_at(state: &mut ProjectState, name: &str, component: &str, anchors: &[&str]) {
        let mut decision = sample_decision(component);
        decision.anchors = anchors
            .iter()
            .map(|anchor| match anchor.split_once("::") {
                Some((file, symbol)) => Anchor::new(file.into(), Some(symbol.into())),
                None => Anchor::new((*anchor).into(), None),
            })
            .map(Result::unwrap)
            .collect();
        state.decisions.insert(name.into(), decision);
    }

    /// Each rule of the order ranks one decision before the next, the
    /// rules after it pointing the other way: `a` asks first; `b` reaches
    /// a symbol, `c` a file, `d` the directory of a path, `e` one two
    /// levels up; `f` and `g` differ by name alone.
    #[test]
    fn the_decisions_on_paths_rank_by_asking_first_then_reach_then_name() {
        let mut state = empty_state();
        anchored_at(&mut state, "g", "store", &["src/store/load.rs"]);
        anchored_at(&mut state, "f", "store", &["src/store/load.rs"]);
        anchored_at(&mut state, "e", "store", &["src"]);
        anchored_at(&mut state, "d", "store", &["src/store", "src"]);
        anchored_at(&mut state, "c", "store", &["src/mcp/mod.rs"]);
        anchored_at(&mut state, "b", "store", &["src/store/load.rs::load"]);
        anchored_at(&mut state, "a", PROJECT_COMPONENT, &["src"]);
        anchored_at(&mut state, "other", "store", &["src/storage", "lib"]);
        let paths = ["src/store/load.rs".to_owned(), "src/mcp/mod.rs".to_owned()];

        let reached = state.decisions_on(&paths);

        let order: Vec<(&str, Reach, &str)> = reached
            .iter()
            .map(|reached| (reached.name, reached.reach, reached.anchor.file()))
            .collect();
        let directory = |levels| Reach::Directory { levels };
        assert_eq!(
            order,
            [
                ("a", directory(2), "src"),
                ("b", Reach::Symbol, "src/store/load.rs"),
                ("c", Reach::File, "src/mcp/mod.rs"),
                ("f", Reach::File, "src/store/load.rs"),
                ("g", Reach::File, "src/store/load.rs"),
                ("d", directory(1), "src/store"),
                ("e", directory(2), "src"),
            ]
        );
    }

    /// A decision two paths reach alike is listed once, under the first
    /// path by name, whatever order the paths are given in.
    #[test]
    fn a_decision_reached_alike_from_two_paths_is_listed_once_under_the_first() {
        let mut state = empty_state();
        anchored_at(&mut state, "dir", "store", &["src"]);
        let forward = ["src/b.rs".to_owned(), "src/a.rs".to_owned()];
        let backward = ["src/a.rs".to_owned(), "src/b.rs".to_owned()];

        for paths in [forward, backward] {
            let reached = state.decisions_on(&paths);

            let listed: Vec<(&str, &str)> = reached.iter().map(|r| (r.name, r.path)).collect();
            assert_eq!(listed, [("dir", "src/a.rs")]);
        }
    }

    #[test]
    fn a_path_is_normalized_to_its_one_spelling() {
        for (path, normalized) in [
            ("./src/store/", "src/store"),
            ("src//store///load.rs", "src/store/load.rs"),
            ("src", "src"),
        ] {
            assert_eq!(normalize_path(path).unwrap(), normalized, "{path}");
        }
    }

    #[test]
    fn a_path_outside_the_code_root_is_refused() {
        for (path, fault) in [
            ("/etc/passwd", PathFault::Absolute),
            ("../escape", PathFault::Traversal),
            ("src\\x.rs", PathFault::Backslash),
            ("C:/x.rs", PathFault::Absolute),
            ("", PathFault::Empty),
            ("./", PathFault::Empty),
        ] {
            assert_eq!(normalize_path(path), Err(fault), "{path:?}");
        }
    }
}
