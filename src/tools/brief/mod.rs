//! The `brief` tool: the decisions that bind a set of files, or those of
//! one component, those that ask the owner first first, paged within the
//! result budget. The selection and its order are the store's
//! ([`ProjectState::decisions_on`]), a value apart from the page, so
//! another read of the decisions on a set of paths lists them as `brief`
//! does.
//!
//! The spec, its arguments and the handler that selects the decisions are
//! in [`tool`]; what a decision of the brief shows, and how one is made to
//! fit a page, in [`page`]. The page is the one every list of decisions
//! paged by position has (`paging::decisions_page`).
//!
//! [`ProjectState::decisions_on`]: crate::store::ProjectState::decisions_on

mod page;
mod tool;

pub(crate) use tool::{BRIEF, depth_names};
