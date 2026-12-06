//! The code tree, the directory tree of the walked and anchored paths, and
//! what a reader takes in of it: a node's roles, the links between its
//! files, a level, a file's frame with the anchors that lie in it and the
//! imports that resolve to no file, and a search.

mod code_tree;
mod coverage;
mod frame;
mod level;
mod links;
mod node;
mod search;
mod unresolved;

pub(crate) use code_tree::{CodeTree, Node, Shape, address_of};
pub(crate) use coverage::{Coverage, SymbolAnchor};
pub(crate) use frame::{FileDefinition, Impls};
pub(crate) use level::{Level, Sums, Weights};
#[cfg(test)]
pub(crate) use links::Weight;
pub(crate) use search::{Found, Hit, Match};
