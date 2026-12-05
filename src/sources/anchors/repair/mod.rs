//! The repairs of the stale anchors `check` reports, the change that
//! deleted what a missing anchor of a decision never accepted names, and
//! the anchors it reports replaced: what the calling branch's history says
//! of their files ([`History`](renames::History)) and the blobs a move or
//! a loss is judged by, each read in one bounded read and handed to `lint`
//! as data (`moves.rs`). Git is asked nothing when no stale file anchor's
//! file is gone, no stale symbol anchor has another file that writes its
//! symbol now, no anchor resolves through a path its symbol only ends and
//! no anchor of a decision never accepted is missing, and nothing with no
//! `.git` at or above the code root.
//!
//! A call runs at most eight git processes for them, whatever the history:
//! two for the read of what is not committed, which names the commit of
//! `HEAD` too; one log limited to the paths of the stale, the suffixed and
//! the unaccepted anchors, ended once each has shown the changes it needs;
//! two for the read of those symbols' files around those changes, which
//! finds the losses; the walk, ended after the oldest commit a gone path
//! or a stale symbol's loss names, and not run when none does; and two
//! for the read of the files each such loss changed, around it and since.
//! A missing anchor of a decision never accepted is read in the first
//! five of them alone, never the walk: a graph that holds one runs those
//! on every call, and a path git's history never held keeps the log to
//! the root commit.
//! What trurlic reads and parses ends at the oldest commit asked; without
//! a commit-graph, which trurlic never writes, the limited log and the
//! walk cost git a visit of every reachable commit. The blobs are indexed
//! through the index's cache, so a warm call indexes none of them again.
//!
//! The write holds what the read judged to the tree again under its lock
//! ([`still_holding`]), through the same `Reads` and with no git but
//! `HEAD` and the walk's (`recheck.rs`).

mod moves;
mod recheck;
mod renames;

pub(super) use moves::with_history;
pub(crate) use recheck::{Seen, still_holding};
