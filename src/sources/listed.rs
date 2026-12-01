//! What the owner's page marks a decision by beyond its status, and a
//! decision as a list of `map` shows it. Whether it asks the owner first
//! is the store's one answer ([`ProjectState::asks_first`]), whether it is
//! a revision its status's; how many of its anchors do not resolve is
//! judged against the calling tree with git not asked, as a frame judges
//! an anchor it cannot span ([`anchors::in_tree`]), by
//! [`anchors_not_resolving`], which `status` gives a decision whole by too.

use crate::code::{CodeFacts, CodeTree, Node};
use crate::lint::anchors;
use crate::store::{Decision, ProjectState, StatusName, Store};

use super::findings::{anchored, calling_facts};
use super::level::{Tallied, holder};

/// A decision's status and the three facts the page marks it by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Marks {
    pub(crate) status: StatusName,
    /// Whether its component is one `[ownership] ask_first` lists,
    /// whatever its status.
    pub(crate) asks_first: bool,
    /// Whether it is a proposed revision of an accepted decision.
    pub(crate) revised: bool,
    /// Its anchors that do not resolve in the calling tree.
    pub(crate) anchors_not_resolving: usize,
}

impl Marks {
    /// The marks of `decision` of `state`, its anchors judged in the tree
    /// of `facts`.
    pub(crate) fn of(facts: &CodeFacts, state: &ProjectState, decision: &Decision) -> Self {
        Self {
            status: decision.status.kind(),
            asks_first: state.asks_first(decision),
            revised: decision.status.is_revision(),
            anchors_not_resolving: anchors_not_resolving(facts, decision),
        }
    }

    /// Whether it is proposed: the counts of a node tally its flags among
    /// the proposed alone.
    pub(crate) const fn is_proposed(&self) -> bool {
        match self.status {
            StatusName::Proposed => true,
            StatusName::Accepted => false,
        }
    }
}

/// The anchors of `decision` that do not resolve in the tree of `facts`:
/// missing on a decision ever accepted, malformed or ambiguous.
pub(crate) fn anchors_not_resolving(facts: &CodeFacts, decision: &Decision) -> usize {
    let not_resolving = decision.anchors.iter().filter(|anchor| {
        let resolution = facts.resolve(anchor);
        anchors::in_tree(&resolution, &decision.status)
            .is_err_and(|kind| kind.name().is_not_resolving())
    });
    not_resolving.count()
}

/// A decision of a list: of the decisions at and under a node, or on a
/// file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListedDecision {
    pub(crate) decision: String,
    pub(crate) choice: String,
    pub(crate) marks: Marks,
}

impl ListedDecision {
    /// `decision`, named `name`, with its `marks`.
    pub(crate) fn of(name: &str, decision: &Decision, marks: Marks) -> Self {
        Self {
            decision: name.to_owned(),
            // clone: the list outlives the state it reads.
            choice: decision.choice.clone(),
            marks,
        }
    }
}

/// A decision anchored at or under a node, and where in the node's level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NodeDecision {
    pub(crate) decision: ListedDecision,
    /// The addresses of the node's children it is anchored in, in the
    /// level's order; none when it is anchored in no one child.
    pub(crate) children: Vec<String>,
}

/// Why a node's decisions are not listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unlisted<'a> {
    /// The address names no node.
    NoNode(&'a str),
    /// The address names a file, which holds no node: its frame lists the
    /// decisions on it.
    File(&'a str),
}

/// The decisions at and under the node at the address `node` in the tree
/// at `store`'s code root, every decision for `None`, by name. It reads
/// every source file the walk takes and every file an anchor names, and
/// fills the index's cache.
pub(crate) fn node_decisions<'a>(
    store: &Store,
    state: &ProjectState,
    node: Option<&'a str>,
) -> Result<Vec<NodeDecision>, Unlisted<'a>> {
    let facts = calling_facts(store, &anchored(&state.decisions));
    decisions_in(&CodeTree::of(&facts), state, node)
}

/// [`node_decisions`] in `tree`.
pub(crate) fn decisions_in<'a>(
    tree: &CodeTree<'_>,
    state: &ProjectState,
    node: Option<&'a str>,
) -> Result<Vec<NodeDecision>, Unlisted<'a>> {
    let holder = holder(tree, node).map_err(|no| Unlisted::NoNode(no.address))?;
    if let (Some(Node::File { .. }), Some(address)) = (holder, node) {
        return Err(Unlisted::File(address));
    }
    let level = tree.level(holder);
    let tallied = Tallied::of(&level, tree, state);
    let listed = tallied
        .anchored
        .into_iter()
        .map(|(name, decision, marks, nodes)| {
            let lie_in = nodes.into_iter().filter_map(|at| level.nodes.get(at));
            NodeDecision {
                decision: ListedDecision::of(name, decision, marks),
                children: lie_in.map(|&child| tree.address(child)).collect(),
            }
        });
    Ok(listed.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::Entry;
    use crate::code::testing::facts;
    use crate::store::testing::sample_decision;
    use crate::store::{Anchor, Status};

    #[test]
    fn a_decision_counts_each_of_its_anchors_the_tree_does_not_resolve() {
        let facts = facts(
            &[("Cargo.toml", "[package]\n"), ("src/lib.rs", "fn f() {}\n")],
            &[("src", Entry::Directory)],
        );
        let mut accepted = sample_decision("store");
        accepted.status = Status::Accepted { via: None };
        let anchors = [
            ("src/lib.rs", Some("f")),
            ("src/lib.rs", Some("gone")),
            ("src/gone.rs", None),
            ("src", None),
        ];
        accepted.anchors = anchors
            .iter()
            .map(|(file, symbol)| Anchor::new((*file).into(), symbol.map(Into::into)).unwrap())
            .collect();

        assert_eq!(anchors_not_resolving(&facts, &accepted), 2);
    }
}
