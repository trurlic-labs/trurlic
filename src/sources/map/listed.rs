//! What the owner's page marks a decision by beyond its status, and a
//! decision as a list of `map` shows it. Whether it asks the owner first,
//! whether it is a revision and what holds it are its label's
//! ([`Label::of`]); whether it is broken and how many entries of its rule
//! hold no file the walk takes, what the rules that bind find ([`Ruled`]); how many of
//! its anchors do not resolve is judged against
//! the calling tree, no other worktree or history read, as a frame judges an anchor it
//! cannot span ([`anchors::in_tree`]), by [`anchors_not_resolving`],
//! which `status` gives a decision whole by too.

use crate::code::{CodeFacts, CodeTree, Shape};
use crate::lint::anchors;
use crate::sources::anchors::with_code_tree;
use crate::store::{Decision, Label, ProjectState, ProofKind, StatusName, Store};

use super::level::{Tallied, holder};
use super::ruled::Ruled;

/// A decision's status and the facts the page marks it by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Marks {
    pub(crate) status: StatusName,
    /// [`ProjectState::asks_first`], whatever its status.
    pub(crate) asks_first: bool,
    /// Whether it is a proposed revision of an accepted decision.
    pub(crate) revised: bool,
    /// The form of the proof that governs it; `None` when nothing but its
    /// text holds it.
    pub(crate) held_by: Option<ProofKind>,
    /// Whether it is broken: ever accepted, and a name breaks the rule
    /// that governs it.
    pub(crate) broken: bool,
    /// Its anchors that do not resolve in the calling tree.
    pub(crate) anchors_not_resolving: usize,
    /// The entries of the rule that binds it that hold no file the walk
    /// of the calling tree takes.
    pub(crate) entries_not_resolving: usize,
}

impl Marks {
    /// The marks of `decision` of `state`, named `name`, its anchors
    /// judged in the tree of `facts` and its rule by `ruled`.
    pub(crate) fn of(
        facts: &CodeFacts,
        state: &ProjectState,
        ruled: &Ruled<'_>,
        (name, decision): (&str, &Decision),
    ) -> Self {
        let label = Label::of(decision, state.asks_first(decision));
        Self {
            status: label.status,
            asks_first: label.asks_first,
            revised: label.revised,
            held_by: label.held_by,
            broken: ruled.is_broken(name),
            anchors_not_resolving: anchors_not_resolving(facts, decision),
            entries_not_resolving: ruled.unresolved_entries(name),
        }
    }

    /// Whether something it names does not resolve, an anchor or an entry
    /// of the rule that binds it: the page's state, which a node counts
    /// once.
    pub(crate) const fn is_not_resolving(&self) -> bool {
        self.anchors_not_resolving > 0 || self.entries_not_resolving > 0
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
/// missing, whatever its status, malformed or ambiguous.
pub(crate) fn anchors_not_resolving(facts: &CodeFacts, decision: &Decision) -> usize {
    let not_resolving = decision.anchors.iter().filter(|anchor| {
        let resolution = facts.resolve(anchor);
        anchors::in_tree(&resolution).is_err_and(|kind| kind.name().is_not_resolving())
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
    /// level's order; none when its anchors name the node itself alone.
    pub(crate) children: Vec<String>,
}

/// Why a node's decisions are not listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unlisted<'a> {
    /// The address names no node.
    NoNode(&'a str),
    /// The address names a file: its frame lists the decisions on it.
    File(&'a str),
}

/// The decisions at and under the node at the address `node` in the tree
/// at `store`'s code root, every decision for `None`, by name.
pub(crate) fn node_decisions<'a>(
    store: &Store,
    state: &ProjectState,
    node: Option<&'a str>,
) -> Result<Vec<NodeDecision>, Unlisted<'a>> {
    with_code_tree(store, state, |tree| decisions_in(tree, state, node))
}

/// [`node_decisions`] in `tree`.
pub(crate) fn decisions_in<'a>(
    tree: &CodeTree<'_>,
    state: &ProjectState,
    node: Option<&'a str>,
) -> Result<Vec<NodeDecision>, Unlisted<'a>> {
    let holder = holder(tree, node).map_err(|no| Unlisted::NoNode(no.address))?;
    if let (Shape::File, Some(address)) = (tree.shape(holder), node) {
        return Err(Unlisted::File(address));
    }
    let level = tree.level(holder);
    let ruled = Ruled::of(tree, state);
    let tallied = Tallied::of(&level, tree, state, &ruled);
    let listed = tallied
        .anchored
        .into_iter()
        .map(|(name, decision, marks, children)| {
            let lie_in = children.into_iter().filter_map(|at| level.children.get(at));
            NodeDecision {
                decision: ListedDecision::of(name, decision, marks),
                children: lie_in.map(|child| child.address().to_owned()).collect(),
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

    /// Each anchor that names nothing counts, a missing one of a decision
    /// never accepted too, which `check` notes and never fails on.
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
        let mut proposed = accepted.clone();
        proposed.status = Status::Proposed {
            accepted_text: None,
        };

        assert_eq!(anchors_not_resolving(&facts, &accepted), 2);
        assert_eq!(anchors_not_resolving(&facts, &proposed), 2);
    }
}
