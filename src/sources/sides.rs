//! The code of the two sides of a change, at the paths asked: a blob git
//! holds, a commit's or the index's, read in one bounded `cat-file
//! --batch` for both sides, and a file on disk read without following a
//! symlink at its name, so no side reads a file outside the code root;
//! each indexed through the index's cache by content, so a revision, the
//! index and the work tree are read alike, and which a review reads and
//! does not write: its files are a few of the tree, and the disk's change
//! on every edit. A link, a submodule or an unmerged path is read on no
//! side. Only the paths asked are read: the tree is walked for no other
//! file, unless one asked is a C or C++ file, whose index its tree's
//! headers change ([`Reads::of_files`]).
//!
//! A file taken out of the index and kept on disk ([`DiffFacts::restorable`])
//! is read on both sides by the same reads, `HEAD`'s blob added to the
//! batch, and is no change where the bytes are equal. They are compared
//! raw, and no filter git's configuration names is run: a disk git would
//! clean to `HEAD`'s blob, its line ends rewritten, is a change, and one
//! holding `HEAD`'s very bytes, which git would rewrite on a commit, is
//! none, as no code read on either side differs. A side that cannot be
//! read, a link or a FIFO at the name, or a file past the bound, is a
//! change, never a wait.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use crate::Result;
use crate::code::{CodeFacts, Entry, FileKind, MAX_SOURCE_BYTES, ReadFault, Sides};
use crate::git::renames::{Blobs, blobs};
use crate::git::{DiffFacts, Mode, Side};
use crate::store::{ReadFailure, Store, read_regular_nofollow};

use super::reads::Reads;
use super::source::{Sourced, Unread, unread};

/// The code of both sides of a change, and the paths the change marked
/// whose disk holds `HEAD`'s file again: no change.
pub(crate) struct Reading {
    pub(crate) sides: Sides,
    pub(crate) restored: BTreeSet<String>,
}

/// What one side holds at a path, to read.
#[derive(Clone, Copy)]
pub(super) enum Read<'d> {
    /// A blob, by its id.
    Blob(&'d str),
    /// The file on disk.
    Disk,
}

impl<'d> Read<'d> {
    /// The blob read, by its id; `None` for the disk.
    fn blob(self) -> Option<&'d str> {
        match self {
            Read::Blob(id) => Some(id),
            Read::Disk => None,
        }
    }
}

/// The code of each of `paths`, paths `diff` changed, on both sides of
/// the change, but those whose disk holds `HEAD`'s file again, which are
/// told apart. A path absent from a side, a link, a submodule, an
/// unmerged path, or a blob git names none for, is absent from its facts.
/// Fails when git cannot read the blobs.
pub(crate) fn sides(store: &Store, diff: &DiffFacts, paths: &BTreeSet<&str>) -> Result<Reading> {
    let kinds = paths.iter().filter_map(|path| FileKind::of(path));
    let mut reads = Reads::of_files(store, kinds);
    let changes = diff.paths();
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for (&path, changed) in paths
        .iter()
        .filter_map(|path| Some((path, changes.get(path)?)))
    {
        before.extend(read(changed.before).map(|read| (path, read)));
        after.extend(read(changed.after).map(|read| (path, read)));
    }
    let restorable: Vec<(&str, &str)> = diff.restorable().collect();
    let ids = before
        .iter()
        .chain(&after)
        .filter_map(|(_, read)| read.blob());
    let blobs = read_blobs(store, ids.chain(restorable.iter().map(|(_, id)| *id)))?;
    // The disk of a changed path its sides read again is kept, and only it.
    let (mut disk, mut restored) = (BTreeMap::new(), BTreeSet::new());
    for (path, id) in restorable {
        let Ok(bytes) = on_disk(store, path) else {
            continue;
        };
        if blobs.get(id) == Some(&bytes[..]) {
            restored.insert(path.to_owned());
        } else if paths.contains(path) {
            disk.insert(path, bytes);
        }
    }
    let kept = |(path, _): &(&str, Read<'_>)| !restored.contains(*path);
    before.retain(kept);
    after.retain(kept);
    let mut facts = |files| {
        let entries = entries(store, &mut reads, &blobs, &disk, files);
        CodeFacts::new(entries, BTreeSet::new())
    };
    let sides = Sides {
        before: facts(before),
        after: facts(after),
    };
    Ok(Reading { sides, restored })
}

/// The blobs `ids` name, each once, read in one bounded batch in the
/// repository holding `store`'s code root.
pub(super) fn read_blobs<'i>(store: &Store, ids: impl Iterator<Item = &'i str>) -> Result<Blobs> {
    let ids: BTreeSet<&str> = ids.collect();
    let ids: Vec<String> = ids.into_iter().map(str::to_owned).collect();
    let max = u64::try_from(MAX_SOURCE_BYTES).unwrap_or(u64::MAX);
    blobs(store.code_root(), &ids, max)
}

/// The entry of each of `files`, read from `blobs` or the disk and
/// indexed; a file of a kind no resolver reads is a file alone, one that
/// cannot be read a file with the fault, and one nothing is at no entry.
pub(super) fn entries(
    store: &Store,
    reads: &mut Reads,
    blobs: &Blobs,
    disk: &BTreeMap<&str, Vec<u8>>,
    files: Vec<(&str, Read<'_>)>,
) -> BTreeMap<String, Entry> {
    let mut entries = BTreeMap::new();
    let mut found: Vec<(FileKind, &str, Cow<'_, [u8]>)> = Vec::new();
    for (path, read) in files {
        let Some(kind) = FileKind::of(path) else {
            entries.insert(path.to_owned(), Entry::Unindexed);
            continue;
        };
        match bytes(store, blobs, disk, path, read) {
            Ok(bytes) => found.push((kind, path, bytes)),
            Err(Some(fault)) => {
                let entry = reads.entry(kind, Sourced::Fault(fault));
                entries.insert(path.to_owned(), entry);
            }
            Err(None) => {}
        }
    }
    let files: Vec<(FileKind, &str, &[u8])> = found
        .iter()
        .map(|(kind, path, bytes)| (*kind, *path, &**bytes))
        .collect();
    let indexed = reads.index(store, &files);
    let indexed = files.iter().zip(indexed);
    entries.extend(indexed.map(|((_, path, _), entry)| ((*path).to_owned(), entry)));
    entries
}

/// The bytes `read` names of the file at `path`, from `disk` where it was
/// read there already; the fault that left them unread, or `None` when
/// nothing is there: a blob git names none for, a file gone from disk.
fn bytes<'b>(
    store: &Store,
    blobs: &'b Blobs,
    disk: &'b BTreeMap<&str, Vec<u8>>,
    path: &str,
    read: Read<'_>,
) -> std::result::Result<Cow<'b, [u8]>, Option<ReadFault>> {
    match read {
        Read::Blob(id) => match (blobs.get(id), blobs.size(id)) {
            (Some(bytes), _) => Ok(Cow::Borrowed(bytes)),
            (None, Some(bytes)) => {
                let max = u64::try_from(MAX_SOURCE_BYTES).unwrap_or(u64::MAX);
                Err(Some(ReadFault::TooLarge { bytes, max }))
            }
            (None, None) => Err(None),
        },
        Read::Disk => match disk.get(path) {
            Some(bytes) => Ok(Cow::Borrowed(bytes)),
            None => on_disk(store, path)
                .map(Cow::Owned)
                .map_err(|failure| match unread(failure) {
                    Unread::Gone => None,
                    Unread::Faulty(fault) => Some(fault),
                }),
        },
    }
}

/// The bytes of the file at `path` on disk, a symlink at its name
/// refused and no FIFO waited on, unread past [`MAX_SOURCE_BYTES`].
fn on_disk(store: &Store, path: &str) -> std::result::Result<Vec<u8>, ReadFailure> {
    read_regular_nofollow(&store.code_root().join(path), MAX_SOURCE_BYTES)
}

/// What to read of `side`: a file's blob, or the file on disk; `None`
/// for nothing, a link, a submodule or an unmerged path.
fn read(side: &Side) -> Option<Read<'_>> {
    match side {
        Side::Blob(Mode::File { .. }, id) => Some(Read::Blob(id)),
        Side::Disk(Mode::File { .. }) | Side::Untracked => Some(Read::Disk),
        Side::Absent
        | Side::Blob(Mode::Link | Mode::Submodule, _)
        | Side::Disk(Mode::Link | Mode::Submodule)
        | Side::Unmerged => None,
    }
}
