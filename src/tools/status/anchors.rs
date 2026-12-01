//! The `anchors` section of `status`: the anchor findings of the decisions
//! under the call's origin, judged in the calling tree alone, as items,
//! and their counts by kind.
//!
//! `status` runs no git in the project, so it cannot tell an anchor
//! another worktree holds (pending) from one none does (stale): it names
//! either one unresolved, "does not resolve in this tree", and leaves the
//! verdict, and the planned anchors of decisions never accepted, to
//! `trurlic check`, which runs git. A malformed, ambiguous, unverified
//! or weak anchor needs no git, and is reported as `check` reports it.

use crate::lint::anchors::{Finding, Kind, KindName, Unasked, Verdict, WEAK_FILES};
use crate::sources::{self, TreeFinding};
use crate::store::{ProjectState, Store};
use crate::tools::spec::output::{Bool, Count, Str, Tag};
use crate::tools::spec::{Output, Shown};

/// One finding: its decision, its anchor as `file::symbol`, its kind, and
/// what makes it one.
pub(crate) struct AnchorItem {
    pub(crate) decision: String,
    pub(crate) anchor: String,
    pub(crate) kind: KindName,
    pub(crate) cause: String,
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
) -> (Vec<AnchorItem>, AnchorCounts) {
    let decisions = state.decisions.iter().filter(|(_, decision)| {
        origin.is_none_or(|origin| decision.origin.as_deref() == Some(origin))
    });
    let found = sources::tree_findings(store, decisions);
    let counts = AnchorCounts::of(&found);
    let items = found.iter().map(AnchorItem::of).collect();
    (items, counts)
}

impl AnchorItem {
    /// `finding` as a result lists it, whatever judged it: `status`, or
    /// `check`, which adds what git told it.
    pub(in crate::tools) fn of<V: Verdict>(finding: &Finding<'_, V>) -> Self {
        Self {
            decision: finding.decision.to_owned(),
            anchor: finding.anchor.to_string(),
            kind: finding.kind.name(),
            cause: finding.kind.to_string(),
        }
    }
}

// The schema states the bound in words.
const _: () = assert!(WEAK_FILES == 10, "the `kind` descriptions name 10 files");

/// The kinds of a finding `status` lists, git not asked.
const UNASKED_KINDS: &str = "`unresolved`: no file at its path or no definition its symbol \
     names in this tree, on a decision ever accepted; stale, or pending on another worktree's \
     branch, which only `trurlic check` tells apart; `malformed`: a symbol out of the grammar \
     or on a directory, which fails `trurlic check`; `ambiguous`: its symbol names definitions \
     of several paths, which fails it too; `unverified`: its file is of a kind no resolver \
     reads or cannot be indexed; `weak`: its symbol is one name, not the whole path of what \
     it names, that 10 or more files of its kind define.";

/// The kinds of a finding of one decision's anchors or one file's, git
/// not asked.
const IN_TREE_KINDS: &str = "`unresolved`: nothing at its path or no definition its symbol \
     names in this tree, on a decision ever accepted; stale, or pending on another worktree's \
     branch, which only `trurlic check` tells apart; `planned`: the same on a decision never \
     accepted; `malformed`: a symbol out of the grammar or on a directory; `ambiguous`: its \
     symbol names definitions of several paths; `unverified`: its file is of a kind no \
     resolver reads or cannot be indexed.";

impl Output for TreeFinding {
    fn declare(fields: &mut Shown<'_, Self>) {
        let kind = Tag {
            all: &KindName::IN_TREE,
            name: KindName::as_str,
        };
        fields.required("kind", IN_TREE_KINDS, &kind, |finding| &finding.kind);
        let cause = "What makes it one, as a sentence.";
        fields.required("cause", cause, &Str, |finding| &finding.cause);
        let not_resolving = "Whether the anchor counts as not resolving in this tree: \
                          `unresolved`, `malformed` or `ambiguous`, the kinds `check` can fail on; \
                          `unverified` and `planned` are no fault of the anchor.";
        fields.required("not_resolving", not_resolving, &Bool, |finding| {
            &finding.not_resolving
        });
    }
}

/// The kinds of a finding `check` lists, git asked.
pub(in crate::tools) const CHECKED_KINDS: &str = "`stale`: it names nothing in this tree and \
     no other worktree holds it, on a decision ever accepted; `malformed`: a symbol out of the \
     grammar or on a directory; `ambiguous`: its symbol names definitions of several paths; \
     `unverified`: its file is of a kind no resolver reads or cannot be indexed; `weak`: its \
     symbol is one name, not the whole path of what it names, that 10 or more files of its \
     kind define; `pending`: another worktree holds what it names; `planned`: it names \
     nothing here, on a decision never accepted.";

/// The fields of the anchor finding `finding` gives of a result `T`: its
/// `kind` one of `kinds`, which `about` describes.
pub(in crate::tools) fn declare_finding<T>(
    fields: &mut Shown<'_, T>,
    finding: fn(&T) -> &AnchorItem,
    kinds: &'static [KindName],
    about: &'static str,
) {
    fields.required("decision", "The decision.", &Str, move |item| {
        finding(item).decision.as_str()
    });
    let anchor = "The anchor, `file` or `file::symbol`.";
    fields.required("anchor", anchor, &Str, move |item| {
        finding(item).anchor.as_str()
    });
    let kind = Tag {
        all: kinds,
        name: KindName::as_str,
    };
    fields.required("kind", about, &kind, move |item| &finding(item).kind);
    let cause = "What makes it one: the cause, or the count.";
    fields.required("cause", cause, &Str, move |item| {
        finding(item).cause.as_str()
    });
}

impl Output for AnchorItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        declare_finding(fields, |item| item, &KindName::UNASKED, UNASKED_KINDS);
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
