use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::tools::{BRIEF, ToolError};

use super::{arguments, json, list_from_cwd};

/// The arguments of `brief` that `trurlic brief` takes as its arguments
/// and flags.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BriefFlags<'a> {
    /// None given is no `files`; each read from the working directory.
    pub(crate) files: &'a [PathBuf],
    pub(crate) component: Option<&'a str>,
    pub(crate) depth: Option<&'a str>,
    pub(crate) from_position: Option<usize>,
}

/// `trurlic brief --json`: the `brief` tool, its arguments given as
/// arguments and flags, printed as the tool's JSON, the one form `brief`
/// prints. It writes nothing.
pub(crate) fn brief(cwd: &Path, flags: BriefFlags<'_>) -> Result<(), ToolError> {
    json(BRIEF.run_under(cwd, |code_root| {
        let files = list_from_cwd(code_root, cwd, "files", flags.files)?;
        Ok(arguments([
            ("files", files),
            ("component", flags.component.map(Value::from)),
            ("depth", flags.depth.map(Value::from)),
            ("from_position", flags.from_position.map(Value::from)),
        ]))
    }))
}
