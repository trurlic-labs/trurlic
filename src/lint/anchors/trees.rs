//! What the anchors resolve to: in the calling tree ([`Here`]), and, with
//! the repository's git asked, in its other worktrees and by its history
//! ([`Asked`]). The facts handed in, never read.

use std::collections::{BTreeMap, BTreeSet};

use crate::code::{CodeFacts, Resolution, Target};
use crate::store::{Anchor, Decision, Proof};

use super::finding::{Class, Part, Removed, Repair, Worktree};

/// Another worktree whose work tree differs from where its line forked
/// from the calling tree's at the files of some missing anchors, and the
/// code facts of those files there and at the fork.
#[derive(Debug)]
pub(crate) struct Elsewhere {
    pub(crate) worktree: Worktree,
    pub(crate) facts: CodeFacts,
    /// The facts of those files at the commit where the two lines forked;
    /// `None` when they share no commit.
    pub(crate) fork: Option<CodeFacts>,
}

/// The decisions whose anchors are judged, by name.
pub(crate) type Decisions<'s> = [(&'s str, &'s Decision)];

/// One anchor a decision names, as the judgement reads it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Named<'s> {
    pub(crate) part: Part,
    pub(crate) anchor: &'s Anchor,
    /// Whether it is judged as a decision ever accepted judges its
    /// anchors: false for the test a revision proposes in its stead,
    /// judged as a decision never accepted's until the owner accepts it.
    pub(crate) accepted: bool,
    /// Whether the decision's own text names it, the text an accept makes
    /// the accepted text: false for the test of an accepted proof that a
    /// revision replaces or drops.
    pub(crate) own: bool,
}

/// Each anchor `decision` names, in the order the judgement reads them:
/// its anchors, then the test its governing proof names, judged as its
/// anchors are, then the one a revision proposes in its stead, judged as
/// a decision never accepted judges its anchors.
pub(crate) fn named(decision: &Decision) -> impl Iterator<Item = Named<'_>> {
    let accepted = decision.status.ever_accepted();
    let anchors = decision.anchors.iter().map(move |anchor| Named {
        part: Part::Anchor,
        anchor,
        accepted,
        own: true,
    });
    let proofs = decision.proofs();
    let governing = proofs.governing.and_then(Proof::test).map(|test| Named {
        part: Part::Proof,
        anchor: test.anchor(),
        accepted,
        own: proofs.governing == decision.proof.as_ref(),
    });
    let proposed = proofs.proposed.and_then(Proof::test).map(|test| Named {
        part: Part::Proof,
        anchor: test.anchor(),
        accepted: false,
        own: true,
    });
    anchors.chain(governing).chain(proposed)
}

/// What each anchor of the decisions resolves to in the calling tree, each
/// anchor resolved once however many decisions name it.
#[derive(Debug)]
pub(crate) struct Here<'s, 'f> {
    pub(super) facts: &'f CodeFacts,
    pub(super) resolutions: BTreeMap<&'s Anchor, Resolution>,
}

impl<'s, 'f> Here<'s, 'f> {
    pub(crate) fn of(decisions: &Decisions<'s>, facts: &'f CodeFacts) -> Self {
        let anchors: BTreeSet<&Anchor> = decisions
            .iter()
            .flat_map(|(_, decision)| named(decision))
            .map(|named| named.anchor)
            .collect();
        let resolutions = anchors
            .into_iter()
            .map(|anchor| (anchor, facts.resolve(anchor)))
            .collect();
        Self { facts, resolutions }
    }

    /// The anchors of `decisions` ever accepted that are missing here,
    /// the test of a governing proof among them: stale unless another
    /// worktree holds them, so those the other worktrees are asked about.
    /// A malformed or unverified anchor is not among them.
    pub(crate) fn unresolved(&self, decisions: &Decisions<'s>) -> BTreeSet<&'s Anchor> {
        self.missing(decisions, |named| named.accepted)
    }

    /// The anchors of `decisions` with nothing at their path here, file
    /// and symbol anchors alike, as a decision never accepted names them,
    /// the test a revision proposes among them: those git's history alone
    /// is asked what removed the file there.
    fn unaccepted(&self, decisions: &Decisions<'s>) -> BTreeSet<&'s Anchor> {
        let mut gone = self.missing(decisions, |named| !named.accepted);
        gone.retain(|anchor| self.resolutions.get(anchor) == Some(&Resolution::FileMissing));
        gone
    }

    /// The anchors `decisions` name, as `kept` keeps them, that are
    /// missing here.
    fn missing(
        &self,
        decisions: &Decisions<'s>,
        kept: impl Fn(&Named<'s>) -> bool,
    ) -> BTreeSet<&'s Anchor> {
        decisions
            .iter()
            .flat_map(|(_, decision)| named(decision))
            .filter(kept)
            .map(|named| named.anchor)
            .filter(|anchor| {
                let resolution = self.resolutions.get(anchor);
                resolution
                    .is_some_and(|resolution| matches!(Class::of(resolution), Class::Missing(_)))
            })
            .collect()
    }

    /// The anchors that resolve to the definitions of a path their symbol
    /// only ends, of a decision of any status, the test of a proof among
    /// them: those git's history is asked whether their file lost their
    /// whole path.
    pub(crate) fn suffixed(&self) -> BTreeSet<&'s Anchor> {
        let resolved = self.resolutions.iter().filter(|(anchor, resolution)| {
            let symbol = matches!(resolution, Resolution::Resolved(Target::Symbol(_)));
            symbol && !self.facts.defines_whole(anchor)
        });
        resolved.map(|(&anchor, _)| anchor).collect()
    }
}

/// What the repository's git says beyond the calling tree, which `check`
/// reads and `status` does not: the other worktrees read, in the shell's
/// order, with the first that holds each anchor [`Here::unresolved`] gave,
/// and those none holds, which are stale; the repair of each stale anchor
/// git's history shows ([`repair`](super::repair)); the change it shows
/// removed the file at the path of each anchor [`Here::unaccepted`] gave;
/// and the anchors [`Here::suffixed`] gave whose file it shows lost their
/// whole path, which are replaced.
#[derive(Debug)]
pub(crate) struct Asked<'s> {
    read: Vec<Elsewhere>,
    /// The place in `read` of the worktree that holds each anchor held.
    holders: BTreeMap<&'s Anchor, usize>,
    stale: BTreeSet<&'s Anchor>,
    unaccepted: BTreeSet<&'s Anchor>,
    pub(super) repairs: BTreeMap<&'s Anchor, Repair>,
    pub(super) removed: BTreeMap<&'s Anchor, Removed>,
    pub(super) replaced: BTreeSet<&'s Anchor>,
    /// Why a read of git's history failed, which leaves each stale anchor
    /// it did not repair unrepaired.
    pub(super) unrepaired: Option<String>,
}

impl<'s> Asked<'s> {
    /// The missing anchors of `decisions` as `here` resolves them: those
    /// [`Here::unresolved`] gives, each stale until a worktree read holds
    /// it, with no repair known yet, and those [`Here::unaccepted`] gives,
    /// with no change known that removed the file at their path.
    pub(crate) fn new(here: &Here<'s, '_>, decisions: &Decisions<'s>) -> Self {
        Self {
            read: Vec::new(),
            holders: BTreeMap::new(),
            stale: here.unresolved(decisions),
            unaccepted: here.unaccepted(decisions),
            repairs: BTreeMap::new(),
            removed: BTreeMap::new(),
            replaced: BTreeSet::new(),
            unrepaired: None,
        }
    }

    /// The anchors no worktree read so far holds: those the next one is
    /// read for.
    pub(crate) fn stale(&self) -> &BTreeSet<&'s Anchor> {
        &self.stale
    }

    /// The anchors of decisions never accepted with nothing at their path,
    /// which no worktree is read for: those git's history is asked what
    /// removed the file there.
    pub(crate) fn unaccepted(&self) -> &BTreeSet<&'s Anchor> {
        &self.unaccepted
    }

    /// Read `tree`, the next other worktree: it holds each anchor still
    /// stale that names one definition there, or several, and named none
    /// at the fork. Code the fork held is code the calling tree's line
    /// removed since, which another worktree's older copy never brings
    /// back, whatever else that worktree changed in the file.
    pub(crate) fn read(&mut self, tree: Elsewhere) {
        let at = self.read.len();
        self.stale.retain(|&anchor| {
            let at_fork = tree.fork.as_ref().is_some_and(|fork| holds(fork, anchor));
            let held = holds(&tree.facts, anchor) && !at_fork;
            if held {
                self.holders.insert(anchor, at);
            }
            !held
        });
        self.read.push(tree);
    }

    /// The worktree that holds `anchor`, the first read that does.
    pub(super) fn holder(&self, anchor: &Anchor) -> Option<&Worktree> {
        let at = *self.holders.get(anchor)?;
        self.read.get(at).map(|tree| &tree.worktree)
    }

    /// The files of the stale file anchors with nothing at their path
    /// here, or a directory that holds no file the walk reaches: those
    /// git's history is asked where they went.
    pub(crate) fn gone(&self, here: &Here<'s, '_>) -> BTreeSet<&'s str> {
        let gone = |anchor: &&&Anchor| {
            let resolution = here.resolutions.get(**anchor);
            matches!(
                resolution,
                Some(Resolution::FileMissing | Resolution::Unreached)
            )
        };
        self.stale
            .iter()
            .filter(|anchor| anchor.symbol().is_none())
            .filter(gone)
            .map(|anchor| anchor.file())
            .collect()
    }

    /// These findings with `repairs`, what git's history shows of the
    /// stale anchors.
    pub(crate) fn with_repairs(self, repairs: BTreeMap<&'s Anchor, Repair>) -> Self {
        Self { repairs, ..self }
    }

    /// These findings with `removed`, the change git's history shows
    /// removed the file at each unaccepted anchor's path.
    pub(crate) fn with_removed(self, removed: BTreeMap<&'s Anchor, Removed>) -> Self {
        Self { removed, ..self }
    }

    /// These findings with `replaced`, the anchors git's history shows
    /// replaced.
    pub(crate) fn with_replaced(self, replaced: BTreeSet<&'s Anchor>) -> Self {
        Self { replaced, ..self }
    }

    /// These findings with `why`, the failure of a read of git's history,
    /// unless an earlier one is kept.
    pub(crate) fn unrepaired(self, why: Option<String>) -> Self {
        let unrepaired = self.unrepaired.or(why);
        Self { unrepaired, ..self }
    }
}

/// Whether `anchor` names what `facts` hold: one definition, or several.
fn holds(facts: &CodeFacts, anchor: &Anchor) -> bool {
    match facts.resolve(anchor) {
        Resolution::Resolved(_) | Resolution::Ambiguous(_) => true,
        Resolution::FileMissing
        | Resolution::Unreached
        | Resolution::SymbolMissing
        | Resolution::TraitAsName(_)
        | Resolution::SymbolOnDirectory
        | Resolution::NoResolver(_)
        | Resolution::Unindexable(_)
        | Resolution::Malformed(_) => false,
    }
}
