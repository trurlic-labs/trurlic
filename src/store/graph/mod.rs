//! The loaded graph and its judgements: [`ProjectState`], the node files
//! one load read, with [`NodeFile`], the name of one of them; the issues
//! validation reports, the cycles of its edges, the reads the tools make
//! of it, which decisions ask the owner first, how strictly a commit is
//! judged, what of each waits for the owner's answer, and whether git
//! agrees with its placement. Every function here takes a state or facts
//! handed in, and reads no file and runs no process.

mod cycles;
mod issue;
mod ownership;
mod placement;
mod query;
mod state;
mod strictness;
mod validate;
mod waiting;

pub(in crate::store) use cycles::cycles;
pub(crate) use issue::{Issue, IssueKind};
pub(in crate::store) use issue::{carry_members, introduced};
pub(crate) use ownership::ASKS_FIRST;
pub(crate) use placement::{LinkedGraph, MainWorktree, PlacementFacts, WorkTreeFacts};
pub(in crate::store) use placement::{listed, partition};
pub(crate) use query::{HELD_BY, Label, Reached, normalize_path};
pub(crate) use state::NodeFile;
pub use state::ProjectState;
pub(crate) use strictness::Strictness;
pub(crate) use validate::text_faulty;
pub(crate) use waiting::{Waiting, Waits};
