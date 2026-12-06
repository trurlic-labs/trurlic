//! What a tree git holds beside the disk: the index, read where git puts
//! it, the work tree's own or inside a `pre-commit` hook the index of the
//! commit being made, which `git commit -a` and `git commit <path>` write
//! apart and name in `GIT_INDEX_FILE`; or a commit's tree. Each says which
//! paths it holds and where the disk cannot stand for it, which the code
//! tree of that side reads the tree's blob in place of.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::{Error, Result};

use super::diff::{Base, Compared, DiffFacts, diff_asked, diffed_by, tree_of, under};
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

/// What a tree git holds under a directory, the index's or a commit's,
/// and where the disk cannot stand for it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    /// Each path a commit of the tree holds.
    pub(crate) tracked: BTreeSet<String>,
    /// Each of those paths whose file on disk is not known to be the
    /// tree's, gone from disk included, with the blob of the tree's file
    /// there; `None` where the tree holds a link or a submodule.
    pub(crate) differ: BTreeMap<String, Option<String>>,
    /// Each of those paths that is a submodule's gitlink, whose files the
    /// tree does not list and the disk stands for, as `check` reads them.
    pub(crate) gitlinks: BTreeSet<String>,
    /// Each of those paths that is a symbolic link.
    pub(crate) links: BTreeSet<String>,
}

impl Held {
    /// Whether `path` is a submodule's gitlink or lies inside one, where
    /// the disk stands for the tree.
    pub(crate) fn is_in_submodule(&self, path: &str) -> bool {
        let mut above = path.match_indices('/').filter_map(|(at, _)| path.get(..at));
        self.gitlinks.contains(path) || above.any(|up| self.gitlinks.contains(up))
    }

    /// Whether the tree lists `path` as a file: neither a symbolic link nor
    /// a submodule's gitlink, which no walk takes.
    pub(crate) fn holds_file(&self, path: &str) -> bool {
        self.tracked.contains(path) && !self.links.contains(path) && !self.gitlinks.contains(path)
    }

    /// Whether the tree holds `path`: lists it or a file below it, or
    /// holds it inside a submodule.
    pub(crate) fn holds(&self, path: &str) -> bool {
        let below = format!("{path}/");
        // clone: a range of `String`s is bounded by one.
        self.tracked.contains(path)
            || self.is_in_submodule(path)
            || self
                .tracked
                .range(below.clone()..)
                .next()
                .is_some_and(|p| p.starts_with(&below))
    }
}

/// The change the index of the work tree holding `dir` stages against
/// `base`, at or under `paths` ([`diff`](super::diff)), and what a commit
/// of it holds where the disk cannot stand for it ([`staged_asked`]), from
/// one `rev-parse` of `HEAD` and the index for both.
pub(crate) fn staged_change(
    dir: &Path,
    base: Base<'_>,
    paths: &[String],
) -> Result<(DiffFacts, Held)> {
    let asked = head_and_index(dir)?;
    let diff = diff_asked(dir, Compared::Index(base), paths, Some(&asked))?;
    let held = staged_asked(dir, named_index().as_deref(), asked)?;
    Ok((diff, held))
}

/// What a commit of the index of the work tree holding `dir`, or of the one
/// `named` ([`named_index`], [`hook_index`]), holds under `dir`, and where
/// the disk cannot stand for it, `asked` what `HEAD` names and the work
/// tree's own index.
///
/// One
/// `ls-files` lists the index's entries: where git found the disk changed
/// or gone, where an entry is marked skip-worktree or assume-unchanged,
/// whose disk git never compares, so a sparse checkout's absent files and a
/// file edited under the mark are read from the index, and where neither,
/// the disk holds the index's file. Two `diff-index --cached` against
/// `HEAD`, with an intent-to-add entry shown and hidden, tell such entries,
/// which a commit leaves out, from an empty file staged: a path they
/// disagree on is one. An unmerged path is taken as the disk holds it, and
/// a path that is not UTF-8 is left out, as the walk never takes one.
fn staged_asked(dir: &Path, named: Option<&OsStr>, asked: HeadAndIndex) -> Result<Held> {
    let HeadAndIndex { head, index } = asked;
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
    let mut held = parsed(&stdout).ok_or_else(|| Error::GitOutput {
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
            held.tracked.remove(path);
            held.differ.remove(path);
        }
    }
    Ok(held)
}

/// What `stdout`'s records say of the index, each `<tag> <mode> <blob>
/// <stage>\t<path>`: every entry once with its own tag, `H` for one git
/// compares with the disk, then again as `C` where the disk changed its
/// file or as `R` where the disk lacks it. A record at stage 0 tagged
/// otherwise than `H` differs: changed, gone, or marked so git never
/// compares it, `S` skip-worktree and a lowercase tag assume-unchanged.
/// `None` for a record of another shape.
fn parsed(stdout: &[u8]) -> Option<Held> {
    let mut held = Held::default();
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
        held.tracked.insert(path.to_owned());
        held.note_mode(mode, path);
        // A stage of an unmerged path, whose disk stands, is no change.
        if tag != b'H' && stage == b"0" {
            held.differ.insert(path.to_owned(), file_blob(mode, id));
        }
    }
    Some(held)
}

/// The mode of a submodule's gitlink entry.
const GITLINK: &[u8] = b"160000";

/// The mode of a symbolic link's entry.
const LINK: &[u8] = b"120000";

impl Held {
    /// Note `path` among the gitlinks or the links where `mode`, its entry's,
    /// is one.
    fn note_mode(&mut self, mode: &[u8], path: &str) {
        let kind = match mode {
            GITLINK => &mut self.gitlinks,
            LINK => &mut self.links,
            // A file's mode: nothing to note.
            _ => return,
        };
        kind.insert(path.to_owned());
    }
}

/// The blob `id` of a tree entry of `mode` as a file's; `None` for a link
/// or a submodule.
fn file_blob(mode: &[u8], id: &str) -> Option<String> {
    matches!(mode, b"100644" | b"100755").then(|| id.to_owned())
}

/// What commit `commit`'s tree holds under `dir`, in the repository
/// holding it, and where the disk differs, from two children: an
/// `ls-tree` of its entries, and a `diff-index` of the work tree against
/// it, which names each path whose disk, read through the index's stat,
/// differs from the commit's file, a path gone from disk or from the
/// index among them. A path that is not UTF-8 is left out, as the walk
/// never takes one.
pub(crate) fn committed(dir: &Path, commit: &str) -> Result<Held> {
    let listed = [
        "--no-optional-locks",
        "ls-tree",
        "-r",
        "-z",
        "--end-of-options",
        commit,
    ];
    let args = listed.map(OsStr::new);
    let stdout = run(command(dir), dir, &args, None)?;
    let (entries, mut held) = tree_entries(&stdout).ok_or_else(|| Error::GitOutput {
        args: shown(&args),
        detail: "a tree entry of another shape",
    })?;
    let stdout = differing(dir, commit)?;
    for path in stdout.split(|&byte| byte == 0).filter(|p| !p.is_empty()) {
        let Some((path, blob)) = std::str::from_utf8(path)
            .ok()
            .and_then(|path| entries.get_key_value(path))
        else {
            continue;
        };
        // clone: the tree's paths key its entries too.
        held.differ.insert(path.clone(), blob.clone());
    }
    held.tracked = entries.into_keys().collect();
    Ok(held)
}

/// The paths under `dir` whose disk, read through the index's stat,
/// differs from commit `commit`'s file, as `diff-index` names them,
/// NUL-separated.
fn differing(dir: &Path, commit: &str) -> Result<Vec<u8>> {
    let compared = [
        "--no-optional-locks",
        "diff-index",
        "--name-only",
        "-z",
        "--relative",
        "--no-renames",
        "--ignore-submodules=none",
        "--end-of-options",
        commit,
        "--",
    ];
    run(command(dir), dir, &compared.map(OsStr::new), None)
}

/// A tree's entries by path, a file's with its blob, and what it holds
/// with the gitlinks and the links among them noted.
type Entries = (BTreeMap<String, Option<String>>, Held);

/// The entries `stdout`'s records list, each `<mode> <type> <id>\t<path>`;
/// `None` for a record of another shape.
fn tree_entries(stdout: &[u8]) -> Option<Entries> {
    let mut entries = BTreeMap::new();
    let mut held = Held::default();
    for record in stdout.split(|&byte| byte == 0).filter(|r| !r.is_empty()) {
        let at = record.iter().position(|&byte| byte == b'\t')?;
        let (entry, path) = (record.get(..at)?, record.get(at + 1..)?);
        let mut fields = entry.split(|&byte| byte == b' ');
        let (mode, _, id) = (fields.next()?, fields.next()?, fields.next()?);
        let id = std::str::from_utf8(id).ok()?;
        let Ok(path) = std::str::from_utf8(path) else {
            continue;
        };
        held.note_mode(mode, path);
        entries.insert(path.to_owned(), file_blob(mode, id));
    }
    Some((entries, held))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::super::testing::{git, isolated};
    use super::*;

    /// What a commit of the index holds, as a staged change reads it.
    fn staged(dir: &Path) -> Result<Held> {
        staged_in(dir, named_index().as_deref())
    }

    /// [`staged`], `named` the index file the environment names.
    fn staged_in(dir: &Path, named: Option<&OsStr>) -> Result<Held> {
        staged_asked(dir, named, head_and_index(dir)?)
    }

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

    fn differ(found: &Held) -> Vec<(&str, Option<&str>)> {
        let differ = found.differ.iter();
        differ
            .map(|(path, id)| (path.as_str(), id.as_deref()))
            .collect()
    }

    fn tracked(found: &Held) -> Vec<&str> {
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

    /// A commit's tree differs from the disk where its file changed, went
    /// or was taken out of the index since, its blob given, a link's
    /// none; a file the commit lacks is not tracked, staged or not.
    #[cfg(unix)]
    #[test]
    fn a_commit_s_tree_differs_from_the_disk_where_its_file_changed_or_went() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        let commit = head(dir);
        let (a, b, c) = (blob(dir, "a.rs"), blob(dir, "b.rs"), blob(dir, "c.rs"));
        fs::write(dir.join("a.rs"), "edited").unwrap();
        git(dir, &["add", "a.rs"]);
        fs::remove_file(dir.join("b.rs")).unwrap();
        git(dir, &["rm", "--cached", "--quiet", "c.rs"]);
        fs::remove_file(dir.join("l.rs")).unwrap();
        fs::write(dir.join("new.rs"), "").unwrap();
        git(dir, &["add", "new.rs"]);

        let found = held_in(dir, &commit);

        assert_eq!(
            found.0,
            [
                ("a.rs".to_owned(), Some(a)),
                ("b.rs".to_owned(), Some(b)),
                ("c.rs".to_owned(), Some(c)),
                ("l.rs".to_owned(), None),
            ]
        );
        assert_eq!(found.1, ["a.rs", "b.rs", "c.rs", "l.rs"]);
    }

    /// Read from a directory below the top, a commit's tree is that
    /// directory's, by paths from it.
    #[test]
    fn a_commit_s_tree_read_below_the_top_is_that_directory_s() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::create_dir(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/x.rs"), "x").unwrap();
        git(dir, &["add", "sub/x.rs"]);
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"];
        git(
            dir,
            &[&identity[..], &["commit", "--quiet", "-m", "sub"]].concat(),
        );
        let commit = head(dir);
        fs::write(dir.join("sub/x.rs"), "edited").unwrap();

        let found = held_in(&dir.join("sub"), &commit);

        let x = blob(dir, "sub/x.rs");
        assert_eq!(found.0, [("x.rs".to_owned(), Some(x))]);
        assert_eq!(found.1, ["x.rs"]);
    }

    /// The commit `HEAD` names in `dir`.
    fn head(dir: &Path) -> String {
        let output = isolated(dir).args(["rev-parse", "HEAD"]).output().unwrap();
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// What [`committed`] says of `commit` in `dir`: the paths that
    /// differ with their blobs, and the paths held.
    fn held_in(dir: &Path, commit: &str) -> (Vec<(String, Option<String>)>, Vec<String>) {
        let held = super::committed(dir, commit).unwrap();
        (
            held.differ.into_iter().collect(),
            held.tracked.into_iter().collect(),
        )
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
