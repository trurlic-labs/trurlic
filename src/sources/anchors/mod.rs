//! The decisions judged in the calling tree's code: the anchor findings of
//! `check` and `status`, for `check` in the other worktrees and git's
//! history too, the repairs of the stale anchors, the rules the decisions
//! hold, and the one code tree of the walk and the anchored paths.

mod findings;
mod repair;
mod worktrees;

pub(crate) use findings::{
    CheckedFindings, CheckedTree, anchor_paths, calling_facts, checked_findings, checked_tree,
    tree_findings, tree_rules, unresolved, with_code_tree,
};
pub(in crate::sources) use findings::{checked_in, named, side_findings};
pub(crate) use repair::{Seen, still_holding};
pub(crate) use worktrees::{UnreadLine, UnreadWorktree};
