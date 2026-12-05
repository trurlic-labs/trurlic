//! What the graph's repository says of its past, for a review of the
//! graph's changes: the commits of a stretch of the branch with the files
//! each changed, the commit of the last `accept`, the branch's first
//! commit, how the files on disk differ from a commit, the files no
//! commit holds, and the bytes of blobs.

use std::collections::BTreeMap;
use std::ffi::OsStr;

use crate::{Error, Result};

use super::super::process::shown;
use super::oid::Oid;
use super::repository::Repository;

/// One commit of the branch's first-parent line, as `log` reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogCommit {
    pub(crate) id: Oid,
    /// The first line of its message: the tool that wrote it.
    pub(crate) subject: String,
    /// Its `Origin:` trailer.
    pub(crate) origin: Option<String>,
    /// The files it changed against its first parent, each its blob before
    /// and after; `None` where that side holds no file.
    pub(crate) files: Vec<FileBlobs>,
}

/// A file and its blob on each side of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileBlobs {
    /// Its path from the graph directory, `/`-separated.
    pub(crate) path: String,
    pub(crate) before: Option<Oid>,
    /// `None` too where the side after is the disk, whose blob git does
    /// not name.
    pub(crate) after: Option<Oid>,
}

/// The commits `log` read, and whether more were left unread.
#[derive(Debug)]
pub(crate) struct Log {
    /// The newest first.
    pub(crate) commits: Vec<LogCommit>,
    pub(crate) cut: bool,
}

impl Repository {
    /// The commits of the branch's first-parent line after `since`, or
    /// all of them, that change a file under `pathspec`, the newest first,
    /// at most `limit`, each with the files under `pathspec` it changed.
    pub(crate) fn log(&self, since: Option<&Oid>, pathspec: &str, limit: usize) -> Result<Log> {
        let count = format!("--max-count={}", limit.saturating_add(1));
        let range = match since {
            Some(since) => format!("{since}..HEAD"),
            None => "HEAD".to_owned(),
        };
        let format = "--format=%x01%H%x00%s%x00%(trailers:key=Origin,valueonly,separator=%x2C)%x00";
        let args = [
            "log",
            "--first-parent",
            "--no-renames",
            "--raw",
            "--no-abbrev",
            "-z",
            &count,
            format,
            &range,
            "--",
            pathspec,
        ]
        .map(OsStr::new);
        let stdout = self.run(&args, None)?;
        let mut commits = parse_log(&stdout).ok_or_else(|| Error::GitOutput {
            args: shown(&args),
            detail: "a commit record it cannot read",
        })?;
        let cut = commits.len() > limit;
        commits.truncate(limit);
        Ok(Log { commits, cut })
    }

    /// The newest commit of the branch's first-parent line whose subject
    /// is `subject`; `None` where none is. Fails where the branch has no
    /// commit.
    pub(crate) fn last_with_subject(&self, subject: &str) -> Result<Option<Oid>> {
        let pattern = format!("--grep=^{subject}$");
        let args = [
            "rev-list",
            "--first-parent",
            "--max-count=1",
            &pattern,
            "HEAD",
        ]
        .map(OsStr::new);
        let stdout = self.run(&args, None)?;
        one_oid(&stdout).ok_or_else(|| Error::GitOutput {
            args: shown(&args),
            detail: "a line that is no object name",
        })
    }

    /// The branch's commit; `None` in a new repository, which has none:
    /// `rev-parse --quiet` exits 1, and only then, where `HEAD` names no
    /// commit.
    pub(crate) fn branch_head(&self) -> Result<Option<Oid>> {
        let args = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"].map(OsStr::new);
        let stdout = match self.run(&args, None) {
            Ok(stdout) => stdout,
            Err(Error::GitFailed { status, .. }) if status.code() == Some(1) => return Ok(None),
            Err(error) => return Err(error),
        };
        one_oid(&stdout)
            .flatten()
            .map(Some)
            .ok_or_else(|| Error::GitOutput {
                args: shown(&args),
                detail: "a line that is no object name",
            })
    }

    /// The first commit of the branch's first-parent line. Fails where git
    /// does, or the branch has no commit.
    pub(crate) fn first_commit(&self) -> Result<Oid> {
        let args = ["rev-list", "--first-parent", "--max-parents=0", "HEAD"].map(OsStr::new);
        let stdout = self.run(&args, None)?;
        one_oid(&stdout).flatten().ok_or_else(|| Error::GitOutput {
            args: shown(&args),
            detail: "a line that is no object name",
        })
    }

    /// The commit `revision` names; [`Error::UnknownGraphRevision`] where
    /// it names none.
    pub(crate) fn commit_of(&self, revision: &str) -> Result<Oid> {
        let named = format!("{revision}^{{commit}}");
        let args = ["rev-parse", "--verify", "--end-of-options", &named].map(OsStr::new);
        let stdout = self.run(&args, None).map_err(|error| match error {
            Error::GitFailed { .. } => Error::UnknownGraphRevision {
                revision: revision.to_owned(),
            },
            error => error,
        })?;
        one_oid(&stdout).flatten().ok_or_else(|| Error::GitOutput {
            args: shown(&args),
            detail: "a line that is no object name",
        })
    }

    /// The files under `pathspec` the index holds whose bytes on disk
    /// differ from those of `commit`, each with its blob there: one
    /// `diff-index`. A file whose bytes git cannot tell from its stat alone
    /// may be listed though the same.
    pub(crate) fn differ_from(&self, commit: &Oid, pathspec: &str) -> Result<Vec<FileBlobs>> {
        let args: Vec<&OsStr> = vec![
            OsStr::new("diff-index"),
            OsStr::new("--raw"),
            OsStr::new("--no-renames"),
            OsStr::new("--no-abbrev"),
            OsStr::new("-z"),
            commit.as_os_str(),
            OsStr::new("--"),
            OsStr::new(pathspec),
        ];
        let stdout = self.run(&args, None)?;
        let mut files = parse_raw(&stdout).ok_or_else(|| Error::GitOutput {
            args: shown(&args),
            detail: "a raw diff record it cannot read",
        })?;
        for file in &mut files {
            // The disk's side: git names no blob for it.
            file.after = None;
        }
        Ok(files)
    }

    /// The files under `pathspec` on disk that the index does not hold,
    /// so no commit does: one `ls-files`.
    pub(crate) fn untracked(&self, pathspec: &str) -> Result<Vec<FileBlobs>> {
        let others = ["ls-files", "-z", "--others", "--", pathspec].map(OsStr::new);
        let stdout = self.run(&others, None)?;
        let untracked = stdout.split(|&byte| byte == 0).filter(|p| !p.is_empty());
        let files = untracked.map(|path| FileBlobs {
            path: String::from_utf8_lossy(path).into_owned(),
            before: None,
            after: None,
        });
        Ok(files.collect())
    }

    /// The bytes of each of `blobs` the repository holds, by name, from one
    /// `cat-file --batch`.
    pub(crate) fn blobs(&self, blobs: &[&Oid]) -> Result<BTreeMap<Oid, Vec<u8>>> {
        if blobs.is_empty() {
            return Ok(BTreeMap::new());
        }
        let input: Vec<u8> = blobs
            .iter()
            .flat_map(|oid| oid.as_bytes().iter().copied().chain(*b"\n"))
            .collect();
        let args = ["cat-file".as_ref(), "--batch".as_ref()];
        let stdout = self.run(&args, Some(&input))?;
        parse_batch(&stdout).ok_or_else(|| Error::GitOutput {
            args: shown(&args),
            detail: "an object record it cannot read",
        })
    }
}

/// The one object name of `stdout`, a line; `Some(None)` where it is
/// empty.
fn one_oid(stdout: &[u8]) -> Option<Option<Oid>> {
    let line = stdout.strip_suffix(b"\n").unwrap_or(stdout);
    match line {
        [] => Some(None),
        line => Oid::parse(line).map(Some),
    }
}

/// The commits of `log -z --raw` with the format [`Repository::log`]
/// gives; `None` where a record is not of that shape.
fn parse_log(stdout: &[u8]) -> Option<Vec<LogCommit>> {
    let mut commits = Vec::new();
    let mut rest = stdout;
    while let Some(record) = rest.strip_prefix(b"\x01") {
        let mut fields = record.splitn(4, |&byte| byte == 0);
        let id = Oid::parse(fields.next()?)?;
        let subject = String::from_utf8_lossy(fields.next()?).into_owned();
        let origin = fields.next()?;
        let origin = (!origin.is_empty()).then(|| String::from_utf8_lossy(origin).into_owned());
        let after = fields.next().unwrap_or_default();
        // The raw records follow the header's NUL and a line break, up to
        // the next commit's mark.
        let start = after
            .iter()
            .position(|&byte| byte != 0 && byte != b'\n')
            .unwrap_or(after.len());
        let body = after.get(start..)?;
        let end = raw_end(body);
        let files = parse_raw(body.get(..end)?)?;
        commits.push(LogCommit {
            id,
            subject,
            origin,
            files,
        });
        rest = body.get(end..)?;
    }
    rest.is_empty().then_some(commits)
}

/// Where the raw records at the start of `body` end: at the next commit's
/// mark that starts a record, or at its end.
fn raw_end(body: &[u8]) -> usize {
    let mut at = 0;
    while let Some(record) = body.get(at..).filter(|r| r.first() == Some(&b':')) {
        // A record is its fields, a NUL, its path and a NUL.
        let Some(fields) = record.iter().position(|&byte| byte == 0) else {
            return body.len();
        };
        let path = record.get(fields + 1..).unwrap_or_default();
        let Some(name) = path.iter().position(|&byte| byte == 0) else {
            return body.len();
        };
        at += fields + 1 + name + 1;
    }
    at
}

/// The records of `--raw -z --no-renames`: `:<mode> <mode> <blob> <blob>
/// <status>\0<path>\0`, each; `None` where one is of another shape.
fn parse_raw(raw: &[u8]) -> Option<Vec<FileBlobs>> {
    let mut files = Vec::new();
    let mut parts = raw.split(|&byte| byte == 0);
    while let Some(fields) = parts.next() {
        if fields.is_empty() {
            continue;
        }
        let path = parts.next()?;
        let mut fields = fields.strip_prefix(b":")?.split(|&byte| byte == b' ');
        let (_, _) = (fields.next()?, fields.next()?);
        let before = Oid::parse(fields.next()?)?;
        let after = Oid::parse(fields.next()?)?;
        let present = |oid: Oid| (!oid.is_null()).then_some(oid);
        files.push(FileBlobs {
            path: String::from_utf8_lossy(path).into_owned(),
            before: present(before),
            after: present(after),
        });
    }
    Some(files)
}

/// The blobs of `cat-file --batch`: `<name> blob <size>\n<bytes>\n` each,
/// `<name> missing\n` for one the repository lacks, which is left out.
fn parse_batch(stdout: &[u8]) -> Option<BTreeMap<Oid, Vec<u8>>> {
    let mut blobs = BTreeMap::new();
    let mut rest = stdout;
    while !rest.is_empty() {
        let line_end = rest.iter().position(|&byte| byte == b'\n')?;
        let line = rest.get(..line_end)?;
        rest = rest.get(line_end + 1..)?;
        let mut header = line.split(|&byte| byte == b' ');
        let oid = Oid::parse(header.next()?)?;
        match (header.next()?, header.next()) {
            (b"missing", None) => continue,
            (_, Some(size)) => {
                let size: usize = std::str::from_utf8(size).ok()?.parse().ok()?;
                let bytes = rest.get(..size)?;
                blobs.insert(oid, bytes.to_vec());
                rest = rest.get(size..)?.strip_prefix(b"\n")?;
            }
            (_, None) => return None,
        }
    }
    Some(blobs)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// A repository made by [`Repository::create`], with a commit of
    /// `decisions/a.toml` by `apply` under origin `one`, one by `accept`
    /// that edits it and adds `b.toml`, and one by `apply` under `two` that
    /// deletes `b.toml`.
    fn history() -> (TempDir, Repository, Vec<Oid>) {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        let repository = Repository::of(dir);
        repository.create(&["/.state/"]).unwrap();
        fs::create_dir_all(dir.join("decisions")).unwrap();
        let mut commits = Vec::new();
        let mut commit = |files: &[(&str, Option<&str>)], message: &str| {
            for (file, text) in files {
                let path = dir.join(file);
                match text {
                    Some(text) => fs::write(path, text).unwrap(),
                    None => fs::remove_file(path).unwrap(),
                }
            }
            let git = |args: &[&str]| {
                let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
                repository.run(&args, None).unwrap();
            };
            git(&["add", "--all"]);
            git(&["commit", "--quiet", "--cleanup=verbatim", "-m", message]);
            commits.push(repository.head().unwrap().unwrap());
        };
        commit(
            &[("decisions/a.toml", Some("a\n"))],
            "apply\n\nOrigin: one\n",
        );
        commit(
            &[
                ("decisions/a.toml", Some("a2\n")),
                ("decisions/b.toml", Some("b\n")),
            ],
            "accept\n",
        );
        commit(&[("decisions/b.toml", None)], "apply\n\nOrigin: two\n");
        (tmp, repository, commits)
    }

    /// The log lists each commit, the newest first, with its subject, its
    /// origin and the blobs of each file it changed; a window cuts it and
    /// says so; `since` starts it after a commit.
    #[test]
    fn the_log_reads_each_commit_s_subject_origin_and_blobs() {
        let (_tmp, repository, commits) = history();

        let log = repository.log(None, "decisions/", 10).unwrap();

        let read: Vec<(&str, Option<&str>, usize)> = log
            .commits
            .iter()
            .map(|c| (c.subject.as_str(), c.origin.as_deref(), c.files.len()))
            .collect();
        assert_eq!(
            read,
            [
                ("apply", Some("two"), 1),
                ("accept", None, 2),
                ("apply", Some("one"), 1)
            ]
        );
        assert!(!log.cut);
        let ids: Vec<&Oid> = log.commits.iter().map(|c| &c.id).collect();
        assert_eq!(ids, [&commits[2], &commits[1], &commits[0]]);
        let deleted = &log.commits[0].files[0];
        assert_eq!(deleted.path, "decisions/b.toml");
        assert!(deleted.before.is_some() && deleted.after.is_none());
        let added = &log.commits[2].files[0];
        assert!(added.before.is_none() && added.after.is_some());

        let cut = repository.log(None, "decisions/", 2).unwrap();
        assert_eq!((cut.commits.len(), cut.cut), (2, true));
        let since = repository.log(Some(&commits[1]), "decisions/", 10).unwrap();
        assert_eq!(since.commits.len(), 1);
    }

    /// The last `accept` is found by its subject, and none where no commit
    /// has it; the first commit is the line's root; a revision is read as
    /// its commit, and one that names none fails.
    #[test]
    fn the_last_accept_the_first_commit_and_a_revision_are_read_as_commits() {
        let (_tmp, repository, commits) = history();

        assert_eq!(
            repository.last_with_subject("accept").unwrap(),
            Some(commits[1].clone())
        );
        assert_eq!(repository.last_with_subject("migrate").unwrap(), None);
        assert_eq!(repository.first_commit().unwrap(), commits[0]);
        assert_eq!(repository.commit_of("HEAD~2").unwrap(), commits[0]);
        let unknown = repository.commit_of("no-such-thing");
        assert!(
            matches!(&unknown, Err(Error::UnknownGraphRevision { revision }) if revision == "no-such-thing"),
            "{unknown:?}"
        );
    }

    /// The disk's differences from a commit list a file edited and one
    /// deleted, and the untracked files one no commit holds; the blobs
    /// read back as their bytes.
    #[test]
    fn the_disk_s_differences_from_a_commit_and_the_blobs_are_read() {
        let (tmp, repository, commits) = history();
        let dir = tmp.path();
        fs::write(dir.join("decisions/a.toml"), "a3\n").unwrap();
        fs::write(dir.join("decisions/c.toml"), "c\n").unwrap();

        let differ = repository.differ_from(&commits[1], "decisions/").unwrap();
        let untracked = repository.untracked("decisions/").unwrap();

        let mut paths: Vec<(&str, bool)> = differ
            .iter()
            .map(|f| (f.path.as_str(), f.before.is_some()))
            .collect();
        paths.sort_unstable();
        assert_eq!(
            paths,
            [("decisions/a.toml", true), ("decisions/b.toml", true)]
        );
        let untracked: Vec<&str> = untracked.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(untracked, ["decisions/c.toml"]);
        let blobs: Vec<&Oid> = differ.iter().filter_map(|f| f.before.as_ref()).collect();
        let read = repository.blobs(&blobs).unwrap();
        let mut texts: Vec<&[u8]> = read.values().map(Vec::as_slice).collect();
        texts.sort_unstable();
        assert_eq!(texts, [b"a2\n".as_slice(), b"b\n".as_slice()]);
    }
}
