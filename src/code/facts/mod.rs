//! Facts over a whole tree of indexes, which no one file's index states:
//! which crate holds each file, which files are test code whole, what an
//! anchor names in the tree, and the code tree, the directory tree of the
//! walked and anchored paths, with each node's roles and the links between
//! its files, read a level at a time and each node by its path, a file's
//! definitions and where anchors lie in it, a search of its paths, and a
//! rule over its edges judged.
//! Each is made from what the shell hands in ([`CodeFacts`]), after every
//! file's own index, so a file's cached index stays a function of its
//! kind and bytes alone.

mod code_facts;
mod coverage;
mod crate_graph;
mod crates;
mod definitions;
mod editions;
mod entry;
mod frame;
mod globs;
mod held;
mod imports;
mod judge;
mod level;
mod links;
mod macros;
mod modules;
mod names;
mod node;
mod packages;
mod path;
mod places;
mod reading;
mod roles;
mod rule;
mod search;
mod targets;
mod tree;
mod twins;
mod unresolved;
mod walk;

pub(crate) use code_facts::Target;
pub(crate) use code_facts::{Code, CodeFacts, Resolution, Sides};
pub(crate) use coverage::{Coverage, SymbolAnchor};
pub(crate) use crate_graph::{Crate, Edge, Endpoint, Standing};
pub(crate) use crates::MANIFEST;
pub(crate) use definitions::Member;
pub(crate) use entry::{Entry, FileFault, ReadFault};
pub(crate) use frame::{FileDefinition, Impls};
pub(crate) use judge::Judge;
pub(crate) use level::{Level, Weights};
#[cfg(test)]
pub(crate) use links::Weight;
pub(crate) use places::{Module, Unresolved};
pub(crate) use rule::RuleEntries;
pub(crate) use search::{Found, Hit, Match};
pub(crate) use tree::{CodeTree, Node, Shape, address_of};
