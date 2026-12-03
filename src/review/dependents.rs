//! The decisions that depend on those a change touched: within
//! [`MAX_HOPS`] edges of `depends_on`, followed backwards, so a change to
//! what one rests on reaches the decisions built on it.

use std::collections::{BTreeMap, BTreeSet};

use crate::store::ProjectState;

/// The most `depends_on` edges a dependent lies from a touched decision.
pub(crate) const MAX_HOPS: usize = 2;

/// A decision that depends on a touched one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dependent<'s> {
    pub(crate) name: &'s str,
    /// The edges between it and the nearest touched decision: 1 where it
    /// depends on one itself.
    pub(crate) hops: usize,
    /// The touched decision it depends on through the fewest edges, the
    /// first by name of those as near.
    pub(crate) on: &'s str,
}

/// The decisions of `state` that depend on one of `touched` within
/// [`MAX_HOPS`] edges, none of `touched` among them, the nearest first,
/// then by name.
pub(crate) fn dependents<'s>(state: &'s ProjectState, touched: &[&'s str]) -> Vec<Dependent<'s>> {
    let edges = state.dependents();
    let mut found: BTreeMap<&'s str, (usize, &'s str)> = BTreeMap::new();
    let seen: BTreeSet<&str> = touched.iter().copied().collect();
    let mut frontier: Vec<(&'s str, &'s str)> = touched.iter().map(|&name| (name, name)).collect();
    frontier.sort_unstable();
    for hops in 1..=MAX_HOPS {
        let mut next = Vec::new();
        for (name, on) in frontier {
            let Some(depending) = edges.get(name) else {
                continue;
            };
            for &dependent in depending {
                if seen.contains(dependent) || found.contains_key(dependent) {
                    continue;
                }
                found.insert(dependent, (hops, on));
                next.push((dependent, on));
            }
        }
        next.sort_unstable();
        frontier = next;
    }
    let mut dependents: Vec<Dependent<'s>> = found
        .into_iter()
        .map(|(name, (hops, on))| Dependent { name, hops, on })
        .collect();
    dependents.sort_by_key(|dependent| (dependent.hops, dependent.name));
    dependents
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::{empty_state, sample_decision};

    /// A decision two edges from a touched one is listed with its hops, one
    /// three edges off is not, and a touched decision is never its own
    /// dependent, though another touched one depends on it.
    #[test]
    fn dependents_reach_two_edges_back_and_leave_the_touched_out() {
        let mut state = empty_state();
        for (name, on) in [
            ("a", None),
            ("b", Some("a")),
            ("c", Some("b")),
            ("d", Some("c")),
            ("t", Some("a")),
        ] {
            let mut decision = sample_decision("store");
            decision.depends_on = on.map(str::to_owned).into_iter().collect();
            state.decisions.insert(name.to_owned(), decision);
        }

        let found = dependents(&state, &["a", "t"]);

        let found: Vec<(&str, usize, &str)> =
            found.iter().map(|d| (d.name, d.hops, d.on)).collect();
        assert_eq!(found, [("b", 1, "a"), ("c", 2, "a")]);
    }
}
