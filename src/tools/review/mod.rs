//! The `review` tool: what a change did to the architecture, judged on
//! the code of its two sides, with its CLI twin's whole report
//! ([`full_review`]).

mod args;
mod code;
mod fit;
mod items;
mod report;
mod tool;

pub(crate) use args::review_sections;
pub(crate) use code::{HunkItem, LeftOutCause, UncoveredItem};
pub(crate) use report::{
    AcceptedItem, DependentItem, FileItem, Report as ReviewReport, RevisionItem,
    Summary as ReviewSummary, TouchItem, TouchedItem,
};
pub(crate) use tool::{REVIEW, full_review};
pub(super) use tool::{accepted_by_hand, accepted_items};
