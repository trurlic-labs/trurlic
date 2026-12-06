//! The values of the graph's files: the types they are read as, the rules
//! every text and name in them meets, and the limits every file and value
//! is held to. Nothing here touches disk, runs a process or reads the
//! clock but [`Timestamp::now`]. `code` names the store's types from here
//! alone; `lint` and `error` name these and a few verdicts of the parts
//! after it. Every other part of the store depends on this one, never the
//! other way.

mod anchor;
mod hooks;
pub(crate) mod limits;
mod name;
mod ownership;
mod path;
mod proof;
mod quality;
mod schema;
mod text;
mod time;
mod version;

pub(crate) use anchor::{Anchor, AnchorFault, Reach, Test};
pub(crate) use hooks::{CommitGate, Hooks};
pub(crate) use name::NameFault;
pub(in crate::store) use name::name_fault;
pub(in crate::store) use ownership::Ownership;
pub(in crate::store) use path::path_fault;
pub(crate) use path::{CODE_ROOT, PathFault};
pub(crate) use proof::{EdgeRule, Proof, ProofFault, ProofInput, ProofKind, RuleInput, TestInput};
pub(crate) use quality::{DecisionField, Level, Pattern, Quality, WordRange};
pub(crate) use schema::{
    AcceptedText, AcceptedVia, COMPONENTS_DIR, Component, DECISIONS_DIR, Decision,
    PROJECT_COMPONENT, PROJECT_FILE, Project, Removal, RemovalKind, STATE_DIR, STORE_DIR, Status,
    StatusName, Text,
};
pub use schema::{FORMAT_VERSION, Placement};
pub(in crate::store) use text::fault;
pub(crate) use text::{TextFault, TextField, visible, visible_lines};
pub(crate) use time::{Timestamp, TimestampError};
pub(crate) use version::FormatVersion;
