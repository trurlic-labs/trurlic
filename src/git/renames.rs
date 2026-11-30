//! What the history of the calling branch says of the code root: its
//! newest commits with the changes each made, or the newest changes of
//! given paths, each log parsed as git prints it and ended once its reader
//! has what it needs; what the work tree and the index changed against
//! `HEAD`; and the bytes of blobs. A change names the
//! blob its path held before and after it, so a file that moved unchanged
//! is the same blob leaving one path and reaching another, which trurlic
//! reads without git's similarity scoring. Every path is relative to the
//! directory git runs in (`--relative`, `<rev>:./<path>`), as an anchor is
//! to its code root, so a path outside that directory is never named; a
//! path that is not UTF-8 names no anchor and is left out.
//!
//! No rename detection, external diff or text conversion runs, and every
//! command runs with the settings of [`PINNED`], so no configuration of the
//! user's changes what it prints.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::ops::{ControlFlow, Range};
use std::path::Path;
use std::process::Command;

use crate::{Error, Result};

use super::process::{MAX_OUTPUT_BYTES, command, run, shown, streamed};

/// The newest commits of `HEAD`'s history the walk lists, in topological
/// order: what a repair is judged by. A file whose code moved before them
/// gets no repair.
const MAX_WALKED_COMMITS: usize = 10_000;

/// The settings every history read runs with, each one a user's
/// configuration may set otherwise: a signature check prints its lines
/// before a commit's header; without the root commit's paths, a file added
/// there has no commit that added it; following a single path asked prints
/// a rename record no change is read as; another encoding of the log's
/// text would not be UTF-8; a color code would sit in what is parsed.
const PINNED: [&str; 6] = [
    "log.showSignature=false",
    "log.showRoot=true",
    "log.follow=false",
    "i18n.logOutputEncoding=UTF-8",
    "color.ui=never",
    "color.diff=never",
];

/// The options of every log of changes: each change with the blobs before
/// and after it, paths relative to the directory git runs in, NUL-separated,
/// newest commit first in topological order.
const LOGGED: [&str; 8] = [
    "log",
    "--raw",
    "--no-renames",
    "--no-abbrev",
    "--relative",
    "--topo-order",
    "-z",
    "--format=commit %H",
];

/// `git -C <dir>` with [`PINNED`], for its caller to add to.
fn history(dir: &Path) -> Command {
    let mut command = command(dir);
    for setting in PINNED {
        command.arg("-c").arg(setting);
    }
    command
}

/// One change of a path, as `--raw` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) path: String,
    /// The letter of its status: `A`, `D`, `M` or `T`.
    pub(crate) status: u8,
    /// The blob at the path before the change and after it; `None` where
    /// git names none: nothing was there, or, for the work tree, git did
    /// not hash the file.
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
}

/// A commit of a log, and the changes it made against its first parent:
/// none for a merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Commit {
    pub(crate) id: String,
    pub(crate) changes: Vec<Change>,
}

/// Hand `visit` each of the [`MAX_WALKED_COMMITS`] newest commits of
/// `HEAD`'s history, newest first, each listed after every commit that
/// descends from it, with the changes it made under `dir`, until `visit`
/// breaks: one walk with no pathspec, read as git prints it and ended
/// there. Fails on an unborn branch.
pub(crate) fn walk(dir: &Path, visit: impl FnMut(Commit) -> ControlFlow<()>) -> Result<()> {
    let count = format!("--max-count={MAX_WALKED_COMMITS}");
    let options: Vec<&str> = LOGGED
        .into_iter()
        .chain([count.as_str(), "HEAD", "--"])
        .collect();
    logged(dir, &options, None, visit)
}

/// The changes a log limited to paths listed, by path, newest first, each
/// with its commit's id.
pub(crate) type PathChanges = BTreeMap<String, Vec<(String, Change)>>;

/// The newest changes of each path of `asked`, relative to `dir`, as many
/// as it names, in `HEAD`'s history, newest first in the order of
/// [`walk`], each with its commit's id: one log of every commit but a merge
/// that changed one of them, the paths given as literal pathspecs, read
/// until each path has shown its count. A file under a path is no change
/// of it: excluded, unless another path asked is under it, and then the
/// path is settled with no change at the first such file listed. A path
/// holding a line break, which the pathspecs' lines cannot carry, gets
/// none.
pub(crate) fn newest_changes(dir: &Path, asked: &BTreeMap<&str, usize>) -> Result<PathChanges> {
    let mut found = PathChanges::new();
    let mut left: BTreeMap<&str, usize> = asked
        .iter()
        .filter(|&(path, &count)| !path.contains('\n') && count > 0)
        .map(|(&path, &count)| (path, count))
        .collect();
    if left.is_empty() {
        return Ok(found);
    }
    let mut input = b"--\n".to_vec();
    for path in left.keys() {
        input.extend_from_slice(format!(":(literal){path}\n").as_bytes());
        // A file under the path, were it a directory once, is no change of
        // it, unless the exclusion would hide another path asked.
        let under = format!("{path}/");
        let mut after = left.range(under.as_str()..);
        if !after
            .next()
            .is_some_and(|(other, _)| other.starts_with(&under))
        {
            input.extend_from_slice(format!(":(exclude,literal){under}\n").as_bytes());
        }
    }
    let more = ["--full-history", "--no-merges", "HEAD", "--stdin"];
    let options: Vec<&str> = LOGGED.into_iter().chain(more).collect();
    logged(dir, &options, Some(&input), |commit| {
        for change in commit.changes {
            // A file under a path no exclusion covers shows that path a
            // directory there, settled with no change of its own.
            if !asked.contains_key(change.path.as_str()) {
                for (at, _) in change.path.match_indices('/') {
                    left.remove(change.path.get(..at).unwrap_or_default());
                }
            }
            let Some(count) = left.get_mut(change.path.as_str()) else {
                continue;
            };
            *count -= 1;
            if *count == 0 {
                left.remove(change.path.as_str());
            }
            // clone: the map keys each change by its path.
            let listed = found.entry(change.path.clone()).or_default();
            // clone: each change names its commit.
            listed.push((commit.id.clone(), change));
        }
        if left.is_empty() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    Ok(found)
}

/// Run the log of `options` in `dir`, `input` on its stdin, handing
/// `visit` each commit whole as git prints it, until `visit` breaks.
fn logged(
    dir: &Path,
    options: &[&str],
    input: Option<&[u8]>,
    visit: impl FnMut(Commit) -> ControlFlow<()>,
) -> Result<()> {
    let args: Vec<&OsStr> = options.iter().map(OsStr::new).collect();
    let read = streamed(history(dir), dir, &args, input, |stdout| {
        commits(&mut || stdout.token(), visit)
    })?;
    read.ok_or_else(|| Error::GitOutput {
        args: shown(&args),
        detail: "a change before any `commit <id>` record, or one cut short",
    })
}

/// Hand `visit` each commit `next` reads, with its changes, once the next
/// record or the end shows it whole, until `visit` breaks or the output
/// ends; `None` for a change before any commit or one cut short.
fn commits(
    next: &mut impl FnMut() -> Option<Vec<u8>>,
    mut visit: impl FnMut(Commit) -> ControlFlow<()>,
) -> Option<()> {
    let mut current: Option<Commit> = None;
    loop {
        match record(next)? {
            Record::Commit(id) => {
                let changes = Vec::new();
                let whole = current.replace(Commit { id, changes });
                if whole.is_some_and(|commit| visit(commit).is_break()) {
                    return Some(());
                }
            }
            Record::Change(change) => current.as_mut()?.changes.push(change),
            Record::Unread => {}
            Record::End => {
                if let Some(commit) = current {
                    let _ = visit(commit);
                }
                return Some(());
            }
        }
    }
}

/// What the work tree and the index changed under `dir` against `HEAD`,
/// each path once: staged or not, untracked files left out.
pub(crate) fn uncommitted(dir: &Path) -> Result<Vec<Change>> {
    // A read: git writes no refreshed index of the project's repository.
    let args: Vec<&OsStr> = [
        "--no-optional-locks",
        "diff",
        "--raw",
        "--no-renames",
        "--no-abbrev",
        "--relative",
        "-z",
        "HEAD",
        "--",
    ]
    .iter()
    .map(OsStr::new)
    .collect();
    let changes = streamed(history(dir), dir, &args, None, |stdout| {
        let mut changes = Vec::new();
        loop {
            match record(&mut || stdout.token())? {
                Record::Change(change) => changes.push(change),
                Record::Unread => {}
                Record::End => return Some(changes),
                Record::Commit(_) => return None,
            }
        }
    })?;
    changes.ok_or_else(|| Error::GitOutput {
        args: shown(&args),
        detail: "a change record cut short",
    })
}

/// One record of `--raw -z` output under `--format='commit %H'`.
#[derive(Debug, PartialEq, Eq)]
enum Record {
    Commit(String),
    Change(Change),
    /// A change of a path that is not UTF-8, which names no anchor.
    Unread,
    /// The end of the output.
    End,
}

/// The next record `next` reads of `--raw -z --no-renames` output, a
/// commit's header or a change: `:<mode> <mode> <blob> <blob> <status>`,
/// then the path, a token of its own whatever bytes it holds. `None` for a
/// record cut short.
fn record(next: &mut impl FnMut() -> Option<Vec<u8>>) -> Option<Record> {
    let mut filled = || {
        // An empty token is no record and no path.
        std::iter::from_fn(&mut *next).find(|token| !token.is_empty())
    };
    let Some(token) = filled() else {
        return Some(Record::End);
    };
    let token = token.strip_prefix(b"\n").unwrap_or(&token);
    if let Some(id) = token.strip_prefix(b"commit ") {
        return Some(Record::Commit(std::str::from_utf8(id).ok()?.to_owned()));
    }
    let fields = std::str::from_utf8(token.strip_prefix(b":")?).ok()?;
    let [_, _, before, after, status] = fields.split(' ').collect::<Vec<_>>()[..] else {
        return None;
    };
    let &status = status.as_bytes().first()?;
    let Ok(path) = String::from_utf8(filled()?) else {
        return Some(Record::Unread);
    };
    Some(Record::Change(Change {
        path,
        status,
        before: blob(before),
        after: blob(after),
    }))
}

/// The blob id `--raw` printed, `None` for git's all-zero id.
fn blob(id: &str) -> Option<String> {
    (!id.bytes().all(|byte| byte == b'0')).then(|| id.to_owned())
}

/// The name of the file at `path`, relative to the directory git runs in,
/// at `revision`, as `cat-file` reads one.
pub(crate) fn at_revision(revision: &str, path: &str) -> String {
    format!("{revision}:./{path}")
}

/// The blobs one read gave: git's output, and where each name's bytes are
/// in it.
#[derive(Debug, Default)]
pub(crate) struct Blobs {
    stdout: Vec<u8>,
    at: BTreeMap<String, Range<usize>>,
}

impl Blobs {
    /// The bytes of the blob git read for `name`.
    pub(crate) fn get(&self, name: &str) -> Option<&[u8]> {
        let at = self.at.get(name)?;
        self.stdout.get(at.start..at.end)
    }
}

/// The bytes git names a blob of at most `max` bytes for, for each of
/// `names`, a blob id or a name from [`at_revision`]: `git cat-file
/// --batch-check` for the sizes, then `--batch` for the blobs within the
/// bound, two processes for them all. Blobs are taken in the order of
/// `names` while their output fits [`MAX_OUTPUT_BYTES`]; the rest, a name
/// holding a line break, which the batch's lines cannot carry, and one git
/// names no blob for are left out.
pub(crate) fn blobs(dir: &Path, names: &[String], max: u64) -> Result<Blobs> {
    let lines = |names: &[&String]| -> Vec<u8> {
        let mut input = Vec::new();
        for name in names {
            input.extend_from_slice(name.as_bytes());
            input.push(b'\n');
        }
        input
    };
    let asked: Vec<&String> = names.iter().filter(|name| !name.contains('\n')).collect();
    if asked.is_empty() {
        return Ok(Blobs::default());
    }
    let check = [OsStr::new("cat-file"), OsStr::new("--batch-check")];
    let sizes = run(history(dir), dir, &check, Some(&lines(&asked)))?;
    let fitting = fitting(asked, &sizes, max);
    if fitting.is_empty() {
        return Ok(Blobs::default());
    }
    let batch = [OsStr::new("cat-file"), OsStr::new("--batch")];
    let stdout = run(history(dir), dir, &batch, Some(&lines(&fitting)))?;
    let ranges = parse_batch(&stdout).ok_or_else(|| Error::GitOutput {
        args: shown(&batch),
        detail: "a blob record cut short",
    })?;
    // clone: each blob is keyed by the name it was asked by.
    let at = fitting.into_iter().cloned().zip(ranges).collect();
    Ok(Blobs { stdout, at })
}

/// Of `asked`, in order, those `sizes`, the lines `cat-file --batch-check`
/// printed of them, name a blob of at most `max` bytes, while the batch's
/// output of them fits [`MAX_OUTPUT_BYTES`].
fn fitting<'a>(asked: Vec<&'a String>, sizes: &[u8], max: u64) -> Vec<&'a String> {
    let mut room = MAX_OUTPUT_BYTES;
    asked
        .into_iter()
        .zip(sizes.split(|&byte| byte == b'\n'))
        .filter_map(|(name, line)| Some((name, blob_size(line).filter(|&size| size <= max)?)))
        .take_while(
            |&(_, size)| match room.checked_sub(size.saturating_add(RECORD_BYTES)) {
                Some(left) => {
                    room = left;
                    true
                }
                None => false,
            },
        )
        .map(|(name, _)| name)
        .collect()
}

/// The most bytes `cat-file --batch` prints around one blob: its header
/// line, `<id> blob <size>`, a SHA-256 id included, and the line break
/// after the bytes.
const RECORD_BYTES: u64 = 100;

/// The size of a `--batch-check` line naming a blob, `<id> blob <size>`.
fn blob_size(line: &[u8]) -> Option<u64> {
    let line = std::str::from_utf8(line).ok()?;
    let mut fields = line.split(' ');
    let (_, kind, size) = (fields.next()?, fields.next()?, fields.next()?);
    (kind == "blob").then(|| size.parse().ok()).flatten()
}

/// Where the contents of each record of `cat-file --batch` are in
/// `stdout`: `<id> <type> <size>`, a line break, the bytes, a line break.
fn parse_batch(stdout: &[u8]) -> Option<Vec<Range<usize>>> {
    let mut contents = Vec::new();
    let mut at = 0;
    while at < stdout.len() {
        let rest = stdout.get(at..)?;
        let header_end = rest.iter().position(|&byte| byte == b'\n')?;
        let size = usize::try_from(blob_size(rest.get(..header_end)?)?).ok()?;
        let start = at + header_end + 1;
        let end = start.checked_add(size)?;
        stdout.get(start..=end)?;
        contents.push(start..end);
        at = end + 1;
    }
    Some(contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The records `stdout` holds, read token by token as a child's output
    /// is; `None` for one cut short.
    fn records(stdout: &[u8]) -> Option<Vec<Record>> {
        let mut tokens = stdout.split(|&byte| byte == 0).map(<[u8]>::to_vec);
        let mut found = Vec::new();
        loop {
            match record(&mut || tokens.next())? {
                Record::End => return Some(found),
                other => found.push(other),
            }
        }
    }

    fn change(path: &str, status: u8, before: Option<&str>, after: Option<&str>) -> Change {
        Change {
            path: path.to_owned(),
            status,
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
        }
    }

    #[test]
    fn each_commit_lists_its_changes_with_their_blobs_newest_first() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let zero = "0".repeat(40);
        let stdout = format!(
            "commit c2\0\n:100644 100644 {a} {b} M\0x.rs\0:000000 100644 {zero} {a} A\0y z.rs\0\
             commit c1\0\n:100644 000000 {b} {zero} D\0gone.rs\0commit c0\0"
        );

        assert_eq!(
            records(stdout.as_bytes()).unwrap(),
            [
                Record::Commit("c2".into()),
                Record::Change(change("x.rs", b'M', Some(&a), Some(&b))),
                Record::Change(change("y z.rs", b'A', None, Some(&a))),
                Record::Commit("c1".into()),
                Record::Change(change("gone.rs", b'D', Some(&b), None)),
                Record::Commit("c0".into()),
            ]
        );
        assert_eq!(
            records(format!(":100644 100644 {a} {b} M\0").as_bytes()),
            None
        );
        assert_eq!(records(b":100644 M\0a.rs\0"), None);
        assert_eq!(records(b""), Some(Vec::new()));
    }

    /// A path is the token after its change whatever bytes it holds: a line
    /// break, the text of a header or of a change, are its own; one that is
    /// not UTF-8 is a change left unread, not a record cut short.
    #[test]
    fn a_path_of_any_bytes_is_read_as_a_path() {
        let a = "a".repeat(40);
        let mut stdout = Vec::new();
        for path in [&b"one\ntwo.rs"[..], b"commit x", b":100644 y", b"\xff.rs"] {
            stdout.extend_from_slice(format!(":000000 100644 {a} {a} A\0").as_bytes());
            stdout.extend_from_slice(path);
            stdout.push(0);
        }

        let found = records(&stdout).unwrap();

        let added = |path: &str| Record::Change(change(path, b'A', Some(&a), Some(&a)));
        let expected = [
            added("one\ntwo.rs"),
            added("commit x"),
            added(":100644 y"),
            Record::Unread,
        ];
        assert_eq!(found, expected);
    }

    /// Each commit is handed over whole, at the next header, and no token is
    /// read past the header that follows the commit the visit stops at.
    #[test]
    fn a_visit_that_stops_reads_no_further_commit() {
        let a = "a".repeat(40);
        let stdout = format!("commit c2\0:000000 100644 {a} {a} A\0x.rs\0commit c1\0commit c0\0:");
        let mut tokens = stdout
            .as_bytes()
            .split(|&byte| byte == 0)
            .map(<[u8]>::to_vec);
        let mut seen = Vec::new();

        let read = commits(&mut || tokens.next(), |commit| {
            seen.push((commit.id, commit.changes.len()));
            ControlFlow::Break(())
        });

        assert_eq!(read, Some(()));
        assert_eq!(seen, [("c2".to_owned(), 1)]);
        assert_eq!(tokens.next(), Some(b"commit c0".to_vec()));
    }

    #[test]
    fn a_batch_of_blobs_is_read_record_by_record() {
        let stdout = b"aa blob 3\nabc\nbb blob 0\n\ncc blob 2\n\n\n\n";

        let ranges = parse_batch(stdout).unwrap();
        let contents: Vec<&[u8]> = ranges.into_iter().map(|at| &stdout[at]).collect();
        assert_eq!(contents, [&b"abc"[..], b"", b"\n\n"]);
        assert_eq!(parse_batch(b"aa blob 5\nab\n"), None);
        assert_eq!(blob_size(b"x.rs missing"), None);
        assert_eq!(blob_size(b"aa tree 12"), None);
    }
}
