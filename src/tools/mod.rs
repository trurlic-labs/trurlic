//! The tool layer: each tool's arguments, handler and result, known to no
//! surface. A surface, the MCP server or a CLI command, finds a tool here
//! and calls it with the directory it serves; it gets back the tool's
//! typed result, or a [`ToolResult`] already fitted to the result budget,
//! and carries it in its own envelope. The layer speaks no JSON-RPC and
//! builds neither MCP's result envelope nor its tool listing. It also
//! holds [`check`]'s verdict, a result no tool returns, which `trurlic
//! check` prints fitted as a tool's.

mod apply;
pub(crate) mod check;
mod handwritten;
mod map;
mod paging;
mod registry;
mod result;
mod spec;
mod status;
#[cfg(test)]
mod testing;
mod truncate;

pub(crate) use apply::{APPLY, Answer, Duplicates};
pub(crate) use map::{FRAME, MAP, SEARCH};
pub(crate) use registry::{TOOLS, Tool};
pub(crate) use result::{ResultKind, ToolError, ToolResult};
pub(crate) use spec::{Destructive, Output, to_value};
pub(crate) use status::{
    AcceptedText, AnchorCounts, Cut, LintItem, OriginCount, PAIRS_MORE, PairCounts, Part,
    PatternCounts, QualityCounts, QueueCounts, QueueItem, Report, STATUS, WholeDecision,
    section_names,
};
