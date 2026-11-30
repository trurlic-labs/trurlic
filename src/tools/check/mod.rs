//! What `trurlic check` finds, as one value its text form prints and its
//! JSON pages: no tool, so no MCP client lists it. `commands` gathers the
//! placement facts from the project's git and hands them in; the anchor
//! findings, the history findings and the rest are read here.
//!
//! The value, gathered once, is [`verdict`]; a page of it within the
//! result budget is [`page`].

mod page;
mod verdict;

pub(crate) use page::page;
pub(crate) use verdict::{Verdict, verdict};
