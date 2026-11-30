use std::path::Path;

use crate::console::{diag, out};
use crate::discovery::discover;
use crate::store::Store;
use crate::tools::ToolError;
use crate::tools::check::{self, Verdict};
use crate::{Error, Result};

use super::{Format, graph_name, json, placement};

/// `trurlic check`: every issue of the graph and of its placement as an
/// error, and a `[quality]` pattern that does not compile, which would
/// refuse every write; every file not in canonical form as a warning; and
/// the anchor findings, with the other worktrees asked: a stale, malformed
/// or ambiguous anchor as an error, an unverified or weak one, and another
/// worktree that went unread, as a warning, a pending or planned one as a
/// note. Fails when there is an error; a file that only needs `trurlic
/// fmt` does not fail it, since a hand edit is a legal write. It says the graph is
/// consistent only when it printed nothing.
///
/// The placement is held to what git says of the directory that holds the
/// graph: a tracked graph is in a work tree whose git tracks it and
/// ignores none of its files; a shared one is tracked by no git, and in a
/// work tree it is the main worktree's graph, beside which no worktree
/// carries another. A shared graph's history is reported too: a leftover
/// index lock, which refuses every write, fails it; graph files not
/// committed, or no repository, are warnings the next write mends.
///
/// The verdict is gathered once and printed in `format`: a line per item
/// for a terminal, or under `--json` the page of it from `from`, fitted as
/// a tool's result, a failure to gather it as a refusal's JSON. Either way
/// it fails on an error.
pub(crate) fn check(
    cwd: &Path,
    format: Format,
    from: Option<usize>,
) -> std::result::Result<(), ToolError> {
    let gathered = gather(cwd).map_err(ToolError::from);
    let errors = gathered
        .as_ref()
        .map_or(0, |(_, verdict)| verdict.counts().errors);
    match format {
        Format::Text => {
            let (store, verdict) = gathered?;
            print(&store, &verdict)?;
        }
        Format::Json => json(gathered.and_then(|(_, verdict)| check::page(verdict, from)))?,
    }
    if errors > 0 {
        return Err(Error::CheckFailed(errors).into());
    }
    Ok(())
}

/// The store found from `cwd` and what `check` finds of its graph, with
/// the placement facts git gives of it.
fn gather(cwd: &Path) -> Result<(Store, Verdict)> {
    let store = discover(cwd)?;
    let state = store.load_state()?;
    let facts = placement::facts(&store)?;
    let verdict = check::verdict(&store, &state, &facts)?;
    Ok((store, verdict))
}

/// Each line of `verdict`, labelled with its severity, on stderr; on
/// stdout that the graph of `store` is consistent when there is none.
fn print(store: &Store, verdict: &Verdict) -> Result<()> {
    let mut lines = verdict.lines().peekable();
    if lines.peek().is_none() {
        out!("{} is consistent", graph_name(store))?;
    }
    for (severity, line) in lines {
        diag!("  {}: {line}", severity.as_str());
    }
    Ok(())
}
