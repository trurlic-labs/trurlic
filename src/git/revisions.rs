//! The questions about commits: the merge base, `HEAD`, and what changed in
//! a work tree since a commit.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::{Error, Result};

use super::encoding::path;
use super::process::{command, failed, finish, run, shown};

/// The best common ancestor of commits `ours` and `theirs`, in the
/// repository holding `dir`: `git merge-base`, `None` when they share no
/// history. Each is a commit id git printed.
pub(crate) fn merge_base(dir: &Path, ours: &str, theirs: &str) -> Result<Option<String>> {
    let args = ["merge-base".as_ref(), ours.as_ref(), theirs.as_ref()];
    let output = finish(command(dir), &args, None)?;
    match output.status.code() {
        Some(0) => match std::str::from_utf8(&output.stdout) {
            Ok(base) => Ok(Some(base.trim_end().to_owned())),
            Err(_) => Err(Error::GitOutput {
                args: shown(&args),
                detail: "a commit id that is not UTF-8",
            }),
        },
        // No common ancestor: the exit status says so, with no output.
        Some(1) if output.stdout.is_empty() => Ok(None),
        // A commit the repository lacks, a fatal error, or a signal.
        _ => Err(failed(dir, &args, output.status, &output.stderr)),
    }
}

/// The commit `HEAD` names in the repository holding `dir`.
pub(crate) fn head(dir: &Path) -> Result<String> {
    let args = ["rev-parse".as_ref(), "--verify".as_ref(), "HEAD".as_ref()];
    let stdout = run(command(dir), dir, &args, None)?;
    String::from_utf8(stdout)
        .map(|id| id.trim_end().to_owned())
        .map_err(|_| Error::GitOutput {
            args: shown(&args),
            detail: "a commit id that is not UTF-8",
        })
}

/// The commit `HEAD` names and the index of the worktree holding a
/// directory, as [`head_and_index`] reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeadAndIndex {
    /// `None` on a branch with no commit yet.
    pub(crate) head: Option<String>,
    /// The index file's path, joined to the directory when git prints it
    /// relative.
    pub(crate) index: PathBuf,
}

/// The commit `HEAD` names and the index of the worktree holding `dir`, in
/// one child: `git rev-parse --git-path index --verify --quiet HEAD`, which
/// prints the index's path, then the commit, or exits 1 after the path on
/// a branch with no commit yet.
pub(crate) fn head_and_index(dir: &Path) -> Result<HeadAndIndex> {
    let args = [
        "rev-parse",
        "--git-path",
        "index",
        "--verify",
        "--quiet",
        "HEAD",
    ]
    .map(OsStr::new);
    let output = finish(command(dir), &args, None)?;
    let mut lines = output.stdout.split(|&byte| byte == b'\n');
    let (index, commit) = (lines.next().unwrap_or_default(), lines.next());
    let head = match (output.status.code(), commit.filter(|line| !line.is_empty())) {
        (Some(0), Some(commit)) => match std::str::from_utf8(commit) {
            Ok(commit) => Some(commit.to_owned()),
            Err(_) => {
                return Err(Error::GitOutput {
                    args: shown(&args),
                    detail: "a commit id that is not UTF-8",
                });
            }
        },
        (Some(1), None) => None,
        // A fatal error, a signal, or output of another shape.
        _ => return Err(failed(dir, &args, output.status, &output.stderr)),
    };
    if index.is_empty() {
        return Err(failed(dir, &args, output.status, &output.stderr));
    }
    Ok(HeadAndIndex {
        head,
        index: dir.join(path(index)),
    })
}

/// Which of `paths`, relative to `dir`, differ in the work tree at `dir`
/// from commit `base`: committed there since, staged or edited and not
/// committed, or untracked. `git diff --name-only`, no rename paired, then
/// `git ls-files --others --directory` with no ignore rule read, each with
/// every path a literal pathspec and without optional locks; a path that
/// is not UTF-8 names no anchor and is left out. A file git ignores is
/// one, as no commit holds it and only the work tree that made it does. A
/// directory git lists whole, untracked or ignored, is not read into, as an
/// ignored build directory would make the listing as long as it is, and
/// only paths asked are given, never a file below an asked directory.
pub(crate) fn changed_since(dir: &Path, base: &str, paths: &[&str]) -> Result<BTreeSet<String>> {
    let pathspecs: Vec<String> = paths
        .iter()
        .map(|path| format!(":(literal){path}"))
        .collect();
    let diff = [
        "--no-optional-locks",
        "diff",
        "--name-only",
        "-z",
        "--relative",
        "--no-renames",
        "--no-ext-diff",
        "--no-textconv",
        base,
        "--",
    ];
    let untracked = [
        "--no-optional-locks",
        "ls-files",
        "-z",
        "--others",
        "--directory",
        "--",
    ];
    let asked: BTreeSet<&str> = paths.iter().copied().collect();
    let mut changed = BTreeSet::new();
    for options in [&diff[..], &untracked[..]] {
        let mut args: Vec<&OsStr> = options.iter().map(OsStr::new).collect();
        args.extend(pathspecs.iter().map(OsStr::new));
        let stdout = run(command(dir), dir, &args, None)?;
        let listed = stdout
            .split(|&byte| byte == 0)
            .filter_map(|path| std::str::from_utf8(path).ok())
            .filter(|path| asked.contains(path))
            .map(str::to_owned);
        changed.extend(listed);
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::super::testing::{git, main_and_linked};
    use super::super::worktrees;
    use super::*;

    /// A branch with no commit has no `HEAD` commit but an index; a
    /// linked worktree reads its own index and the commit its `HEAD` names.
    #[test]
    fn head_and_index_name_the_worktree_s_commit_and_index_none_before_a_commit() {
        let tmp = TempDir::new().unwrap();
        let (main, linked) = main_and_linked(tmp.path());
        let unborn = tmp.path().join("unborn");
        fs::create_dir(&unborn).unwrap();
        git(&unborn, &["init", "--quiet"]);

        let fresh = head_and_index(&unborn).unwrap();
        let read = head_and_index(&linked).unwrap();

        assert_eq!(fresh.head, None);
        assert!(fresh.index.ends_with(".git/index"), "{:?}", fresh.index);
        assert_eq!(read.head, Some(head(&linked).unwrap()));
        assert_ne!(read.index, head_and_index(&main).unwrap().index);
        assert!(
            read.index.ends_with("worktrees/linked/index"),
            "{:?}",
            read.index
        );
    }

    /// The commit each worktree's HEAD names; the fork of two lines is
    /// their merge base, the older commit itself when one holds the other;
    /// and what a work tree changed since a commit, uncommitted edits and
    /// untracked files included, ignored ones too, other paths and an
    /// ignored directory asked left out.
    #[test]
    fn worktrees_name_their_commits_and_the_fork_is_asked_of_the_graph() {
        let tmp = TempDir::new().unwrap();
        let (main, linked) = main_and_linked(tmp.path());
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"];
        fs::write(linked.join("a.rs"), "").unwrap();
        git(&linked, &["add", "a.rs"]);
        let mut commit = identity.to_vec();
        commit.extend(["commit", "--quiet", "-m", "second"]);
        git(&linked, &commit);
        fs::write(linked.join("b.rs"), "").unwrap();
        git(&linked, &["add", "b.rs"]);
        let listed = worktrees(&main).unwrap();
        let (first, second) = (
            listed[0].commit.clone().unwrap(),
            listed[1].commit.clone().unwrap(),
        );

        assert_ne!(first, second);
        assert_eq!(
            merge_base(&main, &first, &second).unwrap(),
            Some(first.clone())
        );
        assert_eq!(
            merge_base(&main, &second, &first).unwrap(),
            Some(first.clone())
        );
        let unknown = "1".repeat(40);
        assert!(matches!(
            merge_base(&main, &unknown, &first),
            Err(Error::GitFailed { .. })
        ));
        fs::write(linked.join("new.rs"), "").unwrap();
        fs::write(linked.join(".gitignore"), "/ignored.rs\n/dist/\n").unwrap();
        fs::write(linked.join("ignored.rs"), "").unwrap();
        fs::create_dir(linked.join("dist")).unwrap();
        fs::write(linked.join("dist/bundle.js"), "").unwrap();
        let asked = ["a.rs", "b.rs", "c.rs", "new.rs", "ignored.rs", "dist"];
        let changed = changed_since(&linked, &first, &asked).unwrap();
        assert_eq!(
            changed,
            BTreeSet::from(["a.rs", "b.rs", "ignored.rs", "new.rs"].map(str::to_owned))
        );
    }
}
