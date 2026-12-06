use std::path::Path;

use serde_json::{Map, Value};

use crate::console::{diag, out};
use crate::discovery::discover;
use crate::store::{Store, visible_lines};
use crate::tools::check::{self, CheckArgs, CheckPage, DecisionArgs, DecisionCheck, Verdict};
use crate::tools::{ToolError, parsed};
use crate::{Error, Result};

use super::{Format, arguments, graph_name, json, placement};

/// `trurlic check`: every issue of the graph and of its placement as an
/// error, and a `[quality]` pattern that does not compile, which would
/// refuse every write; every file not in canonical form as a warning; and
/// the anchor findings, with the other worktrees asked: a stale, malformed
/// or ambiguous anchor as an error, an unverified or weak one, and another
/// worktree that went unread, as a warning, a pending one, or a missing
/// one of a decision never accepted, unresolved, as a note; and what the rules the decisions hold find: of the rule that
/// governs a decision ever accepted, a name that breaks it and an entry
/// that holds no file the walk takes as an error, its undecided names as a warning, and
/// all else a rule finds as a note. Fails when there is an error; a file that only needs `trurlic
/// fmt` does not fail it, since a hand edit is a legal write. It says the graph is
/// consistent only when it printed nothing.
///
/// The placement is held to what git says of the directory that holds the
/// graph: a tracked graph is in a work tree whose git tracks it and
/// ignores none of its files; a shared one is tracked by no git, and in a
/// work tree it is the main worktree's graph, beside which no worktree
/// carries another. A shared graph's history is reported too: a leftover
/// lock of its index, `HEAD` or branch, or a history commit that waits,
/// each of which
/// refuses every write, fails it, and so does an accepted text a hand edit
/// wrote since the last `accept`; graph files not committed, or no
/// repository, are warnings the next write mends.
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
    let errors = match format {
        Format::Text => {
            let store = discover(cwd)?;
            let verdict = gather(&store)?;
            print(&store, &verdict)?;
            verdict.counts().errors
        }
        Format::Json => {
            let page = json_page(cwd, &arguments([("from_position", from.map(Value::from))]));
            let errors = page.as_ref().map_or(0, CheckPage::errors);
            json(page)?;
            errors
        }
    };
    if errors > 0 {
        return Err(Error::CheckFailed(errors).into());
    }
    Ok(())
}

/// The page of `check --json` that `arguments` name, of the graph found
/// from `cwd`, as a tool call takes its steps: the store found, the
/// arguments parsed, then the verdict gathered. What the command prints
/// and the UI's server answers.
pub(super) fn json_page(
    cwd: &Path,
    arguments: &Map<String, Value>,
) -> std::result::Result<CheckPage, ToolError> {
    let store = discover(cwd)?;
    let CheckArgs { from_position } = parsed(arguments)?;
    check::page(gather(&store)?, from_position)
}

/// `trurlic check --json --decision <name>`: the anchor findings of that
/// one decision as JSON, an unknown name or a failure to gather them as a
/// refusal's JSON. It fails when one of them is an error.
pub(crate) fn check_decision(cwd: &Path, name: &str) -> std::result::Result<(), ToolError> {
    let result = decision_json(cwd, &arguments([("decision", Some(Value::from(name)))]));
    let errors = result.as_ref().map_or(0, DecisionCheck::errors);
    json(result)?;
    if errors > 0 {
        return Err(Error::CheckFailed(errors).into());
    }
    Ok(())
}

/// The anchor findings of the decision `arguments` name, of the graph
/// found from `cwd`, as [`json_page`] takes its steps: what the command
/// prints and the UI's server answers.
pub(super) fn decision_json(
    cwd: &Path,
    arguments: &Map<String, Value>,
) -> std::result::Result<DecisionCheck, ToolError> {
    let store = discover(cwd)?;
    let DecisionArgs { decision } = parsed(arguments)?;
    let state = store.load_state()?;
    check::decision_check(&store, &state, &decision)
}

/// What `check` finds of the graph of `store`, with the placement facts
/// git gives of it.
fn gather(store: &Store) -> Result<Verdict> {
    let state = store.load_state()?;
    let facts = placement::facts(store)?;
    check::verdict(store, &state, &facts)
}

/// Each line of `verdict`, labelled with its severity, on stderr; on
/// stdout that the graph of `store` is consistent when there is none.
fn print(store: &Store, verdict: &Verdict) -> Result<()> {
    let mut lines = verdict.lines().peekable();
    if lines.peek().is_none() {
        out!("{} is consistent", graph_name(store))?;
    }
    for (severity, line) in lines {
        diag!("  {}: {}", severity.as_str(), visible_lines(&line));
    }
    Ok(())
}
