//! What the holders of a tree's modules define and bind, its macros and
//! the first steps its editions read apart included, and where each path
//! a file writes leads ([`Resolver`]): to a file for an edge
//! (`resolver.rs`), to a node for a rule (`reading.rs`).

mod editions;
mod extern_prelude;
mod globs;
mod held;
mod macros;
mod modules;
mod reading;
mod resolver;
mod twins;

pub(in crate::code::facts) use editions::{FirstRead, first_reads};
pub(in crate::code::facts) use held::{HeldNames, Reads};
pub(in crate::code::facts) use macros::Invoked;
pub(in crate::code::facts) use modules::{Modules, TargetWalk};
pub(in crate::code::facts) use reading::{Named, NamedNode};
pub(in crate::code::facts) use resolver::{FileEdge, Reader, Resolver, StepKey, file_edges};
