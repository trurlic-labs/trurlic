//! The tool layer: each tool's arguments, handler and result, known to no
//! surface. A surface, the MCP server, a CLI command or the UI's server,
//! finds a tool here and calls it with the directory it serves; it gets
//! back the tool's typed result, or a [`ToolResult`] already fitted to the
//! result budget, and carries it in its own envelope. The layer speaks no
//! JSON-RPC and no HTTP, and builds neither MCP's result envelope nor its
//! tool listing. It also holds the results no tool returns, which a
//! command builds from facts it gathers and fits as a tool's: [`check`]'s
//! verdict, and the change stamp ([`stamp`]); and a file's text by a
//! window of lines ([`text`]), a tool no MCP client lists.

mod accept;
mod apply;
mod brief;
pub(crate) mod check;
mod gate;
mod map;
mod message;
mod paging;
mod part;
mod registry;
mod result;
mod review;
pub(crate) mod shell;
mod spec;
mod stamp;
mod status;
#[cfg(test)]
pub(crate) mod testing;
mod text;
mod truncate;

pub(crate) use accept::{
    ACCEPT, Accepted, Done, Form, GivenArgs, Owner, Reply, Unasked, Via, given,
};
#[cfg(test)]
pub(crate) use accept::{Choice, FormAnswer};
pub(crate) use apply::{
    APPLY, AcceptedChange, Answer, Change, Collisions, Duplicates, SharedAnchor,
};
pub(crate) use brief::{BRIEF, depth_names};
pub(crate) use gate::{Unjudged, gate};
pub(crate) use map::{DECISIONS, FRAME, MAP, SEARCH};
pub(crate) use message::Argument;
pub(crate) use registry::{TOOLS, listed};
pub(crate) use result::{ResultKind, ToolError, ToolResult};
pub(crate) use review::{
    AcceptedItem, DependentItem, FileItem, HunkItem, LeftOutCause, REVIEW, ReviewReport,
    ReviewSummary, RevisionItem, TouchItem, TouchedItem, UncoveredItem, full_review,
    review_sections,
};
#[cfg(test)]
pub(crate) use spec::result_schema;
pub(crate) use spec::{Destructive, Output, Tool, input_schema, parsed, path_argument, to_value};
pub(crate) use stamp::{GitFacts, Stamp, StampArgs, stamp};
pub(crate) use status::{
    AcceptedText, AnchorCounts, AnchorItem, ComponentItem, Cut, Group, GroupCounts, JudgmentItem,
    LintItem, OriginCount, PAIRS_MORE, PairCounts, Part, PatternCounts, QualityCounts, QueueCounts,
    QueueItem, Report, RuleCounts, RulesItem, STATUS, StatedProof, WholeDecision, section_names,
};
pub(crate) use text::TEXT;
