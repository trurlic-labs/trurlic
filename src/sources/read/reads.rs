//! What a call reads of a tree: the files its walk and its anchors name,
//! read and indexed in parallel, and what the reads give the cache. Every
//! read of a call, of any tree, goes through one [`Reads`], so a file is
//! judged against the same blank sets whichever read takes it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::code::{self, Entry, FileFault, FileKind};
use crate::console::diag;
use crate::git::Held;
use crate::store::{Store, SymbolsKey, read_regular};

use super::cache::Content;
use super::indexer::Indexer;
use super::lexical::Cached;
use super::source::{Sourced, index_bytes, read_and_index};
use super::walk::{self, Probe};

/// What is at each of `paths` in the tree at `root`, `None` where nothing
/// is.
pub(in crate::sources) fn read_paths(
    store: &Store,
    root: &Path,
    paths: BTreeSet<String>,
    reads: &mut Reads,
) -> BTreeMap<String, Option<Entry>> {
    let anchored = paths.iter().map(String::as_str);
    let (mut found, _) = read_tree(store, root, Scope::Anchored, anchored, reads);
    paths
        .into_iter()
        .map(|path| {
            let entry = found.remove(&path);
            (path, entry)
        })
        .collect()
}

/// Which files a gather reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::sources) enum Scope {
    /// Every source the walk of the calling tree took (the reads'), once a
    /// call, the anchored paths, and the manifests above an anchored Rust
    /// file the walk does not take.
    Tree,
    /// The anchored paths alone.
    Anchored,
}

/// What is in the tree at `root` by `scope`, by path, and which paths the
/// walk took. Its cache misses and the keys it read go to `reads`.
pub(in crate::sources) fn read_tree<'a>(
    store: &Store,
    root: &Path,
    scope: Scope,
    anchored: impl Iterator<Item = &'a str>,
    reads: &mut Reads,
) -> (BTreeMap<String, Entry>, BTreeSet<String>) {
    let walked = match scope {
        Scope::Tree => std::mem::take(&mut reads.walked),
        Scope::Anchored => BTreeMap::new(),
    };
    let (mut entries, anchored) = probe_anchored(root, anchored, &walked, scope);
    // clone: the facts tell the files the walk took from those an anchor
    // brought in.
    let walked_paths: BTreeSet<String> = walked.keys().cloned().collect();
    let mut to_read = walked;
    to_read.extend(anchored);
    let to_read: Vec<(String, FileKind)> = to_read.into_iter().collect();
    let cached = Cached {
        store,
        misses: &reads.misses,
    };
    let read = reads.indexer.map(&to_read, |worker, (path, kind)| {
        read_and_index(&cached, worker, (root, path, *kind))
    });
    let read = read.unwrap_or_else(|fault| {
        to_read
            .iter()
            .map(|_| Some(Sourced::Fault(fault)))
            .collect()
    });
    for ((path, kind), read) in to_read.into_iter().zip(read) {
        if let Some(entry) = reads.take(kind, read) {
            entries.insert(path, entry);
        }
    }
    (entries, walked_paths)
}

/// What is at each of `anchored` under `root`: the entries of the
/// directories and of the files no resolver reads, and the files to read,
/// with, for `Scope::Tree`, the manifests above each anchored Rust file
/// the walk does not take, which its crate is read from. For `Scope::Tree`
/// an anchored path that is absent is followed up its directories to the
/// first one something is at, each judged as an anchored path is, so the
/// code tree tells a directory that exists above it from one that does
/// not: at most one judgement a segment of the path.
fn probe_anchored<'a>(
    root: &Path,
    anchored: impl Iterator<Item = &'a str>,
    walked: &BTreeMap<String, FileKind>,
    scope: Scope,
) -> (BTreeMap<String, Entry>, BTreeMap<String, FileKind>) {
    let mut probed = Probed::default();
    for path in anchored {
        let mut next = Some(path);
        while let Some(path) = next {
            next = match (probed.judge(root, path, walked, scope), scope) {
                (Probe::Absent, Scope::Tree) => path.rsplit_once('/').map(|(above, _)| above),
                (Probe::Absent, Scope::Anchored) | (Probe::Directory | Probe::Other, _) => None,
            };
        }
    }
    (probed.entries, probed.to_read)
}

/// What the probes of anchored paths found: the entries of the
/// directories and of the files no resolver reads, and the files to read.
#[derive(Default)]
struct Probed {
    entries: BTreeMap<String, Entry>,
    to_read: BTreeMap<String, FileKind>,
}

impl Probed {
    /// Add what is at `path` under `root`, the walk having taken `walked`,
    /// and give what the probe found.
    fn judge(
        &mut self,
        root: &Path,
        path: &str,
        walked: &BTreeMap<String, FileKind>,
        scope: Scope,
    ) -> Probe {
        let probe = walk::probe(root, path);
        match (probe, FileKind::of(path)) {
            (Probe::Absent, _) => {}
            (Probe::Directory, _) => {
                self.entries.insert(path.to_owned(), Entry::Directory);
            }
            (Probe::Other, Some(kind)) => {
                let outside = kind == FileKind::Rust && !walked.contains_key(path);
                if outside && scope == Scope::Tree {
                    self.to_read.extend(walk::manifests_above(root, path));
                }
                self.to_read.insert(path.to_owned(), kind);
            }
            (Probe::Other, None) => {
                self.entries.insert(path.to_owned(), Entry::Unindexed);
            }
        }
        probe
    }
}

/// What a call's reads share: the calling tree's walk, until its read
/// takes it; the indexer its files are indexed through, which holds the
/// calling tree's blank sets; and what the reads give the cache, the
/// entries it lacked, by key, so two files of one content are one entry,
/// and every key read, which bounds the cache. One call fills it once,
/// with the keys of every tree it read, so a few paths of another worktree
/// never prune the entries of the calling tree.
pub(in crate::sources) struct Reads {
    walked: BTreeMap<String, FileKind>,
    pub(super) indexer: Indexer,
    pub(super) misses: BTreeMap<SymbolsKey, Vec<u8>>,
    live: BTreeSet<SymbolsKey>,
}

impl Reads {
    /// The reads of a call in the tree at `store`'s code root: its walk,
    /// and its headers read for the indexer's blank sets. The one maker of
    /// an indexer, so no file is ever indexed against other sets.
    pub(in crate::sources) fn of_tree(store: &Store) -> Self {
        let root = store.code_root();
        let mut reads = Self {
            walked: walk::tree_sources(root).into_iter().collect(),
            indexer: Indexer::new(),
            misses: BTreeMap::new(),
            live: BTreeSet::new(),
        };
        read_headers(store, &mut reads, root);
        reads
    }

    /// The reads of a call that reads a few files of the tree at `store`'s
    /// code root, of `kinds`, and walks it only where one of them is a C or
    /// C++ file, whose index the tree's headers change: then as
    /// [`Reads::of_tree`].
    pub(in crate::sources) fn of_files(
        store: &Store,
        mut kinds: impl Iterator<Item = FileKind>,
    ) -> Self {
        if kinds.any(FileKind::blanks_macros) {
            return Self::of_tree(store);
        }
        Self {
            walked: BTreeMap::new(),
            indexer: Indexer::new(),
            misses: BTreeMap::new(),
            live: BTreeSet::new(),
        }
    }

    /// Take out of the walk every file the index holds otherwise than the
    /// disk under `root`, or does not hold, as `staged` says, a file inside
    /// a submodule, which the disk stands for, kept; and give the
    /// path and the index's blob of each file the walk would take there
    /// that the index holds otherwise, a file gone from disk among them.
    pub(in crate::sources) fn stage<'s>(
        &mut self,
        root: &Path,
        staged: &'s Held,
    ) -> Vec<(&'s str, &'s str)> {
        self.walked
            .retain(|path, _| staged.holds(path) && !staged.differ.contains_key(path));
        let files = staged.differ.iter().filter_map(|(path, id)| {
            let id = id.as_deref().filter(|_| walk::takes(root, path))?;
            Some((path.as_str(), id))
        });
        files.collect()
    }

    /// The entry of a file of `kind` that `read` gave, the cache entries
    /// it used noted; `None` for a file gone.
    pub(super) fn take(&mut self, kind: FileKind, read: Option<Sourced>) -> Option<Entry> {
        read.map(|read| self.entry(kind, read))
    }

    /// The entry of a file of `kind` that `read` gave, the cache entries it
    /// used noted.
    pub(in crate::sources) fn entry(&mut self, kind: FileKind, read: Sourced) -> Entry {
        let (lines, index) = match read {
            Sourced::Fault(fault) => (None, Err(FileFault::Read(fault))),
            Sourced::Unindexed { lines, fault } => (Some(lines), Err(FileFault::Read(fault))),
            Sourced::Indexed {
                lines,
                indexed,
                index,
                lexed,
            } => {
                for used in std::iter::once(index).chain(lexed) {
                    self.note(used.key, used.miss);
                }
                (Some(lines), (*indexed).map_err(FileFault::Index))
            }
        };
        Entry::File { kind, lines, index }
    }

    fn note(&mut self, key: SymbolsKey, miss: Option<Vec<u8>>) {
        self.live.insert(key);
        if let Some(bytes) = miss {
            self.misses.insert(key, bytes);
        }
    }

    /// The entry of each of `files`, its kind, its path and its bytes,
    /// indexed in parallel through the cache, the entries used noted; a
    /// system that starts no thread leaves each unindexed with its lines.
    pub(in crate::sources) fn index(
        &mut self,
        store: &Store,
        files: &[(FileKind, &str, &[u8])],
    ) -> Vec<Entry> {
        let cached = Cached {
            store,
            misses: &self.misses,
        };
        let indexed = self.indexer.map(files, |worker, (kind, path, bytes)| {
            index_bytes(&cached, worker, (path, *kind), bytes)
        });
        let indexed = indexed.unwrap_or_else(|fault| {
            let unindexed = files
                .iter()
                .map(|(.., bytes)| Sourced::unindexed(bytes, fault));
            unindexed.collect()
        });
        let entries = files.iter().zip(indexed);
        entries
            .map(|((kind, ..), sourced)| self.entry(*kind, sourced))
            .collect()
    }

    /// Write the misses when the exclusive lock is free. A failure costs
    /// the next call a re-index, so it is reported and the call goes on.
    pub(in crate::sources) fn write(&self, store: &Store) {
        if self.misses.is_empty() {
            return;
        }
        let written = store.try_lock().and_then(|lock| match lock {
            Some(lock) => store.write_symbols(&lock, &self.misses, &self.live),
            None => Ok(()),
        });
        if let Err(error) = written {
            diag!("warning: the code index's cache was not written: {error}");
        }
    }
}

/// Read the headers of the tree at `root` that `reads` walked, each in a
/// bounded read and within its kind's size, and give their `#define`s to
/// its indexer as the tree's blank sets. A header that cannot be read
/// gives none, as one that vanished; a system that starts no thread leaves
/// the sets empty, and the files' own reads then fail alike.
fn read_headers(store: &Store, reads: &mut Reads, root: &Path) {
    let headers: Vec<(String, FileKind)> = reads
        .walked
        .iter()
        .filter(|(path, kind)| kind.blanks_macros() && code::is_header(path))
        // clone: the sets name each header by its path apart from the walk.
        .map(|(path, kind)| (path.clone(), *kind))
        .collect();
    let cached = Cached {
        store,
        misses: &reads.misses,
    };
    let read = reads.indexer.map(&headers, |_, (path, kind)| {
        let bytes = read_regular(&root.join(path), kind.max_bytes()).ok()?;
        Some(cached.lexed_or_lex(Content::of(&bytes), &bytes))
    });
    let Ok(read) = read else {
        diag!("warning: the C and C++ macros to blank were not read: no thread started");
        return;
    };
    let mut defines = Vec::with_capacity(read.len());
    for ((path, _), read) in headers.into_iter().zip(read) {
        let Some(found) = read else {
            continue;
        };
        reads.note(found.key, found.miss);
        defines.push((path, found.lexed.into_defines()));
    }
    reads.indexer.take_headers(&defines);
}
