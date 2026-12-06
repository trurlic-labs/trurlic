//! What `trurlic check` finds, gathered once: every issue of the graph and
//! of its placement, a `[quality]` pattern that does not compile, a shared
//! graph's history findings and the accepted texts its history tells a
//! hand edit wrote, the files not in canonical form, the anchor
//! findings with the other worktrees asked, the findings of the rules the
//! decisions hold, and the other worktrees that went unread. Each is kept
//! as the item a result lists, with its severity: in the shape `status`
//! gives the same finding, a rule's findings one item each where `status`
//! groups them by decision. The line the text form prints is composed
//! from it by the finding's own composer.

use std::borrow::Cow;
use std::fmt;

use crate::Error;
use crate::lint::Severity;
use crate::lint::anchors::{Checked, Finding, FindingLine, KindName};
use crate::lint::rules::RuleFinding;
use crate::sources::{self, CheckedTree, UnreadLine, UnreadWorktree};
use crate::store::{Issue, Placement, PlacementFacts, ProjectState, Store};
use crate::tools::review::{AcceptedItem, accepted_by_hand};
use crate::tools::spec::output::{Count, Str, Tag};
use crate::tools::spec::{Output, Shown};
use crate::tools::status::{AnchorItem, HistoryItem, IssueItem, history_item, issue_item};

use super::rules::{RuleItem, rule_items};

/// What `check` finds of a graph: every item, errors, then warnings, then
/// notes, each severity in the order the items were found.
pub(crate) struct Verdict {
    /// The placement `project.toml` states.
    pub(super) placement: Placement,
    pub(super) items: Vec<Item>,
}

/// An item of the verdict, in the part it belongs to, with its severity.
pub(super) enum Item {
    /// A validation issue of the graph: an error.
    Issue(Judged<IssueItem>),
    /// A way git contradicts the placement: an error.
    Placement(Judged<IssueItem>),
    /// The first `[quality]` pattern that does not compile, which refuses
    /// every write: an error.
    Pattern(Judged<PatternItem>),
    /// What a shared graph's own history lacks: an error for a lock left
    /// on its index, which refuses every write, else a warning.
    History(Judged<HistoryItem>),
    /// An accepted text a shared graph's history tells a hand edit wrote,
    /// with the command that restores its file: an error.
    Accepted(Judged<AcceptedItem>),
    /// A file not in canonical form: a warning.
    NonCanonical(Judged<FileItem>),
    /// An anchor finding, its severity in it.
    Anchor(AnchorItem<Severity>),
    /// A finding of a rule a decision holds, its severity in it.
    Rule(RuleItem),
    /// Other worktrees not read for pending anchors: a warning.
    Unread(Judged<UnreadItem>),
}

/// An item whose own fields hold no severity, beside the severity its
/// part of [`Item`] gives it, which a result lists among its fields.
pub(super) struct Judged<T> {
    pub(super) severity: Severity,
    pub(super) item: T,
}

/// A `[quality]` pattern that does not compile: its message is all of it.
pub(super) struct PatternItem {
    pub(super) message: String,
}

/// A file of the graph not in canonical form, by its path under the
/// graph directory.
pub(super) struct FileItem {
    pub(super) file: String,
}

/// Other worktrees not read for pending anchors.
pub(super) struct UnreadItem {
    /// `None` when git listed no worktree to read.
    pub(super) worktree: Option<String>,
    pub(super) cause: String,
}

/// The items of a verdict by severity, and the errors by whether they are
/// anchors', a rule's broken names or unresolved entries, or the graph's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) errors: usize,
    warnings: usize,
    notes: usize,
    anchor_errors: usize,
    broken_errors: usize,
    unresolved_entry_errors: usize,
    graph_errors: usize,
}

impl Item {
    pub(super) const fn severity(&self) -> Severity {
        match self {
            Self::Issue(issue) | Self::Placement(issue) => issue.severity,
            Self::Pattern(pattern) => pattern.severity,
            Self::History(finding) => finding.severity,
            Self::Accepted(accepted) => accepted.severity,
            Self::NonCanonical(file) => file.severity,
            Self::Anchor(anchor) => anchor.finding.severity,
            Self::Rule(rule) => rule.finding.severity,
            Self::Unread(unread) => unread.severity,
        }
    }

    /// The line `check` prints of it, after its severity.
    pub(super) fn line(&self) -> Cow<'_, str> {
        match self {
            Self::Issue(issue) | Self::Placement(issue) => Cow::Borrowed(&issue.item.message),
            Self::Pattern(pattern) => Cow::Borrowed(&pattern.item.message),
            Self::History(finding) => Cow::Borrowed(&finding.item.message),
            Self::Accepted(accepted) => Cow::Owned(accepted.item.line()),
            Self::NonCanonical(file) => Cow::Owned(format!(
                "{} is not in canonical form; run `trurlic fmt`",
                file.item.file
            )),
            Self::Anchor(anchor) => {
                let finding = &anchor.finding;
                let line = FindingLine {
                    decision: &anchor.decision,
                    part: anchor.part,
                    anchor: &anchor.anchor,
                    kind: finding.kind,
                    cause: &finding.cause,
                    repair: finding.repair.as_ref().map(|to| to as &dyn fmt::Display),
                };
                Cow::Owned(line.to_string())
            }
            Self::Rule(rule) => Cow::Owned(rule.to_string()),
            Self::Unread(unread) => {
                let worktree = unread.item.worktree.as_ref();
                let line = UnreadLine {
                    worktree: worktree.map(|path| path as &dyn fmt::Display),
                    cause: &unread.item.cause,
                };
                Cow::Owned(line.to_string())
            }
        }
    }

    /// Whether it refuses every write, whatever the write would hold: a
    /// pattern that does not compile, or a lock git left on the index,
    /// the one history finding that is an error.
    pub(super) fn refuses_writes(&self) -> bool {
        match self {
            Self::Pattern(_) => true,
            Self::History(finding) => finding.severity == Severity::Error,
            Self::Issue(_)
            | Self::Placement(_)
            | Self::Accepted(_)
            | Self::NonCanonical(_)
            | Self::Anchor(_)
            | Self::Rule(_)
            | Self::Unread(_) => false,
        }
    }
}

impl Verdict {
    /// Each item's severity and line, in the order `check` prints them.
    pub(crate) fn lines(&self) -> impl Iterator<Item = (Severity, Cow<'_, str>)> {
        self.items.iter().map(|item| (item.severity(), item.line()))
    }

    /// The items by severity: the errors fail `check`, in either form.
    pub(crate) fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for item in &self.items {
            let severity = item.severity();
            let count = match severity {
                Severity::Error => &mut counts.errors,
                Severity::Warning => &mut counts.warnings,
                Severity::Note => &mut counts.notes,
            };
            *count += 1;
            if severity == Severity::Error {
                let errors = match item {
                    Item::Anchor(_) => Some(&mut counts.anchor_errors),
                    Item::Rule(rule) => match rule.finding.found {
                        RuleFinding::Broken(_) => Some(&mut counts.broken_errors),
                        RuleFinding::UnresolvedEntry(_) => {
                            Some(&mut counts.unresolved_entry_errors)
                        }
                        // Never an error: `lint`'s severity table makes an
                        // undecided rule a warning at most.
                        RuleFinding::Undecided(_) => None,
                    },
                    Item::Issue(_)
                    | Item::Placement(_)
                    | Item::Pattern(_)
                    | Item::History(_)
                    | Item::Accepted(_)
                    | Item::NonCanonical(_)
                    | Item::Unread(_) => Some(&mut counts.graph_errors),
                };
                if let Some(errors) = errors {
                    *errors += 1;
                }
            }
        }
        counts
    }

    /// The text that has an agent apply every repair the stale anchors
    /// carry, through `apply`'s `repair_anchors`, the one template of it.
    /// `None` when no stale anchor carries one, or while an item refuses
    /// every write, so `apply` could write none of them. A replaced
    /// anchor's repair is no stale one's: the op with no `repairs` writes
    /// none of them.
    pub(super) fn repair_prompt(&self) -> Option<String> {
        if self.items.iter().any(Item::refuses_writes) {
            return None;
        }
        let repairs = self.items.iter().filter_map(|item| match item {
            Item::Anchor(anchor) if anchor.finding.kind == KindName::Stale => {
                anchor.finding.repair.as_ref()
            }
            Item::Anchor(_) => None,
            Item::Issue(_)
            | Item::Placement(_)
            | Item::Pattern(_)
            | Item::History(_)
            | Item::Accepted(_)
            | Item::NonCanonical(_)
            | Item::Rule(_)
            | Item::Unread(_) => None,
        });
        let repairs = repairs.count();
        (repairs > 0).then(|| {
            let does = format!(
                "With no `repairs` given, the op replaces each stale anchor `trurlic check` \
                 shows a repair for ({repairs} now) in every decision ever accepted that holds it."
            );
            let batch = r#"{"ops": [{"op": "repair_anchors"}]}"#;
            repair_prompt("the decision graph", batch, &does)
        })
    }
}

/// The text that has an agent repair the stale anchors of `of` through
/// `batch`, a batch of one `repair_anchors` op that does what `does`
/// says: the one template of a repair prompt.
pub(super) fn repair_prompt(of: &str, batch: &str, does: &str) -> String {
    format!(
        "Repair the stale anchors of {of}: call trurlic's `apply` tool with {batch}, or run \
         `trurlic apply -` with that batch on stdin. {does} Report the repairs its result lists \
         and the stale anchors it left, then run `trurlic check` again."
    )
}

/// What `check` finds of `state`, the graph of `store`, its placement held
/// to `placement`, the facts git gave of the directory that holds it. A
/// shared graph's history that cannot be read fails it.
pub(crate) fn verdict(
    store: &Store,
    state: &ProjectState,
    placement: &PlacementFacts,
) -> Result<Verdict, Error> {
    let placed = state.placement_issues(store.root(), placement);
    let mut history = history_items(store, state)?;
    history.extend(accepted_items_by_hand(store, state)?);
    let found = sources::checked_tree(store, state);
    Ok(gathered(store, state, placed, history, found))
}

/// What `check` finds of a commit: of `state`, the graph it holds, and of
/// `found`, what its code tree holds, all [`verdict`] finds but the
/// placement and what a shared graph's history lacks, which are the
/// repository's and the graph's own, no commit's. A shared graph's
/// history that cannot be read fails it.
pub(crate) fn commit_verdict(
    store: &Store,
    state: &ProjectState,
    found: CheckedTree<'_>,
) -> Result<Verdict, Error> {
    let accepted = accepted_items_by_hand(store, state)?;
    Ok(gathered(store, state, Vec::new(), accepted, found))
}

/// The verdict of `state`, `placed` its placement issues, `history` its
/// history's items and `found` what its code tree holds, each severity in
/// the order the parts are listed here.
fn gathered(
    store: &Store,
    state: &ProjectState,
    placed: Vec<Issue>,
    history: Vec<Item>,
    found: CheckedTree<'_>,
) -> Verdict {
    let issues = state.validate().into_iter();
    let mut items: Vec<Item> = issues
        .map(|issue| Item::Issue(error(issue_item(issue))))
        .collect();
    items.extend(
        placed
            .into_iter()
            .map(|issue| Item::Placement(error(issue_item(issue)))),
    );
    // Before the history findings: a file not in canonical form is the
    // first warning the text prints.
    items.extend(state.non_canonical.iter().map(|file| {
        let file = file.to_string();
        Item::NonCanonical(warning(FileItem { file }))
    }));
    items.extend(pattern_item(store, state));
    items.extend(history);
    let anchors = found.anchors.findings.iter();
    items.extend(anchors.map(|finding| Item::Anchor(anchor_item(finding))));
    items.extend(found.rules.into_iter().flat_map(rule_items).map(Item::Rule));
    let unread = found.anchors.unread.iter();
    items.extend(unread.map(|unread| Item::Unread(warning(unread_item(unread)))));
    items.sort_by_key(Item::severity);
    Verdict {
        placement: state.project.placement,
        items,
    }
}

/// The items of `state` that say whether a write can be made: the first
/// `[quality]` pattern that does not compile, which refuses every write,
/// and a shared graph's history findings, a lock git left on its index,
/// `HEAD` or branch and a history commit that waits refusing every write.
/// A history that cannot be read fails it.
pub(super) fn write_items(store: &Store, state: &ProjectState) -> Result<Vec<Item>, Error> {
    let mut items: Vec<Item> = pattern_item(store, state).into_iter().collect();
    items.extend(history_items(store, state)?);
    Ok(items)
}

/// The first `[quality]` pattern of `state` that does not compile.
fn pattern_item(store: &Store, state: &ProjectState) -> Option<Item> {
    let refused = store.bar(&state.project.quality).err()?;
    let message = refused.to_string();
    Some(Item::Pattern(error(PatternItem { message })))
}

/// A shared graph's history findings, a lock git left on its index, `HEAD`
/// or branch and a history commit that waits errors. A history that cannot
/// be read fails it.
fn history_items(store: &Store, state: &ProjectState) -> Result<Vec<Item>, Error> {
    let history = store.history_findings(state.project.placement)?;
    let items = history.iter().map(|finding| {
        let item = history_item(finding);
        Item::History(match finding.is_error() {
            true => error(item),
            false => warning(item),
        })
    });
    Ok(items.collect())
}

/// Each accepted text of `state`, the graph of `store`, that its history
/// tells a hand edit wrote ([`accepted_by_hand`]), an error.
fn accepted_items_by_hand(store: &Store, state: &ProjectState) -> Result<Vec<Item>, Error> {
    let items = accepted_by_hand(store, state)?.into_iter();
    Ok(items.map(|item| Item::Accepted(error(item))).collect())
}

/// `item`, an error.
const fn error<T>(item: T) -> Judged<T> {
    Judged {
        severity: Severity::Error,
        item,
    }
}

/// `item`, a warning.
const fn warning<T>(item: T) -> Judged<T> {
    Judged {
        severity: Severity::Warning,
        item,
    }
}

/// `finding` as a result lists it, with its severity.
pub(super) fn anchor_item(finding: &Finding<'_, Checked>) -> AnchorItem<Severity> {
    AnchorItem::of(finding, finding.kind.severity())
}

/// `unread` as a result lists it.
pub(super) fn unread_item(unread: &UnreadWorktree) -> UnreadItem {
    UnreadItem {
        worktree: unread
            .worktree
            .as_ref()
            .map(|path| path.display().to_string()),
        cause: unread.cause.to_string(),
    }
}

/// The severities a part of [`Item`] gives: no part but the anchors and the
/// rules, whose items hold their own, has notes.
const JUDGED: Tag<Severity> = Tag {
    all: &[Severity::Error, Severity::Warning],
    name: Severity::as_str,
};

impl<T: Output> Output for Judged<T> {
    fn declare(fields: &mut Shown<'_, Self>) {
        let severity = "`error`, which fails `trurlic check`, or `warning`.";
        fields.required("severity", severity, &JUDGED, |judged| &judged.severity);
        fields.inline(|judged| &judged.item);
    }
}

impl Output for PatternItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let message = "The pattern, by its place in `[quality] patterns`, and why it does not \
                       compile.";
        fields.required("message", message, &Str, |item| &item.message);
    }
}

impl Output for FileItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let file = "Its path under the graph directory.";
        fields.required("file", file, &Str, |item| &item.file);
    }
}

impl Output for UnreadItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let worktree = "The worktree's path; absent when git listed none to read, so none \
                        was.";
        fields.optional("worktree", worktree, &Str, |item| item.worktree.as_deref());
        let cause = "Why it went unread.";
        fields.required("cause", cause, &Str, |item| &item.cause);
    }
}

impl Output for Counts {
    fn declare(fields: &mut Shown<'_, Self>) {
        let errors = "The items that fail `check`.";
        fields.required("errors", errors, &Count, |counts| &counts.errors);
        fields.required("warnings", "The warnings.", &Count, |counts| {
            &counts.warnings
        });
        let notes = "The notes, which need no action now.";
        fields.required("notes", notes, &Count, |counts| &counts.notes);
        let anchors = "Of `errors`, the anchors: stale, malformed or ambiguous.";
        fields.required("anchor_errors", anchors, &Count, |counts| {
            &counts.anchor_errors
        });
        let broken = "Of `errors`, the names that break the rule governing a decision ever \
                      accepted, one a rule's finding.";
        fields.required("broken_errors", broken, &Count, |counts| {
            &counts.broken_errors
        });
        let unresolved = "Of `errors`, the entries of the rule governing a decision ever \
                          accepted that hold no file the walk takes.";
        fields.required("unresolved_entry_errors", unresolved, &Count, |counts| {
            &counts.unresolved_entry_errors
        });
        let graph = "Of `errors`, the rest, the graph's own: a validation or placement issue, \
                     a `[quality]` pattern that does not compile, a lock on its history.";
        fields.required("graph_errors", graph, &Count, |counts| &counts.graph_errors);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::code::Ambiguity;
    use crate::lint::anchors::{AnchorFinding, Kind, KindName, Part};
    use crate::store::{Anchor, HistoryFinding};

    /// The anchor findings `check` can make with no tree: an ambiguous
    /// anchor and a weak test a proof names, of decision `d`.
    fn findings(anchor: &Anchor) -> [Finding<'_, Checked>; 2] {
        let kinds = [
            (Part::Anchor, Kind::Ambiguous(Ambiguity::of(&["f", "m::f"]))),
            (Part::Proof, Kind::Weak(10)),
        ];
        kinds.map(|(part, kind)| Finding {
            decision: "d",
            part,
            anchor,
            kind,
        })
    }

    /// An anchor item renders, through the composer a finding prints
    /// with, to the line the finding prints, and keeps its severity.
    #[test]
    fn an_anchor_item_renders_to_the_line_the_finding_prints() {
        let at = Anchor::new("src/a.rs".to_owned(), Some("f".to_owned())).unwrap();
        for finding in findings(&at) {
            let item = Item::Anchor(anchor_item(&finding));

            assert_eq!(item.line(), finding.to_string());
            assert_eq!(item.severity(), finding.kind.severity());
        }
    }

    /// A stale anchor with its repair, of decision `d`.
    fn stale() -> Item {
        Item::Anchor(AnchorItem {
            decision: "d".to_owned(),
            part: Part::Anchor,
            anchor: "src/a.rs::f".to_owned(),
            finding: AnchorFinding {
                kind: KindName::Stale,
                cause: "its file defines nothing its symbol names".to_owned(),
                severity: Severity::Error,
                repair: Some("src/b.rs::f".to_owned()),
            },
        })
    }

    /// A stale anchor prints its repair after its cause, which holds no
    /// repair of its own.
    #[test]
    fn a_stale_anchor_prints_its_repair_after_its_cause() {
        let line = stale().line().into_owned();

        assert_eq!(
            line,
            "anchor `src/a.rs::f` of `d` is stale: its file defines nothing its symbol names; \
             repair: `src/b.rs::f`"
        );
    }

    /// A verdict of one stale anchor with its repair, and `beside`.
    fn repairable(beside: Option<Item>) -> Verdict {
        Verdict {
            placement: Placement::Tracked,
            items: [Some(stale()), beside].into_iter().flatten().collect(),
        }
    }

    /// A pattern that does not compile is an error of the graph; a weak
    /// anchor is an anchor and no error, a file not in canonical form no
    /// error of the graph.
    #[test]
    fn the_errors_are_the_anchors_and_the_graph_s() {
        let pattern = Item::Pattern(error(PatternItem {
            message: "patterns[0] does not compile".to_owned(),
        }));
        let file = Item::NonCanonical(warning(FileItem {
            file: "decisions/d.toml".to_owned(),
        }));
        let at = Anchor::new("src/a.rs".to_owned(), Some("f".to_owned())).unwrap();
        let [_, weak] = findings(&at);
        let verdict = Verdict {
            placement: Placement::Tracked,
            items: vec![stale(), pattern, Item::Anchor(anchor_item(&weak)), file],
        };

        let counts = verdict.counts();

        assert_eq!(
            (counts.errors, counts.anchor_errors, counts.graph_errors),
            (2, 1, 1)
        );
    }

    /// The prompt is offered while `apply` could write a repair; a
    /// pattern that does not compile, or a lock git left on the history's
    /// `HEAD`, refuses every write, and no prompt is offered beside it.
    #[test]
    fn the_repair_prompt_is_absent_while_an_item_refuses_every_write() {
        let pattern = Item::Pattern(error(PatternItem {
            message: "patterns[0] does not compile".to_owned(),
        }));
        let lock = HistoryFinding::Locked {
            lock: PathBuf::from("/g/.git/HEAD.lock"),
        };
        let locked = Item::History(error(history_item(&lock)));

        let offered = repairable(None).repair_prompt();
        let refused = [pattern, locked].map(|item| repairable(Some(item)).repair_prompt());

        assert!(offered.is_some_and(|prompt| prompt.contains("(1 now)")));
        assert_eq!(refused, [None, None]);
    }
}
