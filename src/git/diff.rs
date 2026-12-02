//! What the work tree or the index changed against `HEAD`, from one `git
//! status --porcelain=v2 -z`: for each changed path the mode and blob
//! `HEAD` holds, and the mode and blob the index stages or the mode the
//! disk holds, unmerged paths and the files git does not track that no
//! ignore rule matches among them. A branch with no commit has nothing on
//! the side before.
//!
//! `status` refreshes the index's view of the disk in memory and, under
//! `--no-optional-locks`, writes no index and takes no `index.lock`, where
//! `git diff` against the work tree rewrites a stale index: a review or a
//! repair runs beside the owner's own `git add` and `commit`. No rename is
//! paired: a moved file is its old path deleted and its new path added.
//! Submodules are compared whatever the configuration ignores of them.
//! Status compares the disk with the index alone, so a path staged and
//! changed on disk again, or taken out of the index and kept, may hold
//! `HEAD`'s file again: it is marked with `HEAD`'s blob, for the reader of
//! both sides to tell ([`Diff::restorable`]).
//!
//! Paths are relative to the directory git runs in, as an anchor is to its
//! code root: git prints them from the top of the work tree, and that
//! directory's place below the top, which `rev-parse` prints with `HEAD`'s
//! commit in one process, is cut, so a path outside it is never named.
//! A path that is not UTF-8 names no anchor's file: it is kept as the
//! longest run of whole directories before its first byte that is not.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::Path;

use crate::{Error, Result};

use super::process::{command, failed, finish, run, shown};
use super::renames::Change;

/// What a change is compared with `HEAD` by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Compared {
    /// The files on disk, those git does not track and does not ignore
    /// among them.
    WorkTree,
    /// What the index stages.
    Index,
}

/// What a path is in a tree, by its git mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A file, executable or not.
    File { executable: bool },
    /// A symbolic link, whose blob is the path it names.
    Link,
    /// A submodule's commit.
    Submodule,
}

/// What one side of a change holds at a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Side {
    /// Nothing.
    Absent,
    /// A blob git holds, of a mode, by its id.
    Blob(Mode, String),
    /// The file on disk, of the mode the index's view of it says.
    Disk(Mode),
    /// A file git does not track, on disk.
    Untracked,
    /// The index holds the path unmerged, in stages of a merge.
    Unmerged,
}

/// One changed path: what it was in `HEAD`, and what it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Changed {
    pub(crate) before: Side,
    pub(crate) after: Side,
}

/// What a change changed against `HEAD`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Diff {
    /// The commit `HEAD` names; `None` on a branch with no commit yet,
    /// where nothing is before.
    pub(crate) head: Option<String>,
    /// Each changed path once.
    pub(crate) changes: BTreeMap<String, Changed>,
    /// Each changed path that is not UTF-8, as its longest directory that
    /// is, `""` for the directory git runs in, and the change.
    pub(crate) unread: Vec<(String, Changed)>,
    /// The paths whose disk may hold `HEAD`'s bytes again: staged, then
    /// changed on disk again, or taken out of the index and kept on disk.
    restorable: Vec<String>,
}

impl Diff {
    /// Each changed path whose disk may hold `HEAD`'s file again, with the
    /// blob `HEAD` holds there: a file staged, then changed on disk again
    /// to the mode `HEAD` gives it, or taken out of the index and kept on
    /// disk, whose mode status does not tell. Only their bytes tell them
    /// from a change; `HEAD`'s link is never one.
    pub(crate) fn restorable(&self) -> impl Iterator<Item = (&str, &str)> {
        self.restorable.iter().filter_map(|path| {
            let changed = self.changes.get(path)?;
            let Side::Blob(Mode::File { executable }, id) = &changed.before else {
                return None;
            };
            let same_mode = match changed.after {
                Side::Disk(Mode::File { executable: now }) => now == *executable,
                Side::Untracked => true,
                Side::Absent | Side::Blob(..) | Side::Disk(_) | Side::Unmerged => false,
            };
            same_mode.then_some((path.as_str(), id.as_str()))
        })
    }
}

/// What `compared` changed against `HEAD` in the work tree holding `dir`,
/// at or under `paths`, each a literal path relative to `dir`, or under
/// `dir` when none is given, as `git status` says it: the disk compared
/// with the index alone.
pub(crate) fn diff(dir: &Path, compared: Compared, paths: &[String]) -> Result<Diff> {
    let (prefix, head) = located(dir)?;
    let pathspecs: Vec<String> = match paths {
        [] => vec![":(literal).".to_owned()],
        paths => paths
            .iter()
            .map(|path| format!(":(literal){path}"))
            .collect(),
    };
    let options = [
        "--no-optional-locks",
        "status",
        "--porcelain=v2",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        "--ignored=no",
        "--ignore-submodules=none",
        "--",
    ];
    let mut args: Vec<&OsStr> = options.iter().map(OsStr::new).collect();
    args.extend(pathspecs.iter().map(OsStr::new));
    let stdout = run(command(dir), dir, &args, None)?;
    let mut diff = parsed(&stdout, &prefix, compared).ok_or_else(|| Error::GitOutput {
        args: shown(&args),
        detail: "a status record of another shape",
    })?;
    diff.head = head;
    Ok(diff)
}

/// Where `dir` is below the top of its work tree, as git prints a path
/// there, and the commit `HEAD` names, `None` on a branch with no commit:
/// `git rev-parse --show-prefix --verify --quiet HEAD`, which prints the
/// prefix's line, then the commit's, or exits 1 after the prefix.
fn located(dir: &Path) -> Result<(Vec<u8>, Option<String>)> {
    let args = ["rev-parse", "--show-prefix", "--verify", "--quiet", "HEAD"].map(OsStr::new);
    let output = finish(command(dir), &args, None)?;
    let stdout = output.stdout.strip_suffix(b"\n").unwrap_or(&output.stdout);
    let (prefix, head) = match output.status.code() {
        // The commit is the last line; a line break may sit in the prefix.
        Some(0) => match stdout.iter().rposition(|&byte| byte == b'\n') {
            Some(at) => (stdout.get(..at), stdout.get(at + 1..)),
            None => (None, None),
        },
        Some(1) => (Some(stdout), None),
        _ => (None, None),
    };
    let Some(prefix) = prefix else {
        return Err(failed(dir, &args, output.status, &output.stderr));
    };
    let head = match head.map(std::str::from_utf8) {
        None => None,
        Some(Ok(head)) => Some(head.to_owned()),
        Some(Err(_)) => {
            return Err(Error::GitOutput {
                args: shown(&args),
                detail: "a commit id that is not UTF-8",
            });
        }
    };
    if output.status.code() == Some(0) && head.is_none() {
        return Err(failed(dir, &args, output.status, &output.stderr));
    }
    Ok((prefix.to_vec(), head))
}

/// The change `stdout`, status's records, says `compared` made, its paths
/// cut to below `prefix`; `None` for a record of another shape.
fn parsed(stdout: &[u8], prefix: &[u8], compared: Compared) -> Option<Diff> {
    let mut diff = Diff::default();
    let records = stdout
        .split(|&byte| byte == 0)
        .filter(|record| !record.is_empty());
    for record in records {
        let parsed = match record.first() {
            Some(b'1') => ordinary(record, compared),
            Some(b'u') => unmerged(record),
            Some(b'?') if compared == Compared::WorkTree => untracked(record),
            Some(b'?') => continue,
            _ => None,
        };
        let (path, changed, restorable) = parsed?;
        let Some(changed) = changed else {
            continue;
        };
        let path = path.strip_prefix(prefix)?;
        match std::str::from_utf8(path) {
            Ok(path) => {
                match diff.changes.get_mut(path) {
                    // An untracked file at a path the index no longer
                    // holds: `HEAD`'s file before, the disk's after.
                    Some(held) => {
                        held.after = changed.after;
                        diff.restorable.push(path.to_owned());
                    }
                    None => {
                        diff.changes.insert(path.to_owned(), changed);
                    }
                }
                if restorable {
                    diff.restorable.push(path.to_owned());
                }
            }
            Err(error) => {
                let valid = path.get(..error.valid_up_to()).unwrap_or_default();
                let directory = valid.iter().rposition(|&byte| byte == b'/');
                let directory = valid.get(..directory.unwrap_or(0)).unwrap_or_default();
                let directory = String::from_utf8_lossy(directory).into_owned();
                diff.unread.push((directory, changed));
            }
        }
    }
    Some(diff)
}

/// The path and the change of a `1 <XY> <sub> <mH> <mI> <mW> <hH> <hI>
/// <path>` record, the change `None` where `compared` holds none: the index
/// changed nothing staged, or a path the index added is gone from disk;
/// and whether the disk may hold `HEAD`'s bytes again, changed both in
/// the index and on disk.
fn ordinary(record: &[u8], compared: Compared) -> Option<(&[u8], Option<Changed>, bool)> {
    let mut fields = record.splitn(9, |&byte| byte == b' ');
    let [_, xy, _, head, index, disk, head_blob, index_blob, path] =
        std::array::from_fn(|_| fields.next().unwrap_or_default());
    let (&staged, &unstaged) = (xy.first()?, xy.get(1)?);
    let before = blob(head, head_blob)?;
    let after = match compared {
        Compared::Index if staged == b'.' => return Some((path, None, false)),
        Compared::Index => blob(index, index_blob)?,
        // The disk holds what the index stages: its blob is the file's.
        Compared::WorkTree if unstaged == b'.' => blob(index, index_blob)?,
        Compared::WorkTree => match mode(disk)? {
            None => Side::Absent,
            Some(mode) => Side::Disk(mode),
        },
    };
    let restorable = matches!(after, Side::Disk(_)) && staged != b'.';
    let changed =
        (before != Side::Absent || after != Side::Absent).then_some(Changed { before, after });
    Some((path, changed, restorable))
}

/// The path of a `u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>`
/// record, unmerged on both sides: no stage is `HEAD`'s alone.
fn unmerged(record: &[u8]) -> Option<(&[u8], Option<Changed>, bool)> {
    let path = record.splitn(11, |&byte| byte == b' ').nth(10)?;
    let changed = Changed {
        before: Side::Unmerged,
        after: Side::Unmerged,
    };
    Some((path, Some(changed), false))
}

/// The path of a `? <path>` record, a file the work tree added.
fn untracked(record: &[u8]) -> Option<(&[u8], Option<Changed>, bool)> {
    let changed = Changed {
        before: Side::Absent,
        after: Side::Untracked,
    };
    Some((record.strip_prefix(b"? ")?, Some(changed), false))
}

/// The side of a mode and a blob id as a record prints them; `None` for a
/// field of another shape.
fn blob(mode_field: &[u8], id: &[u8]) -> Option<Side> {
    Some(match mode(mode_field)? {
        None => Side::Absent,
        Some(mode) => Side::Blob(mode, std::str::from_utf8(id).ok()?.to_owned()),
    })
}

/// The mode of an octal mode field, `Some(None)` for `000000`: nothing.
fn mode(field: &[u8]) -> Option<Option<Mode>> {
    Some(match field {
        b"000000" => None,
        b"120000" => Some(Mode::Link),
        b"160000" => Some(Mode::Submodule),
        b"100644" => Some(Mode::File { executable: false }),
        b"100755" => Some(Mode::File { executable: true }),
        _ => return None,
    })
}

/// What the work tree and the index changed under `dir` against `HEAD`, as
/// `git diff --raw HEAD` lists it: each tracked path once, with the blob
/// after the change where the disk holds what the index stages, a path
/// taken out of the index deleted whatever the disk holds; and the commit
/// `HEAD` names. The questions of an anchor's repair. Untracked files and
/// paths that are not UTF-8 are left out. One difference, which no repair
/// tells: a file staged and then restored on disk to `HEAD`'s bytes is
/// modified here, with no blob after, where `git diff` hashes it to list
/// nothing; a repair keeps a modified file where it is, as it does an
/// unchanged one, and reading it would cost the repair its bytes.
pub(crate) fn uncommitted(dir: &Path) -> Result<(Option<String>, Vec<Change>)> {
    let diff = diff(dir, Compared::WorkTree, &[])?;
    let changes = diff.changes.into_iter().filter_map(|(path, changed)| {
        let id = |side: &Side| match side {
            // clone: the change names its blobs apart from the diff.
            Side::Blob(_, id) => Some(id.clone()),
            Side::Absent | Side::Disk(_) | Side::Untracked | Side::Unmerged => None,
        };
        let kind = |side: &Side| match side {
            Side::Blob(mode, _) | Side::Disk(mode) => Some(std::mem::discriminant(mode)),
            Side::Absent | Side::Untracked | Side::Unmerged => None,
        };
        let status = match (&changed.before, &changed.after) {
            (Side::Absent, Side::Untracked) => return None,
            (Side::Unmerged, _) => b'U',
            (Side::Absent, _) => b'A',
            (_, Side::Absent | Side::Untracked) => b'D',
            (before, after) if kind(before) != kind(after) => b'T',
            // Both sides hold a path of one kind.
            _ => b'M',
        };
        Some(Change {
            path,
            status,
            before: id(&changed.before),
            after: id(&changed.after).filter(|_| status != b'D'),
        })
    });
    Ok((diff.head, changes.collect()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::super::testing::{git, isolated};
    use super::*;

    /// How each path of `diff` changed, as a letter for each side: `-`
    /// nothing, `f` a file's blob, `l` a link's, `s` a submodule's, `d` the
    /// disk, `u` untracked, `!` unmerged.
    fn sides(diff: &Diff) -> Vec<(&str, String)> {
        let letter = |side: &Side| match side {
            Side::Absent => '-',
            Side::Blob(Mode::File { .. }, _) => 'f',
            Side::Blob(Mode::Link, _) => 'l',
            Side::Blob(Mode::Submodule, _) => 's',
            Side::Disk(_) => 'd',
            Side::Untracked => 'u',
            Side::Unmerged => '!',
        };
        let changes = diff.changes.iter();
        changes
            .map(|(path, c)| {
                (
                    path.as_str(),
                    [letter(&c.before), letter(&c.after)].iter().collect(),
                )
            })
            .collect()
    }

    /// A repository at `dir` whose one commit holds `kept.rs`, `edited.rs`
    /// and `gone.rs`.
    fn committed(dir: &Path) {
        git(dir, &["init", "--quiet"]);
        for file in ["kept.rs", "edited.rs", "gone.rs"] {
            fs::write(dir.join(file), file).unwrap();
        }
        git(dir, &["add", "--all"]);
        commit(dir);
    }

    fn commit(dir: &Path) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"];
        git(
            dir,
            &[&identity[..], &["commit", "--quiet", "-m", "c"]].concat(),
        );
    }

    /// The index holds what is staged alone; the work tree adds what is
    /// not, untracked files git does not ignore among them.
    #[test]
    fn the_index_holds_what_is_staged_and_the_work_tree_every_change() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::write(dir.join("edited.rs"), "staged").unwrap();
        git(dir, &["add", "edited.rs"]);
        fs::write(dir.join("kept.rs"), "unstaged").unwrap();
        fs::remove_file(dir.join("gone.rs")).unwrap();
        fs::write(dir.join("new a b.rs"), "").unwrap();
        fs::write(dir.join(".gitignore"), "/ignored.rs\n").unwrap();
        fs::write(dir.join("ignored.rs"), "").unwrap();

        let staged = diff(dir, Compared::Index, &[]).unwrap();
        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();

        assert_eq!(sides(&staged), [("edited.rs", "ff".to_owned())]);
        let worked = sides(&worked);
        let worked: Vec<(&str, &str)> = worked.iter().map(|(p, s)| (*p, s.as_str())).collect();
        assert_eq!(
            worked,
            [
                (".gitignore", "-u"),
                ("edited.rs", "ff"),
                ("gone.rs", "f-"),
                ("kept.rs", "fd"),
                ("new a b.rs", "-u")
            ]
        );
    }

    /// Neither review writes the index or takes its lock, though a file
    /// whose time moved makes git's view of the index stale.
    #[test]
    fn no_review_writes_the_index() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        let index = dir.join(".git/index");
        // A time before any test ran: the files' stat no longer matches the index.
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        fs::File::options()
            .write(true)
            .open(dir.join("kept.rs"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&index)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let written = || {
            (
                fs::read(&index).unwrap(),
                fs::metadata(&index).unwrap().modified().unwrap(),
            )
        };
        let before = written();

        let staged = diff(dir, Compared::Index, &[]).unwrap();
        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();

        assert_eq!((staged.changes.len(), worked.changes.len()), (0, 0));
        assert!(written() == before, "the index was written");
        assert!(uncommitted(dir).unwrap().1.is_empty());
        assert!(written() == before, "the index was written");
    }

    /// A branch with no commit has nothing before: everything staged is
    /// added.
    #[test]
    fn a_branch_with_no_commit_has_nothing_before() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        fs::write(dir.join("a.rs"), "").unwrap();
        git(dir, &["add", "a.rs"]);
        fs::write(dir.join("b.rs"), "").unwrap();

        let staged = diff(dir, Compared::Index, &[]).unwrap();
        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();

        assert!(staged.head.is_none() && worked.head.is_none());
        assert_eq!(sides(&staged), [("a.rs", "-f".to_owned())]);
        assert_eq!(
            sides(&worked),
            [("a.rs", "-f".to_owned()), ("b.rs", "-u".to_owned())]
        );
    }

    /// A path with a line break is one path; one that is not UTF-8 is kept
    /// as its longest directory that is.
    #[cfg(unix)]
    #[test]
    fn a_path_of_any_bytes_is_one_change() {
        use std::os::unix::ffi::OsStrExt;

        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::create_dir_all(dir.join("src/deep")).unwrap();
        fs::write(dir.join("line\nbreak.rs"), "").unwrap();
        fs::write(dir.join(OsStr::from_bytes(b"src/deep/\xff.rs")), "").unwrap();
        git(dir, &["add", "--all"]);
        fs::create_dir_all(dir.join(OsStr::from_bytes(b"src/\xfe"))).unwrap();
        fs::write(dir.join(OsStr::from_bytes(b"src/\xfe/a.rs")), "").unwrap();

        let staged = diff(dir, Compared::Index, &[]).unwrap();
        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();

        assert_eq!(sides(&staged), [("line\nbreak.rs", "-f".to_owned())]);
        let directories = |diff: &Diff| {
            diff.unread
                .iter()
                // clone: the test compares the directories alone.
                .map(|(d, _)| d.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(directories(&staged), ["src/deep"]);
        assert_eq!(directories(&worked), ["src/deep", "src"]);
    }

    /// A path given narrows the change to it, read literally; with none,
    /// the change is the directory's, a path above it never named and its
    /// own paths relative to it.
    #[test]
    fn paths_narrow_the_change_literally_and_the_directory_bounds_it() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::create_dir(dir.join("sub")).unwrap();
        for file in ["kept.rs", "*.rs", "sub/a.rs", "sub/*.rs"] {
            fs::write(dir.join(file), "changed").unwrap();
        }
        let sub = dir.join("sub");

        let narrowed = diff(dir, Compared::WorkTree, &["*.rs".to_owned()]).unwrap();
        let below = diff(&sub, Compared::WorkTree, &[]).unwrap();

        assert_eq!(sides(&narrowed), [("*.rs", "-u".to_owned())]);
        let below: Vec<&str> = below.changes.keys().map(String::as_str).collect();
        assert_eq!(below, ["*.rs", "a.rs"]);
    }

    /// An unmerged path is unmerged on both sides, in either review.
    #[test]
    fn an_unmerged_path_is_unmerged() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        git(dir, &["checkout", "--quiet", "-b", "other"]);
        fs::write(dir.join("edited.rs"), "theirs").unwrap();
        commit_all(dir);
        git(dir, &["checkout", "--quiet", "-"]);
        fs::write(dir.join("edited.rs"), "ours").unwrap();
        commit_all(dir);
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"];
        let merge = isolated(dir)
            .args(identity)
            .args(["merge", "--quiet", "other"])
            .output()
            .unwrap();
        assert!(!merge.status.success());

        for compared in [Compared::Index, Compared::WorkTree] {
            let found = diff(dir, compared, &[]).unwrap();
            assert_eq!(sides(&found), [("edited.rs", "!!".to_owned())]);
        }
    }

    fn commit_all(dir: &Path) {
        git(dir, &["add", "--all"]);
        commit(dir);
    }

    /// A symbolic link is a link's blob in the index and a link on disk,
    /// never the file it names.
    #[cfg(unix)]
    #[test]
    fn a_link_is_told_from_a_file() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::remove_file(dir.join("kept.rs")).unwrap();
        std::os::unix::fs::symlink("edited.rs", dir.join("kept.rs")).unwrap();
        git(dir, &["add", "kept.rs"]);
        fs::remove_file(dir.join("gone.rs")).unwrap();
        std::os::unix::fs::symlink("edited.rs", dir.join("gone.rs")).unwrap();

        let staged = diff(dir, Compared::Index, &[]).unwrap();
        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();

        assert_eq!(sides(&staged), [("kept.rs", "fl".to_owned())]);
        assert_eq!(worked.changes["gone.rs"].after, Side::Disk(Mode::Link));
        let (_, changes) = uncommitted(dir).unwrap();
        let statuses: Vec<(&str, u8)> = changes
            .iter()
            .map(|c| (c.path.as_str(), c.status))
            .collect();
        assert_eq!(statuses, [("gone.rs", b'T'), ("kept.rs", b'T')]);
    }

    /// A file taken out of the index and kept on disk is `HEAD`'s file
    /// before and the disk's after, marked as may hold `HEAD`'s file again,
    /// and deleted for a repair, as `git diff --raw HEAD` lists it.
    #[test]
    fn a_file_taken_out_of_the_index_is_judged_by_the_disk() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        git(dir, &["rm", "--quiet", "--cached", "kept.rs", "edited.rs"]);
        fs::write(dir.join("edited.rs"), "edited").unwrap();

        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();
        let (_, changes) = uncommitted(dir).unwrap();

        assert_eq!(
            sides(&worked),
            [("edited.rs", "fu".to_owned()), ("kept.rs", "fu".to_owned())]
        );
        let restorable: Vec<&str> = worked.restorable().map(|(path, _)| path).collect();
        assert_eq!(restorable, ["edited.rs", "kept.rs"]);
        let statuses: Vec<(&str, u8, bool)> = changes
            .iter()
            .map(|c| (c.path.as_str(), c.status, c.after.is_some()))
            .collect();
        assert_eq!(
            statuses,
            [("edited.rs", b'D', false), ("kept.rs", b'D', false)]
        );
    }

    /// A file staged and then changed on disk again may hold `HEAD`'s file
    /// while its disk holds `HEAD`'s mode, with `HEAD`'s blob; with another
    /// mode, or changed on disk alone, it is a change.
    #[cfg(unix)]
    #[test]
    fn a_file_staged_and_changed_again_to_head_s_mode_may_be_head_s() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        for file in ["kept.rs", "edited.rs"] {
            fs::write(dir.join(file), "staged").unwrap();
            git(dir, &["add", file]);
            fs::write(dir.join(file), file).unwrap();
        }
        let edited = dir.join("edited.rs");
        fs::set_permissions(&edited, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(dir.join("gone.rs"), "unstaged").unwrap();

        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();
        let staged = diff(dir, Compared::Index, &[]).unwrap();

        let kept = match &worked.changes["kept.rs"].before {
            Side::Blob(_, id) => id.as_str(),
            other => panic!("{other:?}"),
        };
        let restorable: Vec<(&str, &str)> = worked.restorable().collect();
        assert_eq!(restorable, [("kept.rs", kept)]);
        assert_eq!(worked.changes.len(), 3);
        assert_eq!(staged.restorable().count(), 0);
    }
}
