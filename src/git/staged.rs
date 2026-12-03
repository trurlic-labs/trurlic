//! What the index stages, read where git puts it: the work tree's own
//! index, or inside a `pre-commit` hook the index of the commit being
//! made, which `git commit -a` and `git commit <path>` write apart and
//! name in `GIT_INDEX_FILE`; and where the disk cannot stand for it, which
//! the code tree of the staged side reads the index's blob in place of.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::{Error, Result};

use super::diff::{diffed_by, tree_of, under};
use super::patch::Pair;
use super::process::{command, run, shown, with_index};
use super::revisions::{HeadAndIndex, head_and_index};

/// The index file `GIT_INDEX_FILE` names: inside a `pre-commit` hook, the
/// index of the commit being made, which `git commit -a` and `git commit
/// <path>` write apart from the work tree's own.
pub(super) fn named_index() -> Option<OsString> {
    std::env::var_os("GIT_INDEX_FILE")
}

/// The index file a read of what is staged takes in place of the work
/// tree's own at `own`: the one `named` names, made absolute against the
/// process's directory, where it exists and its directory is `own`'s, each
/// with its symlinks followed, as git puts the index of a commit it is
/// making. `None` where nothing is named or no file is at the name, an
/// empty name among them: git would read an empty index, whose tree no
/// commit judged here holds. Fails for an existing index elsewhere,
/// another repository's among them, which would judge a tree other than
/// the commit's.
pub(super) fn hook_index(named: Option<&OsStr>, own: &Path) -> Result<Option<PathBuf>> {
    let Some(index) = named.and_then(|named| std::path::absolute(named).ok()) else {
        return Ok(None);
    };
    if !index.is_file() {
        return Ok(None);
    }
    let directory = |path: &Path| std::fs::canonicalize(path.parent()?).ok();
    let beside = directory(&index).zip(directory(own));
    if beside.is_some_and(|(found, own)| found == own) {
        return Ok(Some(index));
    }
    Err(Error::IndexFileElsewhere {
        index,
        beside: own.parent().map(Path::to_owned).unwrap_or_default(),
    })
}

/// What the index holds under a directory, and where the disk cannot stand
/// for it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Staged {
    /// Each path a commit of the index holds.
    pub(crate) tracked: BTreeSet<String>,
    /// Each of those paths whose file on disk is not known to be the
    /// index's, gone from disk included, with the blob of the index's file
    /// there; `None` where the index holds a link or a submodule.
    pub(crate) differ: BTreeMap<String, Option<String>>,
}

/// What a commit of the index of the work tree holding `dir`, or of the one
/// a hook names ([`named_index`], [`hook_index`]), holds under `dir`, and
/// where the disk cannot stand for it.
///
/// One `rev-parse` names the work tree's own index and `HEAD`. One
/// `ls-files` lists the index's entries: where git found the disk changed
/// or gone, where an entry is marked skip-worktree or assume-unchanged,
/// whose disk git never compares, so a sparse checkout's absent files and a
/// file edited under the mark are read from the index, and where neither,
/// the disk holds the index's file. Two `diff-index --cached` against
/// `HEAD`, with an intent-to-add entry shown and hidden, tell such entries,
/// which a commit leaves out, from an empty file staged: a path they
/// disagree on is one. An unmerged path is taken as the disk holds it, and
/// a path that is not UTF-8 is left out, as the walk never takes one.
pub(crate) fn staged(dir: &Path) -> Result<Staged> {
    staged_in(dir, named_index().as_deref())
}

/// [`staged`], `named` the index file the environment names.
fn staged_in(dir: &Path, named: Option<&OsStr>) -> Result<Staged> {
    let HeadAndIndex { head, index } = head_and_index(dir)?;
    let index = hook_index(named, &index)?;
    let git = || match &index {
        Some(index) => with_index(dir, index),
        None => command(dir),
    };
    let options = [
        "--no-optional-locks",
        "ls-files",
        "-z",
        "-t",
        "-v",
        "--stage",
        "--modified",
        "--deleted",
    ];
    let args = options.map(OsStr::new);
    let stdout = run(git(), dir, &args, None)?;
    let mut staged = parsed(&stdout).ok_or_else(|| Error::GitOutput {
        args: shown(&args),
        detail: "an index entry of another shape",
    })?;
    let trees = [tree_of(dir, head.as_deref())?];
    let cached = |shown: &str| -> Result<BTreeMap<Vec<u8>, Pair>> {
        let options = ["diff-index", "--cached", shown];
        let pairs = diffed_by(git(), dir, &options, &trees, &under(&[]))?;
        // clone: each pair is keyed by its own path.
        Ok(pairs.into_iter().map(|p| (p.path.clone(), p)).collect())
    };
    let hidden = cached("--ita-invisible-in-index")?;
    for (path, pair) in cached("--ita-visible-in-index")? {
        if hidden.get(&path) != Some(&pair)
            && let Ok(path) = std::str::from_utf8(&path)
        {
            staged.tracked.remove(path);
            staged.differ.remove(path);
        }
    }
    Ok(staged)
}

/// What `stdout`'s records say of the index, each `<tag> <mode> <blob>
/// <stage>\t<path>`: every entry once with its own tag, `H` for one git
/// compares with the disk, then again as `C` where the disk changed its
/// file or as `R` where the disk lacks it. A record at stage 0 tagged
/// otherwise than `H` differs: changed, gone, or marked so git never
/// compares it, `S` skip-worktree and a lowercase tag assume-unchanged.
/// `None` for a record of another shape.
fn parsed(stdout: &[u8]) -> Option<Staged> {
    let mut staged = Staged::default();
    for record in stdout.split(|&byte| byte == 0).filter(|r| !r.is_empty()) {
        let (&tag, rest) = record.split_first()?;
        let rest = rest.strip_prefix(b" ")?;
        let at = rest.iter().position(|&byte| byte == b'\t')?;
        let (entry, path) = (rest.get(..at)?, rest.get(at + 1..)?);
        let mut fields = entry.split(|&byte| byte == b' ');
        let (mode, id, stage) = (fields.next()?, fields.next()?, fields.next()?);
        let id = std::str::from_utf8(id).ok()?;
        let Ok(path) = std::str::from_utf8(path) else {
            continue;
        };
        staged.tracked.insert(path.to_owned());
        // A stage of an unmerged path, whose disk stands, is no change.
        if tag != b'H' && stage == b"0" {
            let file = matches!(mode, b"100644" | b"100755").then(|| id.to_owned());
            staged.differ.insert(path.to_owned(), file);
        }
    }
    Some(staged)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::super::testing::{git, isolated};
    use super::*;

    /// A repository at `dir` whose one commit holds `a.rs`, `b.rs`,
    /// `c.rs` and a link `l.rs`.
    fn committed(dir: &Path) {
        git(dir, &["init", "--quiet"]);
        for file in ["a.rs", "b.rs", "c.rs"] {
            fs::write(dir.join(file), file).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("a.rs", dir.join("l.rs")).unwrap();
        commit_all(dir);
    }

    fn commit_all(dir: &Path) {
        git(dir, &["add", "--all"]);
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"];
        git(
            dir,
            &[&identity[..], &["commit", "--quiet", "-m", "c"]].concat(),
        );
    }

    /// The blob the index holds at `path`.
    fn blob(dir: &Path, path: &str) -> String {
        let output = isolated(dir)
            .args(["rev-parse", &format!(":{path}")])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn differ(found: &Staged) -> Vec<(&str, Option<&str>)> {
        let differ = found.differ.iter();
        differ
            .map(|(path, id)| (path.as_str(), id.as_deref()))
            .collect()
    }

    fn tracked(found: &Staged) -> Vec<&str> {
        found.tracked.iter().map(String::as_str).collect()
    }

    /// A file the disk changed or deleted differs, with the index's blob,
    /// a link's with none; one staged as the disk holds it does not; and a
    /// path the index holds nothing at, ignored or not, is not tracked.
    #[cfg(unix)]
    #[test]
    fn the_index_differs_from_the_disk_where_a_file_changed_or_went() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::write(dir.join("a.rs"), "edited").unwrap();
        fs::remove_file(dir.join("b.rs")).unwrap();
        fs::write(dir.join("c.rs"), "staged").unwrap();
        git(dir, &["add", "c.rs"]);
        fs::remove_file(dir.join("l.rs")).unwrap();
        std::os::unix::fs::symlink("b.rs", dir.join("l.rs")).unwrap();
        fs::create_dir(dir.join("new")).unwrap();
        fs::write(dir.join("new/x.rs"), "").unwrap();
        fs::write(dir.join(".gitignore"), "*.log\n").unwrap();
        fs::write(dir.join("t.log"), "").unwrap();

        let found = staged(dir).unwrap();

        let (a, b) = (blob(dir, "a.rs"), blob(dir, "b.rs"));
        assert_eq!(
            differ(&found),
            [
                ("a.rs", Some(a.as_str())),
                ("b.rs", Some(b.as_str())),
                ("l.rs", None)
            ]
        );
        assert_eq!(tracked(&found), ["a.rs", "b.rs", "c.rs", "l.rs"]);
    }

    /// An entry git never compares with the disk, marked skip-worktree,
    /// absent from disk or not, or assume-unchanged, differs with the
    /// index's blob, whatever the disk holds.
    #[test]
    fn an_entry_git_never_compares_with_the_disk_differs() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        git(dir, &["update-index", "--skip-worktree", "a.rs", "b.rs"]);
        git(dir, &["update-index", "--assume-unchanged", "c.rs"]);
        fs::write(dir.join("a.rs"), "edited unstaged").unwrap();
        fs::remove_file(dir.join("b.rs")).unwrap();
        fs::write(dir.join("c.rs"), "edited unstaged").unwrap();

        let found = staged(dir).unwrap();

        let ids = ["a.rs", "b.rs", "c.rs"].map(|path| blob(dir, path));
        let expected: Vec<(&str, Option<&str>)> = ["a.rs", "b.rs", "c.rs"]
            .into_iter()
            .zip(ids.iter().map(|id| Some(id.as_str())))
            .collect();
        assert_eq!(differ(&found), expected);
    }

    /// An intent-to-add entry, which a commit leaves out, is not tracked,
    /// on disk or gone from it, and its path in `HEAD` taken out of the
    /// index with it; an empty file staged is.
    #[test]
    fn an_intent_to_add_entry_is_no_file_of_the_commit() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::write(dir.join("intended.rs"), "fn f() {}").unwrap();
        fs::write(dir.join("gone.rs"), "").unwrap();
        fs::write(dir.join("empty.rs"), "").unwrap();
        git(dir, &["add", "empty.rs"]);
        git(dir, &["rm", "--quiet", "--cached", "a.rs"]);
        git(dir, &["add", "-N", "intended.rs", "gone.rs", "a.rs"]);
        fs::remove_file(dir.join("gone.rs")).unwrap();

        let found = staged(dir).unwrap();

        assert_eq!(tracked(&found), ["b.rs", "c.rs", "empty.rs", "l.rs"]);
        assert!(found.differ.is_empty(), "{:?}", found.differ);
    }

    /// A path the index holds unmerged is tracked and taken as the disk
    /// holds it, though each of its stages differs from the disk.
    #[test]
    fn an_unmerged_path_is_taken_as_the_disk_holds_it() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        git(dir, &["checkout", "--quiet", "-b", "other"]);
        fs::write(dir.join("a.rs"), "theirs").unwrap();
        commit_all(dir);
        git(dir, &["checkout", "--quiet", "-"]);
        fs::write(dir.join("a.rs"), "ours").unwrap();
        commit_all(dir);
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"];
        let merge = isolated(dir)
            .args(identity)
            .args(["merge", "--quiet", "other"])
            .output()
            .unwrap();
        assert!(!merge.status.success());

        let found = staged(dir).unwrap();

        assert!(found.tracked.contains("a.rs"));
        assert!(found.differ.is_empty(), "{:?}", found.differ);
    }

    /// The index a hook names is read in place of the work tree's own
    /// where it lies beside it, as git puts the index of a commit it is
    /// making; a name where no file is falls back to the work tree's own,
    /// and an index elsewhere, another repository's, is refused.
    #[test]
    fn a_hook_s_index_is_read_where_it_lies_beside_the_work_tree_s_own() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::write(dir.join("a.rs"), "edited").unwrap();
        let next = dir.join(".git/next-index");
        fs::copy(dir.join(".git/index"), &next).unwrap();
        let added = isolated(dir)
            .env("GIT_INDEX_FILE", &next)
            .args(["add", "a.rs"])
            .status()
            .unwrap();
        assert!(added.success());
        let elsewhere = TempDir::new().unwrap();
        let foreign = elsewhere.path().join("index");
        fs::copy(&next, &foreign).unwrap();
        let missing = dir.join(".git/missing-index");

        let differs = |named: Option<&Path>| {
            let found = staged_in(dir, named.map(Path::as_os_str)).unwrap();
            found.differ.contains_key("a.rs")
        };

        assert!(differs(None));
        assert!(!differs(Some(&next)));
        assert!(differs(Some(&missing)));
        let refused = staged_in(dir, Some(foreign.as_os_str())).unwrap_err();
        assert!(
            matches!(&refused, Error::IndexFileElsewhere { index, .. } if *index == foreign),
            "{refused:?}"
        );
    }
}
