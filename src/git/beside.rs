//! What the work tree holds beside what `diff-index` compares, from one
//! `ls-files`: the files git does not track that no ignore rule matches,
//! the paths the index holds unmerged, which `diff-index` compares as the
//! disk's file, and the paths whose disk no patch reads (`diff.rs`).

use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::{Error, Result};

use super::diff::{Mode, Side};
use super::encoding;
use super::process::{command, run, shown};
use super::raw::side;

/// What the work tree holds beside what `diff-index` compares, by raw
/// path.
#[derive(Debug, Default)]
pub(super) struct Beside {
    /// Each file git does not track and no ignore rule matches, a file
    /// taken out of the index and kept among them, and each path the index
    /// holds unmerged, with what the work tree holds there.
    pub(super) held: Vec<(Vec<u8>, Side)>,
    /// Each path the index holds a file at, by its mode and blob, at any
    /// stage, whose disk is neither a file, a link nor a directory: a FIFO,
    /// a socket or a device, which no patch reads.
    pub(super) odd: Vec<(Vec<u8>, Mode, String)>,
}

/// What the work tree holds beside what `diff-index` compares, at or
/// under `pathspecs`, from one `ls-files` of the untracked, the unmerged
/// and the changed paths, the last of which `lstat` tells apart.
pub(super) fn beside(dir: &Path, pathspecs: &[OsString]) -> Result<Beside> {
    let options = [
        "--no-optional-locks",
        "ls-files",
        "-z",
        "-t",
        "--others",
        "--exclude-standard",
        "--unmerged",
        "--modified",
        "--",
    ];
    let mut args: Vec<&OsStr> = options.iter().map(OsStr::new).collect();
    args.extend(pathspecs.iter().map(OsString::as_os_str));
    let stdout = run(command(dir), dir, &args, None)?;
    listed(dir, &stdout).ok_or_else(|| Error::GitOutput {
        args: shown(&args),
        detail: "a file record of another tag, or with no path",
    })
}

/// What `stdout`'s records list beside the diff under `dir`, each tagged:
/// `? <path>` for a file git does not track, and `<tag> <mode> <blob>
/// <stage>\t<path>` for an entry, `M` for each stage of an unmerged path
/// and `C` for a file the disk changed. `None` for a record of another
/// shape.
fn listed(dir: &Path, stdout: &[u8]) -> Option<Beside> {
    let mut beside = Beside::default();
    for record in stdout.split(|&byte| byte == 0).filter(|r| !r.is_empty()) {
        let (&tag, rest) = record.split_first()?;
        let rest = rest.strip_prefix(b" ")?;
        if tag == b'?' {
            beside.held.push((rest.to_vec(), Side::Untracked));
            continue;
        }
        let at = rest.iter().position(|&byte| byte == b'\t')?;
        let (entry, path) = (rest.get(..at)?, rest.get(at + 1..)?);
        let mut fields = entry.split(|&byte| byte == b' ');
        let (mode, id) = (fields.next()?, fields.next()?);
        match (tag, side(mode, id)?) {
            (b'M', _) => beside.held.push((path.to_vec(), Side::Unmerged)),
            (b'C', Side::Blob(mode, id)) if is_odd(dir, path) => {
                beside.odd.push((path.to_vec(), mode, id));
            }
            (b'C', _) => {}
            _ => return None,
        }
    }
    Some(beside)
}

/// Whether something is at `path` under `dir` that is neither a file, a
/// link nor a directory.
fn is_odd(dir: &Path, path: &[u8]) -> bool {
    let metadata = std::fs::symlink_metadata(dir.join(encoding::path(path)));
    metadata.is_ok_and(|metadata| {
        let kind = metadata.file_type();
        !kind.is_file() && !kind.is_symlink() && !kind.is_dir()
    })
}

/// `magic` and `path`, a pathspec.
pub(super) fn pathspec(magic: &str, path: &[u8]) -> OsString {
    let mut pathspec = OsString::from(magic);
    pathspec.push(encoding::path(path));
    pathspec
}
