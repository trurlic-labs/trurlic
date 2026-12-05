//! The anchor findings: each anchor of a decision that does not plainly
//! resolve in the calling tree, judged from that tree's code facts and,
//! when the caller asked the repository's git ([`Asked`]), the facts of
//! its other live worktrees.
//!
//! The verdict follows the cause. An anchor whose file is gone or defines
//! nothing its symbol names is [`Missing`](finding::Missing): its code
//! moved, went, or was never written. On a decision never accepted it is
//! unresolved, a note that names the change git's history shows removed
//! the file at its path, when nothing is there and it shows one; on a decision ever accepted (an
//! accepted one, or a proposed revision of one, all of whose anchors are
//! judged as the accepted decision's, since the accepted text keeps none)
//! it is pending when another worktree that changed its file since its
//! line forked holds what it names, and stale when none does. Only the
//! repository's git tells those apart, so where neither is read a missing
//! anchor is unresolved, whatever its decision's status. An
//! anchor that can never resolve as spelled, a symbol out of the grammar
//! or on a directory, is malformed whatever the decision's status; one on
//! a file trurlic cannot read, of a kind no resolver reads or that cannot
//! be indexed, is unverified, whatever the status: neither is asked of
//! another worktree. A symbol that names definitions of several paths is
//! ambiguous; a resolved symbol that is one plain name, not the whole path
//! of what it names, which [`WEAK_FILES`] or more files of its kind define,
//! is weak. A symbol that resolves through a path it only ends, where
//! git's history shows a change of its file that removed the definitions
//! of its whole path, is replaced, whatever the decision's status: it
//! names other code than it was written for, and its repair is the path it
//! names now, whole, which no op writes unless listed. A symbol that names
//! one path's definitions of several kinds, a field and its getter, is no
//! finding: the index makes them one place on purpose. Findings sort by
//! kind, the most severe first, then by decision, part and anchor. A stale
//! anchor carries its repair when the tree and git's history show one
//! ([`repair`]).
//!
//! A test a decision's proof names is judged as one of its anchors is, the
//! test of a proof a revision proposes as a decision never accepted's
//! until the owner accepts it. Resolved, it is held to what the
//! index says of it: a test is no finding, a definition outside test code,
//! or only ones in it that are no test, is [`NotTest`](finding::NotTest)
//! whatever the status, and
//! functions of a language with forms of a test the index does not read,
//! or under an attribute it does not expand, are unverified.

mod finding;
mod judge;
pub(crate) mod repair;
mod trees;

pub(crate) use finding::{
    AnchorFinding, Checked, Finding, FindingLine, Kind, KindName, Part, Removed, Repair, Unasked,
    Verdict, Worktree,
};
pub(crate) use judge::{WEAK_FILES, findings, in_tree, named_in_tree, unasked, unresolved};
pub(crate) use repair::{Prior, Renames};
pub(crate) use trees::{Asked, Decisions, Elsewhere, Here, Named, named};

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
