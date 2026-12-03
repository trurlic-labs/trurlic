//! One source file's bytes, their lines and their index: the bounded read
//! of the file, its lines counted from its bytes on every read, and its
//! index from the cache when an entry holds its key, else built by the
//! indexer's worker. What a read gave is [`Sourced`], which the call's
//! [`Reads`](super::reads::Reads) takes.

use std::io::ErrorKind;
use std::path::Path;

use crate::code::{self, FileKind, FileMacros, Indexed, MAX_SOURCE_BYTES, ReadFault};
use crate::store::{ReadFailure, SymbolsKey, read_regular};

use super::cache::{self, Content};
use super::indexer::Worker;
use super::lexical::Cached;

/// What reading a file gave.
pub(in crate::sources) enum Sourced {
    /// No bytes of it.
    Fault(ReadFault),
    /// Its bytes' [`line_count`](code::line_count), and the fault that
    /// left them with no index.
    Unindexed { lines: usize, fault: ReadFault },
    /// Its bytes' line count, its index, and the cache entries it used:
    /// the index's and, for a C or C++ file, its lexical pass's.
    Indexed {
        lines: usize,
        indexed: Box<Indexed>,
        index: Used,
        lexed: Option<Used>,
    },
}

impl Sourced {
    /// What a read of `bytes` gave that `fault` left with no index.
    pub(super) fn unindexed(bytes: &[u8], fault: ReadFault) -> Self {
        Self::Unindexed {
            lines: code::line_count(bytes),
            fault,
        }
    }
}

/// A cache entry a read used: its key, and its bytes to write when the
/// cache held none.
pub(in crate::sources) struct Used {
    pub(super) key: SymbolsKey,
    pub(super) miss: Option<Vec<u8>>,
}

/// Read the file at `path` under `root`, of `kind`, and index it, from
/// the cache when it holds the index; `None` when the file is gone.
pub(super) fn read_and_index(
    cached: &Cached<'_>,
    worker: &Worker<'_>,
    (root, path, kind): (&Path, &str, FileKind),
) -> Option<Sourced> {
    match read_regular(&root.join(path), MAX_SOURCE_BYTES).map_err(unread) {
        Ok(bytes) => Some(index_bytes(cached, worker, (path, kind), &bytes)),
        Err(Gone) => None,
        Err(Faulty(fault)) => Some(Sourced::Fault(fault)),
    }
}

/// The lines and the index of `bytes`, the file at `path` of `kind`: its
/// lines counted, its index the cache's, else built. The count is taken
/// on a warm read too, from the bytes its key is hashed from, so no entry
/// holds it.
pub(super) fn index_bytes(
    cached: &Cached<'_>,
    worker: &Worker<'_>,
    (path, kind): (&str, FileKind),
    bytes: &[u8],
) -> Sourced {
    let content = Content::of(bytes);
    let (macros, lexed) = match kind.blanks_macros() {
        true => {
            let found = cached.lexed_or_lex(content, bytes);
            let lexed = Used {
                key: found.key,
                miss: found.miss,
            };
            (worker.tree().of_file(path, &found.lexed), Some(lexed))
        }
        false => (FileMacros::default(), None),
    };
    let key = cache::key(kind, content, &macros);
    let (indexed, miss) = match cached.index(key, kind, bytes.len()) {
        Some(indexed) => (indexed, None),
        None => match worker.index(kind, bytes, &macros) {
            Ok(indexed) => {
                let miss = Some(cache::encode(key, &indexed));
                (indexed, miss)
            }
            Err(fault) => return Sourced::unindexed(bytes, fault),
        },
    };
    Sourced::Indexed {
        lines: code::line_count(bytes),
        indexed: Box::new(indexed),
        index: Used { key, miss },
        lexed,
    }
}

/// Why a source file gave no bytes.
pub(in crate::sources) enum Unread {
    Gone,
    Faulty(ReadFault),
}
use Unread::{Faulty, Gone};

/// What a failed read of a file says of it.
pub(in crate::sources) fn unread(failure: ReadFailure) -> Unread {
    match failure {
        ReadFailure::NotAFile => Faulty(ReadFault::NotAFile),
        ReadFailure::TooLarge { bytes, max } => Faulty(ReadFault::TooLarge {
            bytes,
            max: u64::try_from(max).unwrap_or(u64::MAX),
        }),
        ReadFailure::Io(error) => match error.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => Gone,
            kind => Faulty(ReadFault::Unreadable(kind)),
        },
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_file_gone_before_its_read_is_absent_not_a_fault() {
        let tmp = TempDir::new().unwrap();
        let read = |path: &Path| read_regular(path, MAX_SOURCE_BYTES).map_err(unread);

        assert!(matches!(read(&tmp.path().join("gone.rs")), Err(Gone)));
        assert!(matches!(read(&tmp.path().join("gone.rs/x")), Err(Gone)));
        assert!(matches!(read(tmp.path()), Err(Faulty(ReadFault::NotAFile))));
    }
}
