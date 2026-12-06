//! The `map` tools: one level of the code tree, the nodes one node holds
//! with what each is, what lies in and under it and the edges between
//! them; the
//! decisions at and under a node; one file's frame; and a search of the
//! tree's paths, each paged within the result budget. No MCP client lists
//! them; `trurlic map --json` runs them.
//!
//! The level's spec and handler are in [`tool`], how a level is cut into
//! pages in [`page`], and what a page shows of each child in [`child`];
//! the decisions of a node are in [`decisions`], a frame is in [`frame`]
//! and a search in [`search`]. Each pages through `tools::paging`.

mod child;
mod decisions;
mod frame;
mod page;
mod search;
mod tool;

pub(crate) use decisions::DECISIONS;
pub(crate) use frame::FRAME;
pub(crate) use search::SEARCH;
pub(crate) use tool::MAP;
pub(in crate::tools) use tool::MAX_ADDRESS_BYTES;
