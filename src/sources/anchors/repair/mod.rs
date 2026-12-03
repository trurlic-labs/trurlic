//! The repairs of the stale anchors `check` reports: what the calling
//! branch's history says of their files ([`History`](renames::History))
//! and the blobs a move is judged by, each read in one bounded read and
//! handed to `lint` as data (`moves.rs`). Git is asked nothing when no
//! stale file anchor's file is gone and no stale symbol anchor has another
//! file that writes its symbol now, and nothing with no `.git` at or above
//! the code root.
//!
//! A call runs at most eight git processes for them, whatever the history:
//! the diff of what is not committed; one log limited to the stale
//! anchors' paths, ended once each has shown the changes it needs; two for
//! the read of the stale symbols' files around those changes, which finds
//! the losses; the walk, ended after the oldest commit a gone path or a
//! loss names, and not run when none does; two for the read of the files
//! each loss changed, around it and since; and the eighth, `HEAD` read
//! alone when a repair stands and no walk was read or the walk failed.
//! What trurlic reads and parses ends at the oldest commit asked; without
//! a commit-graph, which trurlic never writes, the limited log and the
//! walk cost git a visit of every reachable commit. The blobs are indexed
//! through the index's cache, so a warm call indexes none of them again.
//!
//! The write holds what the read judged to the tree again under its lock
//! ([`still_holding`]), through the same `Reads` and with no git but
//! `HEAD` (`recheck.rs`).

mod moves;
mod recheck;
mod renames;

pub(super) use moves::with_history;
pub(crate) use recheck::{Seen, still_holding};
