//! `trurlic review`: the decisions a change touched, as text, for the agent
//! that hands the change over. The change is the working tree against
//! `HEAD`, files git does not track and does not ignore included, or the
//! index against `HEAD`, the commit's own inside a `pre-commit` hook; a
//! renamed file is its old path deleted and its new path added. The
//! decisions are those `review` judges touched,
//! in its order, each with its label, how each anchor was touched, its
//! choice and what it rejected.
//!
//! The graph's own files under the code root, which a tracked graph puts
//! in the diff, are reached by an anchor that names them and by no
//! directory anchor, and are counted apart from the changed paths. A path
//! that is not UTF-8 is reached by the directory anchors above it alone.
//! The report fits the result budget a tool's result fits: the decisions
//! are listed whole while they fit, one that passes the budget alone with
//! its alternatives counted, and the rest are counted, with the call that
//! narrows the review to fewer paths.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::console::out;
use crate::discovery::discover;
use crate::git::{self, Compared, DiffFacts, DotGit, Mode, PathChange, Side};
use crate::review::{self, Change, CodeEdit, Edit, How, Touched, Unjudged, Unread};
use crate::sources;
use crate::store::{Label, STORE_DIR, StatusName, normalize_path};
use crate::{Error, Result};

/// `trurlic review [-- <path>...]`: the review of the working tree
/// against `HEAD` ([`reviewed`]).
pub(crate) fn review(cwd: &Path, paths: &[String]) -> Result<()> {
    reviewed(cwd, Compared::WorkTree, paths)
}

/// `trurlic review --staged [-- <path>...]`: the review of the index
/// against `HEAD` ([`reviewed`]).
pub(crate) fn review_staged(cwd: &Path, paths: &[String]) -> Result<()> {
    reviewed(cwd, Compared::Index, paths)
}

/// Print the decisions the change `compared` makes against `HEAD` touched,
/// at or under `paths` when any is given, each spelled as an anchor's
/// file, answered from the graph as it loads. It writes nothing, and
/// fails only when it cannot run: a path no anchor
/// could name, a graph that cannot be read, no git work tree, or git
/// failing.
fn reviewed(cwd: &Path, compared: Compared<'_>, paths: &[String]) -> Result<()> {
    let paths = paths
        .iter()
        .map(|path| {
            normalize_path(path).map_err(|fault| Error::ReviewPath {
                path: path.to_owned(),
                fault,
            })
        })
        .collect::<Result<Vec<String>>>()?;
    let store = discover(cwd)?;
    let state = store.load_state()?;
    let root = store.code_root();
    if git::dot_git(root)? == DotGit::Absent {
        return Err(Error::ReviewOutsideGit {
            dir: root.to_path_buf(),
        });
    }
    let diff = git::diff(root, compared, &paths)?;
    let mut changes = changes(&diff);
    // clone: the decisions on the changed paths borrow them.
    let changed: Vec<String> = changes.keys().cloned().collect();
    let candidates = state.decisions_on(&changed);
    let symbols = candidates
        .iter()
        .flat_map(|reached| &reached.decision.anchors);
    let read: BTreeSet<&str> = symbols
        .filter(|anchor| anchor.symbol().is_some() && changes.contains_key(anchor.file()))
        .map(|anchor| anchor.file())
        .collect();
    let reading = sources::sides(&store, &diff, &read)?;
    changes.retain(|path, _| !reading.restored.contains(path));
    let touched = review::touched(&candidates, &changes, &reading.sides);
    let graph = changes.values().filter(|change| change.graph).count();
    let summary = Summary {
        staged: compared == Compared::Index,
        unborn: diff.base.is_none(),
        changed: changes.len() - graph,
        graph,
        unread: diff.unread.len(),
    };
    out!("{}", report(&summary, &touched))
}

/// How each path of `diff` changed, the graph's own files marked. A path
/// that is not UTF-8 stands as `<directory>/\0<n>`, its longest directory
/// that is and a name no anchor spells, as no anchor holds a NUL: only a
/// directory anchor at or above that directory reaches it.
fn changes(diff: &DiffFacts) -> BTreeMap<String, Change> {
    let graph_dir = format!("{STORE_DIR}/");
    let is_graph = |path: &str| path == STORE_DIR || path.starts_with(&graph_dir);
    let paths = diff.paths().into_iter();
    let named = paths.map(|(path, changed)| (path.to_owned(), change(changed, is_graph(path))));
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
            (stand_in, change(changed, is_graph(directory)))
        });
    named.chain(unread).collect()
}

/// `changed` as a review judges it: how it differs, and what keeps its
/// code from being read on a side.
fn change(changed: PathChange<'_>, graph: bool) -> Change {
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

/// What a review read of a change, besides the decisions it touched.
struct Summary {
    /// The change is the index's, not the working tree's.
    staged: bool,
    /// `HEAD` names no commit, so nothing is before the change.
    unborn: bool,
    /// The changed paths but the graph's files.
    changed: usize,
    /// The graph's own files the change changed.
    graph: usize,
    /// Of the changed paths, those named in bytes that are not UTF-8.
    unread: usize,
}

impl Summary {
    /// The first line, and a line for each kind of path apart.
    fn header(&self, touched: usize) -> String {
        let compared = match self.staged {
            false => "the working tree",
            true => "the staged changes",
        };
        let base = match self.unborn {
            true => "the empty tree, as HEAD names no commit yet",
            false => "HEAD",
        };
        let changed = match self.changed {
            0 => "no changed path".to_owned(),
            changed => count(changed, "changed path"),
        };
        let found = match (self.changed + self.graph, touched) {
            (0, _) => "no change".to_owned(),
            (_, 0) => format!("{changed}, no decision touched"),
            (_, touched) => format!("{changed}, {} touched", count(touched, "decision")),
        };
        let mut header = format!("Review of {compared} against {base}: {found}.");
        if self.graph > 0 {
            let files = count(self.graph, "file");
            let _ = write!(
                header,
                "\nBesides: {files} of the graph, which only an anchor that names it reaches."
            );
        }
        if self.unread > 0 {
            let paths = count(self.unread, "path");
            let _ = write!(
                header,
                "\nOf them: {paths} named in bytes that are not UTF-8, which only a directory \
                 anchor above reaches."
            );
        }
        header
    }

    /// The line that counts the `omitted` decisions and names the call that
    /// shows them.
    fn more(&self, omitted: usize) -> String {
        let staged = match self.staged {
            false => "",
            true => " --staged",
        };
        format!(
            "\n\n{} touched, not shown within the {MAX_TOOL_RESULT_BYTES} bytes a review \
             prints; review fewer paths: trurlic review{staged} -- <path>...",
            count(omitted, "more decision")
        )
    }
}

/// The report of `touched` within [`MAX_TOOL_RESULT_BYTES`]: the header,
/// then each decision whole while it fits beside the line that would count
/// the rest; one that passes that room alone is shown with its
/// alternatives counted, so every decision is named with its choice while
/// the room lasts.
fn report(summary: &Summary, touched: &[Touched<'_>]) -> String {
    let mut text = summary.header(touched.len());
    let room = MAX_TOOL_RESULT_BYTES.saturating_sub(summary.more(touched.len()).len());
    let alone = room.saturating_sub(text.len());
    let mut shown = 0;
    for decision in touched {
        let mut printed = block(decision, true);
        if printed.len() > alone {
            printed = block(decision, false);
        }
        if text.len() + printed.len() > room {
            break;
        }
        text.push_str(&printed);
        shown += 1;
    }
    if shown < touched.len() {
        text.push_str(&summary.more(touched.len() - shown));
    }
    text
}

/// One decision as the report shows it, after a blank line: its name and
/// label, each anchor touched and how, its choice, the accepted one apart
/// where a revision changed it, standing first where the decision asks the
/// owner first, and each alternative it rejected, or their count when not
/// `alternatives`.
fn block(touched: &Touched<'_>, alternatives: bool) -> String {
    let decision = touched.reached.decision;
    let label = Label::of(decision, touched.reached.asks_first);
    let mut block = format!("\n\n{} ({})", touched.reached.name, marks(&label));
    for touch in &touched.touches {
        let _ = write!(
            block,
            "\n  touched: `{}`, {}",
            touch.anchor,
            how(&touch.how)
        );
    }
    // A revision that kept the choice changes nothing an agent builds on.
    let accepted = label
        .accepted_choice
        .filter(|&choice| choice != decision.choice);
    match (accepted, label.asks_first) {
        (Some(accepted), true) => {
            let _ = write!(block, "\n  standing choice: {accepted}");
            let _ = write!(block, "\n  proposed choice: {}", decision.choice);
        }
        (Some(accepted), false) => {
            let _ = write!(block, "\n  choice: {}", decision.choice);
            let _ = write!(block, "\n  replaces the accepted choice: {accepted}");
        }
        (None, _) => {
            let _ = write!(block, "\n  choice: {}", decision.choice);
        }
    }
    match alternatives {
        true => {
            for alternative in &decision.alternatives {
                let _ = write!(block, "\n  rejected: {alternative}");
            }
        }
        false => {
            let left = count(decision.alternatives.len(), "alternative");
            let _ = write!(block, "\n  rejected: {left} left out to fit the report");
        }
    }
    block
}

/// The marks of `label`: its status, a revision, the origin of a proposed
/// decision, what holds it, a removal that waits for the owner, and
/// whether it asks the owner first.
fn marks(label: &Label<'_>) -> String {
    let status = match (label.status, label.revised) {
        (StatusName::Accepted, _) => "accepted",
        (StatusName::Proposed, true) => "proposed revision",
        (StatusName::Proposed, false) => "proposed",
    };
    let mut marks = status.to_owned();
    if let Some(origin) = label.origin {
        let _ = write!(marks, ", origin {origin:?}");
    }
    if let Some(held_by) = label.held_by {
        let _ = write!(marks, ", held by a {}", held_by.as_str());
    }
    if label.removal.is_some() {
        marks.push_str(", removal proposed");
    }
    if label.asks_first {
        marks.push_str("; asks the owner first");
    }
    marks
}

/// How a change touched an anchor, as the report says it.
fn how(how: &How) -> String {
    match how {
        How::Code(CodeEdit::Changed) => "its code changed".to_owned(),
        How::Code(CodeEdit::Added) => "its definition was added".to_owned(),
        How::Code(CodeEdit::Removed) => "its definition was removed".to_owned(),
        How::Unjudged(unjudged) => {
            let cause = match unjudged {
                Unjudged::Path(Unread::Link) => "its file is a symbolic link on a side".to_owned(),
                Unjudged::Path(Unread::Submodule) => "its path is a submodule on a side".to_owned(),
                Unjudged::Path(Unread::Unmerged) => "the index holds its file unmerged".to_owned(),
                Unjudged::Resolution(resolution) => resolution.to_string(),
                Unjudged::Undefined => "neither side defines what it names".to_owned(),
            };
            format!("its file changed and its code cannot be judged: {cause}")
        }
        How::File(Edit::Added) => "the file was added".to_owned(),
        How::File(Edit::Deleted) => "the file was deleted".to_owned(),
        How::File(Edit::Modified) => "the file changed".to_owned(),
        How::Directory(paths) => format!("{} under it", count(*paths, "changed path")),
    }
}

/// `n` and `noun`, plural but for one.
fn count(n: usize, noun: &str) -> String {
    match n {
        1 => format!("1 {noun}"),
        n => format!("{n} {noun}s"),
    }
}
