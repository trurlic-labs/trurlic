//! The shell around the code index and the anchor findings: it walks and
//! reads the code root, and, for `check`, the files of the anchors
//! missing in it that the other live worktrees changed since their line
//! forked from the calling tree's, and what git's history says of the
//! stale anchors' files and their repairs; reads and fills the index's
//! cache through the [`Store`](crate::store::Store); and hands the facts
//! to `code` and `lint` as data, and builds what `map` shows of the one
//! code tree of the walk and the anchored paths: a level, what a node is
//! (`roles.rs`), a file's frame and a search, one decision's anchors
//! (`anchored.rs`), a decision as a list of a node or a file shows it
//! (`listed.rs`), and a file's bytes to show as its text (`text.rs`);
//! and, for a review, the code of the two sides of a change at the paths
//! asked (`sides.rs`); and, for a commit, the rules judged in the code
//! tree of the staged side (`staged.rs`).
//! `tools` (`status`, `apply`, `map`, `text`, the stamp) and `commands`
//! (`check`, `review`) stand on it. A caller holds no lock of the store while it
//! runs: the cache's write takes the exclusive lock when it is free, and
//! the caller's own shared lock would keep it busy.
//!
//! A file is opened once without waiting on a FIFO and read from that
//! handle in one bounded read (`store::read_regular`), refused past
//! [`MAX_SOURCE_BYTES`](crate::code::MAX_SOURCE_BYTES) and when it is no
//! regular file, and indexed from the cache when an entry holds its key
//! (`source.rs`); a C or C++ file's key holds the part of the tree's blank
//! sets it writes, which its lexical pass, cached by content, says
//! (`lexical.rs`). Every read of a call, of the calling tree, another
//! worktree or git's history, and the recheck of a repair under the write
//! lock, goes through one `Reads`, made by one function from the calling
//! tree's walk and headers (`reads.rs`), so a file is judged against the
//! same sets whichever read takes it. The findings are gathered in
//! `findings.rs`, the repairs of the stale ones, and their recheck under
//! the write lock, in `repair/`. Indexing runs in
//! parallel, on threads the call starts and ends (`indexer.rs`); a file
//! that vanishes between the walk and the read is absent. The misses of
//! every tree a call reads are written to the cache once, after the
//! call's own work, under the exclusive lock when it is free: a busy lock
//! skips the write, since the cache is never authoritative.

mod anchored;
mod blobs;
mod cache;
mod change;
mod findings;
mod frame;
mod graph_files;
mod held;
mod indexer;
mod level;
mod lexical;
mod listed;
mod reads;
mod repair;
mod roles;
mod ruled;
mod search;
mod sides;
mod source;
mod text;
mod walk;
mod worktrees;

pub(crate) use anchored::{
    AnchorDefinition, AnchorReading, MAX_LISTED_DEFINITIONS, Reading, Resolved, TargetKind,
    TestReadings, anchor_readings,
};
pub(crate) use change::{ChangeFacts, ChangeSources, Compare, Written, change, judged_side};
pub(crate) use findings::{
    CheckedTree, checked_findings, checked_tree, planned, tree_findings, tree_rules,
};
pub(crate) use frame::{
    AnchoredDecision, DEFINITION_KINDS, FileDefinition, Frame, ImplBlock, Impls, IndexState,
    LineRange, UnspannedAnchor, VISIBILITIES, frame,
};
pub(crate) use level::{
    Child, DecisionCounts, Definitions, DependencyCounts, Edges, ForbiddenNames, ImportCounts,
    Level, Lines, MAX_FORBIDDEN_DECISIONS, OutsideEdge, SiblingEdge, Weights, level,
};
#[cfg(test)]
pub(crate) use listed::Marks;
pub(crate) use listed::{ListedDecision, NodeDecision, Unlisted, node_decisions};
pub(crate) use repair::{Seen, still_holding};
pub(crate) use roles::{
    CargoTarget, CrateRole, CrateStanding, Dependencies, Dependency, Doc, EndpointKind, FilePlace,
    ModuleRole, NodeKind, Roles,
};
pub(crate) use search::{
    Hit, HitDefinition, HitKind, MAX_QUERY_BYTES, MIN_QUERY_BYTES, Match, Query, QueryFault,
    Search, Window, search,
};
pub(crate) use text::served_bytes;
pub(crate) use walk::tree_sources;
pub(crate) use worktrees::{UnreadLine, UnreadWorktree};

#[cfg(test)]
pub(crate) use findings::{anchor_paths, calling_facts, with_code_tree};
#[cfg(test)]
pub(crate) use frame::frame_in;
#[cfg(test)]
pub(crate) use level::level_in;
#[cfg(test)]
pub(crate) use listed::decisions_in;
#[cfg(test)]
pub(crate) use search::search_in;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
