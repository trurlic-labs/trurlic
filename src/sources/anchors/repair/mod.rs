//! The repairs of the stale anchors `check` reports, the change that
//! removed the file at a missing anchor's path, of a decision never
//! accepted, and
//! the anchors it reports replaced: what the calling branch's history says
//! of their files ([`History`](renames::History)) and the blobs a move or
//! a loss is judged by, each read in one bounded read and handed to `lint`
//! as data (`moves.rs`). Git is asked nothing when no stale file anchor's
//! file is gone, no stale symbol anchor has another file that writes its
//! symbol now, no anchor resolves through a path its symbol only ends and
//! no anchor of a decision never accepted has nothing at its path, and
//! nothing with no
//! `.git` at or above the code root.
//!
//! A call runs at most eight git processes for them, whatever the history:
//! two for the read of what is not committed, which names the commit of
//! `HEAD` too; one log limited to the paths of the stale, the suffixed and
//! the unaccepted anchors, ended once each has shown the changes it needs
//! and at `HEAD`'s `MAX_WALKED_COMMITS`th first-parent ancestor at most;
//! two for the read of those symbols' files around those changes, which
//! finds the losses; the walk, ended after the oldest commit a gone path
//! or a stale symbol's loss names, and not run when none does; and two
//! for the read of the files each such loss changed, around it and since.
//! An anchor of a decision never accepted with nothing at its path is read
//! in the first three of them alone, its file's newest change in the log,
//! never a version and never the walk; a symbol its file no longer defines
//! is read in none.
//! What trurlic reads and parses ends at the oldest commit asked; without
//! a commit-graph, which trurlic never writes, the walk costs git a visit
//! of every reachable commit, and the limited log one of each it reaches,
//! a path it never held keeping it to its bound. The blobs are indexed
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
