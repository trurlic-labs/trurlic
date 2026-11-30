//! A file's bytes, to show as its text: only a file in a place the walk
//! reaches, of a kind the walk takes or named by an anchor, read through
//! one handle that is the file judged.
//!
//! A path is judged by its real path, its symlinks followed: it must lie
//! under the code root and outside the graph directory, and the walk's own
//! rule must reach it, no hidden name and no directory the walk passes
//! over on the way. An anchor widens the kinds of file served, never the
//! places. The real path is then looked at without following a symlink,
//! opened, and read only when the open handle is that regular file, so a
//! path swapped between the judgement and the read is refused.

use std::fmt;
use std::fs::{self, File, Metadata};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use crate::code::{FileKind, MAX_SOURCE_BYTES, ReadFault};
use crate::store::Store;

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
    /// The walk does not reach its place.
    Unwalked,
    /// Its kind is none the walk takes, and no anchor names it.
    Unlisted,
    /// The file opened is not the one judged: the path changed between.
    Swapped,
    /// It is no regular file, larger than its kind's cap, or the file
    /// system refused the read.
    Unread(ReadFault),
}

impl fmt::Display for Unserved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("names nothing on disk"),
            Self::Outside => f.write_str("leads outside the code root"),
            Self::InGraph => f.write_str("lies in the graph directory"),
            Self::Unwalked => {
                f.write_str("lies where the walk of the code tree does not reach, a hidden name or a skipped directory")
            }
            Self::Unlisted => {
                f.write_str("is of no kind the walk of the code tree takes, and no anchor names it")
            }
            Self::Swapped => f.write_str("changed while it was read"),
            Self::Unread(fault) => fault.fmt(f),
        }
    }
}

/// The bytes of the file at `path` under the code root of `store`, by the
/// rule above; `anchored` are the paths the graph's anchors name.
pub(crate) fn served_bytes<'a>(
    store: &Store,
    mut anchored: impl Iterator<Item = &'a str>,
    path: &str,
) -> Result<Vec<u8>, Unserved> {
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
    let judged = fs::symlink_metadata(&file).map_err(|error| unread(&error))?;
    if !judged.is_file() {
        return Err(Unserved::Unread(ReadFault::NotAFile));
    }
    let handle = File::open(&file).map_err(|error| unread(&error))?;
    read_judged(&judged, handle, u64::try_from(max).unwrap_or(u64::MAX))
}

/// The bytes `handle` holds, at most `max`, when it is the regular file
/// `judged` describes, as far as the platform gives a file an identity.
fn read_judged(judged: &Metadata, handle: File, max: u64) -> Result<Vec<u8>, Unserved> {
    let held = handle.metadata().map_err(|error| unread(&error))?;
    if !held.is_file() || !is_same_file(judged, &held) {
        return Err(Unserved::Swapped);
    }
    let too_large = |bytes| Unserved::Unread(ReadFault::TooLarge { bytes, max });
    if held.len() > max {
        return Err(too_large(held.len()));
    }
    let mut bytes = Vec::new();
    handle
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| unread(&error))?;
    match u64::try_from(bytes.len()) {
        Ok(read) if read <= max => Ok(bytes),
        Ok(read) => Err(too_large(read)),
        Err(_) => Err(too_large(u64::MAX)),
    }
}

/// Whether `a` and `b` describe one file: its device and inode.
#[cfg(unix)]
fn is_same_file(a: &Metadata, b: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

/// Whether `a` and `b` describe one file, where the platform gives no
/// identity: their length and modification time.
#[cfg(not(unix))]
fn is_same_file(a: &Metadata, b: &Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// The path `path` leads to, its symlinks followed.
fn real(path: &Path) -> Result<PathBuf, Unserved> {
    path.canonicalize().map_err(|error| unread(&error))
}

/// What an I/O failure says of a path.
fn unread(error: &std::io::Error) -> Unserved {
    match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => Unserved::Gone,
        kind => Unserved::Unread(ReadFault::Unreadable(kind)),
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// A handle that is not the file judged is refused, so a path swapped
    /// between the look and the open is never read; the judged one is.
    #[test]
    fn a_handle_that_is_not_the_judged_file_is_refused() {
        let tmp = TempDir::new().unwrap();
        let (judged, other) = (tmp.path().join("judged.rs"), tmp.path().join("other.rs"));
        fs::write(&judged, "judged").unwrap();
        fs::write(&other, "other").unwrap();
        let looked = fs::symlink_metadata(&judged).unwrap();

        let swapped = read_judged(&looked, File::open(&other).unwrap(), 100);
        let kept = read_judged(&looked, File::open(&judged).unwrap(), 100);
        let large = read_judged(&looked, File::open(&judged).unwrap(), 3);

        assert_eq!(swapped, Err(Unserved::Swapped));
        assert_eq!(kept.unwrap(), b"judged");
        let too_large = ReadFault::TooLarge { bytes: 6, max: 3 };
        assert_eq!(large, Err(Unserved::Unread(too_large)));
    }
}
