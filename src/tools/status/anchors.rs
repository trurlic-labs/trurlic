//! The `anchors` section of `status`: the anchor findings of the decisions
//! under the call's origin, judged in the calling tree alone, as items,
//! and their counts by kind.
//!
//! `status` reads no other worktree and no history, so it cannot tell an
//! anchor another worktree holds (pending) from one none does (stale), nor
//! one whose code was deleted from one never written: it names each one
//! unresolved, "does not resolve in this tree", whatever its decision's
//! status, and leaves the verdict to `trurlic check`, which reads them; so
//! is a replaced anchor, which only git's history shows. A malformed,
//! ambiguous, unverified or weak anchor
//! needs no git, and is the finding `check` gives, but for the severity
//! `check` alone judges.
//!
//! An anchor finding has one shape in every result that gives one, this
//! section's, `check`'s, a decision's anchors and a frame's: an
//! [`AnchorFinding`], declared here, under the key `finding`, a list's
//! item ([`AnchorItem`]) holding it beside its decision, its part (one of
//! the decision's anchors, or the test its proof names) and its anchor.

use crate::lint::Severity;
use crate::lint::anchors::{
    AnchorFinding, Finding, Kind, KindName, Part, Unasked, Verdict, WEAK_FILES,
};
use crate::sources;
use crate::store::{ProjectState, Store};
use crate::tools::spec::output::{Bool, Count, Nested, Str, Tag};
use crate::tools::spec::{Output, Shown};

/// One finding: its decision, the part of it that names the anchor, its
/// anchor as `file::symbol`, and the finding, its severity `S`
/// ([`AnchorFinding`]).
pub(crate) struct AnchorItem<S> {
    pub(crate) decision: String,
    pub(crate) part: Part,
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
    pub(crate) not_test: usize,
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
                Kind::NotTest(_) => &mut counts.not_test,
                Kind::Weak(_) => &mut counts.weak,
                // Only git's history shows one, which `status` never asks.
                Kind::Replaced(_) => continue,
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
    /// Whether it is the test a proof names, not one of the anchors.
    pub(crate) fn is_proof(&self) -> bool {
        self.part == Part::Proof
    }

    /// `finding` as a result lists it, its severity `severity`.
    pub(in crate::tools) fn of<V: Verdict>(finding: &Finding<'_, V>, severity: S) -> Self {
        Self {
            decision: finding.decision.to_owned(),
            part: finding.part,
            anchor: finding.anchor.to_string(),
            finding: AnchorFinding::of(&finding.kind, severity),
        }
    }
}

/// How `check` reports a finding, where a result has it.
pub(in crate::tools) trait Judgement {
    /// `None` where no other worktree or history was read, so no severity
    /// was judged.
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
     a decision ever accepted; `unresolved`: it names nothing in this tree, where no other \
     worktree or history was read or on a decision never accepted; `trurlic check` tells a stale \
     from a pending one of a decision ever accepted, and, of one of a decision never accepted \
     with nothing at its path, names the commit git's history shows removed the file there; \
     `malformed`: a symbol out of the grammar \
     or on a directory; `not_test`: named by a proof, it names a definition outside test code, \
     or only ones in it that are no test, a helper of a test module among them; `ambiguous`: its symbol names definitions of \
     several paths; `replaced`: it resolves through a path its symbol only ends, where git's \
     history shows a change of its file that removed the definitions of its whole path; \
     `unverified`: its file is of a kind no resolver reads or cannot be indexed, \
     or, named by a proof, its language has forms of a test the index does not read or an \
     attribute the index does not expand is on it; `weak`: its \
     symbol is one name, not the whole path of what it names, that 10 or more files of its \
     kind define; `pending`: it names nothing here and another worktree holds what it names. \
     `stale`, `pending` and `replaced` only where other worktrees and history were read.";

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
                             `map` list counts it: `stale` or `unresolved`, or another kind \
                             `trurlic check` fails on, `malformed`, `not_test` or `ambiguous`. A \
                             `pending` one resolves in another worktree, a `replaced` one here; \
                             an `unverified` or `weak` one is no fault of the anchor.";
        fields.required("not_resolving", not_resolving, &Bool, |finding| {
            if finding.kind.is_not_resolving() {
                &true
            } else {
                &false
            }
        });
        let severity = "Where `trurlic check` judged it: `error` for `stale`, \
                        `malformed`, `not_test` and `ambiguous`, which fail it; `warning` for \
                        `replaced`, `unverified` and `weak`; `note` for `pending` and \
                        `unresolved`.";
        fields.optional("severity", severity, &SEVERITY, |finding| {
            finding.severity.severity()
        });
        let repair = "Present on a stale anchor the tree and git's history show moved: the \
                      anchor `repair_anchors` replaces it by; and on a replaced anchor: the path \
                      it names now, whole, which `repair_anchors` writes only where listed.";
        fields.optional("repair", repair, &Str, |finding| finding.repair.as_deref());
    }
}

impl<S: Judgement> Output for AnchorItem<S> {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The decision.", &Str, |item| &item.decision);
        let part = "Which part of the decision names it: `anchor`, one of its anchors, or \
                    `proof`, the test its proof names, judged as an anchor is, the one a \
                    revision proposes as a decision never accepted's.";
        let parts = Tag {
            all: &Part::ALL,
            name: Part::as_str,
        };
        fields.required("part", part, &parts, |item| &item.part);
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
        let not_test = "Tests named by a proof that name no test.";
        fields.required("not_test", not_test, &Count, |c| &c.not_test);
        fields.required("weak", "Weak anchors.", &Count, |c| &c.weak);
    }
}
