//! What `map`, the page and `status` show of the one code tree of the walk
//! and the anchored paths: a level, what a node is, a file's frame, a
//! search, the decisions a node lists, one decision's anchors, and what
//! the rules that bind find.

mod anchored;
mod frame;
mod level;
mod listed;
mod roles;
mod ruled;
mod search;

pub(crate) use anchored::{
    AnchorDefinition, AnchorReading, MAX_LISTED_DEFINITIONS, Reading, Resolved, TargetKind,
    TestReadings, anchor_readings,
};
pub(crate) use frame::{
    AnchoredDecision, DEFINITION_KINDS, FileDefinition, Frame, ImplBlock, Impls, IndexState,
    LineRange, UnresolvedImport, UnspannedAnchor, VISIBILITIES, frame,
};
pub(crate) use level::{
    Child, DecisionCounts, Definitions, DependencyCounts, Edges, ForbiddenNames, ImportCounts,
    Imports, Level, Lines, MAX_FORBIDDEN_DECISIONS, OutsideEdge, SiblingEdge, Weights, level,
};
pub(crate) use listed::{ListedDecision, NodeDecision, Unlisted, node_decisions};
pub(crate) use roles::{
    CargoTarget, CrateRole, CrateStanding, Dependencies, Dependency, Doc, EndpointKind, FilePlace,
    ModuleRole, NodeKind, Roles,
};
pub(crate) use search::{
    Hit, HitDefinition, HitKind, MAX_QUERY_BYTES, MIN_QUERY_BYTES, Match, Query, QueryFault,
    Search, Window, search,
};

#[cfg(test)]
pub(crate) use frame::frame_in;
#[cfg(test)]
pub(crate) use level::level_in;
#[cfg(test)]
pub(crate) use listed::{Marks, decisions_in};
#[cfg(test)]
pub(crate) use search::search_in;

#[cfg(test)]
mod tests;
