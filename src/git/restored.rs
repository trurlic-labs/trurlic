//! Which files a change of the work tree took out of the index and kept on
//! disk git would stage again as the change's base holds them, mode and
//! blob: what `git add` would make of the disk, asked of git, never read
//! from the disk's bytes. The base is the commit the work tree is
//! compared with ([`Base`]), which need not be `HEAD`. Under
//! `core.autocrlf`, an `eol` or `text` attribute or a clean filter, an
//! unchanged file's bytes differ from its blob, and a blob's very bytes
//! can be a change.
//!
//! One `hash-object --stdin-paths`, without `-w`, so it writes no object,
//! hashes the regular files as `git add` would: the filters and line-end
//! conversions the repository's attributes and configuration name, its
//! clean filters run as `git add` and `git status` run them. Git keeps
//! one bit of a file's mode, the owner's execute bit, and none under
//! `core.fileMode=false`, which one `config` read gives, run only where a
//! bit is set. A link is staged as its target's bytes, no filter run, so
//! it is compared with its blob as it is. Nothing else on disk is the
//! base's file: a path gone, a directory or a special file is never
//! hashed, so no FIFO is waited on, and neither is a file that cannot be
//! opened for reading, which `git add` would fail on and `git status`
//! calls a change.
//!
//! [`Base`]: super::diff::Base

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::path::{Path, PathBuf};

use crate::{Error, Result};

use super::diff::{DiffFacts, Mode, Side};
use super::encoding;
#[cfg(not(test))]
use super::process::command;
use super::process::{failed, finish, run, shown};
use super::renames::blobs;
// A test's git reads no configuration of the host's, the repository's
// alone, so what it asserts holds on every machine.
#[cfg(test)]
use super::testing::isolated as command;

/// A path the base holds a file or a link at, kept on disk as a file or a
/// link.
struct Kept<'d> {
    path: &'d str,
    /// The base's mode there.
    mode: Mode,
    /// The blob of the base's file or link.
    id: &'d str,
    /// The mode git would stage the disk's file or link with.
    staged: Mode,
}

/// Each path `diff`, a change of the work tree under `dir`, took out of
/// the index and kept on disk, whose disk git would stage as the base's
/// file there, of its mode and blob: no change. A file that cannot be
/// opened for reading is a change. Fails when git cannot hash a file that
/// opens, as `git add` fails.
pub(crate) fn restored(dir: &Path, diff: &DiffFacts) -> Result<BTreeSet<String>> {
    let mut kept = Vec::new();
    for (path, change) in &diff.files {
        // Every other pair of sides is a change whatever the disk holds.
        let (Side::Blob(mode, id), Side::Untracked) = (&change.before, &change.after) else {
            continue;
        };
        let on_disk = dir.join(path);
        let Ok(disk) = fs::symlink_metadata(&on_disk) else {
            continue;
        };
        let staged = if disk.is_symlink() {
            Mode::Link
        } else if disk.is_file() && opens(&on_disk) {
            Mode::File {
                executable: is_executable(&disk),
            }
        } else {
            // A directory, a special file, or a file that cannot be read.
            continue;
        };
        let mode = *mode;
        kept.push(Kept {
            path,
            mode,
            id,
            staged,
        });
    }
    let executable = Mode::File { executable: true };
    if kept.iter().any(|k| k.staged == executable) && !trusts_executable_bit(dir)? {
        let files = kept.iter_mut().filter(|k| k.staged == executable);
        files.for_each(|file| file.staged = Mode::File { executable: false });
    }
    kept.retain(|k| k.mode == k.staged);
    let (links, files): (Vec<Kept>, Vec<Kept>) =
        kept.into_iter().partition(|k| k.mode == Mode::Link);
    let mut restored = same_files(dir, &files)?;
    restored.extend(same_links(dir, &links)?);
    Ok(restored.into_iter().map(str::to_owned).collect())
}

/// Whether the regular file at `path` opens for reading, as `hash-object`
/// opens it: a file that does not is a change, never hashed.
fn opens(path: &Path) -> bool {
    File::open(path)
        .and_then(|file| file.metadata())
        .is_ok_and(|disk| disk.is_file())
}

/// Whether the owner may execute the file `metadata` describes, the one
/// bit of its permissions git stages.
#[cfg(unix)]
fn is_executable(metadata: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o100 != 0
}

/// Never: no execute bit is on the disk.
#[cfg(not(unix))]
fn is_executable(_: &Metadata) -> bool {
    false
}

/// Whether git stages the execute bit of a file under `dir`:
/// `core.fileMode`, true where unset.
fn trusts_executable_bit(dir: &Path) -> Result<bool> {
    let args = [
        "config",
        "--type=bool",
        "--default=true",
        "--get",
        "core.fileMode",
    ]
    .map(OsStr::new);
    match run(command(dir), dir, &args, None)?.as_slice() {
        b"true\n" => Ok(true),
        b"false\n" => Ok(false),
        // A value of another shape.
        _ => Err(Error::GitOutput {
            args: shown(&args),
            detail: "a value that is not a bool",
        }),
    }
}

/// Of `files`, each a regular file kept on disk under `dir` that opened
/// for reading, the paths whose disk `git add` would stage as the base's
/// blob, from one `hash-object --stdin-paths`. It runs at the top of the
/// work tree, as `--stdin-paths` reads a path from the top whatever
/// directory git runs in, and each path is `dir`'s prefix and the path in
/// a C-quoted line, which git unquotes: a line break, a trailing carriage
/// return or a leading quote stays in its path.
///
/// Git stops at the first path it cannot hash, the ids before it printed.
/// Where that file no longer [`opens`], it went away or lost its read bit
/// since the check, a race: it is a change, and the paths after it are
/// hashed by one more `hash-object`. Any other failure is git's.
fn same_files<'d>(dir: &Path, files: &[Kept<'d>]) -> Result<Vec<&'d str>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let (top, prefix) = top_and_prefix(dir)?;
    let args = ["hash-object", "--stdin-paths"].map(OsStr::new);
    let unread = || Error::GitOutput {
        args: shown(&args),
        detail: "an object id for each path asked",
    };
    let mut same = Vec::new();
    let mut rest = files;
    while !rest.is_empty() {
        let mut input = Vec::new();
        for file in rest {
            input.extend(line(&[prefix.as_slice(), file.path.as_bytes()].concat()));
        }
        let output = finish(command(&top), &args, Some(&input))?;
        // Each id ends its line; a line cut short is no id.
        let mut ids: Vec<&[u8]> = output.stdout.split(|&byte| byte == b'\n').collect();
        ids.pop();
        let hashed = rest.get(..ids.len()).ok_or_else(unread)?;
        let hashed = hashed.iter().zip(ids.iter());
        same.extend(
            hashed
                .filter(|(file, id)| file.id.as_bytes() == **id)
                .map(|(file, _)| file.path),
        );
        let stopped = rest.get(ids.len()..).and_then(<[_]>::split_first);
        rest = match (output.status.success(), stopped) {
            (true, None) => break,
            (true, Some(_)) => return Err(unread()),
            (false, Some((stopped, after))) if !opens(&dir.join(stopped.path)) => after,
            // A file that still opens, or no path left to stop at.
            (false, _) => return Err(failed(&top, &args, output.status, &output.stderr)),
        };
    }
    Ok(same)
}

/// The top of the work tree holding `dir`, and the path of `dir` below
/// it, `/`-ended or empty, from one `rev-parse --show-cdup --show-prefix`,
/// which prints the way up, `../` at a time, and the prefix, each on a
/// line.
fn top_and_prefix(dir: &Path) -> Result<(PathBuf, Vec<u8>)> {
    let args = ["rev-parse", "--show-cdup", "--show-prefix"].map(OsStr::new);
    let stdout = run(command(dir), dir, &args, None)?;
    let mut lines = stdout.splitn(2, |&byte| byte == b'\n');
    let (Some(up), Some(prefix)) = (lines.next(), lines.next()) else {
        return Err(Error::GitOutput {
            args: shown(&args),
            detail: "two lines",
        });
    };
    let prefix = prefix.strip_suffix(b"\n").unwrap_or(prefix);
    Ok((dir.join(encoding::path(up)), prefix.to_vec()))
}

/// `path` as one line of `--stdin-paths`: in quotes, a quote and a
/// backslash escaped, every control byte in octal.
fn line(path: &[u8]) -> Vec<u8> {
    let mut line = vec![b'"'];
    for &byte in path {
        match byte {
            b'"' | b'\\' => line.extend([b'\\', byte]),
            ..b' ' | 0x7f => line.extend(format!("\\{byte:03o}").bytes()),
            // Every other byte, UTF-8's beyond ASCII among them, as it is.
            _ => line.push(byte),
        }
    }
    line.extend(b"\"\n");
    line
}

/// Of `links`, each a link kept on disk under `dir`, the paths whose
/// target is the bytes of the base's blob, read in one bounded batch.
fn same_links<'d>(dir: &Path, links: &[Kept<'d>]) -> Result<Vec<&'d str>> {
    let targets: Vec<(&Kept, Vec<u8>)> = links
        .iter()
        .filter_map(|link| {
            let target = fs::read_link(dir.join(link.path)).ok()?;
            Some((link, encoding::path_bytes(&target)))
        })
        .collect();
    let ids: Vec<String> = targets.iter().map(|(link, _)| link.id.to_owned()).collect();
    let longest = targets.iter().map(|(_, target)| target.len()).max();
    let max = longest.map_or(0, |bytes| u64::try_from(bytes).unwrap_or(u64::MAX));
    let read = blobs(dir, &ids, max)?;
    let same = targets
        .iter()
        .filter(|(link, target)| read.get(link.id) == Some(&target[..]));
    Ok(same.map(|(link, _)| link.path).collect())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::super::diff::{Base, Compared, diff};
    use super::super::testing::{commit_all, git, main_and_linked};
    use super::*;

    /// The paths of the work tree's change under `dir` that [`restored`]
    /// finds, and those `git add` itself stages as `HEAD` holds them, of
    /// every file the change took out of the index: the two must agree.
    fn found_and_git_s(dir: &Path) -> (BTreeSet<String>, BTreeSet<String>) {
        let worked = diff(dir, Compared::WorkTree(Base::Head), &[]).unwrap();
        let found = restored(dir, &worked).unwrap();
        let kept: Vec<&str> = worked
            .files
            .iter()
            .filter(|(_, change)| change.after == Side::Untracked)
            .map(|(path, _)| path.as_str())
            .collect();
        let literal = |args: &[&str]| {
            let mut git = command(dir);
            git.arg("--literal-pathspecs").args(args).args(&kept);
            git
        };
        let added = literal(&["add", "--"]).status();
        assert!(added.unwrap().success());
        let cached = ["diff-index", "--cached", "--relative", "--name-only", "-z"];
        let staged = literal(&[&cached[..], &["HEAD", "--"]].concat())
            .output()
            .unwrap();
        let changed: Vec<&[u8]> = staged.stdout.split(|&byte| byte == 0).collect();
        let git_s = kept
            .iter()
            .filter(|path| !changed.contains(&path.as_bytes()));
        (found, git_s.map(|path| (*path).to_owned()).collect())
    }

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    /// Under `core.autocrlf` and a clean filter, a file git cleans to
    /// `HEAD`'s blob is `HEAD`'s file though its bytes differ; an edited
    /// file is not, and neither is one holding `HEAD`'s very bytes, which
    /// git would clean to another blob.
    #[cfg(unix)]
    #[test]
    fn a_kept_file_is_head_s_where_git_would_clean_it_to_head_s_blob() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        let committed = [
            ("checked_out.rs", "a\nb\n"),
            ("edited.rs", "a\nb\n"),
            ("crlf.txt", "a\r\nb\r\n"),
            ("clean.py", "x = 1\n"),
            ("cleaned_edit.py", "x = 1\n"),
        ];
        for (path, text) in committed {
            fs::write(dir.join(path), text).unwrap();
        }
        commit_all(dir);
        git(dir, &["config", "core.autocrlf", "true"]);
        git(dir, &["config", "filter.hash.clean", "tr -d '#'"]);
        fs::write(dir.join(".git/info/attributes"), "*.py filter=hash\n").unwrap();
        let on_disk = [
            ("checked_out.rs", "a\r\nb\r\n"),
            ("edited.rs", "a\r\nc\r\n"),
            ("clean.py", "x = 1#\n"),
            ("cleaned_edit.py", "x = 2#\n"),
        ];
        for (path, text) in on_disk {
            fs::write(dir.join(path), text).unwrap();
        }
        let paths = committed.map(|(path, _)| path);
        git(dir, &[&["rm", "--quiet", "--cached"][..], &paths].concat());

        let (found, git_s) = found_and_git_s(dir);

        assert_eq!(found, set(&["checked_out.rs", "clean.py"]));
        assert_eq!(found, git_s);
    }

    /// The hash of a kept file adds no object to the repository: an
    /// edited file's blob is not in it after.
    #[test]
    fn a_kept_file_is_hashed_into_no_object() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        fs::write(dir.join("a.rs"), "a\n").unwrap();
        commit_all(dir);
        fs::write(dir.join("a.rs"), "edited\n").unwrap();
        git(dir, &["rm", "--quiet", "--cached", "a.rs"]);
        let worked = diff(dir, Compared::WorkTree(Base::Head), &[]).unwrap();

        restored(dir, &worked).unwrap();

        let id = command(dir).args(["hash-object", "a.rs"]).output().unwrap();
        let id = String::from_utf8(id.stdout).unwrap();
        let held = command(dir).args(["cat-file", "-e", id.trim()]).status();
        assert!(!held.unwrap().success(), "{id} was written");
    }

    /// A flip of the execute bit alone is a change, as git stages it;
    /// under `core.fileMode=false` git stages no execute bit, so a file
    /// `HEAD` holds executable is a change whatever the disk's bit.
    #[cfg(unix)]
    #[test]
    fn a_flip_of_the_execute_bit_is_a_change_as_git_stages_it() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        let modes = [
            ("plain", 0o644, 0o644),
            ("made_executable", 0o644, 0o755),
            ("executable", 0o755, 0o755),
            ("made_plain", 0o755, 0o644),
        ];
        let set_mode = |path: &str, mode: u32| {
            fs::set_permissions(dir.join(path), fs::Permissions::from_mode(mode)).unwrap();
        };
        for (path, committed, _) in modes {
            fs::write(dir.join(path), path).unwrap();
            set_mode(path, committed);
        }
        commit_all(dir);
        let kept = |file_mode: &str| {
            git(dir, &["config", "core.fileMode", file_mode]);
            git(dir, &["reset", "--quiet"]);
            for (path, _, on_disk) in modes {
                set_mode(path, on_disk);
            }
            let paths = modes.map(|(path, ..)| path);
            git(dir, &[&["rm", "--quiet", "--cached"][..], &paths].concat());
            found_and_git_s(dir)
        };

        let trusted = kept("true");
        let ignored = kept("false");

        assert_eq!(trusted.0, set(&["executable", "plain"]));
        assert_eq!(trusted.0, trusted.1);
        assert_eq!(ignored.0, set(&["made_executable", "plain"]));
        assert_eq!(ignored.0, ignored.1);
    }

    /// From a directory below the top of a linked worktree, each kept
    /// file is hashed at its own path, whatever its bytes: a line break, a
    /// trailing carriage return, a leading quote or a backslash, beside
    /// files of the same names at the top that hold other bytes.
    #[cfg(unix)]
    #[test]
    fn a_kept_file_of_any_name_below_the_top_is_hashed_at_its_own_path() {
        let tmp = TempDir::new().unwrap();
        let (_, linked) = main_and_linked(tmp.path());
        let sub = linked.join("sub");
        fs::create_dir(&sub).unwrap();
        let names = ["a\nb.rs", "c.rs\r", "\"q.rs", "back\\slash.rs", "plain.rs"];
        for name in names {
            fs::write(sub.join(name), name).unwrap();
            fs::write(linked.join(name), "other").unwrap();
        }
        commit_all(&linked);
        git(&sub, &[&["rm", "--quiet", "--cached"][..], &names].concat());

        let (found, git_s) = found_and_git_s(&sub);

        assert_eq!(found, set(&names));
        assert_eq!(found, git_s);
    }

    /// A kept file that cannot be opened for reading is a change, never a
    /// failure, as `git status` takes it, and the files beside it are
    /// judged.
    #[cfg(unix)]
    #[test]
    fn a_kept_file_that_cannot_be_read_is_a_change() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        let paths = ["a.rs", "locked.rs", "z.rs"];
        for path in paths {
            fs::write(dir.join(path), path).unwrap();
        }
        commit_all(dir);
        git(dir, &[&["rm", "--quiet", "--cached"][..], &paths].concat());
        let locked = dir.join("locked.rs");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        // A user that reads a file whatever its mode, root among them,
        // cannot hold one unreadable.
        if fs::File::open(&locked).is_ok() {
            return;
        }
        let worked = diff(dir, Compared::WorkTree(Base::Head), &[]).unwrap();

        let found = restored(dir, &worked).unwrap();

        assert_eq!(found, set(&["a.rs", "z.rs"]));
    }

    /// A kept file gone between the check that it opens and its hash, the
    /// race that fails `hash-object` on it, is a change, and the files
    /// after it are judged all the same.
    #[test]
    fn a_kept_file_gone_before_its_hash_is_a_change() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        let paths = ["a.rs", "gone.rs", "z.rs"];
        let mut ids = Vec::new();
        for path in paths {
            fs::write(dir.join(path), path).unwrap();
            let id = command(dir).args(["hash-object", path]).output().unwrap();
            ids.push(String::from_utf8(id.stdout).unwrap().trim().to_owned());
        }
        fs::remove_file(dir.join("gone.rs")).unwrap();
        let file = Mode::File { executable: false };
        let kept: Vec<Kept> = paths
            .iter()
            .zip(&ids)
            .map(|(path, id)| Kept {
                path,
                mode: file,
                id,
                staged: file,
            })
            .collect();

        let same = same_files(dir, &kept).unwrap();

        assert_eq!(same, ["a.rs", "z.rs"]);
    }

    /// A failure of `hash-object` on a file that still opens is git's, as
    /// `git add` fails on it: a required clean filter that fails.
    #[test]
    fn a_hash_that_fails_on_a_file_that_opens_fails_the_call() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        fs::write(dir.join("a.py"), "x = 1\n").unwrap();
        commit_all(dir);
        git(dir, &["rm", "--quiet", "--cached", "a.py"]);
        git(dir, &["config", "filter.broken.clean", "false"]);
        git(dir, &["config", "filter.broken.required", "true"]);
        fs::write(dir.join(".git/info/attributes"), "*.py filter=broken\n").unwrap();
        let worked = diff(dir, Compared::WorkTree(Base::Head), &[]).unwrap();

        let err = restored(dir, &worked).unwrap_err();

        let Error::GitFailed { args, .. } = &err else {
            panic!("{err:?}");
        };
        assert_eq!(args, "hash-object --stdin-paths");
    }

    /// A link is `HEAD`'s link where its target is the same, and nothing
    /// that is no regular file is `HEAD`'s file: a link to a file of
    /// `HEAD`'s very bytes is a change.
    #[cfg(unix)]
    #[test]
    fn a_kept_link_is_head_s_by_its_target_and_no_link_is_head_s_file() {
        use std::os::unix::fs::symlink;

        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        fs::write(dir.join("target.rs"), "t\n").unwrap();
        fs::write(dir.join("file.rs"), "t\n").unwrap();
        symlink("target.rs", dir.join("same.rs")).unwrap();
        symlink("target.rs", dir.join("moved.rs")).unwrap();
        commit_all(dir);
        fs::remove_file(dir.join("file.rs")).unwrap();
        symlink("target.rs", dir.join("file.rs")).unwrap();
        fs::remove_file(dir.join("moved.rs")).unwrap();
        symlink("file.rs", dir.join("moved.rs")).unwrap();
        let paths = ["file.rs", "same.rs", "moved.rs"];
        git(dir, &[&["rm", "--quiet", "--cached"][..], &paths].concat());

        let (found, git_s) = found_and_git_s(dir);

        assert_eq!(found, set(&["same.rs"]));
        assert_eq!(found, git_s);
    }
}
