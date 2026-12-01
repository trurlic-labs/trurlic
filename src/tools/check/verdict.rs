//! What `trurlic check` finds, gathered once: every issue of the graph and
//! of its placement, a `[quality]` pattern that does not compile, a shared
//! graph's history findings, the files not in canonical form, the anchor
//! findings with the other worktrees asked, and the other worktrees that
//! went unread. Each is kept as the item a result lists, in the shape
//! `status` gives the same finding; the line the text form prints is
//! composed from it by the finding's own composer.

use std::borrow::Cow;
use std::fmt;

use crate::Error;
use crate::lint::anchors::{Checked, Finding, FindingLine, KindName, Severity};
use crate::sources::{self, UnreadLine};
use crate::store::{Placement, PlacementFacts, ProjectState, Store};
use crate::tools::spec::output::{Count, Str, Tag};
use crate::tools::spec::{Output, Shown};
use crate::tools::status::{
    AnchorItem, CHECKED_KINDS, HistoryItem, IssueItem, declare_finding, history_item, issue_item,
};

/// What `check` finds of a graph: every item, errors, then warnings, then
/// notes, each severity in the order the items were found.
pub(crate) struct Verdict {
    /// The placement `project.toml` states.
    pub(super) placement: Placement,
    pub(super) items: Vec<Item>,
}

/// An item of the verdict, in the part it belongs to.
pub(super) enum Item {
    /// A validation issue of the graph: an error.
    Issue(IssueItem),
    /// A way git contradicts the placement: an error.
    Placement(IssueItem),
    /// The first `[quality]` pattern that does not compile, which refuses
    /// every write: an error.
    Pattern(PatternItem),
    /// What a shared graph's own history lacks: an error for a lock left
    /// on its index, which refuses every write, else a warning.
    History(HistoryItem),
    /// A file not in canonical form: a warning.
    NonCanonical(FileItem),
    Anchor(CheckedAnchor),
    /// Other worktrees not read for pending anchors: a warning.
    Unread(UnreadItem),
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

/// An anchor finding as `status` lists it, with what `check` adds: its
/// severity, and the repair of a stale anchor the tree and git's history
/// show.
pub(super) struct CheckedAnchor {
    pub(super) finding: AnchorItem,
    pub(super) severity: Severity,
    pub(super) repair: Option<String>,
}

/// Other worktrees not read for pending anchors.
pub(super) struct UnreadItem {
    /// `None` when git listed no worktree to read.
    pub(super) worktree: Option<String>,
    pub(super) cause: String,
}

/// The items of a verdict by severity, and of the errors the anchors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) errors: usize,
    warnings: usize,
    notes: usize,
    anchor_errors: usize,
}

impl Item {
    pub(super) const fn severity(&self) -> Severity {
        match self {
            Self::Issue(_) | Self::Placement(_) | Self::Pattern(_) => Severity::Error,
            Self::History(finding) if finding.refuses_writes => Severity::Error,
            Self::History(_) | Self::NonCanonical(_) | Self::Unread(_) => Severity::Warning,
            Self::Anchor(anchor) => anchor.severity,
        }
    }

    /// The line `check` prints of it, after its severity.
    pub(super) fn line(&self) -> Cow<'_, str> {
        match self {
            Self::Issue(issue) | Self::Placement(issue) => Cow::Borrowed(&issue.message),
            Self::Pattern(pattern) => Cow::Borrowed(&pattern.message),
            Self::History(finding) => Cow::Borrowed(&finding.message),
            Self::NonCanonical(FileItem { file }) => Cow::Owned(format!(
                "{file} is not in canonical form; run `trurlic fmt`"
            )),
            Self::Anchor(anchor) => {
                let finding = &anchor.finding;
                let line = FindingLine {
                    decision: &finding.decision,
                    anchor: &finding.anchor,
                    kind: finding.kind,
                    cause: &finding.cause,
                    repair: anchor.repair.as_ref().map(|to| to as &dyn fmt::Display),
                };
                Cow::Owned(line.to_string())
            }
            Self::Unread(unread) => {
                let worktree = unread.worktree.as_ref();
                let line = UnreadLine {
                    worktree: worktree.map(|path| path as &dyn fmt::Display),
                    cause: &unread.cause,
                };
                Cow::Owned(line.to_string())
            }
        }
    }

    /// Whether it refuses every write, whatever the write would hold: a
    /// pattern that does not compile, or a lock git left on the index.
    const fn refuses_writes(&self) -> bool {
        match self {
            Self::Pattern(_) => true,
            Self::History(finding) => finding.refuses_writes,
            Self::Issue(_)
            | Self::Placement(_)
            | Self::NonCanonical(_)
            | Self::Anchor(_)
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
            if let (Item::Anchor(_), Severity::Error) = (item, severity) {
                counts.anchor_errors += 1;
            }
        }
        counts
    }

    /// The text that has an agent apply every repair the anchor findings
    /// carry, through `apply`'s `repair_anchors`, the one template of it.
    /// `None` when no finding carries one, or while an item refuses every
    /// write, so `apply` could write none of them.
    pub(super) fn repair_prompt(&self) -> Option<String> {
        if self.items.iter().any(Item::refuses_writes) {
            return None;
        }
        let repairs = self.items.iter().filter_map(|item| match item {
            Item::Anchor(anchor) => anchor.repair.as_ref(),
            Item::Issue(_)
            | Item::Placement(_)
            | Item::Pattern(_)
            | Item::History(_)
            | Item::NonCanonical(_)
            | Item::Unread(_) => None,
        });
        let repairs = repairs.count();
        (repairs > 0).then(|| {
            format!(
                "Repair the stale anchors of the decision graph: call trurlic's `apply` tool \
                 with {{\"ops\": [{{\"op\": \"repair_anchors\"}}]}}, or run `trurlic apply -` \
                 with that batch on stdin. With no `repairs` given, the op replaces each stale \
                 anchor `trurlic check` shows a repair for ({repairs} now) in every decision \
                 ever accepted that holds it. Report the repairs its result lists and the stale \
                 anchors it left, then run `trurlic check` again."
            )
        })
    }
}

/// What `check` finds of `state`, the graph of `store`, its placement held
/// to `placement`, the facts git gave of the directory that holds it. A
/// shared graph's history that cannot be read fails it.
pub(crate) fn verdict(
    store: &Store,
    state: &ProjectState,
    placement: &PlacementFacts,
) -> Result<Verdict, Error> {
    let issues = state.validate().into_iter();
    let mut items: Vec<Item> = issues.map(|issue| Item::Issue(issue_item(issue))).collect();
    let placed = state.placement_issues(store.root(), placement).into_iter();
    items.extend(placed.map(|issue| Item::Placement(issue_item(issue))));
    if let Err(error) = store.bar(&state.project.quality) {
        let message = error.to_string();
        items.push(Item::Pattern(PatternItem { message }));
    }
    // Before the history findings: a file not in canonical form is the
    // first warning the text prints.
    items.extend(state.non_canonical.iter().map(|file| {
        let file = file.to_string();
        Item::NonCanonical(FileItem { file })
    }));
    let history = store.history_findings(state.project.placement)?;
    items.extend(
        history
            .iter()
            .map(|finding| Item::History(history_item(finding))),
    );
    let found = sources::checked_findings(store, &state.decisions);
    items.extend(found.findings.iter().map(anchor));
    items.extend(found.unread.iter().map(|unread| {
        let worktree = unread.worktree.as_ref();
        Item::Unread(UnreadItem {
            worktree: worktree.map(|path| path.display().to_string()),
            cause: unread.cause.to_string(),
        })
    }));
    items.sort_by_key(Item::severity);
    Ok(Verdict {
        placement: state.project.placement,
        items,
    })
}

/// `finding` with its severity and the repair a stale one carries.
fn anchor(finding: &Finding<'_, Checked>) -> Item {
    Item::Anchor(CheckedAnchor {
        finding: AnchorItem::of(finding),
        severity: finding.kind.severity(),
        repair: finding.kind.repair().map(ToString::to_string),
    })
}

const SEVERITY: Tag<Severity> = Tag {
    all: &Severity::ALL,
    name: Severity::as_str,
};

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

impl Output for CheckedAnchor {
    fn declare(fields: &mut Shown<'_, Self>) {
        let kinds = &KindName::CHECKED;
        declare_finding(fields, |item| &item.finding, kinds, CHECKED_KINDS);
        let severity = "`error` for `stale`, `malformed` and `ambiguous`, which fail `check`; \
                        `warning` for `unverified` and `weak`; `note` for `pending` and \
                        `planned`.";
        fields.required("severity", severity, &SEVERITY, |item| &item.severity);
        let repair = "Present on a stale anchor the tree and git's history show moved: the \
                      anchor `repair_anchors` replaces it by.";
        fields.optional("repair", repair, &Str, |item| item.repair.as_deref());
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
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::lint::anchors::Kind;
    use crate::store::{Anchor, HistoryFinding};

    /// The anchor findings `check` can make with no tree: an ambiguous and
    /// a weak one, of decision `d`.
    fn findings(anchor: &Anchor) -> [Finding<'_, Checked>; 2] {
        [Kind::Ambiguous(2), Kind::Weak(10)].map(|kind| Finding {
            decision: "d",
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
            let item = anchor(&finding);

            assert_eq!(item.line(), finding.to_string());
            assert_eq!(item.severity(), finding.kind.severity());
        }
    }

    /// A stale anchor with its repair, of decision `d`.
    fn stale() -> Item {
        Item::Anchor(CheckedAnchor {
            finding: AnchorItem {
                decision: "d".to_owned(),
                anchor: "src/a.rs::f".to_owned(),
                kind: KindName::Stale,
                cause: "its file defines nothing its symbol names".to_owned(),
            },
            severity: Severity::Error,
            repair: Some("src/b.rs::f".to_owned()),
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

    /// A pattern that does not compile is an error and no anchor; a weak
    /// anchor is an anchor and no error.
    #[test]
    fn the_anchor_errors_are_the_anchors_among_the_errors() {
        let pattern = Item::Pattern(PatternItem {
            message: "patterns[0] does not compile".to_owned(),
        });
        let at = Anchor::new("src/a.rs".to_owned(), Some("f".to_owned())).unwrap();
        let [_, weak] = findings(&at);
        let verdict = Verdict {
            placement: Placement::Tracked,
            items: vec![stale(), pattern, anchor(&weak)],
        };

        let counts = verdict.counts();

        assert_eq!((counts.errors, counts.anchor_errors), (2, 1));
    }

    /// The prompt is offered while `apply` could write a repair; a
    /// pattern that does not compile, or a lock git left on the history's
    /// index, refuses every write, and no prompt is offered beside it.
    #[test]
    fn the_repair_prompt_is_absent_while_an_item_refuses_every_write() {
        let pattern = Item::Pattern(PatternItem {
            message: "patterns[0] does not compile".to_owned(),
        });
        let lock = HistoryFinding::IndexLocked {
            lock: PathBuf::from("/g/.git/index.lock"),
        };
        let locked = Item::History(history_item(&lock));

        let offered = repairable(None).repair_prompt();
        let refused = [pattern, locked].map(|item| repairable(Some(item)).repair_prompt());

        assert!(offered.is_some_and(|prompt| prompt.contains("(1 now)")));
        assert_eq!(refused, [None, None]);
    }
}
