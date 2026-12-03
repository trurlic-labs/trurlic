//! The code tree of a side git holds, the index's or a commit's: the
//! staged side is the one a commit's rules are judged on, and a review
//! reads a range's side after alike. The staged side is the walk of the
//! disk, the index's blob read in place of each file git does not see the
//! disk hold, a file gone from disk or marked skip-worktree or
//! assume-unchanged among them, and no file a commit of the index leaves
//! out, an ignored one or an intent-to-add entry. Inside a
//! `pre-commit` hook the index is the commit's (`git::staged_change`), so an
//! edit left unstaged changes no result. The blobs are read in one
//! bounded `cat-file` batch and every file is indexed through the cache by
//! content, as the walk's files are. The blank sets of C and C++ files
//! come from the disk's headers, so a header whose staged macros differ
//! from its disk indexes a C file as its disk does.

use std::collections::BTreeMap;

use crate::code::CodeFacts;
use crate::git::renames::Blobs;
use crate::store::Store;

use super::reads::{Reads, Scope, read_tree};
use super::sides::{Read, entries};

/// The facts of a side's tree: the walk `reads` holds, with each of
/// `held`, a file and the blob the side holds in place of the disk's, read
/// from `blobs`, and the paths of `anchored`.
pub(super) fn side_facts<'a, P: AsRef<str>>(
    store: &Store,
    reads: &mut Reads,
    held: &[(P, P)],
    blobs: &Blobs,
    anchored: impl Iterator<Item = &'a str>,
) -> CodeFacts {
    let root = store.code_root();
    let (mut entries_read, mut walked) = read_tree(store, root, Scope::Tree, anchored, reads);
    let files = held
        .iter()
        .map(|(path, id)| (path.as_ref(), Read::Blob(id.as_ref())));
    let from_held = entries(store, reads, blobs, &BTreeMap::new(), files.collect());
    walked.extend(held.iter().map(|(path, _)| path.as_ref().to_owned()));
    entries_read.extend(from_held);
    CodeFacts::new(entries_read, walked)
}
