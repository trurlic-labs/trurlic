use std::path::Path;

use serde_json::Value;

use crate::tools::{BRIEF, ToolError};

use super::{arguments, from_cwd, json};

/// The arguments of `brief` that `trurlic brief` takes as its arguments
/// and flags.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BriefFlags<'a> {
    /// None given is no `files`; each read from the working directory.
    pub(crate) files: &'a [String],
    pub(crate) component: Option<&'a str>,
    pub(crate) depth: Option<&'a str>,
    pub(crate) from_position: Option<usize>,
}

/// `trurlic brief --json`: the `brief` tool, its arguments given as
/// arguments and flags, printed as the tool's JSON, the one form `brief`
/// prints. It writes nothing.
pub(crate) fn brief(cwd: &Path, flags: BriefFlags<'_>) -> Result<(), ToolError> {
    let files = flags.files.iter().map(|file| from_cwd(cwd, file));
    let files = (!flags.files.is_empty()).then(|| Value::from_iter(files));
    json(BRIEF.run(
        cwd,
        &arguments([
            ("files", files),
            ("component", flags.component.map(Value::from)),
            ("depth", flags.depth.map(Value::from)),
            ("from_position", flags.from_position.map(Value::from)),
        ]),
    ))
}
