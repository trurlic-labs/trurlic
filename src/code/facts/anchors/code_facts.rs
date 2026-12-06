//! The code facts of one tree, which the shell gathers and hands in as
//! data (`entry.rs`): each path with what was found there, the paths the
//! walk took and those it reached and did not take, and the files test
//! code whole. What an anchor names in them is `resolution.rs`'s.

use std::collections::{BTreeMap, BTreeSet};

use super::entry::Entry;
use crate::code::facts::crates::{Crates, Files};
use crate::code::facts::modules::test_files;
use crate::code::index::{Definition, FileIndex, FileKind, Role, Scopes};

/// The code facts of the two sides of a change, each of the paths read of
/// it: the side before and the side after.
#[derive(Debug)]
pub(crate) struct Sides {
    pub(crate) before: CodeFacts,
    pub(crate) after: CodeFacts,
}

/// The entries of one tree by path, `/`-separated from its root, and the
/// files that are test code whole.
///
/// The tree's own facts, its crates and test files, come from the files
/// the walk takes alone, built once. A file indexed only because an
/// anchor names it is read against those and the manifests on its own
/// path, which govern no walked file, and adds nothing any other file is
/// read against, so what an anchor resolves to never depends on which
/// other anchors there are.
#[derive(Debug)]
pub(crate) struct CodeFacts {
    pub(in crate::code::facts) entries: BTreeMap<String, Entry>,
    test_files: BTreeSet<String>,
    /// The paths the walk took, which a count over the tree and the code
    /// tree read.
    pub(in crate::code::facts) walked: BTreeSet<String>,
    /// The paths of the files the walk reached and did not take, which
    /// the code tree lists and nothing reads.
    pub(in crate::code::facts) untaken: BTreeSet<String>,
}

/// The kind and index of `entry`, when it is a file with an index.
pub(super) fn indexed(entry: &Entry) -> Option<(FileKind, &FileIndex)> {
    match entry {
        Entry::File {
            kind,
            index: Ok(index),
            ..
        } => Some((*kind, index)),
        Entry::File { index: Err(_), .. }
        | Entry::Directory
        | Entry::Unreached
        | Entry::Unindexed => None,
    }
}

/// The indexed files of `entries`, those `walked` holds apart from the
/// rest: the tree's files and those an anchor brought.
fn split<'i>(
    entries: &'i BTreeMap<String, Entry>,
    walked: &BTreeSet<String>,
) -> (Files<'i>, Files<'i>) {
    entries
        .iter()
        .filter_map(|(path, entry)| Some((path.as_str(), indexed(entry)?)))
        .partition(|(path, _)| walked.contains(*path))
}

impl CodeFacts {
    /// The facts of `entries`, which hold every path an anchor to be
    /// resolved names, every file of `walked` (the tree's sources and
    /// manifests) and the manifests above each anchored Rust file outside
    /// them: a path absent from them is missing.
    pub(crate) fn new(entries: BTreeMap<String, Entry>, walked: BTreeSet<String>) -> Self {
        let (tree, outside) = split(&entries, &walked);
        let paths = || entries.keys().map(String::as_str);
        let is_walked = |path: &&str| walked.contains(*path);
        let crates = Crates::of(paths().filter(is_walked), paths().filter(|p| !is_walked(p)));
        let test_files: BTreeSet<String> = test_files(&tree, &outside, &crates)
            .into_iter()
            .map(str::to_owned)
            .collect();
        Self {
            entries,
            test_files,
            walked,
            untaken: BTreeSet::new(),
        }
    }

    /// These facts, with `untaken` the files the walk reached and did not
    /// take.
    pub(crate) fn reaching(self, untaken: BTreeSet<String>) -> Self {
        Self { untaken, ..self }
    }

    /// The facts of `read`, paths of another tree read there with what was
    /// found, `None` where nothing was: each read against this tree's
    /// crates and module declarations, which stand in for that tree's, so
    /// no walk of it is needed. Only the read paths are in the facts, and
    /// none is walked.
    pub(crate) fn beside(&self, read: &BTreeMap<String, Option<Entry>>) -> Self {
        let entries: BTreeMap<String, Entry> = read
            .iter()
            // clone: the facts own what was read; the paths also mask this tree's.
            .filter_map(|(path, entry)| Some((path.clone(), entry.clone()?)))
            .collect();
        let still = |path: &&String| self.walked.contains(*path) && !read.contains_key(*path);
        let tree: Files<'_> = self
            .entries
            .iter()
            .filter(|(path, _)| still(path))
            .filter_map(|(path, entry)| Some((path.as_str(), indexed(entry)?)))
            .collect();
        let outside: Files<'_> = entries
            .iter()
            .filter_map(|(path, entry)| Some((path.as_str(), indexed(entry)?)))
            .collect();
        let walked = self.entries.keys().filter(still).map(String::as_str);
        let crates = Crates::of(walked, entries.keys().map(String::as_str));
        let test_files = test_files(&tree, &outside, &crates)
            .into_iter()
            .filter(|path| entries.contains_key(*path))
            .map(str::to_owned)
            .collect();
        Self {
            entries,
            test_files,
            walked: BTreeSet::new(),
            untaken: BTreeSet::new(),
        }
    }

    /// Every definition of the tree's indexed files, with its file, the
    /// scopes its path is walked through, and its role in the tree: test
    /// code when its file is.
    pub(crate) fn definitions(
        &self,
    ) -> impl Iterator<Item = (&str, Scopes<'_>, &Definition, Role)> {
        self.entries.iter().flat_map(move |(path, entry)| {
            let index = indexed(entry).map(|(_, index)| index);
            let file_role = self.file_role(path);
            index
                .map_or(&[][..], |index| &index.definitions)
                .iter()
                .filter_map(move |definition| {
                    Some((
                        path.as_str(),
                        Scopes(&index?.scopes),
                        definition,
                        definition.role.or(file_role),
                    ))
                })
        })
    }

    /// Whether the file at `path` has an index that holds a definition.
    pub(crate) fn defines_anything(&self, path: &str) -> bool {
        self.entries
            .get(path)
            .and_then(indexed)
            .is_some_and(|(_, index)| !index.definitions.is_empty())
    }

    /// `Test` for a file these facts hold as test code whole.
    pub(in crate::code::facts) fn file_role(&self, path: &str) -> Role {
        match self.test_files.contains(path) {
            true => Role::Test,
            false => Role::Code,
        }
    }
}
