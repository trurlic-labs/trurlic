//! The `map` tool: its spec, its arguments, and the handler that reads a
//! level of the code tree and cuts the page asked for.

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::sources;
use crate::store::{ProjectState, Store};
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{Address, Text};
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields};

use super::page::{Page, page};

pub(crate) static MAP: ToolSpec<MapArgs, Page> = ToolSpec {
    name: "map",
    title: "Map",
    description: "One level of the code tree, paged.",
    destructive: Destructive::No,
    access: Access::Read(map),
};

/// The arguments of `map`, and the argument and flag of `trurlic map`.
#[derive(Debug)]
pub(crate) struct MapArgs {
    node: Option<String>,
    from: Option<String>,
}

/// The most bytes an address argument holds: an address a page lists
/// takes no more raw bytes than its JSON escape, which the page holds
/// within the result budget.
pub(in crate::tools) const MAX_ADDRESS_BYTES: usize = MAX_TOOL_RESULT_BYTES;

impl Args for MapArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let node = Address {
            max_bytes: MAX_ADDRESS_BYTES,
            code_root: fields.code_root(),
        };
        Self {
            node: fields.optional(
                "node",
                "The address of the node whose children to list: its path from the code root, \
                 as a level gives it, or the absolute path under it, `.` for the code root, \
                 which it lists without it.",
                &node,
            ),
            from: fields.optional(
                "from",
                "The address of the first child to list: a previous page's `next`.",
                &Text {
                    max_bytes: MAX_ADDRESS_BYTES,
                },
            ),
        }
    }
}

/// The page of the level below `arguments.node` that starts at
/// `arguments.from`.
fn map(store: &Store, state: &ProjectState, arguments: MapArgs) -> Outcome<Page> {
    let MapArgs { node, from } = arguments;
    let page = sources::level(store, state, node.as_deref(), |level| {
        page(level, from.as_deref())
    });
    page.map_err(|no| no_node(no.address))?
}

/// The refusal of `address`, which names no node of the code tree.
pub(super) fn no_node(address: &str) -> ToolError {
    let message =
        format!("`{address}` is no node of the code tree: a level gives each node's address");
    ToolError::invalid("node", message)
}
