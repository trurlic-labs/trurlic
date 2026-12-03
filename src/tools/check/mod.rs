//! What `trurlic check` finds, as one value its text form prints and its
//! JSON pages: no tool, so no MCP client lists it. `commands` gathers the
//! placement facts from the project's git and hands them in; the anchor
//! findings, the history findings and the rest are read here.
//!
//! The value, gathered once, is [`verdict`]; a page of it within the
//! result budget is [`page`], from where [`CheckArgs`] says. The anchor
//! findings of one decision, which [`DecisionArgs`] names, are
//! [`decision_check`].

mod args;
mod decision;
mod page;
mod rules;
mod verdict;

pub(crate) use args::{CheckArgs, DecisionArgs};
pub(crate) use decision::{DecisionCheck, decision_check};
pub(crate) use page::{CheckPage, page};
pub(crate) use verdict::{Verdict, commit_verdict, verdict};
