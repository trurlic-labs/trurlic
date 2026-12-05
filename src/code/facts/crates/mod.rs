//! What a tree's Cargo manifests state: which directory each file's crate
//! is, the roots of each package's targets, the crates and their edges,
//! and the crates a path may lead out of its own crate with.

mod crate_graph;
mod layout;
mod packages;
mod targets;

pub(crate) use crate_graph::{Crate, Edge, Endpoint, Standing};
pub(in crate::code::facts) use crate_graph::{Required, crates, editions};
pub(crate) use layout::MANIFEST;
pub(in crate::code::facts) use layout::{Crates, Files};
pub(in crate::code::facts) use packages::{Packages, is_judged};
pub(in crate::code::facts) use targets::{Root, Roots};
