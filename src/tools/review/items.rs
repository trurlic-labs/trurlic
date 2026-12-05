//! The items of the review's sections, made from what `review` and
//! `sources` return: a change of an accepted decision with its restore, a
//! decision touched, a revision, an uncovered file, a hunk, and the
//! queue's counts.

use std::collections::BTreeMap;

use crate::lint::Severity;
use crate::lint::anchors::{Checked, Finding};
use crate::review::{
    self, AcceptedChange, AcceptedKind, Change, CodeEdit, Edit, Fields, Gone, How, LeftOut,
    RevisionKind, Touch, Touched, Touches, Unindexed, Unjudged, Unread,
};
use crate::store::{Anchor, ByHand, DECISIONS_DIR, Label, ProjectState};
use crate::tools::shell;
use crate::tools::status::{AnchorItem, counted, ranked};

use super::code::{CoverageReport, DefinitionItem, HunkItem, LeftOutCause, RunItem, UncoveredItem};
use super::fit::Items;
use super::report::{
    AcceptedItem, DependentItem, FileItem, QUEUE_MORE, QueueCounts, RevisionItem, TouchItem,
    TouchedItem,
};

/// Where a decision file is restored from: the project's own repository
/// under `tracked`, or the graph's under `shared`, in the graph directory
/// `dir` names from the code root, as it is, unquoted.
#[derive(Debug, Clone, Copy)]
pub(super) enum Restorer<'a> {
    Project { dir: &'a str },
    Graph { dir: &'a str },
}

/// What a `git restore` of a deleted decision restores: the index too, so
/// a deletion staged is undone as well as one of the work tree alone.
const BOTH: &str = "--staged --worktree";

/// `change` as `accepted_changes` lists it, with the command that restores
/// what the owner accepted ([`restore_of`]).
pub(super) fn accepted_item(
    change: &AcceptedChange<'_>,
    restorer: Option<Restorer<'_>>,
) -> AcceptedItem {
    let (restore, answer) = restore_of(change, restorer);
    let mut item = AcceptedItem {
        decision: change.name.to_owned(),
        origin: change.origin.map(str::to_owned),
        change: "",
        accepted_choice: change.accepted_choice.to_owned(),
        choice: None,
        changed: Vec::new(),
        into: None,
        governs: None,
        commit: None,
        restore,
        answer,
    };
    match change.kind {
        AcceptedKind::Revised { ref fields } => {
            item.change = "revised";
            item.choice = fields.choice.map(|[_, proposed]| proposed.to_owned());
            item.changed = fields.names().into_iter().map(str::to_owned).collect();
        }
        AcceptedKind::Removed { heir, stopped } => {
            item.change = "removed";
            item.into = heir.map(str::to_owned);
            item.governs = Some(!stopped);
        }
        AcceptedKind::Merged { into, stopped } => {
            item.change = "merged";
            item.into = Some(into.to_owned());
            item.governs = Some(!stopped);
        }
        AcceptedKind::Deleted { into, holder } => {
            item.change = "deleted";
            item.into = into.map(str::to_owned);
            item.commit = holder.map(str::to_owned);
        }
        AcceptedKind::Accepted { .. } => item.change = "accepted",
        AcceptedKind::AcceptedByHand(_) => item.change = "accepted_by_hand",
    }
    item
}

/// The command that restores what `change` changed of the text the owner
/// accepted, and the answer it asks for: `trurlic accept` answered
/// `reject` where the change waits; a `git restore` of a deleted file from
/// the revision that holds it; for an acceptance, the file as the side
/// before held it, and for one by hand, as it was before the hand edit,
/// every write since undone. None where no revision holds the file, or
/// where there is no `restorer`, as for a graph directory no shell word
/// spells.
fn restore_of(
    change: &AcceptedChange<'_>,
    restorer: Option<Restorer<'_>>,
) -> (Option<String>, Option<&'static str>) {
    let name = change.name;
    match change.kind {
        AcceptedKind::Revised { .. }
        | AcceptedKind::Removed { .. }
        | AcceptedKind::Merged { .. } => {
            let accept = format!("trurlic accept {}", shell::word(name));
            (Some(accept), Some("reject"))
        }
        AcceptedKind::Deleted { holder, .. } => {
            let restored = restorer.zip(holder);
            (
                restored.map(|(restorer, holder)| restorer.restore(name, holder)),
                None,
            )
        }
        AcceptedKind::Accepted { holder } => (
            restorer.map(|restorer| restorer.side_before(name, holder)),
            None,
        ),
        AcceptedKind::AcceptedByHand(hand) => {
            (restorer.map(|restorer| restorer.by_hand(name, hand)), None)
        }
    }
}

impl AcceptedItem {
    /// The line that states it with the command that restores it, as the
    /// commit gate and `trurlic check` print it.
    pub(crate) fn line(&self) -> String {
        let decision = &self.decision;
        let restore = |what: &str| match (&self.restore, self.answer) {
            (Some(restore), Some(answer)) => format!("; `{restore}`, answered {answer}, {what}"),
            (Some(restore), None) => format!("; `{restore}` {what}"),
            (None, _) => String::new(),
        };
        match self.change {
            "accepted" => format!(
                "`{decision}` is accepted in this change, by `trurlic accept` or by hand, \
                 which a tracked graph cannot tell apart{}",
                restore("restores the side before")
            ),
            "accepted_by_hand" => format!(
                "`{decision}` is accepted by a hand edit, as the graph's history tells{}",
                restore("restores its file as it was before that edit, every write since undone")
            ),
            // A revision, a removal or a merge that waits, or a deletion.
            change => {
                let origin = self.origin.as_ref().map_or_else(String::new, |origin| {
                    format!(" under the origin {origin:?}")
                });
                let into = self
                    .into
                    .as_ref()
                    .map_or_else(String::new, |into| format!(" into `{into}`"));
                format!(
                    "`{decision}`, which the owner accepted, is {change}{into}{origin}{}",
                    restore("restores it")
                )
            }
        }
    }
}

impl Restorer<'_> {
    /// The `git restore` of the file of the decision `name` from `holder`,
    /// the revision that holds it, in the repository this names.
    fn restore(self, name: &str, holder: &str) -> String {
        let source = shell::word(&format!("--source={holder}"));
        match self {
            Self::Project { dir } => {
                let file = shell::word(&format!("{dir}/{DECISIONS_DIR}/{name}.toml"));
                format!("git restore {BOTH} {source} -- {file}")
            }
            Self::Graph { dir } => {
                let file = shell::word(&format!("{DECISIONS_DIR}/{name}.toml"));
                format!(
                    "git -C {} restore {BOTH} {source} -- {file}",
                    shell::word(dir)
                )
            }
        }
    }

    /// The deletion of the file of the decision `name`, out of the
    /// project's index too under `tracked`. A shared graph's index is never
    /// judged: the disk is.
    fn remove(self, name: &str) -> String {
        match self {
            Self::Project { dir } => {
                let file = shell::word(&format!("{dir}/{DECISIONS_DIR}/{name}.toml"));
                format!("git rm --cached --ignore-unmatch --quiet -- {file} && rm -f -- {file}")
            }
            Self::Graph { dir } => {
                let file = shell::word(&format!("{dir}/{DECISIONS_DIR}/{name}.toml"));
                format!("rm -f -- {file}")
            }
        }
    }

    /// The command that brings back the file of the decision `name` as
    /// `holder` held it, or where it held none, its deletion.
    fn side_before(self, name: &str, holder: Option<&str>) -> String {
        match holder {
            Some(holder) => self.restore(name, holder),
            None => self.remove(name),
        }
    }

    /// The command that undoes `hand`, the hand edit that wrote the
    /// accepted text of the decision `name`: the file it changed back as it
    /// was before, and where a rename since took the text to `name`, that
    /// file deleted.
    fn by_hand(self, name: &str, hand: &ByHand) -> String {
        let before = self.side_before(&hand.from, hand.holder.as_deref());
        match hand.from == name {
            true => before,
            false => format!("{before} && {}", self.remove(name)),
        }
    }
}

pub(super) fn edit(edit: Edit) -> &'static str {
    match edit {
        Edit::Added => "added",
        Edit::Deleted => "deleted",
        Edit::Modified => "modified",
    }
}

/// `touched` as a section lists it, with what it rejected where
/// `alternatives`.
pub(super) fn touched_item(touched: &Touched<'_>, alternatives: bool) -> TouchedItem {
    let decision = touched.reached.decision;
    let label = Label::of(decision, touched.reached.asks_first);
    let touches = touched.touches.iter().map(touch_item);
    TouchedItem {
        decision: touched.reached.name.to_owned(),
        status: label.status,
        revised: label.revised,
        asks_first: label.asks_first,
        removal: label.removal.is_some(),
        held_by: label.held_by,
        origin: label.origin.map(str::to_owned),
        touches: touches.collect(),
        // clone: the item outlives the state it reads.
        choice: decision.choice.clone(),
        accepted_choice: label
            .accepted_choice
            .filter(|&choice| choice != decision.choice)
            .map(str::to_owned),
        alternatives: match alternatives {
            // clone: the item outlives the state it reads.
            true => decision.alternatives.clone(),
            false => Vec::new(),
        },
        omitted: 0,
    }
}

/// `touch` as a touched decision lists it: its anchor and how.
fn touch_item(touch: &Touch<'_>) -> TouchItem {
    let whole = |path: &str| Some(format!("{}::{path}", touch.anchor.file()));
    let (how, cause, was, now, paths) = match &touch.how {
        How::Code(CodeEdit::Changed) => ("code_changed", None, None, None, None),
        How::Code(CodeEdit::Added) => ("code_added", None, None, None, None),
        How::Code(CodeEdit::Removed) => ("code_removed", None, None, None, None),
        How::Code(CodeEdit::Replaced { was, now }) => {
            ("code_replaced", None, whole(was), whole(now), None)
        }
        How::Unjudged(unjudged) => ("unjudged", Some(cause(unjudged)), None, None, None),
        How::File(Edit::Added) => ("file_added", None, None, None, None),
        How::File(Edit::Deleted) => ("file_deleted", None, None, None, None),
        How::File(Edit::Modified) => ("file_modified", None, None, None, None),
        How::Directory(paths) => ("under_directory", None, None, None, Some(*paths)),
    };
    TouchItem {
        anchor: touch.anchor.to_string(),
        proof: touch.proof,
        how,
        cause,
        was,
        now,
        paths,
    }
}

/// Why a symbol's code cannot be judged, in words.
pub(super) fn cause(unjudged: &Unjudged) -> String {
    match unjudged {
        Unjudged::Path(Unread::Link) => "its file is a symbolic link on a side".to_owned(),
        Unjudged::Path(Unread::Submodule) => "its path is a submodule on a side".to_owned(),
        Unjudged::Path(Unread::Unmerged) => "the index holds its file unmerged".to_owned(),
        Unjudged::Resolution(resolution) => resolution.to_string(),
        Unjudged::Undefined => "neither side defines what it names".to_owned(),
    }
}

pub(super) fn revision_item(revision: &review::Revision<'_>) -> RevisionItem {
    let mut item = RevisionItem {
        decision: revision.name.to_owned(),
        origin: revision.origin.map(str::to_owned),
        ..RevisionItem::default()
    };
    match &revision.kind {
        RevisionKind::Added { choice } => {
            item.kind = "added";
            item.choice = Some((*choice).to_owned());
        }
        RevisionKind::Removed {
            choice,
            accepted,
            gone,
        } => {
            item.kind = "removed";
            item.choice = Some((*choice).to_owned());
            item.accepted = Some(*accepted);
            item.removal = Some(gone_name(*gone));
        }
        RevisionKind::Merged {
            into,
            choice,
            accepted,
            gone,
        } => {
            item.kind = "merged";
            item.choice = Some((*choice).to_owned());
            item.accepted = Some(*accepted);
            item.merged_into = Some((*into).to_owned());
            item.removal = Some(gone_name(*gone));
        }
        RevisionKind::Unread => item.kind = "unread",
        RevisionKind::Revised { from, fields } => revised(&mut item, *from, fields),
    }
    item
}

/// `item`, a revision, renamed `from` and its `fields` changed as they say.
fn revised(item: &mut RevisionItem, from: Option<&str>, fields: &Fields<'_>) {
    let owned = |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect();
    item.kind = "revised";
    item.renamed_from = from.map(str::to_owned);
    if let Some([before, after]) = fields.choice {
        item.choice_before = Some(before.to_owned());
        item.choice = Some(after.to_owned());
    }
    // The choice is its pair, and each list its entries added and removed.
    let shown = ["choice", "alternatives", "anchors", "depends_on"];
    let changed = fields.names().into_iter();
    let changed = changed.filter(|name| !shown.contains(name));
    item.changed = changed.map(str::to_owned).collect();
    item.alternatives_added = owned(&fields.alternatives.added);
    item.alternatives_removed = owned(&fields.alternatives.removed);
    // clone: the item outlives the revision it reads.
    item.anchors_added = fields.anchors.added.clone();
    item.anchors_removed = fields.anchors.removed.clone();
    item.depends_on_added = owned(&fields.depends_on.added);
    item.depends_on_removed = owned(&fields.depends_on.removed);
}

/// Where a removed decision is, in a word.
const fn gone_name(gone: Gone) -> &'static str {
    match gone {
        Gone::Waits => "waits",
        Gone::Confirmed => "confirmed",
        Gone::Deleted => "deleted",
    }
}

pub(super) fn coverage_items(coverage: &review::Coverage) -> Vec<UncoveredItem> {
    let files = coverage.files.iter().map(|file| UncoveredItem {
        // clone: the item outlives the coverage it reads.
        path: file.path.clone(),
        added: file.added,
        outside_lines: file.outside_lines,
        definitions: file
            .definitions
            .iter()
            .map(|definition| DefinitionItem {
                // clone: the item outlives the coverage it reads.
                name: definition.name.clone(),
                kind: definition.kind.name(),
                first_line: definition.first_line,
                last_line: definition.last_line,
                written: definition.written,
            })
            .collect(),
        omitted: 0,
        unindexed: file.unindexed.map(|unindexed| match unindexed {
            Unindexed::NoResolver => "is of a kind no resolver reads".to_owned(),
            Unindexed::Refused(fault) => fault.to_string(),
        }),
    });
    files.collect()
}

/// The counts of `coverage`, with no file listed yet.
pub(super) fn coverage_counts(coverage: review::Coverage) -> CoverageReport {
    CoverageReport {
        definitions: coverage.definitions,
        uncovered: coverage.uncovered,
        test_definitions: coverage.test_definitions,
        outside: coverage.outside,
        not_code: coverage.not_code,
        unindexed: coverage.unindexed,
        path_dependency: coverage.path_dependency,
        passed_over: coverage.passed_over,
        files: crate::tools::part::Listed::all(Vec::new()).cut(None, ""),
    }
}

/// The items of `hunks`, each naming why the coverage leaves its file out,
/// where it does.
pub(super) fn hunk_items(hunks: &review::Hunks) -> Vec<HunkItem> {
    let run = |run: &review::Run| RunItem {
        start: run.start,
        count: run.count,
    };
    let left_out = hunks.left_out.map(left_out_cause);
    let items = hunks.hunks.iter().map(|hunk| HunkItem {
        start: hunk.run.start,
        count: hunk.run.count,
        uncovered: hunk.uncovered.iter().map(run).collect(),
        omitted: 0,
        left_out,
    });
    items.collect()
}

/// Why the coverage leaves a file out, as its count names it.
const fn left_out_cause(left_out: LeftOut) -> LeftOutCause {
    match left_out {
        LeftOut::NotCode => LeftOutCause::NotCode,
        LeftOut::Unindexed(_) => LeftOutCause::Unindexed,
        LeftOut::PathDependency => LeftOutCause::PathDependency,
        LeftOut::PassedOver => LeftOutCause::PassedOver,
    }
}

/// The owner's queue of what waits in `state` under `origin`, or of all of
/// it, counted as `status` counts it.
pub(super) fn queue(state: &ProjectState, origin: Option<&str>) -> QueueCounts {
    let (items, accepted) = ranked(state, origin);
    let counts = counted(&items, accepted);
    QueueCounts {
        waiting: items.len(),
        asks_first: counts.asks_first,
        revised: counts.revised,
        removals: counts.removals,
        more: QUEUE_MORE,
    }
}

/// The findings of `findings` on an anchor that reaches a path of
/// `changes`, as items.
pub(super) fn anchor_items(
    findings: &[Finding<'_, Checked>],
    changes: &BTreeMap<String, Change>,
) -> Vec<AnchorItem<Severity>> {
    let reaches = |anchor: &Anchor| changes.keys().any(|path| anchor.reach(path).is_some());
    let findings = findings.iter().filter(|finding| reaches(finding.anchor));
    let items = findings.map(|finding| AnchorItem::of(finding, finding.kind.severity()));
    items.collect()
}

/// The sections of the decisions, the code's left empty: `accepted` and
/// `interdiff`; the decisions `touches` holds, touched and nearby, and
/// those that depend on the touched, of `state`; and the queue under
/// `origin`.
pub(super) fn decision_items(
    state: &ProjectState,
    touches: &Touches<'_>,
    accepted: Vec<AcceptedItem>,
    interdiff: Vec<RevisionItem>,
    origin: Option<&str>,
) -> Items {
    let names: Vec<&str> = touches.touched.iter().map(|t| t.reached.name).collect();
    let dependents = review::dependents(state, &names);
    let dependents = dependents.iter().filter_map(|dependent| {
        let decision = state.decisions.get(dependent.name)?;
        Some(DependentItem {
            decision: dependent.name.to_owned(),
            hops: dependent.hops,
            on: dependent.on.to_owned(),
            // clone: the item outlives the state it reads.
            choice: decision.choice.clone(),
        })
    });
    let touched = touches.touched.iter().map(|t| touched_item(t, true));
    let nearby = touches.nearby.iter().map(|t| touched_item(t, false));
    Items {
        accepted_changes: accepted,
        files: Vec::new(),
        rules: Vec::new(),
        anchors: Vec::new(),
        touched: touched.collect(),
        interdiff,
        nearby: nearby.collect(),
        dependents: dependents.collect(),
        coverage: Vec::new(),
        hunks: None,
        queue: queue(state, origin),
    }
}

/// A changed path as `files` lists it: a path named in bytes that are not
/// UTF-8, which the change keys by its directory and a NUL, as that
/// directory and `unread`.
pub(super) fn file_item(path: &str, change: &Change) -> FileItem {
    let (path, unread) = match path.split_once('\0') {
        Some((directory, _)) => (directory.trim_end_matches('/'), true),
        None => (path, false),
    };
    FileItem {
        path: path.to_owned(),
        edit: edit(change.edit),
        graph: change.graph,
        unread,
    }
}
