//! A change git gives, of a range, the index or the work tree against a
//! base, as a review and a commit read it: its facts, the graph and the
//! code of its two sides, and what is judged on its side after.

mod change;
mod graph_files;
mod held;
mod sides;

pub(crate) use change::{ChangeFacts, ChangeSources, Compare, Written, change, judged_side};
pub(crate) use graph_files::{PlacementChange, StrictnessChange, head_commit_gate, shared_sides};
