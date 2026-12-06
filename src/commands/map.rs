use std::path::Path;

use serde_json::Value;

use crate::tools::{DECISIONS, FRAME, MAP, SEARCH, ToolError};

use super::{arguments, from_cwd, json};

/// What `trurlic map` prints, by the argument or flag that names it, with
/// where its page starts. An address is read from the working directory,
/// `.` naming it; `from`, a page's `next`, is the address as a page gives
/// it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum MapUnit<'a> {
    /// The level below the node at an address, the code root's for `None`,
    /// from the child at an address.
    Level {
        node: Option<&'a str>,
        from: Option<&'a str>,
    },
    /// The decisions at and under the node at an address, every decision
    /// for `None`, from a position.
    Decisions {
        node: Option<&'a str>,
        from: Option<usize>,
    },
    /// The frame of the file at an address, from a position.
    Frame { file: &'a str, from: Option<usize> },
    /// The hits of a query, from a position.
    Search { query: &'a str, from: Option<usize> },
}

/// `trurlic map --json`: the `map` tool of `unit`, printed as the tool's
/// JSON, the one form a reader of the code tree has. It writes nothing but
/// the code index's cache, and runs git only for what the walk passes
/// over.
pub(crate) fn map(cwd: &Path, unit: MapUnit<'_>) -> Result<(), ToolError> {
    match unit {
        MapUnit::Level { node, from } => {
            let node = node.map(|node| from_cwd(cwd, node));
            json(MAP.run(
                cwd,
                &arguments([("node", node), ("from", from.map(Value::from))]),
            ))
        }
        MapUnit::Decisions { node, from } => {
            let node = node.map(|node| from_cwd(cwd, node));
            json(DECISIONS.run(
                cwd,
                &arguments([("node", node), ("from_position", from.map(Value::from))]),
            ))
        }
        MapUnit::Frame { file, from } => {
            let file = Some(from_cwd(cwd, file));
            json(FRAME.run(
                cwd,
                &arguments([("file", file), ("from_position", from.map(Value::from))]),
            ))
        }
        MapUnit::Search { query, from } => {
            let query = Some(Value::from(query));
            json(SEARCH.run(
                cwd,
                &arguments([("query", query), ("from_position", from.map(Value::from))]),
            ))
        }
    }
}
