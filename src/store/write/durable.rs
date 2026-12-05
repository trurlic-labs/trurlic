//! Files that survive a crash: staged bytes are flushed before a rename
//! puts them in place, and a directory is flushed after its entries change.
//! The graph's files are staged in `.state/tmp/`; a file outside any graph
//! that `install` writes is staged beside it ([`replace_file`]).
//!
//! A rename is atomic but not durable. Without the flushes, a power loss
//! can keep the rename and lose the data it pointed at, which leaves an
//! empty node file behind.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Error, Result};

use crate::store::format::Store;

impl Store {
    /// A fresh path in `.state/tmp/`, named after this process and a
    /// counter. A name is never used twice, so no write stages onto a file
    /// that a crashed write of another process left behind.
    pub(super) fn temp_path(&self) -> PathBuf {
        self.tmp_dir().join(temp_name())
    }

    /// Write `bytes` to a fresh temp file and flush them to disk. The
    /// caller creates `.state/tmp/` and renames or removes the file.
    pub(super) fn stage(&self, bytes: &[u8]) -> Result<PathBuf> {
        let path = self.temp_path();
        match stage_at(&path, bytes) {
            Ok(()) => Ok(path),
            Err(source) => Err(Error::Io { path, source }),
        }
    }

    /// Refuse unless a file staged in `.state/tmp/` renames into `dir` and
    /// is removed from it, as a commit's renames and removals there will
    /// be: an empty file staged, renamed to [`PROBE_NAME`] in `dir`, and
    /// removed. A failure names the probe's path in `dir`.
    pub(super) fn check_renames_into(&self, dir: &Path) -> Result<()> {
        let staged = self.temp_path();
        File::create_new(&staged).map_err(Error::io(&staged))?;
        let probe = dir.join(PROBE_NAME);
        place(&staged, &probe)?;
        fs::remove_file(&probe).map_err(Error::io(&probe))
    }
}

/// The name of the empty file [`Store::check_renames_into`] renames into a
/// directory. One name, so a probe a crash left there is replaced and
/// removed by the next commit into that directory; no load reads it, its
/// name not ending in `.toml`, and a tracked graph's `.gitignore` keeps it
/// out of the project's git.
pub(super) const PROBE_NAME: &str = ".trurlic-probe";

/// A name no other staged file of any process has: this process's id and
/// a counter.
pub(super) fn temp_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{}-{n}", std::process::id())
}

/// Write `bytes` to a new file at `path` and flush them to disk, removing
/// the file when either fails.
pub(super) fn stage_at(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let written = File::create_new(path).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_data()
    });
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}

/// Put `bytes` at the file `name` of `dir`, a file outside any graph:
/// staged as a dot file beside it, flushed, renamed over it, and `dir`
/// flushed, so a reader finds the old file or the new one whole. The new
/// file keeps the permissions of a regular file it replaces; a symlink
/// there is replaced, never followed. A failure names the file.
pub(crate) fn replace_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    replace(dir, name, bytes, Run::No)
}

/// [`replace_file`] for a program git runs, a hook: the new file is also
/// executable by whoever may read it, before its rename, so git never
/// finds it there and not executable.
pub(crate) fn replace_program(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    replace(dir, name, bytes, Run::Executable)
}

/// Whether a file [`replace`] puts in place is run as a program.
#[derive(Debug, Clone, Copy)]
enum Run {
    No,
    Executable,
}

fn replace(dir: &Path, name: &str, bytes: &[u8], run: Run) -> Result<()> {
    let target = dir.join(name);
    let staged = dir.join(format!(".{name}.{}", temp_name()));
    let staging = stage_at(&staged, bytes)
        .and_then(|()| match fs::symlink_metadata(&target) {
            Ok(found) if found.is_file() => fs::set_permissions(&staged, found.permissions()),
            // No regular file to replace: the new one has the process's mode.
            Ok(_) | Err(_) => Ok(()),
        })
        .and_then(|()| match run {
            Run::No => Ok(()),
            Run::Executable => executable(&staged),
        });
    if let Err(source) = staging {
        let _ = fs::remove_file(&staged);
        return Err(Error::Io {
            path: target,
            source,
        });
    }
    place(&staged, &target)?;
    sync_dir(dir).map_err(Error::io(dir))
}

/// Let whoever may read the file at `path` run it, as `chmod +x` does
/// under a umask that kept those read bits.
#[cfg(unix)]
fn executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path)?.permissions().mode();
    fs::set_permissions(
        path,
        fs::Permissions::from_mode(mode | ((mode & 0o444) >> 2)),
    )
}

/// Windows runs no file by a permission bit; git for Windows runs a hook
/// by its name.
#[cfg(not(unix))]
fn executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Rename the file [`Store::stage`] wrote to `target`, removing it when the
/// rename fails.
pub(super) fn place(staged: &Path, target: &Path) -> Result<()> {
    fs::rename(staged, target).map_err(|source| {
        let _ = fs::remove_file(staged);
        Error::Io {
            path: target.to_path_buf(),
            source,
        }
    })
}

/// Flush `dir`'s entries, so the renames and removals in it survive a
/// power loss.
#[cfg(unix)]
pub(super) fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

/// std opens no directory handle on Windows, so there is nothing to flush;
/// renames there are as durable as NTFS makes them.
#[cfg(not(unix))]
pub(super) fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::setup_store;
    use tempfile::TempDir;

    #[test]
    fn temp_paths_never_repeat_and_name_the_process() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());

        let first = store.temp_path();
        let second = store.temp_path();

        assert_ne!(first, second);
        let pid = format!("{}-", std::process::id());
        assert!(
            first
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(&pid)
        );
    }

    #[test]
    fn stage_writes_the_bytes_to_a_new_temp_file() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        fs::create_dir_all(store.tmp_dir()).unwrap();

        let staged = store.stage(b"generation = 1\n").unwrap();

        assert_eq!(staged.parent(), Some(store.tmp_dir().as_path()));
        assert_eq!(fs::read(&staged).unwrap(), b"generation = 1\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_replaced_file_keeps_its_permissions_and_leaves_no_staged_file() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("AGENTS.md");
        fs::write(&target, "old\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();

        replace_file(tmp.path(), "AGENTS.md", b"new\n").unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"new\n");
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let names: Vec<_> = fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["AGENTS.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_executable_by_whoever_may_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("pre-commit");
        fs::write(&target, "old\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();

        replace_program(tmp.path(), "pre-commit", b"new\n").unwrap();

        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o750);
    }
}
