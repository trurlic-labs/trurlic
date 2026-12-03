//! A file's bytes, to show as its text: only a file in a place the walk
//! reaches, of a kind the walk takes or named by an anchor, read through
//! one handle that is the file judged.
//!
//! A path is judged by its real path, its symlinks followed: it must lie
//! under the code root and outside the graph directory, and the walk's own
//! rule must reach it, no hidden name, no private key's name and no
//! directory the walk passes over on the way. An anchor widens the kinds
//! of file served, never the places. Its metadata must say a regular
//! file within the bytes its kind may hold; a frame states the same
//! judgement of its file ([`is_text_given`]), so a page asks for no text
//! the route refuses. The real path is then read through one handle
//! ([`read_regular_nofollow`]), never following a symlink at its last name
//! or waiting on a FIFO, so a symlink or a FIFO put at that name after the
//! judgement is refused. A directory above it swapped for
//! a symlink in between is followed.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::code::{FileKind, MAX_SOURCE_BYTES, ReadFault};
use crate::store::{ReadFailure, Store, read_regular_nofollow};

use super::source::{Unread, unread};
use super::walk::{is_walked_place, tree_wide_kind};

/// Why a file's bytes are not given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unserved {
    /// Nothing is at the path.
    Gone,
    /// It lies outside the code root once its symlinks are followed.
    Outside,
    /// It lies in the graph directory, whose files are the graph's.
    InGraph,
    /// The walk does not reach its place, or passes over its name.
    Unwalked,
    /// Its kind is none the walk takes, and no anchor names it.
    Unlisted,
    /// It is no regular file, larger than its kind's cap, or the file
    /// system refused the read.
    Unread(ReadFault),
}

impl From<Unread> for Unserved {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::Gone => Self::Gone,
            Unread::Faulty(fault) => Self::Unread(fault),
        }
    }
}

impl fmt::Display for Unserved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("names nothing on disk"),
            Self::Outside => f.write_str("leads outside the code root"),
            Self::InGraph => f.write_str("lies in the graph directory"),
            Self::Unwalked => {
                f.write_str("lies where the walk of the code tree does not reach, a hidden name, a private key's name or a skipped directory")
            }
            Self::Unlisted => {
                f.write_str("is of no kind the walk of the code tree takes, and no anchor names it")
            }
            Self::Unread(fault) => fault.fmt(f),
        }
    }
}

/// The bytes of the file at `path` under the code root of `store`, by the
/// rule above; `anchored` are the paths the graph's anchors name.
pub(crate) fn served_bytes<'a>(
    store: &Store,
    anchored: impl Iterator<Item = &'a str>,
    path: &str,
) -> Result<Vec<u8>, Unserved> {
    let (file, max) = served_file(store, anchored, path)?;
    read_regular_nofollow(&file, max).map_err(|failure| unread(failure).into())
}

/// Whether the text of the file at `path` under the code root of `store`
/// is given, by the judgement [`served_bytes`] reads it after: what a
/// frame says of its file, so a reader asks for no text it is refused.
pub(crate) fn is_text_given<'a>(
    store: &Store,
    anchored: impl Iterator<Item = &'a str>,
    path: &str,
) -> bool {
    served_file(store, anchored, path).is_ok()
}

/// The real path of the file at `path` under the code root of `store`,
/// judged by the rule above and as a regular file within the bytes its
/// kind may hold, and those bytes; why its text is not given.
fn served_file<'a>(
    store: &Store,
    mut anchored: impl Iterator<Item = &'a str>,
    path: &str,
) -> Result<(PathBuf, usize), Unserved> {
    let root = real(store.code_root())?;
    let file = real(&root.join(path))?;
    let Ok(relative) = file.strip_prefix(&root) else {
        return Err(Unserved::Outside);
    };
    if file.starts_with(real(store.root())?) {
        return Err(Unserved::InGraph);
    }
    if !is_walked_place(&root, relative) {
        return Err(Unserved::Unwalked);
    }
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if tree_wide_kind(name).is_none() && !anchored.any(|anchor| anchor == path) {
        return Err(Unserved::Unlisted);
    }
    let max = FileKind::of(name).map_or(MAX_SOURCE_BYTES, FileKind::max_bytes);
    let metadata = fs::metadata(&file).map_err(|error| unread(ReadFailure::Io(error)))?;
    if !metadata.is_file() {
        return Err(Unserved::Unread(ReadFault::NotAFile));
    }
    let bytes = metadata.len();
    let max_bytes = u64::try_from(max).unwrap_or(u64::MAX);
    if bytes > max_bytes {
        return Err(Unserved::Unread(ReadFault::TooLarge {
            bytes,
            max: max_bytes,
        }));
    }
    Ok((file, max))
}

/// The path `path` leads to, its symlinks followed.
fn real(path: &Path) -> Result<PathBuf, Unserved> {
    path.canonicalize()
        .map_err(|error| unread(ReadFailure::Io(error)).into())
}
