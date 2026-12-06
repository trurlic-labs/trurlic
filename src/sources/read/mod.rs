//! What a call reads of a tree: the walk of the code root, each file's
//! bounded read and its index, from the index's cache or on the indexer's
//! threads, the files of git's history, and a file's bytes to show as its
//! text.

mod blobs;
mod cache;
mod indexer;
mod lexical;
mod reads;
mod source;
mod text;
mod walk;

pub(in crate::sources) use blobs::Blobs;
pub(in crate::sources) use reads::{Reads, Scope, read_paths, read_tree};
pub(in crate::sources) use source::{Sourced, Unread, unread};
pub(crate) use text::{is_text_given, served_bytes};
pub(in crate::sources) use walk::is_walked_place;
pub(crate) use walk::{IgnoredPath, ignored_paths, is_absent, tree_sources};

#[cfg(test)]
mod tests;
