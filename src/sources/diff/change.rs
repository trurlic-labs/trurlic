//! What a review of a change reads: the change git gives, a range of
//! commits, the index or the work tree against a base, as `review` judges
//! it; the graph of its side after; the decisions of the graph's two sides
//! where the project's diff holds the graph's files; and the code of both
//! sides, read once for every part of the report.
//!
//! The side after is one code tree, read as `check` reads the calling
//! tree: the walk of the disk, with the index's or the commit's blob in
//! place of each file it holds otherwise and no file it does not hold
//! ([`git::staged_change`], [`git::committed`]), and every path a decision on the
//! changed paths anchors or names by a proof. The touched decisions, the
//! rules, the anchor findings and the uncovered definitions all read it.
//! The side before is read for the changed files a symbol or a proof's
//! test names alone ([`before`](super::sides::before)). The side after
//! writes its cache misses, the walk's as `check` writes them and the
//! held blobs' by their content too, so a staged read repeated at every
//! commit indexes none of them again; it writes into nothing but the
//! index cache, which is never authoritative. The side before writes
//! none.
//!
//! With the graph the code root's own `.trurlic/`, where the project's git
//! holds its `project.toml` at the base or on the side after, whatever
//! `placement` either states, or on neither and the disk states
//! `tracked`, the graph's files are paths of the project's diff: the side
//! before of each decision file is its blob at the base, and the graph of
//! the side after is the disk's, with the index's or the commit's bytes in
//! place of each graph file that differs from it, handed to the store as
//! bytes, so the store asks git nothing about the project's repository.
//! That graph is placed `tracked`. Under `shared`, the project's git
//! holding the graph on neither side, the graph's own history holds its
//! changes, read by the store from its own repository over the stretch a
//! review names ([`Store::graph_history`]): its git processes come on top
//! of those below. Where the side after holds no graph that reads, under
//! `shared`, for a graph that is not the code root's own, for a change
//! that takes the graph out of the project's git, or for a graph file of
//! the side after that does not read as its kind, the disk's graph judges
//! it; under `tracked` neither side of the graph is then read.
//!
//! The git processes, each form: the work tree runs a `rev-parse`, a
//! `worktree list` and, off the main work tree's commit, a `merge-base`,
//! then an `ls-files` and one `diff-index` of patch and raw records; the
//! index a `rev-parse`, one `diff-index --cached` of both, an `ls-files
//! --stage` and two `diff-index --cached --raw`, an intent-to-add entry
//! shown and hidden ([`git::staged_change`]); a range two `rev-parse`s, a
//! `diff-tree`, an `ls-tree` and a `diff-index`. Each then reads its blobs in at most two `cat-file` batches of two processes
//! each, none where no blob is asked: the graph's and the index's or the
//! commit's files first, the side before's code second. The work tree
//! and the index add, only where an anchor is missing, `check`'s reads of
//! the other worktrees and of git's history: each is the side this
//! worktree commits next, which a range's end is not.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::code::{CodeFacts, CodeTree, FileKind, Judge, Sides};
use crate::git::renames::Blobs;
use crate::git::{self, Base, Compared, DiffFacts, DotGit, Held, Lines, Mode, PathChange, Side};
use crate::lint::anchors::{self as lint_anchors, Decisions};
use crate::lint::rules::{self, DecisionRules, holds_rule};
use crate::review::{
    self, Blank, Change, Coverage, Edit, GraphSides, Hunks, NewLines, Run, Unread,
};
use crate::sources::anchors::{CheckedFindings, CheckedTree, checked_in, named, side_findings};
use crate::sources::read::Reads;
use crate::store::{GraphRange, ProjectState, Reached, STORE_DIR, Store};
use crate::{Error, Result};

use super::graph_files::{
    GraphFiles, Placed, PlacementChange, StrictnessChange, placed, shared_sides, side_after,
};
use super::held::{Holding, side_facts};
use super::sides::{before, on_disk, read_blobs};

/// The change a review reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Compare<'a> {
    /// The work tree against `base`, by default where its line forked from
    /// the main work tree's.
    WorkTree { base: Option<&'a str> },
    /// What the index stages against `base`, by default `HEAD`.
    Staged { base: Option<&'a str> },
    /// Commit `to` against commit `from`.
    Range { from: &'a str, to: &'a str },
}

/// The facts of a change a review judges, and the graph of its side after.
pub(crate) struct ChangeFacts {
    /// The commit the change is compared from; `None` for the empty tree,
    /// before a branch's first commit.
    pub(crate) base: Option<String>,
    /// Whether `base` is the commit `HEAD` names.
    pub(crate) at_head: bool,
    /// How each changed path changed, a renamed file's old path deleted
    /// and its new one added.
    pub(crate) changes: BTreeMap<String, Change>,
    /// The lines each changed file put on the side after.
    pub(crate) lines: BTreeMap<String, NewLines>,
    /// The changed paths named in bytes that are not UTF-8.
    pub(crate) unread: usize,
    /// The graph of the side after, held to how strictly the side before's
    /// `project.toml` judges a commit, and placed `tracked` where the
    /// project's git holds it there.
    pub(crate) state: ProjectState,
    /// The decisions of the graph's two sides, where they are read.
    pub(crate) graph: GraphSides,
    /// Whether the graph's two sides are read: from the project's diff,
    /// where it holds the graph and the side after's reads, which then
    /// judges the change; under `shared`, from the graph's history.
    pub(crate) graph_read: bool,
    /// Why the graph's two sides are not read, where a graph file of the
    /// side after does not read as its kind.
    pub(crate) graph_unread: Option<String>,
    /// Whether the graph is `shared`, its history its own: the disk
    /// states it, and the project's git holds the graph on neither side
    /// or it is not the code root's own.
    pub(crate) shared: bool,
    /// How strictly each side's `project.toml` judges a commit, where the
    /// project's diff holds the graph and the change changed the file.
    pub(crate) strictness: Option<StrictnessChange>,
    /// What the change states or makes of where the graph is held, where
    /// the project's diff holds the graph.
    pub(crate) placement: Option<PlacementChange>,
    /// Under `shared`, the commit of the graph's history its side before
    /// is read at; `None` from the first, or for an origin.
    pub(crate) graph_start: Option<String>,
    /// Under `shared`, whether the walk of the graph's history stopped at
    /// its bound before the stretch's start.
    pub(crate) history_cut: bool,
}

/// What a review reads of a change beyond its facts: the code of both
/// sides, as asked once the decisions on its paths are known.
pub(crate) struct ChangeSources {
    diff: DiffFacts,
    /// The index's or the commit's blob of each file the walk takes that
    /// differs from the disk, by path.
    held: Vec<(String, String)>,
    /// What the side after holds, where it is not the disk.
    tracked: Option<Held>,
    blobs: Blobs,
    reads: Reads,
    /// Whether the side after is this worktree's, its disk or its index,
    /// where an anchor missing is judged as `check` judges it, in the
    /// other worktrees and git's history.
    ours: bool,
}

/// The facts of the change `compare` makes at or under `paths` in the
/// repository holding `store`'s code root, each path spelled as an
/// anchor's file, and what is left to read of it; under `shared`, the
/// graph's two sides are those of `range` of its history, and none is
/// read where `range` is `None`, for a caller that reads no interdiff.
/// Fails when the code root is in no git work tree, a revision names no
/// commit, a graph cannot be read, or git fails.
pub(crate) fn change(
    store: &Store,
    compare: Compare<'_>,
    paths: &[String],
    range: Option<GraphRange<'_>>,
) -> Result<(ChangeFacts, ChangeSources)> {
    let (diff, held) = diffed(store.code_root(), compare, paths)?;
    let mut reads = Reads::of_tree(store);
    let staged = staged(&mut reads, store.code_root(), held.as_ref());
    let placed = placed(store, &diff, held.as_ref())?;
    let files = GraphFiles::of(&diff, held.as_ref(), placed, store)?;
    let ids = files.ids().chain(staged.iter().map(|(_, id)| id.as_str()));
    let blobs = read_blobs(store, ids)?;
    let (mut state, unread) = side_after(store, &files.overlay(&blobs), compare)?;
    let (strictness, placement) = files.hold(placed, &mut state, &blobs);
    let shared = placed == Placed::Shared;
    let (graph, graph_start, history_cut) = match (shared, &unread) {
        (true, _) => shared_sides(store, range, &state)?,
        (false, None) => (files.sides(&blobs, diff.base.as_deref()), None, false),
        // The disk's graph judges it, of which the base's decision files
        // are no side before.
        (false, Some(_)) => (GraphSides::default(), None, false),
    };
    let facts = ChangeFacts {
        // clone: the sources keep the diff for the sides read later.
        base: diff.base.clone(),
        at_head: diff.at_head,
        changes: changes(&diff),
        lines: new_lines(&diff),
        unread: diff.unread.len(),
        state,
        graph,
        graph_read: (placed.reads_diff() && unread.is_none()) || (shared && range.is_some()),
        graph_unread: unread,
        shared,
        strictness,
        placement,
        graph_start,
        history_cut,
    };
    let sources = ChangeSources {
        tracked: held,
        diff,
        held: staged,
        blobs,
        reads,
        // The work tree's disk and its index are this worktree's own.
        ours: !matches!(compare, Compare::Range { .. }),
    };
    Ok((facts, sources))
}

/// Fails as [`Error::ReviewOutsideGit`] where `root` is in no git work
/// tree.
fn in_git(root: &Path) -> Result<()> {
    match git::dot_git(root)? {
        DotGit::Absent => Err(Error::ReviewOutsideGit {
            dir: root.to_path_buf(),
        }),
        DotGit::Directory | DotGit::File => Ok(()),
    }
}

/// Each file `held` holds otherwise than the disk under `root`, where the
/// walk `reads` holds would take one, with its blob; the walk left without
/// it.
fn staged(reads: &mut Reads, root: &Path, held: Option<&Held>) -> Vec<(String, String)> {
    let staged = held.map_or_else(Vec::new, |held| reads.stage(root, held));
    let staged = staged.into_iter();
    // clone: the sources keep the paths and blobs past the held side.
    staged
        .map(|(path, id)| (path.to_owned(), id.to_owned()))
        .collect()
}

/// What git says `compare` changed under `root`, at or under `paths`: the
/// work tree against where its branch forked by default, the index
/// against `HEAD`, or a range; and what its side after holds in place of
/// the disk, the index's or a commit's, nothing for the work tree. The
/// index's two reads share one `rev-parse` of `HEAD` and the index. Fails
/// first where `root` is in no git work tree ([`in_git`]).
fn diffed(
    root: &Path,
    compare: Compare<'_>,
    paths: &[String],
) -> Result<(DiffFacts, Option<Held>)> {
    in_git(root)?;
    match compare {
        Compare::WorkTree { base } => {
            let compared = Compared::WorkTree(base.map_or(Base::Fork, Base::Commit));
            Ok((git::diff(root, compared, paths)?, None))
        }
        Compare::Staged { base } => {
            let base = base.map_or(Base::Head, Base::Commit);
            let (diff, held) = git::staged_change(root, base, paths)?;
            Ok((diff, Some(held)))
        }
        Compare::Range { from, to } => {
            let diff = git::diff(root, Compared::Range { from, to }, paths)?;
            Ok((diff, Some(git::committed(root, to)?)))
        }
    }
}

impl ChangeSources {
    /// The code of both sides of the change: the side after whole, with
    /// every path `decisions` anchor or name by a proof, and the side
    /// before at `paths`, the changed files a symbol or a test names; with
    /// the paths whose disk holds `HEAD`'s file again, no change.
    pub(crate) fn sides(
        &mut self,
        store: &Store,
        decisions: &Decisions<'_>,
        paths: &BTreeSet<&str>,
    ) -> Result<(Sides, BTreeSet<String>)> {
        let named = decisions.iter().flat_map(|(_, d)| lint_anchors::named(d));
        let anchored = named.map(|named| named.anchor.file());
        let held = self.tracked.as_ref();
        // A path git ignores is read from the disk on any side: no commit
        // holds it, and the work tree that made it does.
        let read =
            |path: &&str| held.is_none_or(|held| held.holds(path)) || self.reads.is_ignored(path);
        let anchored: Vec<&str> = anchored.filter(read).collect();
        let holding = Holding {
            files: &self.held,
            blobs: &self.blobs,
            listed: held,
        };
        let after = side_facts(store, &mut self.reads, &holding, anchored.into_iter());
        let (before, restored) = before(store, &self.diff, paths)?;
        Ok((Sides { before, after }, restored))
    }

    /// The anchor findings of `decisions` in `after`, the side after's
    /// code, as `check` gives them: where that side is this worktree's, a
    /// missing anchor is looked for in the other worktrees and git's
    /// history.
    pub(crate) fn findings<'s>(
        &mut self,
        store: &Store,
        decisions: &Decisions<'s>,
        after: &CodeFacts,
    ) -> CheckedFindings<'s> {
        side_findings(store, decisions, after, &mut self.reads, self.ours)
    }

    /// Everything `check` reports of `after`, the side after's code, for
    /// `state`'s decisions, each read in it as [`findings`](Self::findings)
    /// reads one: what `check` would find were the side after the calling
    /// tree. `after` holds every path the decisions anchor only where
    /// [`sides`](Self::sides) was given them all.
    pub(crate) fn checked<'s>(
        &mut self,
        store: &Store,
        state: &'s ProjectState,
        after: &CodeFacts,
    ) -> CheckedTree<'s> {
        checked_in(store, state, after, &mut self.reads, self.ours)
    }

    /// The blank lines of each file of `changes` the coverage counts, code
    /// the change did not delete, as the side after holds it: the index's
    /// or the commit's blob where it holds one other than the disk's, else
    /// the disk's file. A file unread has none.
    pub(crate) fn blank(&self, store: &Store, changes: &BTreeMap<String, Change>) -> Blank {
        let counted = changes.iter().filter(|(path, change)| {
            change.edit != Edit::Deleted && FileKind::of(path).is_some_and(FileKind::is_code)
        });
        let held: BTreeMap<&str, &str> = self
            .held
            .iter()
            .map(|(path, id)| (path.as_str(), id.as_str()))
            .collect();
        let blank = counted.filter_map(|(path, _)| {
            let lines = match held.get(path.as_str()) {
                Some(id) => blank_lines(self.blobs.get(id)?),
                None => blank_lines(&on_disk(store, path).ok()?),
            };
            // clone: the lines are keyed by the path the change keys.
            Some((path.clone(), lines))
        });
        blank.collect()
    }

    /// Write the cache misses of the side after's walk.
    pub(crate) fn finish(self, store: &Store) {
        self.reads.write(store);
    }
}

/// What the code tree of a change's side after says: each rule the graph's
/// decisions hold, judged; the changed definitions no decision covers; and
/// the hunks of one file asked for.
pub(crate) struct SideJudged<'s> {
    pub(crate) rules: Vec<DecisionRules<'s>>,
    pub(crate) coverage: Coverage,
    pub(crate) hunks: Option<Hunks>,
}

/// What a change wrote that its coverage reads: its paths, the lines it
/// wrote on the side after and the blank ones among them, and the
/// decisions on its paths, whose symbol anchors cover lines.
pub(crate) struct Written<'w> {
    pub(crate) changes: &'w BTreeMap<String, Change>,
    pub(crate) lines: &'w BTreeMap<String, NewLines>,
    pub(crate) blank: &'w Blank,
    pub(crate) candidates: &'w [Reached<'w>],
}

/// What the code tree of `after`, a change's side after, says of the
/// change: the rules `state`'s decisions hold, judged once; the coverage
/// of what it `written`; and the hunks of `hunks`, a changed file, where
/// asked.
pub(crate) fn judged_side<'s>(
    after: &CodeFacts,
    state: &'s ProjectState,
    written: &Written<'_>,
    hunks: Option<&str>,
) -> SideJudged<'s> {
    let Written {
        changes,
        lines,
        blank,
        candidates,
    } = *written;
    let tree = CodeTree::of_rules(after);
    let decisions = named(&state.decisions);
    let rules = match decisions.iter().any(|(_, decision)| holds_rule(decision)) {
        true => rules::judged(&decisions, &mut Judge::of(&tree)),
        false => Vec::new(),
    };
    let hunks = hunks.and_then(|path| {
        let new = lines.get(path)?;
        Some(review::hunks(&tree, path, new, blank.get(path), candidates))
    });
    SideJudged {
        rules,
        coverage: review::coverage(&tree, changes, lines, blank, candidates),
        hunks,
    }
}

/// The lines of `bytes` that hold nothing but white space, from 1; the
/// line break that ends the last line starts none.
fn blank_lines(bytes: &[u8]) -> BTreeSet<usize> {
    let text = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let lines = text.split(|&byte| byte == b'\n').enumerate();
    let blank = lines.filter(|(_, line)| line.iter().all(u8::is_ascii_whitespace));
    blank.map(|(at, _)| at + 1).collect()
}

/// How each path of `diff` changed, the graph's own files marked. A path
/// that is not UTF-8 stands as `<directory>/\0<n>`, its longest directory
/// that is and a name no anchor spells, as no anchor holds a NUL: only a
/// directory anchor at or above that directory reaches it.
fn changes(diff: &DiffFacts) -> BTreeMap<String, Change> {
    let graph_dir = format!("{STORE_DIR}/");
    let is_graph = |path: &str| path == STORE_DIR || path.starts_with(&graph_dir);
    let paths = diff.paths().into_iter();
    let named =
        paths.map(|(path, changed)| (path.to_owned(), path_change(changed, is_graph(path))));
    let unread = diff
        .unread
        .iter()
        .enumerate()
        .map(|(n, (directory, changed))| {
            let stand_in = match directory.as_str() {
                "" => format!("\0{n}"),
                directory => format!("{directory}/\0{n}"),
            };
            let changed = PathChange {
                before: &changed.before,
                after: &changed.after,
            };
            (stand_in, path_change(changed, is_graph(directory)))
        });
    named.chain(unread).collect()
}

/// `changed` as a review judges it: how it differs, and what keeps its
/// code from being read on a side.
fn path_change(changed: PathChange<'_>, graph: bool) -> Change {
    let edit = match (
        *changed.before == Side::Absent,
        *changed.after == Side::Absent,
    ) {
        (true, _) => Edit::Added,
        (false, true) => Edit::Deleted,
        (false, false) => Edit::Modified,
    };
    let sides = [changed.before, changed.after];
    let any = |mode: Mode| {
        let mut sides = sides.iter();
        sides.any(|side| matches!(side, Side::Blob(found, _) | Side::Disk(found) if *found == mode))
    };
    let unread = if sides.contains(&&Side::Unmerged) {
        Some(Unread::Unmerged)
    } else if any(Mode::Submodule) {
        Some(Unread::Submodule)
    } else if any(Mode::Link) {
        Some(Unread::Link)
    } else {
        None
    };
    Change {
        edit,
        unread,
        graph,
    }
}

/// The lines each file of `diff` put on its side after, by its path
/// there; none for a file deleted.
fn new_lines(diff: &DiffFacts) -> BTreeMap<String, NewLines> {
    let files = diff
        .files
        .iter()
        .filter(|(_, change)| change.after != Side::Absent);
    let lines = files.map(|(path, change)| {
        let lines = match &change.lines {
            Lines::Whole => NewLines::Whole,
            Lines::Hunks(hunks) => NewLines::Runs(
                hunks
                    .iter()
                    .map(|hunk| Run {
                        start: hunk.after.start,
                        count: hunk.after.len(),
                    })
                    .collect(),
            ),
        };
        // clone: the lines are keyed by the path the diff keys the file by.
        (path.clone(), lines)
    });
    lines.collect()
}
