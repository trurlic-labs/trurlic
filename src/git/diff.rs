//! What a change changed, whatever it compares: the commits of a range,
//! the index against `HEAD`, or the work tree against `HEAD`. Each is one
//! diff of the same options, so one model holds every source: each file
//! pair git compares, with what each side holds, the path a rename moved
//! the file from, and the lines that differ, from the hunk headers of a
//! patch with no context (`patch.rs`). A branch with no commit has the
//! empty tree before.
//!
//! The diff is plumbing, `diff-tree -r`, `diff-index --cached` or
//! `diff-index`, which writes no index and takes no `index.lock`, so a
//! review or a repair runs beside the owner's own `git add` and `commit`:
//! `git diff` against the work tree rewrites a stale index. A file on disk
//! whose stat moved is compared by its content, as git cleans it, and a
//! pair with no line, mode or path that differs is no change. The index
//! holds no intent-to-add entry, which a commit leaves out. The work tree
//! adds, in one `ls-files`, the files git does not track that no ignore
//! rule matches, the paths the index holds unmerged, which `diff-index`
//! compares as the disk's file, and the paths whose disk no patch reads
//! ([`work_tree`]). Every setting plumbing reads that would change a fact is
//! pinned ([`RAW`], [`PATCHED`], [`PINNED`]); renames are paired at git's
//! default similarity, among the paths the diff compares. The output is
//! read as git prints it, its changed lines never kept (`patch.rs`).
//!
//! Paths are relative to the directory git runs in, as an anchor is to its
//! code root, and a path outside it is never named (`--relative`, and the
//! directory as the pathspec where no path is given). A path that is not
//! UTF-8 names no anchor's file: it is kept as the longest run of whole
//! directories before its first byte that is not, and a rename to or from
//! one is its two paths apart.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, Result};

use super::encoding;
use super::patch::{Lines, MAX_DIFF_FILES, MAX_DIFF_HUNKS, Pair, Unread, pairs};
use super::process::{command, run, shown, streamed, with_index};
use super::renames::Change;
use super::revisions::{HeadAndIndex, head_and_index};
use super::staged::{hook_index, named_index};

/// What a change is: the side after it, compared with the side before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Compared<'r> {
    /// The files on disk against `HEAD`, those git does not track and
    /// does not ignore among them.
    WorkTree,
    /// What the index stages against `HEAD`: inside a `pre-commit` hook,
    /// the index of the commit being made ([`named_index`]).
    Index,
    /// Commit `to` against commit `from`, each a revision git resolves.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "no command reviews a range of commits until review takes one"
        )
    )]
    Range { from: &'r str, to: &'r str },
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
    /// A blob git holds, of a mode, by its id: a commit's, or the index's,
    /// which a file on disk holds too when git did not see it change.
    Blob(Mode, String),
    /// The file on disk, of the mode git saw there, which git did not hash.
    Disk(Mode),
    /// A file git does not track, on disk.
    Untracked,
    /// The index holds the path unmerged, in stages of a merge.
    Unmerged,
}

/// What a change made of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileChange {
    /// The path the file had before, where the change moved it here, which
    /// its side before is at.
    pub(crate) from: Option<String>,
    pub(crate) before: Side,
    pub(crate) after: Side,
    pub(crate) lines: Lines,
}

/// What a path held on each side of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PathChange<'d> {
    pub(crate) before: &'d Side,
    pub(crate) after: &'d Side,
}

/// What a change changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct DiffFacts {
    /// The commit the side before is: `HEAD`'s, or a range's first; `None`
    /// on a branch with no commit, whose side before is the empty tree.
    pub(crate) base: Option<String>,
    /// Each changed file once, by its path after the change, a deleted one
    /// by its path before.
    pub(crate) files: BTreeMap<String, FileChange>,
    /// Each changed file whose path is not UTF-8, as its longest directory
    /// that is, `""` for the directory git runs in, and the change.
    pub(crate) unread: Vec<(String, FileChange)>,
}

/// What no side holds.
static ABSENT: Side = Side::Absent;

impl DiffFacts {
    /// What each changed path held on each side. A renamed file is its old
    /// path, which it left, and its new path, which it reached, so a
    /// reader of paths finds each as a move without the pairing shows it.
    pub(crate) fn paths(&self) -> BTreeMap<&str, PathChange<'_>> {
        let mut paths = BTreeMap::new();
        for (path, change) in &self.files {
            let (before, after) = (&change.before, &change.after);
            match &change.from {
                Some(from) => {
                    let left = PathChange {
                        before,
                        after: &ABSENT,
                    };
                    paths.insert(from.as_str(), left);
                    let reached = PathChange {
                        before: &ABSENT,
                        after,
                    };
                    paths.insert(path.as_str(), reached);
                }
                None => {
                    paths.insert(path.as_str(), PathChange { before, after });
                }
            }
        }
        paths
    }

    /// Each changed path whose disk may hold the file `HEAD` holds, with
    /// that blob: a file taken out of the index and kept on disk, whose
    /// mode no diff compares. Only their bytes tell them from a change;
    /// `HEAD`'s link is never one.
    pub(crate) fn restorable(&self) -> impl Iterator<Item = (&str, &str)> {
        self.files.iter().filter_map(|(path, change)| {
            match (&change.before, &change.after) {
                (Side::Blob(Mode::File { .. }, id), Side::Untracked) => {
                    Some((path.as_str(), id.as_str()))
                }
                // Every other pair of sides is a change whatever the bytes.
                _ => None,
            }
        })
    }
}

/// The options of every diff: raw records, NUL-separated, paths relative
/// to the directory git runs in, and every submodule compared, whatever
/// `submodule.<name>.ignore` says.
const RAW: [&str; 4] = ["-z", "--raw", "--relative", "--ignore-submodules=none"];

/// The options of a diff of lines: a patch with no context, by git's own
/// algorithm whatever `diff.<driver>.algorithm` a file's attributes reach
/// names, a hunk slid as git's default heuristic places it whatever
/// `diff.indentHeuristic` says, and renames paired at git's default
/// similarity with the limit git ships, whatever `diff.renameLimit` says.
/// Plumbing reads no other setting that changes a patch: no external
/// driver, text conversion, color, prefix, abbreviation, context or rename
/// default of a porcelain's configuration.
const PATCHED: [&str; 6] = [
    "--patch",
    "--unified=0",
    "--diff-algorithm=myers",
    "--indent-heuristic",
    "--find-renames",
    "-l1000",
];

/// The settings every diff runs with, over the user's: names quoted as the
/// patch's headers are matched (`patch.rs`), and a file compared as binary
/// only past git's default size. That a file's attributes mark it binary
/// stands: its lines are whole.
const PINNED: [&str; 4] = [
    "-c",
    "core.quotePath=true",
    "-c",
    "core.bigFileThreshold=512m",
];

/// The pathspecs of `paths`, each a literal path relative to the directory
/// git runs in, or that directory when none is given: a diff with
/// `--relative` and no pathspec can fail on a path the index holds
/// unmerged outside it.
pub(super) fn under(paths: &[String]) -> Vec<OsString> {
    if paths.is_empty() {
        return vec![OsString::from(":(literal).")];
    }
    let pathspecs = paths.iter().map(|path| format!(":(literal){path}").into());
    pathspecs.collect()
}

/// What `compared` changed in the repository holding `dir`, at or under
/// `paths`, each a literal path relative to `dir`, or under `dir` when
/// none is given.
pub(crate) fn diff(dir: &Path, compared: Compared<'_>, paths: &[String]) -> Result<DiffFacts> {
    let pathspecs = under(paths);
    let located = located(dir, compared)?;
    let changes = match compared {
        Compared::WorkTree => work_tree(dir, &located, pathspecs)?,
        Compared::Index | Compared::Range { .. } => located.diffed(dir, &pathspecs)?,
    };
    Ok(facts(located.base, changes))
}

/// One file pair before its paths are read as text: the raw path it was
/// renamed from, and what it made of the file.
#[derive(Debug)]
struct Raw {
    from: Option<Vec<u8>>,
    before: Side,
    after: Side,
    lines: Lines,
}

impl Raw {
    /// A file a change made of `before` and `after` whose lines no patch
    /// compares.
    fn whole(before: Side, after: Side) -> Self {
        Self {
            from: None,
            before,
            after,
            lines: Lines::Whole,
        }
    }
}

/// The changes by raw path.
type Changes = BTreeMap<Vec<u8>, Raw>;

/// A diff to run: the commit the side before is, the index it reads in
/// place of the work tree's own, the command and its options, and the
/// trees it compares.
struct Located {
    base: Option<String>,
    index: Option<PathBuf>,
    options: &'static [&'static str],
    trees: Vec<String>,
}

impl Located {
    /// What this diff says changed at or under `pathspecs`, by raw path,
    /// its lines compared.
    fn diffed(&self, dir: &Path, pathspecs: &[OsString]) -> Result<Changes> {
        let git = match &self.index {
            Some(index) => with_index(dir, index),
            None => command(dir),
        };
        let options = [self.options, &PATCHED[..]].concat();
        let pairs = diffed_by(git, dir, &options, &self.trees, pathspecs)?;
        changes(pairs).ok_or_else(|| Error::GitOutput {
            args: options.join(" "),
            detail: "a diff record of another shape",
        })
    }
}

/// The diff of `compared` in the repository holding `dir`: a `rev-parse`
/// of `HEAD` and the index, or of a range's commits, and a `hash-object` of
/// the empty tree on a branch with no commit. Fails where a hook's index is
/// named elsewhere ([`hook_index`]).
fn located(dir: &Path, compared: Compared<'_>) -> Result<Located> {
    let (base, index, options): (_, _, &[&str]) = match compared {
        Compared::WorkTree => (head_and_index(dir)?.head, None, &["diff-index"]),
        Compared::Index => {
            let HeadAndIndex { head, index } = head_and_index(dir)?;
            let index = hook_index(named_index().as_deref(), &index)?;
            let options = &["diff-index", "--cached", "--ita-invisible-in-index"];
            (head, index, options)
        }
        Compared::Range { from, to } => {
            let (from, to) = (commit(dir, from)?, commit(dir, to)?);
            // clone: the facts name the commit the diff compares from.
            let trees = vec![from.clone(), to];
            return Ok(Located {
                base: Some(from),
                index: None,
                options: &["diff-tree", "-r"],
                trees,
            });
        }
    };
    let trees = vec![tree_of(dir, base.as_deref())?];
    Ok(Located {
        base,
        index,
        options,
        trees,
    })
}

/// The file pairs `git <PINNED> <options> <RAW> <trees> -- <pathspecs>`
/// prints, read as it prints them ([`pairs`]): a patch within its counts,
/// when `options` ask for one, raw records within the bytes alone.
pub(super) fn diffed_by(
    mut git: Command,
    dir: &Path,
    options: &[&str],
    trees: &[String],
    pathspecs: &[OsString],
) -> Result<Vec<Pair>> {
    git.arg("--no-optional-locks").args(PINNED);
    let patched = options.contains(&"--patch");
    let options = options.iter().chain(&RAW);
    let mut args: Vec<&OsStr> = options.map(OsStr::new).collect();
    args.push(OsStr::new("--end-of-options"));
    args.extend(trees.iter().map(OsStr::new));
    args.push(OsStr::new("--"));
    args.extend(pathspecs.iter().map(OsString::as_os_str));
    let read = streamed(git, dir, &args, None, |stdout| pairs(stdout, patched))?;
    read.map_err(|unread| {
        let args = shown(&args);
        match unread {
            Unread::Shape => Error::GitOutput {
                args,
                detail: "a diff record or a patch section of another shape",
            },
            Unread::Files => Error::GitDiffTooLarge {
                what: "changed files",
                max: MAX_DIFF_FILES,
            },
            Unread::Hunks => Error::GitDiffTooLarge {
                what: "runs of changed lines",
                max: MAX_DIFF_HUNKS,
            },
        }
    })
}

/// The tree a diff compares with: commit `base`, or the empty tree, whose
/// id `hash-object` gives in the repository's own format.
pub(super) fn tree_of(dir: &Path, base: Option<&str>) -> Result<String> {
    match base {
        Some(base) => Ok(base.to_owned()),
        None => {
            let args = ["hash-object", "-t", "tree", "--stdin"].map(OsStr::new);
            text(run(command(dir), dir, &args, Some(b""))?, &args)
        }
    }
}

/// The commit `revision` names in the repository holding `dir`; git's
/// failure, with its message, for one that names none.
fn commit(dir: &Path, revision: &str) -> Result<String> {
    let name = format!("{revision}^{{commit}}");
    let args = ["rev-parse", "--verify", "--end-of-options", &name].map(OsStr::new);
    text(run(command(dir), dir, &args, None)?, &args)
}

/// The id a command printed on one line.
fn text(stdout: Vec<u8>, args: &[&OsStr]) -> Result<String> {
    match String::from_utf8(stdout) {
        Ok(id) => Ok(id.trim_end().to_owned()),
        Err(_) => Err(Error::GitOutput {
            args: shown(args),
            detail: "an object id that is not UTF-8",
        }),
    }
}

/// The changes of `pairs`, by raw path; `None` for a pair of another
/// shape. A pair with no section and no mode changed is a file on disk
/// whose content is as it was, and no change.
fn changes(pairs: Vec<Pair>) -> Option<Changes> {
    let mut changes = Changes::new();
    for pair in pairs {
        let before = side(&pair.modes[0], &pair.ids[0])?;
        let after = side(&pair.modes[1], &pair.ids[1])?;
        let lines = match pair.lines {
            Some(lines) => lines,
            None if is_unchanged(&pair, &after) => continue,
            None => return None,
        };
        let (path, raw) = match (pair.status, pair.renamed) {
            (b'U', None) => (pair.path, Raw::whole(Side::Unmerged, Side::Unmerged)),
            (b'R', Some(to)) => {
                let from = Some(pair.path);
                let raw = Raw {
                    from,
                    before,
                    after,
                    lines,
                };
                (to, raw)
            }
            (b'A' | b'D' | b'M' | b'T', None) => {
                let raw = Raw {
                    from: None,
                    before,
                    after,
                    lines,
                };
                (pair.path, raw)
            }
            _ => return None,
        };
        changes.insert(path, raw);
    }
    Some(changes)
}

/// Whether `pair`, which the patch has no section for, is no change: a
/// file on disk git did not hash, of the mode it had, whose content git
/// found as it was.
fn is_unchanged(pair: &Pair, after: &Side) -> bool {
    let on_disk = match after {
        Side::Disk(_) => true,
        Side::Absent | Side::Blob(..) | Side::Untracked | Side::Unmerged => false,
    };
    pair.status == b'M' && on_disk && pair.modes[0] == pair.modes[1]
}

/// The side of a mode and a blob id as a raw record prints them: nothing
/// for mode `000000`, the file on disk for the id of zeros; `None` for a
/// field of another shape.
fn side(mode: &[u8], id: &[u8]) -> Option<Side> {
    let mode = match mode {
        b"000000" => return Some(Side::Absent),
        b"120000" => Mode::Link,
        b"160000" => Mode::Submodule,
        b"100644" => Mode::File { executable: false },
        b"100755" => Mode::File { executable: true },
        _ => return None,
    };
    if id.iter().all(|&byte| byte == b'0') {
        return Some(Side::Disk(mode));
    }
    let id = std::str::from_utf8(id).ok()?;
    Some(Side::Blob(mode, id.to_owned()))
}

/// What the work tree changed against the tree `located` names, at or
/// under `pathspecs`: the diff, with what one `ls-files` lists beside it
/// ([`Beside`]). The side after of a path the diff adds or a rename reaches
/// is the disk, which git may name by a hash it never stored: an
/// intent-to-add entry's. A path whose disk no patch reads is left out of
/// the diff, which would fail on it, and compared as the index against the
/// tree in one more diff of raw records, run only when there is one, its
/// disk a change of every line. A rename from or to a path the work tree
/// holds beside the index is its two paths apart.
fn work_tree(dir: &Path, located: &Located, mut pathspecs: Vec<OsString>) -> Result<Changes> {
    let beside = beside(dir, &pathspecs)?;
    let excluded = beside.odd.iter();
    pathspecs.extend(excluded.map(|(path, ..)| pathspec(":(exclude,literal)", path)));
    let mut changes = located.diffed(dir, &pathspecs)?;
    for raw in changes.values_mut() {
        let reached = raw.from.is_some() || raw.before == Side::Absent;
        if let (true, Side::Blob(mode, _)) = (reached, &raw.after) {
            raw.after = Side::Disk(*mode);
        }
    }
    if !beside.odd.is_empty() {
        let odd = beside.odd.iter();
        let odd: Vec<OsString> = odd.map(|(path, ..)| pathspec(":(literal)", path)).collect();
        let cached = ["diff-index", "--cached"];
        let staged = diffed_by(command(dir), dir, &cached, &located.trees, &odd)?;
        let mut staged: BTreeMap<Vec<u8>, Side> = staged
            .into_iter()
            .filter_map(|pair| Some((pair.path, side(&pair.modes[0], &pair.ids[0])?)))
            .collect();
        for (path, mode, id) in beside.odd {
            let before = staged.remove(&path).unwrap_or(Side::Blob(mode, id));
            changes.insert(path, Raw::whole(before, Side::Disk(mode)));
        }
    }
    let held: BTreeSet<&[u8]> = beside
        .held
        .iter()
        .map(|(path, _)| path.as_slice())
        .collect();
    take_apart(&mut changes, |to, from| {
        held.contains(to) || held.contains(from)
    });
    for (path, after) in beside.held {
        let before = match after {
            // A file taken out of the index is deleted there; the disk
            // keeps it.
            Side::Untracked => changes.remove(&path).map_or(Side::Absent, |raw| raw.before),
            Side::Absent | Side::Blob(..) | Side::Disk(_) | Side::Unmerged => Side::Unmerged,
        };
        changes.insert(path, Raw::whole(before, after));
    }
    Ok(changes)
}

/// `magic` and `path`, a pathspec.
fn pathspec(magic: &str, path: &[u8]) -> OsString {
    let mut pathspec = OsString::from(magic);
    pathspec.push(encoding::path(path));
    pathspec
}

/// What the work tree holds beside what `diff-index` compares, by raw
/// path.
#[derive(Debug, Default)]
struct Beside {
    /// Each file git does not track and no ignore rule matches, a file
    /// taken out of the index and kept among them, and each path the index
    /// holds unmerged, with what the work tree holds there.
    held: Vec<(Vec<u8>, Side)>,
    /// Each path the index holds a file at, by its mode and blob, at any
    /// stage, whose disk is neither a file, a link nor a directory: a FIFO,
    /// a socket or a device, which no patch reads.
    odd: Vec<(Vec<u8>, Mode, String)>,
}

/// What the work tree holds beside what `diff-index` compares, at or
/// under `pathspecs`, from one `ls-files` of the untracked, the unmerged
/// and the changed paths, the last of which `lstat` tells apart.
fn beside(dir: &Path, pathspecs: &[OsString]) -> Result<Beside> {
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

/// Take apart each rename of `changes` for which `split` holds, given its
/// path after and its path before: its file deleted at the path it left
/// and added at the path it reached, every line of each changed.
fn take_apart(changes: &mut Changes, split: impl Fn(&[u8], &[u8]) -> bool) {
    let renames: Vec<Vec<u8>> = changes
        .iter()
        .filter(|(to, raw)| raw.from.as_deref().is_some_and(|from| split(to, from)))
        // clone: the renames are taken out of the map they key.
        .map(|(to, _)| to.clone())
        .collect();
    for to in renames {
        let Some(Raw {
            from: Some(from),
            before,
            after,
            ..
        }) = changes.remove(&to)
        else {
            continue;
        };
        changes.insert(to, Raw::whole(Side::Absent, after));
        changes.insert(from, Raw::whole(before, Side::Absent));
    }
}

/// The facts of `changes` from `base`, each path read as text: a path
/// that is not UTF-8 kept as its longest directory that is, and a rename
/// one of whose paths is not UTF-8 taken apart into its two paths.
fn facts(base: Option<String>, mut changes: Changes) -> DiffFacts {
    let is_text = |path: &[u8]| std::str::from_utf8(path).is_ok();
    take_apart(&mut changes, |to, from| !is_text(to) || !is_text(from));
    let mut facts = DiffFacts {
        base,
        ..DiffFacts::default()
    };
    for (path, raw) in changes {
        // Every rename left has paths of text.
        let from = raw.from.and_then(|from| String::from_utf8(from).ok());
        let change = FileChange {
            from,
            before: raw.before,
            after: raw.after,
            lines: raw.lines,
        };
        match String::from_utf8(path) {
            Ok(path) => {
                facts.files.insert(path, change);
            }
            Err(error) => {
                let path = error.as_bytes();
                let valid = path.get(..error.utf8_error().valid_up_to());
                let valid = valid.unwrap_or_default();
                let directory = valid.iter().rposition(|&byte| byte == b'/');
                let directory = valid.get(..directory.unwrap_or(0)).unwrap_or_default();
                let directory = String::from_utf8_lossy(directory).into_owned();
                facts.unread.push((directory, change));
            }
        }
    }
    facts
}

/// What the work tree and the index changed under `dir` against `HEAD`,
/// as a commit of every tracked file's disk would, from one diff of raw
/// records, which hashes no file and pairs no rename: each tracked path
/// once, a rename its old path deleted and its new path added, with the
/// blob after the change where git saw the disk hold what the index
/// stages, and a path taken out of the index deleted whatever the disk
/// holds; and the commit `HEAD` names. A file whose stat alone moved is a
/// change, its disk the side after. The questions of an anchor's repair,
/// which follows a file by its blob, never by a pairing. Untracked files
/// and paths that are not UTF-8 are left out.
pub(crate) fn uncommitted(dir: &Path) -> Result<(Option<String>, Vec<Change>)> {
    let located = located(dir, Compared::WorkTree)?;
    let (options, trees) = (located.options, &located.trees);
    let pairs = diffed_by(command(dir), dir, options, trees, &under(&[]))?;
    let blob = |mode: &[u8], id: &[u8]| match side(mode, id)? {
        Side::Blob(_, id) => Some(id),
        Side::Absent | Side::Disk(_) | Side::Untracked | Side::Unmerged => None,
    };
    let changes = pairs.into_iter().filter_map(|pair| {
        Some(Change {
            before: blob(&pair.modes[0], &pair.ids[0]),
            after: blob(&pair.modes[1], &pair.ids[1]),
            status: pair.status,
            path: String::from_utf8(pair.path).ok()?,
        })
    });
    Ok((located.base, changes.collect()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::ops::Range;

    use tempfile::TempDir;

    use super::super::patch::Hunk;
    use super::super::testing::{git, isolated};
    use super::*;

    /// What `side` is, as a letter: `-` nothing, `f` a file's blob, `l` a
    /// link's, `s` a submodule's, `d` the disk, `u` untracked, `!`
    /// unmerged.
    fn letter(side: &Side) -> char {
        match side {
            Side::Absent => '-',
            Side::Blob(Mode::File { .. }, _) => 'f',
            Side::Blob(Mode::Link, _) => 'l',
            Side::Blob(Mode::Submodule, _) => 's',
            Side::Disk(_) => 'd',
            Side::Untracked => 'u',
            Side::Unmerged => '!',
        }
    }

    fn letters(change: &FileChange) -> String {
        [letter(&change.before), letter(&change.after)]
            .iter()
            .collect()
    }

    /// How each file of `diff` changed, as a letter for each side.
    fn sides(diff: &DiffFacts) -> Vec<(&str, String)> {
        let files = diff.files.iter();
        files.map(|(path, c)| (path.as_str(), letters(c))).collect()
    }

    /// A repository at `dir` whose one commit holds `kept.rs`, `edited.rs`
    /// and `gone.rs`.
    fn committed(dir: &Path) {
        git(dir, &["init", "--quiet"]);
        for file in ["kept.rs", "edited.rs", "gone.rs"] {
            fs::write(dir.join(file), file).unwrap();
        }
        commit_all(dir);
    }

    fn commit(dir: &Path) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"];
        git(
            dir,
            &[&identity[..], &["commit", "--quiet", "-m", "c"]].concat(),
        );
    }

    fn commit_all(dir: &Path) {
        git(dir, &["add", "--all"]);
        commit(dir);
    }

    fn hunks(spans: &[(Range<usize>, Range<usize>)]) -> Lines {
        let hunks = spans.iter().map(|(before, after)| Hunk {
            before: before.clone(),
            after: after.clone(),
        });
        Lines::Hunks(hunks.collect())
    }

    /// `facts` as the work tree gives them: the side after of a file added
    /// or reached by a rename is the disk.
    fn on_disk(mut facts: DiffFacts) -> DiffFacts {
        let files = facts.files.values_mut();
        let unread = facts.unread.iter_mut().map(|(_, change)| change);
        for change in files.chain(unread) {
            let reached = change.from.is_some() || change.before == Side::Absent;
            if let (true, Side::Blob(mode, _)) = (reached, &change.after) {
                change.after = Side::Disk(*mode);
            }
        }
        facts
    }

    /// A repository at `dir` whose first commit holds the files a change
    /// then modifies, renames and deletes, beside a file it adds with a
    /// line break in its name; one renamed file moves to a path with a
    /// space, another to one that is not UTF-8. The change is staged, and
    /// `HEAD` is the first commit.
    #[cfg(unix)]
    fn staged_change(dir: &Path) {
        use std::os::unix::ffi::OsStrExt;

        git(dir, &["init", "--quiet"]);
        let kept = "fn kept() {}\n".repeat(8);
        fs::write(dir.join("edited.rs"), "a\nb\nc\n").unwrap();
        fs::write(dir.join("kept.rs"), &kept).unwrap();
        fs::write(dir.join("other.rs"), kept.replace("kept", "other")).unwrap();
        fs::write(dir.join("gone.rs"), "gone\n").unwrap();
        fs::write(dir.join("bin.dat"), b"\0a").unwrap();
        commit_all(dir);
        fs::write(dir.join("edited.rs"), "a\nB\nc\nd\n").unwrap();
        fs::write(dir.join("bin.dat"), b"\0b").unwrap();
        fs::rename(dir.join("kept.rs"), dir.join("moved a.rs")).unwrap();
        let unread = dir.join(OsStr::from_bytes(b"\xfe.rs"));
        fs::rename(dir.join("other.rs"), unread).unwrap();
        fs::remove_file(dir.join("gone.rs")).unwrap();
        fs::write(dir.join("line\nbreak.rs"), "x\n").unwrap();
        git(dir, &["add", "--all"]);
    }

    /// A range, the index and the work tree give one model of one change:
    /// each file with its sides, the path a rename moved it from, and the
    /// lines that differ by the hunks of a patch with no context. A rename
    /// to a path that is not UTF-8 is its two paths apart, and a binary
    /// file's lines are whole.
    #[cfg(unix)]
    #[test]
    fn a_range_the_index_and_the_work_tree_give_one_model_of_a_change() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        staged_change(dir);
        let first = head_and_index(dir).unwrap().head.unwrap();

        let staged = diff(dir, Compared::Index, &[]).unwrap();
        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();
        commit(dir);
        let range = Compared::Range {
            from: &first,
            to: "HEAD",
        };
        let ranged = diff(dir, range, &[]).unwrap();

        assert_eq!(staged, ranged);
        assert_eq!(worked, on_disk(diff(dir, range, &[]).unwrap()));
        assert_eq!(ranged.base.as_deref(), Some(first.as_str()));
        let found: Vec<(&str, Option<&str>, String, &Lines)> = ranged
            .files
            .iter()
            .map(|(path, c)| (path.as_str(), c.from.as_deref(), letters(c), &c.lines))
            .collect();
        let expected = [
            ("bin.dat", None, "ff", Lines::Whole),
            (
                "edited.rs",
                None,
                "ff",
                hunks(&[(2..3, 2..3), (4..4, 4..5)]),
            ),
            ("gone.rs", None, "f-", hunks(&[(1..2, 1..1)])),
            ("line\nbreak.rs", None, "-f", hunks(&[(1..1, 1..2)])),
            ("moved a.rs", Some("kept.rs"), "ff", hunks(&[])),
            ("other.rs", None, "f-", Lines::Whole),
        ];
        let expected: Vec<(&str, Option<&str>, String, &Lines)> = expected
            .iter()
            .map(|(path, from, sides, lines)| (*path, *from, (*sides).to_owned(), lines))
            .collect();
        assert_eq!(found, expected);
        let unread: Vec<(&str, String)> = ranged
            .unread
            .iter()
            .map(|(directory, c)| (directory.as_str(), letters(c)))
            .collect();
        assert_eq!(unread, [("", "-f".to_owned())]);
        let paths = ranged.paths();
        assert_eq!(*paths["kept.rs"].after, Side::Absent);
        assert_eq!(*paths["moved a.rs"].before, Side::Absent);
    }

    /// No setting of the user's configuration that plumbing reads changes
    /// a fact, each seeded alone where it would: the quoting of names, the
    /// size past which a file is binary, the algorithm a diff driver of a
    /// file's attributes names, the heuristic that slides a hunk, the
    /// limit on rename pairing, and a submodule ignored.
    #[test]
    fn the_user_s_configuration_changes_no_fact() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        let lines = |from: usize| {
            (from..from + 20)
                .map(|n| format!("{n}\n"))
                .collect::<String>()
        };
        let first = [
            ("order.rs", "a\na\nc\n".to_owned()),
            ("big.rs", "fn big() {}\n".to_owned()),
            ("slid.txt", "{\n  y\n    z\n    z\n".to_owned()),
            ("r1.rs", lines(1)),
            ("r2.rs", lines(100)),
            ("\u{e9}.rs", "e\n".to_owned()),
            (
                ".gitmodules",
                "[submodule \"sub\"]\n\tpath = sub\n".to_owned(),
            ),
        ];
        for (file, text) in &first {
            fs::write(dir.join(file), text).unwrap();
        }
        let gitlink = |id: &str| format!("160000,{id},sub");
        let link = ["update-index", "--add", "--cacheinfo"];
        git(dir, &["add", "--all"]);
        git(dir, &[&link[..], &[&gitlink(&"1".repeat(40))]].concat());
        commit(dir);
        fs::write(dir.join("order.rs"), "c\na\na\n").unwrap();
        fs::write(dir.join("big.rs"), "fn big() { 1 }\n").unwrap();
        fs::write(dir.join("slid.txt"), "{\n{\n  y\n    z\n    z\n").unwrap();
        for (from, to) in [("r1.rs", "s1.rs"), ("r2.rs", "s2.rs")] {
            fs::rename(dir.join(from), dir.join(to)).unwrap();
            let mut text = fs::read_to_string(dir.join(to)).unwrap();
            text.push_str("added\n");
            fs::write(dir.join(to), text).unwrap();
        }
        fs::write(dir.join("\u{e9}.rs"), "E\n").unwrap();
        git(dir, &["add", "--all"]);
        git(dir, &[&link[..], &[&gitlink(&"2".repeat(40))]].concat());
        fs::write(dir.join(".git/info/attributes"), "* diff=x\n").unwrap();
        let all = |dir: &Path| {
            let sources = [Compared::Index, Compared::WorkTree];
            sources.map(|compared| diff(dir, compared, &[]).unwrap())
        };
        let plain = all(dir);
        let settings = [
            ("core.quotePath", "false"),
            ("core.bigFileThreshold", "1"),
            ("diff.x.algorithm", "patience"),
            ("diff.indentHeuristic", "false"),
            ("diff.renameLimit", "1"),
            ("submodule.sub.ignore", "all"),
        ];

        for (key, value) in settings {
            git(dir, &["config", key, value]);
            assert_eq!(all(dir), plain, "{key}");
            git(dir, &["config", "--unset", key]);
        }

        let staged = &plain[0].files;
        assert_eq!(
            staged["order.rs"].lines,
            hunks(&[(1..1, 1..2), (3..4, 4..4)])
        );
        assert_eq!(staged["big.rs"].lines, hunks(&[(1..2, 1..2)]));
        assert_eq!(staged["slid.txt"].lines, hunks(&[(1..1, 1..2)]));
        assert_eq!(staged["s1.rs"].from.as_deref(), Some("r1.rs"));
        assert!(staged.contains_key("sub"));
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

    /// Neither source writes the index or takes its lock, though a file
    /// whose time moved makes git's view of the index stale; a file whose
    /// stat alone moved is no change.
    #[test]
    fn no_diff_writes_the_index() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        let index = dir.join(".git/index");
        // A time before any test ran: the files' stat no longer matches the index.
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        for file in [dir.join("kept.rs"), index.clone()] {
            let file = fs::File::options().write(true).open(file).unwrap();
            file.set_modified(old).unwrap();
        }
        let written = || {
            (
                fs::read(&index).unwrap(),
                fs::metadata(&index).unwrap().modified().unwrap(),
            )
        };
        let before = written();

        let staged = diff(dir, Compared::Index, &[]).unwrap();
        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();

        assert_eq!((staged.files.len(), worked.files.len()), (0, 0));
        assert!(written() == before, "the index was written");
        let (_, changes) = uncommitted(dir).unwrap();
        let listed: Vec<(&str, u8, bool)> = changes
            .iter()
            .map(|c| (c.path.as_str(), c.status, c.after.is_some()))
            .collect();
        assert_eq!(listed, [("kept.rs", b'M', false)]);
        assert!(written() == before, "the index was written");
    }

    /// A branch with no commit has the empty tree before: everything
    /// staged is added.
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

        assert!(staged.base.is_none() && worked.base.is_none());
        assert_eq!(sides(&staged), [("a.rs", "-f".to_owned())]);
        assert_eq!(
            sides(&worked),
            [("a.rs", "-d".to_owned()), ("b.rs", "-u".to_owned())]
        );
    }

    /// A path with a line break is one path; one that is not UTF-8 is kept
    /// as its longest directory that is, untracked or staged.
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
        let directories = |diff: &DiffFacts| {
            let unread = diff.unread.iter();
            unread
                .map(|(d, _)| d.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(directories(&staged), "src/deep");
        assert_eq!(directories(&worked), "src/deep src");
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
        let below: Vec<&str> = below.files.keys().map(String::as_str).collect();
        assert_eq!(below, ["*.rs", "a.rs"]);
    }

    /// [`committed`] with `sub/a.rs`, and a merge that leaves `edited.rs`
    /// unmerged.
    fn conflicted(dir: &Path) {
        committed(dir);
        fs::create_dir(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/a.rs"), "a").unwrap();
        commit_all(dir);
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
    }

    /// An unmerged path is unmerged on both sides, in either source, its
    /// lines whole.
    #[test]
    fn an_unmerged_path_is_unmerged() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        conflicted(dir);

        for compared in [Compared::Index, Compared::WorkTree] {
            let found = diff(dir, compared, &[]).unwrap();
            assert_eq!(sides(&found), [("edited.rs", "!!".to_owned())]);
            assert_eq!(found.files["edited.rs"].lines, Lines::Whole);
        }
    }

    /// A directory's change is read beside a path the index holds unmerged
    /// outside it, which a diff with no pathspec can fail on.
    #[test]
    fn a_directory_s_change_is_read_beside_an_unmerged_path_outside_it() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        conflicted(dir);
        let sub = dir.join("sub");
        fs::write(sub.join("a.rs"), "edited").unwrap();
        git(&sub, &["add", "a.rs"]);

        for compared in [Compared::Index, Compared::WorkTree] {
            let found = diff(&sub, compared, &[]).unwrap();
            assert_eq!(sides(&found), [("a.rs", "ff".to_owned())]);
        }
        let (_, changes) = uncommitted(&sub).unwrap();
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["a.rs"]);
    }

    /// A FIFO at a path, merged or unmerged, is read by no diff: the
    /// work tree's file there changed every line, an unmerged path stays
    /// unmerged, and the read of what is not committed hashes neither.
    #[cfg(unix)]
    #[test]
    fn a_fifo_at_a_path_merged_or_not_is_read_by_no_diff() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        conflicted(dir);
        for file in ["edited.rs", "kept.rs"] {
            fs::remove_file(dir.join(file)).unwrap();
            let made = std::process::Command::new("mkfifo")
                .arg(dir.join(file))
                .status();
            assert!(made.unwrap().success());
        }

        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();
        let (_, changes) = uncommitted(dir).unwrap();

        assert_eq!(
            sides(&worked),
            [("edited.rs", "!!".to_owned()), ("kept.rs", "fd".to_owned())]
        );
        assert_eq!(worked.files["kept.rs"].lines, Lines::Whole);
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["edited.rs", "kept.rs"]);
    }

    /// An intent-to-add entry is no file of what the index stages, and in
    /// the work tree its disk is the side after, a rename's target or an
    /// added file, though a deletion beside it makes git hash it.
    #[test]
    fn an_intent_to_add_file_is_its_disk_and_nothing_staged() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        fs::write(dir.join("moved.rs"), "edited.rs\nmore\n").unwrap();
        fs::write(dir.join("edited.rs"), "edited.rs\n").unwrap();
        commit_all(dir);
        fs::remove_file(dir.join("edited.rs")).unwrap();
        fs::remove_file(dir.join("moved.rs")).unwrap();
        fs::write(dir.join("new.rs"), "edited.rs\nmore\nnew\n").unwrap();
        fs::write(dir.join("other.rs"), "fn other() {}\n").unwrap();
        git(dir, &["add", "-N", "new.rs", "other.rs"]);

        let staged = diff(dir, Compared::Index, &[]).unwrap();
        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();

        assert!(staged.files.is_empty(), "{staged:?}");
        assert_eq!(
            sides(&worked),
            [
                ("edited.rs", "f-".to_owned()),
                ("new.rs", "fd".to_owned()),
                ("other.rs", "-d".to_owned())
            ]
        );
        assert_eq!(worked.files["new.rs"].from.as_deref(), Some("moved.rs"));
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
        assert_eq!(worked.files["gone.rs"].after, Side::Disk(Mode::Link));
        let (_, changes) = uncommitted(dir).unwrap();
        let statuses: Vec<(&str, u8)> = changes
            .iter()
            .map(|c| (c.path.as_str(), c.status))
            .collect();
        assert_eq!(statuses, [("gone.rs", b'T'), ("kept.rs", b'T')]);
    }

    /// A file taken out of the index and kept on disk is `HEAD`'s file
    /// before and an untracked file after, marked as may hold `HEAD`'s
    /// file again, and deleted for a repair. A rename from a path the disk
    /// holds again, untracked, is its two paths apart.
    #[test]
    fn a_file_taken_out_of_the_index_is_judged_by_the_disk() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        git(dir, &["rm", "--quiet", "--cached", "kept.rs", "edited.rs"]);
        fs::write(dir.join("edited.rs"), "edited").unwrap();
        git(dir, &["mv", "gone.rs", "moved.rs"]);
        fs::write(dir.join("gone.rs"), "gone.rs").unwrap();

        let worked = diff(dir, Compared::WorkTree, &[]).unwrap();
        let (_, changes) = uncommitted(dir).unwrap();

        assert_eq!(
            sides(&worked),
            [
                ("edited.rs", "fu".to_owned()),
                ("gone.rs", "fu".to_owned()),
                ("kept.rs", "fu".to_owned()),
                ("moved.rs", "-d".to_owned())
            ]
        );
        let restorable: Vec<&str> = worked.restorable().map(|(path, _)| path).collect();
        assert_eq!(restorable, ["edited.rs", "gone.rs", "kept.rs"]);
        let statuses: Vec<(&str, u8, bool)> = changes
            .iter()
            .map(|c| (c.path.as_str(), c.status, c.after.is_some()))
            .collect();
        assert_eq!(
            statuses,
            [
                ("edited.rs", b'D', false),
                ("gone.rs", b'D', false),
                ("kept.rs", b'D', false),
                ("moved.rs", b'A', true)
            ]
        );
    }

    /// A file staged and then restored on disk to `HEAD`'s bytes and mode
    /// is no change of the work tree, which git compares by content; with
    /// another mode, or changed on disk alone, it is one.
    #[cfg(unix)]
    #[test]
    fn a_file_staged_and_restored_on_disk_is_no_change_of_the_work_tree() {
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

        assert_eq!(
            sides(&worked),
            [("edited.rs", "fd".to_owned()), ("gone.rs", "fd".to_owned())]
        );
        assert_eq!(worked.files["edited.rs"].lines, hunks(&[]));
        assert_eq!(staged.files.len(), 2);
        assert_eq!(worked.restorable().count(), 0);
    }

    /// A revision that names no commit is git's failure.
    #[test]
    fn a_range_from_a_revision_that_names_no_commit_fails() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        committed(dir);
        let range = Compared::Range {
            from: "HEAD",
            to: "no-such-branch",
        };

        let found = diff(dir, range, &[]);

        assert!(matches!(found, Err(Error::GitFailed { .. })), "{found:?}");
    }
}
