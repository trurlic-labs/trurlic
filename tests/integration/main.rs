//! Integration tests that drive the built `trurlic` binary.
//!
//! One test crate, so the binary and the harness link once. Modules that
//! need the `failpoints` feature compile only when it is enabled.

mod accept;
mod anchors;
mod apply;
mod brief;
mod budget;
mod canonical_form;
#[cfg(unix)]
mod check;
mod decision_text;
mod determinism;
#[cfg(feature = "failpoints")]
mod failpoints;
mod flags;
mod git_merge;
mod golden;
mod harness;
mod history;
#[cfg(unix)]
mod hook;
#[cfg(unix)]
mod install;
mod invalid_graph;
mod lint;
mod malformed_node;
mod map;
mod migrate;
mod output;
#[cfg(unix)]
mod placement;
#[cfg(unix)]
mod repair;
#[cfg(unix)]
mod review;
mod review_graph;
mod rules;
#[cfg(feature = "failpoints")]
mod server_failpoints;
mod status;
mod stdio;
mod ui;
