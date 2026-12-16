mod accept;
mod apply;
mod brief;
mod check;
mod fmt;
mod hook;
mod init;
mod install;
mod map;
mod migrate;
mod placement;
mod review;
mod serve;
mod status;
mod ui;

pub(crate) use accept::accept;
pub(crate) use apply::{apply, apply_schema};
pub(crate) use brief::{BriefFlags, brief};
pub(crate) use check::{check, check_decision};
pub(crate) use fmt::fmt;
pub(crate) use hook::pre_commit;
pub(crate) use init::init;
pub(crate) use install::{InstallError, InstructionFile, Scope, install, uninstall};
#[cfg(test)]
pub(crate) use install::{code_spans, written_texts};
pub(crate) use map::{MapUnit, map};
pub(crate) use migrate::migrate;
pub(crate) use review::{ReviewFlags, ReviewFormat, review};
pub(crate) use serve::serve;
pub(crate) use status::{StatusFlags, status};
pub(crate) use ui::{DEFAULT_PORT, ui};

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::Result;
use crate::console::out;
use crate::store::{STORE_DIR, Store};
use crate::tools::{Argument, Output, ToolError, ToolResult, path_argument, to_value};

/// How a tool's CLI twin prints its result: for a terminal, or as the
/// JSON the tool's call returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Text,
    Json,
}

/// What a tool's CLI twin prints of `outcome`, the tool's result or its
/// refusal: `print` for a terminal, the text the call returns under
/// `--json`, its refusal included. A refusal fails the command either way,
/// and `cli` prints its message on stderr.
fn answer<O: Output>(
    outcome: std::result::Result<O, ToolError>,
    format: Format,
    print: impl FnOnce(&O) -> Result<()>,
) -> std::result::Result<(), ToolError> {
    match format {
        Format::Json => json(outcome),
        Format::Text => Ok(print(&outcome?)?),
    }
}

/// The text a tool's call returns of `outcome`, its result or its
/// refusal, printed: what a command prints under `--json`. A refusal fails
/// the command, and `cli` prints its message on stderr.
fn json<O: Output>(
    outcome: std::result::Result<O, ToolError>,
) -> std::result::Result<(), ToolError> {
    out!("{}", fitted(&outcome).text())?;
    outcome.map(drop)
}

/// The text a tool's call returns of `outcome`, its result or its refusal,
/// fitted to the result budget: what [`json`] prints, and what the UI's
/// server answers for the same arguments, so the two cannot differ.
fn fitted<O: Output>(outcome: &std::result::Result<O, ToolError>) -> ToolResult {
    match outcome {
        Ok(result) => ToolResult::structured(to_value(result)),
        Err(refusal) => ToolResult::refusal(refusal),
    }
}

/// The arguments a call takes of `fields`, each key with its value, one
/// with none left out: a command's flags as its tool reads them.
fn arguments<const N: usize>(fields: [(&str, Option<Value>); N]) -> Map<String, Value> {
    let given = fields.into_iter();
    given
        .filter_map(|(key, value)| Some((key.to_owned(), value?)))
        .collect()
}

/// `path`, the path a command is given for the argument `name`, as its
/// tool reads it: joined to the working directory `cwd`, as git reads a
/// path, then the path from `code_root` it names ([`path_argument`]).
/// `None` where none is given.
fn from_cwd(
    code_root: &Path,
    cwd: &Path,
    name: &str,
    path: Option<&Path>,
) -> std::result::Result<Option<Value>, ToolError> {
    let read = path.map(|path| path_argument(code_root, cwd, path, Argument::from(name)));
    Ok(read.transpose()?.map(Value::from))
}

/// `paths`, the paths a command is given for the list argument `name`,
/// each read as [`from_cwd`] reads a path; `None` where none is given.
fn list_from_cwd(
    code_root: &Path,
    cwd: &Path,
    name: &str,
    paths: &[PathBuf],
) -> std::result::Result<Option<Value>, ToolError> {
    if paths.is_empty() {
        return Ok(None);
    }
    let each = paths.iter().enumerate().map(|(index, path)| {
        let argument = Argument::from(name).item(index);
        path_argument(code_root, cwd, path, argument).map(Value::from)
    });
    each.collect::<std::result::Result<Value, _>>().map(Some)
}

/// Whether a mutating command should preview its plan or actually write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DryRun {
    Yes,
    No,
}

/// The graph directory as a message names it: `.trurlic/` when it is the
/// code root's own, else its path, since a tree that reaches the graph
/// through a symlink or a linked worktree holds no such directory.
fn graph_name(store: &Store) -> String {
    if store.is_local() {
        format!("{STORE_DIR}/")
    } else {
        format!("{}/", store.root().display())
    }
}
