//! The read of a file by a name another process could replace. The file is
//! opened once without waiting on a FIFO, judged a regular file within its
//! cap on that handle, and read from it, so what is judged is what is read
//! and nothing put at the name in between holds the read.
//!
//! Every file of the graph and its `.state/` (a node file, `project.toml`,
//! the journal, an entry of the index's cache, the lock file) is opened
//! with no symlink followed at its name ([`read_regular_nofollow`],
//! [`open_nofollow`]), so no file a link leads to is read as the graph's
//! or written in its place. A file of the code tree and the ignore file
//! `init` appends to are the project's own, kept behind a link where its
//! owner chose one, and [`read_regular`] follows it.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::Path;

use crate::Error;

/// Why a file's bytes were not read.
#[derive(Debug)]
pub(crate) enum ReadFailure {
    /// It is no regular file: a directory, a FIFO, a device, a socket, or
    /// a symlink where none is followed.
    NotAFile,
    /// It holds more than `max` bytes; `bytes` is its size when found.
    TooLarge { bytes: u64, max: usize },
    /// The open or the read failed, a name that leads nowhere and bytes
    /// too many to hold among them.
    Io(io::Error),
}

impl ReadFailure {
    /// The error of a read of the file at `path` that failed so.
    pub(crate) fn at(self, path: &Path) -> Error {
        let path = path.to_path_buf();
        match self {
            Self::NotAFile => Error::NotAFile { path },
            Self::TooLarge { max, .. } => Error::FileTooLarge { path, max },
            Self::Io(source) => Error::Io { path, source },
        }
    }
}

/// The bytes of the regular file at `path`, its symlinks followed, unread
/// past `max`.
pub(crate) fn read_regular(path: &Path, max: usize) -> Result<Vec<u8>, ReadFailure> {
    read_opened(open(path)?, max)
}

/// The bytes of the regular file at `path`, unread past `max`, a symlink
/// at its last name refused as [`ReadFailure::NotAFile`] ([`open_nofollow`]).
pub(crate) fn read_regular_nofollow(path: &Path, max: usize) -> Result<Vec<u8>, ReadFailure> {
    read_opened(open_nofollow(File::options().read(true), path)?, max)
}

/// `options` opened at `path` without waiting on a FIFO, their custom
/// flags set to those of [`UNWAITED`] and `O_NOFOLLOW`. A symlink at its
/// last name fails the open with `ELOOP` and is refused as
/// [`ReadFailure::NotAFile`]; the names above the last are followed.
#[cfg(unix)]
pub(crate) fn open_nofollow(options: &mut OpenOptions, path: &Path) -> Result<File, ReadFailure> {
    use std::os::unix::fs::OpenOptionsExt;
    let opened = options.custom_flags(UNWAITED | libc::O_NOFOLLOW).open(path);
    opened.map_err(|error| match error.raw_os_error() {
        Some(libc::ELOOP) => ReadFailure::NotAFile,
        _ => open_failure(error),
    })
}

/// `options` opened at `path`. Off Unix no flag refuses a symlink at the
/// name, so it is followed.
#[cfg(not(unix))]
pub(crate) fn open_nofollow(options: &mut OpenOptions, path: &Path) -> Result<File, ReadFailure> {
    options
        .open(path)
        .map_err(|error| open_failure(path, error))
}

/// The file at `path`, opened to read without waiting on a FIFO.
#[cfg(unix)]
fn open(path: &Path) -> Result<File, ReadFailure> {
    use std::os::unix::fs::OpenOptionsExt;
    let opened = File::options().read(true).custom_flags(UNWAITED).open(path);
    opened.map_err(open_failure)
}

/// The file at `path`, opened to read. No FIFO stands at a path of the
/// file system off Unix, so the open waits on nothing.
#[cfg(not(unix))]
fn open(path: &Path) -> Result<File, ReadFailure> {
    open_nofollow(File::options().read(true), path)
}

/// The flags of every open here: `O_NONBLOCK` opens a FIFO or a device at
/// once, and `O_NOCTTY` keeps a terminal from becoming the process's own,
/// for the handle to refuse. On a regular file `O_NONBLOCK` changes
/// nothing for a read; a read that a file system fails with `EAGAIN` is an
/// I/O failure of that file.
#[cfg(unix)]
const UNWAITED: libc::c_int = libc::O_NONBLOCK | libc::O_NOCTTY;

/// What a failed open says of a file: a socket, or a device with nothing
/// behind it, refuses the open itself (`ENXIO`, or `EOPNOTSUPP` for a
/// socket on macOS), and is no regular file.
#[cfg(unix)]
fn open_failure(error: io::Error) -> ReadFailure {
    match error.raw_os_error() {
        Some(libc::ENXIO | libc::EOPNOTSUPP) => ReadFailure::NotAFile,
        _ => ReadFailure::Io(error),
    }
}

/// What a failed open says of the file at `path`: a directory, which
/// Windows refuses to open to read, is no regular file.
#[cfg(not(unix))]
fn open_failure(path: &Path, error: io::Error) -> ReadFailure {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => ReadFailure::NotAFile,
        Ok(_) | Err(_) => ReadFailure::Io(error),
    }
}

/// The bytes `file` holds, unread past `max`, when its handle is a regular
/// file: the read stops one byte past the cap, so a file that grows while
/// it is read costs no more, and room for its size is reserved only when
/// the system gives it.
fn read_opened(file: File, max: usize) -> Result<Vec<u8>, ReadFailure> {
    let metadata = file.metadata().map_err(ReadFailure::Io)?;
    let too_large = |bytes| ReadFailure::TooLarge { bytes, max };
    if !metadata.is_file() {
        return Err(ReadFailure::NotAFile);
    }
    let cap = u64::try_from(max).unwrap_or(u64::MAX);
    if metadata.len() > cap {
        return Err(too_large(metadata.len()));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(usize::try_from(metadata.len()).unwrap_or(usize::MAX))
        .map_err(|error| ReadFailure::Io(io::Error::new(io::ErrorKind::OutOfMemory, error)))?;
    file.take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(ReadFailure::Io)?;
    match bytes.len() {
        read if read <= max => Ok(bytes),
        read => Err(too_large(u64::try_from(read).unwrap_or(u64::MAX))),
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::fs;
    use std::os::unix::net::UnixListener;

    use tempfile::TempDir;

    use super::*;
    use crate::store::testing::{fifo, within_bound};

    /// What both reads give for `path`, each run within the bound.
    fn both(path: &Path) -> [Result<Vec<u8>, ReadFailure>; 2] {
        let path = path.to_path_buf();
        within_bound(move || [read_regular(&path, 64), read_regular_nofollow(&path, 64)])
    }

    fn is_not_a_file(read: &Result<Vec<u8>, ReadFailure>) -> bool {
        matches!(read, Err(ReadFailure::NotAFile))
    }

    /// A FIFO no writer opens is refused by either read at once.
    #[test]
    fn a_fifo_is_refused_as_no_regular_file_without_waiting() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("fifo.toml");
        fifo(&path);

        let refused = both(&path);

        assert!(refused.iter().all(is_not_a_file), "{refused:?}");
    }

    /// A socket refuses the open itself, so no handle is judged.
    #[test]
    fn a_socket_is_refused_as_no_regular_file() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("socket.toml");
        let _listening = UnixListener::bind(&path).unwrap();

        let refused = both(&path);

        assert!(refused.iter().all(is_not_a_file), "{refused:?}");
    }

    #[test]
    fn a_symlink_at_the_name_is_followed_by_one_read_and_refused_by_the_other() {
        let tmp = TempDir::new().unwrap();
        let (file, link) = (tmp.path().join("file.toml"), tmp.path().join("link.toml"));
        fs::write(&file, "a = 1\n").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();

        let followed = read_regular(&link, 64);
        let refused = read_regular_nofollow(&link, 64);

        assert_eq!(followed.unwrap(), b"a = 1\n");
        assert!(is_not_a_file(&refused), "{refused:?}");
    }

    /// A sparse file larger than memory under no cap fails the read with
    /// an I/O failure instead of aborting the process.
    #[test]
    fn a_file_too_large_to_hold_is_an_io_failure_not_an_abort() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("txn.toml");
        fs::File::create(&path).unwrap().set_len(1 << 40).unwrap();

        let failed = read_regular(&path, usize::MAX);

        let kind = match &failed {
            Err(ReadFailure::Io(error)) => Some(error.kind()),
            _ => None,
        };
        assert_eq!(kind, Some(io::ErrorKind::OutOfMemory), "{failed:?}");
    }
}
