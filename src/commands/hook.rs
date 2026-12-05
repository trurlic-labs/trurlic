//! `trurlic hook pre-commit`, which the hooks `trurlic install --git-hook`
//! writes run in the code root of each graph they gate: the commit gate on
//! what the commit being made holds, printed on stderr, where git shows a
//! hook's output, each path and text of the graph or the commit shown as
//! [`visible`] makes it. It writes nothing but the index cache, as `check`
//! does.
//!
//! Where no graph is found it prints nothing and lets the commit through.
//! Under `[hooks] commit = "report"` it prints what it finds and lets
//! every commit through; under `"block"` it refuses a commit any line of
//! which refuses, an error of `check` or a pending change of a decision
//! that asks the owner first, and one it could not judge. The mode is the
//! stricter of the one at `HEAD` and the one the commit holds
//! ([`tools::gate`]). Where it fails before it reads them, the stricter of
//! the modes `HEAD`'s and the disk's `project.toml` state judges, and
//! where it can read neither, as before a first commit, the mode is
//! unknown: it prints why and lets the commit through, as `check` names
//! the fault.
//!
//! A refusal exits [`REFUSED`] and nothing else does: the hook takes every
//! other status, clap's usage status 2 from a `trurlic` with no gate among
//! them, for a gate that did not run.

use std::path::Path;
use std::process::ExitCode;

use crate::Error;
use crate::console::diag;
use crate::discovery::discover;
use crate::store::{CommitGate, visible};
use crate::tools::{self, Unjudged};

use super::graph_name;

/// The status of a refused commit, the one the hooks read as a refusal.
pub(super) const REFUSED: u8 = 1;

/// The commit gate on the commit the index stages in the work tree
/// holding the working directory: success, or [`REFUSED`] only under
/// `[hooks] commit = "block"`.
pub(crate) fn pre_commit() -> ExitCode {
    match std::env::current_dir() {
        Ok(cwd) => judged(&cwd),
        Err(source) => {
            let error = Error::system("read the working directory")(source);
            unchecked(None, error)
        }
    }
}

fn judged(cwd: &Path) -> ExitCode {
    let store = match discover(cwd) {
        Ok(store) => store,
        Err(Error::StoreNotFound(_)) => return ExitCode::SUCCESS,
        Err(error) => return unchecked(None, error),
    };
    let gate = match tools::gate(&store) {
        Ok(gate) => gate,
        Err(Unjudged { mode, error }) => return unchecked(mode, *error),
    };
    if gate.lines.is_empty() {
        return ExitCode::SUCCESS;
    }
    let graph = graph_name(&store);
    diag!(
        "trurlic: the commit, judged by the decisions in {}:",
        visible(&graph)
    );
    for line in &gate.lines {
        diag!("  {}: {}", line.kind.as_str(), visible(&line.text));
    }
    match (gate.mode, gate.refusing()) {
        (CommitGate::Block, refusing @ 1..) => refused(&Error::CommitRefused(refusing)),
        (CommitGate::Block | CommitGate::Report, _) => {
            diag!("trurlic: `trurlic review --staged` shows the decisions the commit touches");
            ExitCode::SUCCESS
        }
    }
}

/// The gate's answer when it could not judge the commit for `error`:
/// a refusal where `mode` blocks, else a line that says so.
fn unchecked(mode: Option<CommitGate>, error: Error) -> ExitCode {
    match mode {
        Some(CommitGate::Block) => refused(&Error::CommitUnchecked(Box::new(error))),
        Some(CommitGate::Report) | None => {
            let error = error.to_string();
            diag!(
                "trurlic: the commit is not checked against the decisions: {}",
                visible(&error)
            );
            ExitCode::SUCCESS
        }
    }
}

/// The refusal `error` states, printed, and its status.
fn refused(error: &Error) -> ExitCode {
    let error = error.to_string();
    diag!("error: {}", visible(&error));
    ExitCode::from(REFUSED)
}
