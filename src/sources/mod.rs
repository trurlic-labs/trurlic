//! The shell around the code index, `lint` and `review`: it reads the code
//! root, the repository's other worktrees and git's history, reads and
//! fills the index's cache through the [`Store`](crate::store::Store), and
//! hands the facts to `code`, `lint` and `review` as data. It holds four
//! parts, each naming only the parts before it: `read/` walks and reads a
//! tree; `anchors/` judges the decisions' anchors and rules in the calling
//! tree, for `check` in the other worktrees and git's history too, with the
//! repairs of the stale anchors; `map/` builds what `map`, the page and
//! `status` show of the one code tree of the walk and the anchored paths;
//! and `diff/` reads a change's two sides for a review and a commit.
//! `tools` and `commands` stand on it. A caller holds no lock of the store
//! while it runs: the cache's write takes the exclusive lock when it is
//! free, and the caller's own shared lock would keep it busy.
//!
//! A file is opened once without waiting on a FIFO and read from that
//! handle in one bounded read (`store::read_regular`), refused past
//! [`MAX_SOURCE_BYTES`](crate::code::MAX_SOURCE_BYTES) and when it is no
//! regular file, and indexed from the cache when an entry holds its key
//! (`read/source.rs`); a C or C++ file's key holds the part of the tree's
//! blank sets it writes, which its lexical pass, cached by content, says
//! (`read/lexical.rs`). Every read of a call, of the calling tree, another
//! worktree or git's history, and the recheck of a repair under the write
//! lock, goes through one `Reads`, made by one function from the calling
//! tree's walk and headers (`read/reads.rs`), so a file is judged against
//! the same sets whichever read takes it. The findings are gathered in
//! `anchors/findings.rs`, the repairs of the stale ones, and their recheck
//! under the write lock, in `anchors/repair/`. Indexing runs in parallel,
//! on threads the call starts and ends (`read/indexer.rs`); a file that
//! vanishes between the walk and the read is absent. The misses of every
//! tree a call reads are written to the cache once, after the call's own
//! work, under the exclusive lock when it is free: a busy lock skips the
//! write, since the cache is never authoritative.

mod anchors;
mod diff;
mod map;
mod read;

pub(crate) use anchors::{
    CheckedTree, Seen, UnreadLine, UnreadWorktree, checked_findings, checked_tree, still_holding,
    tree_findings, tree_rules, unresolved,
};
pub(crate) use diff::{
    ChangeFacts, ChangeSources, Compare, PlacementChange, StrictnessChange, Written, change,
    head_commit_gate, judged_side, shared_sides,
};
pub(crate) use map::{
    AnchorDefinition, AnchorReading, AnchoredDecision, CargoTarget, Child, CrateRole,
    CrateStanding, DEFINITION_KINDS, DecisionCounts, Definitions, Dependencies, Dependency,
    DependencyCounts, Doc, Edges, EndpointKind, FileDefinition, FilePlace, ForbiddenNames, Frame,
    Hit, HitDefinition, HitKind, ImplBlock, Impls, ImportCounts, Imports, IndexState, Level,
    LineRange, Lines, ListedDecision, MAX_FORBIDDEN_DECISIONS, MAX_LISTED_DEFINITIONS,
    MAX_QUERY_BYTES, MIN_QUERY_BYTES, Match, ModuleRole, NodeDecision, NodeKind, OutsideEdge,
    Query, QueryFault, Reading, Resolved, Roles, Search, SiblingEdge, TargetKind, TestReadings,
    Unlisted, UnresolvedImport, UnspannedAnchor, VISIBILITIES, Weights, Window, anchor_readings,
    frame, level, node_decisions, search,
};
pub(crate) use read::{IgnoredPath, ignored_paths, is_absent, served_bytes, tree_sources};

#[cfg(test)]
pub(crate) use anchors::{anchor_paths, calling_facts, with_code_tree};
#[cfg(test)]
pub(crate) use map::{Marks, decisions_in, frame_in, level_in, search_in};
#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use crate::purity::Crate;

    /// The parts of `sources`, each after every part its code may name.
    pub(crate) const PARTS: [&str; 4] = ["read", "anchors", "map", "diff"];

    /// What every part may name outside `sources`: its arrow of the module
    /// map, with the error and the console.
    pub(crate) const OUTSIDE: [&str; 8] = [
        "code", "lint", "review", "store", "git", "Error", "Result", "console",
    ];

    /// A part names another's items through that part, never through the
    /// re-exports of the root, which hide the part an item belongs to, and
    /// names outside `sources` only [`OUTSIDE`]. `crate::purity` states
    /// what the check cannot see.
    #[test]
    pub(crate) fn each_part_of_sources_names_only_the_parts_before_it() {
        let source = Crate::read(Path::new(env!("CARGO_MANIFEST_DIR")));
        let parts: Vec<String> = PARTS
            .iter()
            .map(|part| format!("sources::{part}"))
            .collect();
        for (index, part) in parts.iter().enumerate() {
            let within: Vec<&str> = parts[..=index]
                .iter()
                .map(String::as_str)
                .chain(OUTSIDE)
                .collect();

            let found = source.places_beyond(part, &within);

            assert_eq!(found, Vec::<String>::new(), "{part}");
        }
    }
}
