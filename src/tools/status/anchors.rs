//! The `anchors` section of `status`: the anchor findings of the decisions
//! under the call's origin, judged in the calling tree alone, as items,
//! and their counts by kind.
//!
//! `status` runs no git in the project, so it cannot tell an anchor
//! another worktree holds (pending) from one none does (stale): it names
//! either one unresolved, "does not resolve in this tree", and leaves the
//! verdict, and the planned anchors of decisions never accepted, to
//! `trurlic check`, which runs git. A malformed, ambiguous, unverified
//! or weak anchor needs no git, and is the finding `check` gives, but for
//! the severity `check` alone judges.
//!
//! An anchor finding has one shape in every result that gives one, this
//! section's, `check`'s, a decision's anchors and a frame's: an
//! [`AnchorFinding`], declared here, under the key `finding`, a list's
//! item ([`AnchorItem`]) holding it beside its decision and anchor.

use crate::lint::Severity;
use crate::lint::anchors::{AnchorFinding, Finding, Kind, KindName, Unasked, Verdict, WEAK_FILES};
use crate::sources;
use crate::store::{ProjectState, Store};
use crate::tools::spec::output::{Bool, Count, Nested, Str, Tag};
use crate::tools::spec::{Output, Shown};

/// One finding: its decision, its anchor as `file::symbol`, and the
/// finding, its severity `S` ([`AnchorFinding`]).
pub(crate) struct AnchorItem<S> {
    pub(crate) decision: String,
    pub(crate) anchor: String,
    pub(crate) finding: AnchorFinding<S>,
}

/// The findings by kind, every one counted, those a cut leaves out
/// included.
#[derive(Default)]
pub(crate) struct AnchorCounts {
    pub(crate) unresolved: usize,
    pub(crate) malformed: usize,
    pub(crate) ambiguous: usize,
    pub(crate) unverified: usize,
    pub(crate) weak: usize,
}

impl AnchorCounts {
    fn of(findings: &[Finding<'_, Unasked>]) -> Self {
        let mut counts = Self::default();
        for finding in findings {
            let count = match finding.kind {
                Kind::Missing(..) => &mut counts.unresolved,
                Kind::Malformed(_) => &mut counts.malformed,
                Kind::Ambiguous(_) => &mut counts.ambiguous,
                Kind::Unverified(_) => &mut counts.unverified,
                Kind::Weak(_) => &mut counts.weak,
            };
            *count += 1;
        }
        counts
    }
}

/// The anchor findings of the decisions whose origin is `origin`, or of
/// every decision, in the order `lint` gives them, with their counts.
pub(super) fn anchor_section(
    store: &Store,
    state: &ProjectState,
    origin: Option<&str>,
) -> (Vec<AnchorItem<Unasked>>, AnchorCounts) {
    let decisions = state.decisions.iter().filter(|(_, decision)| {
        origin.is_none_or(|origin| decision.origin.as_deref() == Some(origin))
    });
    let found = sources::tree_findings(store, decisions);
    let counts = AnchorCounts::of(&found);
    let items = found
        .iter()
        .map(|finding| AnchorItem::of(finding, Unasked))
        .collect();
    (items, counts)
}

impl<S> AnchorItem<S> {
    /// `finding` as a result lists it, its severity `severity`.
    pub(in crate::tools) fn of<V: Verdict>(finding: &Finding<'_, V>, severity: S) -> Self {
        Self {
            decision: finding.decision.to_owned(),
            anchor: finding.anchor.to_string(),
            finding: AnchorFinding::of(&finding.kind, severity),
        }
    }
}

/// How `check` reports a finding, where a result has it.
pub(in crate::tools) trait Judgement {
    /// `None` where git was not asked, so no severity was judged.
    fn severity(&self) -> Option<&Severity>;
}

impl Judgement for Severity {
    fn severity(&self) -> Option<&Severity> {
        Some(self)
    }
}

impl Judgement for Unasked {
    fn severity(&self) -> Option<&Severity> {
        None
    }
}

// The schema states the bound in words.
const _: () = assert!(WEAK_FILES == 10, "the `kind` description names 10 files");

/// The kinds of an anchor finding.
const KINDS: &str = "`stale`: it names nothing in this tree and no other worktree holds it, on \
     a decision ever accepted; `unresolved`: the same where git was not asked, so stale or \
     pending, which only `trurlic check` tells apart; `malformed`: a symbol out of the grammar \
     or on a directory; `ambiguous`: its symbol names definitions of several paths; \
     `unverified`: its file is of a kind no resolver reads or cannot be indexed; `weak`: its \
     symbol is one name, not the whole path of what it names, that 10 or more files of its \
     kind define; `pending`: it names nothing here and another worktree holds what it names; \
     `planned`: it names nothing here, on a decision never accepted. `stale` and `pending` \
     only where git was asked, `unresolved` only where it was not.";

pub(in crate::tools) const SEVERITY: Tag<Severity> = Tag {
    all: &Severity::ALL,
    name: Severity::as_str,
};

impl<S: Judgement> Output for AnchorFinding<S> {
    fn declare(fields: &mut Shown<'_, Self>) {
        let kind = Tag {
            all: &KindName::ALL,
            name: KindName::as_str,
        };
        fields.required("kind", KINDS, &kind, |finding| &finding.kind);
        let cause = "What makes it one, as a sentence after the anchor: the cause, or the count.";
        fields.required("cause", cause, &Str, |finding| &finding.cause);
        let not_resolving = "Whether the anchor counts as not resolving in this tree, as a \
                             `map` list counts it: a kind `trurlic check` fails on, `stale`, \
                             `malformed` or `ambiguous`, or `unresolved`, which it finds stale \
                             or pending. A `pending` one resolves in another worktree; an \
                             `unverified`, `weak` or `planned` one is no fault of the anchor.";
        fields.required("not_resolving", not_resolving, &Bool, |finding| {
            if finding.kind.is_not_resolving() {
                &true
            } else {
                &false
            }
        });
        let severity = "Where git was asked, `trurlic check`: `error` for `stale`, `malformed` \
                        and `ambiguous`, which fail it; `warning` for `unverified` and `weak`; \
                        `note` for `pending` and `planned`.";
        fields.optional("severity", severity, &SEVERITY, |finding| {
            finding.severity.severity()
        });
        let repair = "Present on a stale anchor the tree and git's history show moved: the \
                      anchor `repair_anchors` replaces it by.";
        fields.optional("repair", repair, &Str, |finding| finding.repair.as_deref());
    }
}

impl<S: Judgement> Output for AnchorItem<S> {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The decision.", &Str, |item| &item.decision);
        let anchor = "The anchor, `file` or `file::symbol`.";
        fields.required("anchor", anchor, &Str, |item| &item.anchor);
        let kind = Nested::<AnchorFinding<S>>::new();
        fields.required("finding", "The finding.", &kind, |item| &item.finding);
    }
}

impl Output for AnchorCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        let unresolved = "Anchors that do not resolve in this tree.";
        fields.required("unresolved", unresolved, &Count, |c| &c.unresolved);
        fields.required("malformed", "Malformed anchors.", &Count, |c| &c.malformed);
        fields.required("ambiguous", "Ambiguous anchors.", &Count, |c| &c.ambiguous);
        fields.required("unverified", "Unverified anchors.", &Count, |c| {
            &c.unverified
        });
        fields.required("weak", "Weak anchors.", &Count, |c| &c.weak);
    }
}
