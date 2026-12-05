//! The judgement: each anchor of the decisions, and each test their
//! proofs name, made a [`Finding`] from what it resolves to, with git asked
//! or not, sorted by kind, decision, part and anchor. A test a proof names
//! is judged as an anchor is, and then by what the index says of it: a
//! test, no test, or what the index cannot tell.

use std::collections::BTreeSet;

use crate::code::{CodeFacts, Resolution, Role, Target, TestMark};
use crate::store::{Anchor, Status};

use super::finding::{
    Checked, Class, Finding, InTree, Kind, KindName, NotTest, Part, Replaced, Unasked, Unread,
    Verdict,
};
use super::trees::{Asked, Decisions, Here, Named, named};

/// The files of its kind that define a name, at least, for an anchor whose
/// symbol is that name alone, resolved through a suffix, to be weak.
pub(crate) const WEAK_FILES: usize = 10;

/// The findings of `decisions`' anchors with git asked, judged from what
/// they resolve to `here`, in the other worktrees `asked` read and by the
/// losses git's history shows.
pub(crate) fn findings<'s>(
    decisions: &Decisions<'s>,
    here: &Here<'s, '_>,
    asked: &Asked<'s>,
) -> Vec<Finding<'s, Checked>> {
    judged(decisions, here, &asked.replaced, |named| {
        if !named.accepted {
            return Some(Checked::Planned);
        }
        Some(match asked.holder(named.anchor) {
            // clone: a finding outlives the facts it is judged from.
            Some(worktree) => Checked::Pending(worktree.clone()),
            None => {
                // clone: each finding owns its repair, which decisions share.
                let repair = asked.repairs.get(named.anchor).cloned();
                // clone: each finding unrepaired owns why, which all share.
                let unrepaired = repair.is_none().then(|| asked.unrepaired.clone());
                Checked::Stale {
                    repair,
                    unrepaired: unrepaired.flatten(),
                }
            }
        })
    })
}

/// The findings of `decisions`' anchors in the calling tree alone, git
/// not asked: a missing anchor of a decision ever accepted is unresolved,
/// and one of a decision never accepted no finding.
pub(crate) fn unasked<'s>(
    decisions: &Decisions<'s>,
    here: &Here<'s, '_>,
) -> Vec<Finding<'s, Unasked>> {
    judged(decisions, here, &BTreeSet::new(), |named| {
        named.accepted.then_some(Unasked)
    })
}

/// The decisions of `decisions` with an anchor or a test of their own
/// text missing in the calling tree, each judged as a text never accepted
/// is, whatever its status: what an accept of a proposed text refuses, a
/// revision's included, whose missing anchor `check` calls stale. The
/// test of an accepted proof that a revision replaces or drops is not
/// judged, since the accept leaves it. Git is not asked: code that another
/// tree holds is not written here.
pub(crate) fn planned<'s>(decisions: &Decisions<'s>, here: &Here<'s, '_>) -> BTreeSet<&'s str> {
    let found = judged(decisions, here, &BTreeSet::new(), |named| {
        named.own.then_some(InTree::Planned)
    });
    let planned = found
        .into_iter()
        .filter(|finding| finding.kind.name() == KindName::Planned);
    planned.map(|finding| finding.decision).collect()
}

/// What an anchor of a decision of `status` that resolves to
/// `resolution` is in the calling tree alone, as one file's anchors are
/// read with git not asked: what it names, or its finding as [`unasked`]
/// judges it, a missing anchor of a decision never accepted planned.
pub(crate) fn in_tree<'r>(
    resolution: &'r Resolution,
    status: &Status,
) -> Result<&'r Target, Kind<InTree>> {
    named_in_tree(resolution, Part::Anchor, status.ever_accepted())
}

/// What an anchor `part` names, judged as a decision ever accepted judges
/// its anchors when `accepted`, that resolves to `resolution`, is in the
/// calling tree alone, as [`in_tree`] reads an anchor, a test a proof
/// names then held to being one.
pub(crate) fn named_in_tree(
    resolution: &Resolution,
    part: Part,
    accepted: bool,
) -> Result<&Target, Kind<InTree>> {
    match Class::of(resolution) {
        Class::Resolved(target) => match tested(part, target) {
            Some(kind) => Err(kind),
            None => Ok(target),
        },
        Class::Missing(cause) => {
            let verdict = match accepted {
                true => InTree::Unasked(Unasked),
                false => InTree::Planned,
            };
            Err(Kind::Missing(cause, verdict))
        }
        Class::Settled(settled) => Err(settled.kind()),
    }
}

/// What a resolved `part` that names `target` is beyond what it names:
/// nothing for an anchor or a test; for a proof that names no test, or
/// one the index cannot tell, the finding. A test lies in test code, so a
/// path with a definition outside it is no test whatever its marks, and a
/// `cfg` twin outside the tests is never hidden by a test twin. In test
/// code the greatest mark of its definitions judges it, so a namesake
/// that is no callable, a module or a constant, leaves a test a test.
fn tested<V>(part: Part, target: &Target) -> Option<Kind<V>> {
    let set = match (part, target) {
        (Part::Anchor, _) => return None,
        (Part::Proof, Target::Symbol(set)) => set,
        // A test is named by its symbol: the read refuses a proof with
        // none, and a symbol on a directory is malformed.
        (Part::Proof, Target::File | Target::Directory) => return None,
    };
    let members = set.members();
    let outside = members.iter().find(|member| member.role == Role::Code);
    let judging = outside.or_else(|| members.iter().max_by_key(|member| member.test))?;
    let not_test = NotTest {
        kind: judging.kind,
        role: judging.role,
    };
    match (judging.role, judging.test) {
        (Role::Code, _) | (Role::Test, TestMark::NotTest) => Some(Kind::NotTest(not_test)),
        (Role::Test, TestMark::Test) => None,
        (Role::Test, mark @ (TestMark::UnreadForm | TestMark::UnreadAttribute)) => {
            Some(Kind::Unverified(Unread::Test(mark)))
        }
    }
}

/// The kind of an anchor that resolves to `resolution`, a missing one
/// judged by `missing`; `None` for one that resolves, or a missing one
/// `missing` makes no finding.
fn unresolved<V: Verdict>(
    resolution: &Resolution,
    missing: impl FnOnce() -> Option<V>,
) -> Option<Kind<V>> {
    match Class::of(resolution) {
        Class::Resolved(_) => None,
        Class::Missing(cause) => Some(Kind::Missing(cause, missing()?)),
        Class::Settled(settled) => Some(settled.kind()),
    }
}

/// What `anchor`, which resolves to `target` in `facts` through a path
/// its symbol only ends, names now, and its repair: that path whole, where
/// it names the same definitions.
fn replaced(anchor: &Anchor, target: &Target, facts: &CodeFacts) -> Option<Replaced> {
    let Target::Symbol(set) = target else {
        return None;
    };
    let now = set.path().to_owned();
    // clone: the repair owns its file and its symbol.
    let whole = Anchor::new(anchor.file().to_owned(), Some(now.clone())).ok();
    // clone: the resolution compared with holds its own definitions.
    let same = |to: &Anchor| facts.resolve(to) == Resolution::Resolved(target.clone());
    Some(Replaced {
        now,
        repair: whole.filter(same),
    })
}

/// The findings of `decisions`' anchors and of the tests their proofs
/// name ([`named`]), a missing one judged by `missing` from how it is
/// named, one of `replaced` replaced, sorted.
fn judged<'s, V: Verdict>(
    decisions: &Decisions<'s>,
    here: &Here<'s, '_>,
    replaced: &BTreeSet<&'s Anchor>,
    missing: impl Fn(Named<'s>) -> Option<V>,
) -> Vec<Finding<'s, V>> {
    let spread = here.facts.spread(here.resolutions.keys().copied());
    let judge = |named: Named<'s>| -> Option<Kind<V>> {
        let anchor = named.anchor;
        let resolution = here.resolutions.get(anchor)?;
        if let Resolution::Resolved(target) = resolution {
            if let Some(kind) = tested(named.part, target) {
                return Some(kind);
            }
            if replaced.contains(anchor) {
                return self::replaced(anchor, target, here.facts).map(Kind::Replaced);
            }
            let files = *spread.get(anchor)?;
            return (files >= WEAK_FILES).then_some(Kind::Weak(files));
        }
        unresolved(resolution, || missing(named))
    };
    let mut found: Vec<Finding<'s, V>> = decisions
        .iter()
        .flat_map(|&(name, decision)| {
            let judge = &judge;
            named(decision).filter_map(move |named| {
                Some(Finding {
                    decision: name,
                    part: named.part,
                    anchor: named.anchor,
                    kind: judge(named)?,
                })
            })
        })
        .collect();
    found.sort_by(|a, b| {
        let key = |f: &Finding<'s, V>| (f.kind.name(), f.decision, f.part, f.anchor);
        key(a).cmp(&key(b))
    });
    found
}
