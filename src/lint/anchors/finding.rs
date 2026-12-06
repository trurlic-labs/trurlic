//! What an anchor finding says: the cause of a missing, malformed or
//! unread anchor, the [`Kind`] of a finding with the verdict of the git it
//! was or was not judged by, its severity, the [`Worktree`] a pending
//! anchor names, the [`Repair`] a stale anchor carries, the change git's
//! history shows [`Removed`] an unresolved one's file, and what a replaced
//! anchor names now ([`Replaced`]); the [`Part`] of
//! the decision that holds the anchor, one of its anchors or the test its
//! proof names; and what a result keeps of it ([`AnchorFinding`]) and the
//! line it prints ([`FindingLine`]).

use std::fmt;

use crate::code::{Ambiguity, Code, DefinitionKind, Resolution, Role, Target, TestMark};
use crate::lint::Severity;
use crate::store::Anchor;

/// A stale anchor's repair: the anchor it is replaced by, and the code that
/// anchor names in the tree it was judged in, which the write holds it to
/// again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Repair {
    pub(crate) to: Anchor,
    pub(crate) code: Code,
}

/// The change git's history shows removed the file at a missing anchor's
/// path: deleted, or moved elsewhere, as a log of the path alone cannot
/// tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Removed {
    /// The commit, by its id.
    Commit(String),
    /// A change of the work tree or the index against `HEAD`.
    NotCommitted,
}

impl fmt::Display for Removed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Commit(id) => write!(f, "commit `{id}` removed the file there"),
            Self::NotCommitted => f.write_str("a change not committed removed the file there"),
        }
    }
}

/// Why an anchor names nothing here when its code moved, went, or was
/// never written: nothing is at its path, or its file defines nothing its
/// symbol names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Missing(pub(super) Resolution);

/// Why an anchor can never resolve as spelled: a symbol out of the grammar
/// of its file's kind, or a symbol on a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Broken(pub(super) Resolution);

/// Why trurlic cannot say what an anchor names: its symbol is on a kind of
/// file no resolver reads, or on a file that cannot be read or indexed;
/// or, for a test a proof names, whether what it names is a test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unread {
    File(Resolution),
    /// Its definitions are what the index cannot tell of a test: `0` is
    /// [`TestMark::UnreadForm`] or [`TestMark::UnreadAttribute`].
    Test(TestMark),
}

/// What an anchor names whose file's history shows a change that removed
/// the definitions of its symbol's whole path: those of another path,
/// which the symbol only ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Replaced {
    /// That path, spelled as a symbol.
    pub(crate) now: String,
    /// The anchor of that path whole, which names the same definitions:
    /// `None` where that spelling names other ones.
    pub(crate) repair: Option<Anchor>,
}

/// What a proof names that is no test: the kind of the definition that is
/// none, and whether it is test code, a helper of a test module, or lies
/// outside the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NotTest {
    pub(crate) kind: DefinitionKind,
    pub(crate) role: Role,
}

/// Which part of a decision names an anchor: one of its anchors, or the
/// test its proof names, judged as an anchor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    Anchor,
    Proof,
}

impl Part {
    pub(crate) const ALL: [Self; 2] = [Self::Anchor, Self::Proof];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Anchor => "anchor",
            Self::Proof => "proof",
        }
    }
}

/// A live worktree of the repository other than the calling tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Worktree {
    /// Where it is read, as a message shows it: its top, joined with the
    /// calling tree's place in its own worktree.
    pub(crate) path: String,
    /// `None` when its HEAD is detached.
    pub(crate) branch: Option<String>,
}

/// What a [`Resolution`] makes of an anchor before its decision's status
/// and the other worktrees are asked.
pub(super) enum Class<'r> {
    /// It names this.
    Resolved(&'r Target),
    Missing(Missing),
    /// A finding whatever the decision's status and the other worktrees.
    Settled(Settled),
}

/// The finding of an anchor that names nothing, whatever its decision's
/// status and the other worktrees.
pub(super) enum Settled {
    Broken(Broken),
    Unread(Unread),
    Ambiguous(Ambiguity),
}

impl<'r> Class<'r> {
    pub(super) fn of(resolution: &'r Resolution) -> Self {
        // clone: the class keeps the cause the finding names, a variant
        // that holds no definition.
        let cause = || resolution.clone();
        match resolution {
            Resolution::Resolved(target) => Self::Resolved(target),
            Resolution::FileMissing
            | Resolution::Unreached
            | Resolution::SymbolMissing
            | Resolution::TraitAsName(_) => Self::Missing(Missing(cause())),
            Resolution::Malformed(_) | Resolution::SymbolOnDirectory => {
                Self::Settled(Settled::Broken(Broken(cause())))
            }
            Resolution::NoResolver(_) | Resolution::Unindexable(_) => {
                Self::Settled(Settled::Unread(Unread::File(cause())))
            }
            // clone: the finding names the paths the resolution holds.
            Resolution::Ambiguous(paths) => Self::Settled(Settled::Ambiguous(paths.clone())),
        }
    }
}

impl Settled {
    /// The finding, of a judgement of any verdict.
    pub(super) fn kind<V>(self) -> Kind<V> {
        match self {
            Self::Broken(cause) => Kind::Malformed(cause),
            Self::Unread(cause) => Kind::Unverified(cause),
            Self::Ambiguous(paths) => Kind::Ambiguous(paths),
        }
    }
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(Resolution::NoResolver(declarations)) => write!(
                f,
                "its symbol is on a kind of file no resolver reads, so what it names is not \
                 verified{declarations}"
            ),
            Self::File(resolution) => write!(f, "{resolution}, so what it names is not verified"),
            Self::Test(TestMark::UnreadAttribute) => f.write_str(
                "it is under an attribute the index does not expand, so whether it is a test is \
                 not verified",
            ),
            Self::Test(_) => f.write_str(
                "its language has forms of a test the index does not read, so whether it is a \
                 test is not verified",
            ),
        }
    }
}

impl fmt::Display for NotTest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.kind.name();
        match self.role {
            Role::Test => write!(f, "it names a {kind} of test code that is no test itself"),
            Role::Code => write!(f, "it names a {kind} outside test code, where no test lies"),
        }
    }
}

/// What a finding says of its anchor, a missing one judged as `V` says:
/// [`Checked`] with the repository's git asked, [`Unasked`] without.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind<V> {
    /// It names nothing here, for want of its file or its symbol.
    Missing(Missing, V),
    /// It can never resolve as spelled.
    Malformed(Broken),
    /// Its file is one trurlic cannot read, or, named by a proof, the
    /// index cannot tell whether what it names is a test.
    Unverified(Unread),
    /// Named by a proof, it names a definition outside test code, or only
    /// ones in it that are no test.
    NotTest(NotTest),
    /// Its symbol names definitions of these paths, which a fuller
    /// spelling tells apart.
    Ambiguous(Ambiguity),
    /// It resolves, through a path its symbol only ends, where git's
    /// history shows its file lost its whole path.
    Replaced(Replaced),
    /// Its symbol is one name, not the whole path of what it names, that
    /// this many files of its kind define.
    Weak(usize),
}

/// What `check`, which runs the repository's git, makes of a missing
/// anchor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Checked {
    /// No other worktree holds it, on a decision ever accepted. `repair` is
    /// what it is repaired as, when the tree and git's history show one;
    /// `unrepaired`, without one, why a read of git's history failed.
    Stale {
        repair: Option<Repair>,
        unrepaired: Option<String>,
    },
    /// It names what `0` holds, on a decision ever accepted.
    Pending(Worktree),
    /// It is on a decision never accepted, which no other worktree is
    /// asked of; `Some` where nothing is at its path and git's history
    /// shows the change that removed the file there, `None` otherwise.
    Unresolved(Option<Removed>),
}

/// What a judgement that reads no other worktree and no history, as
/// `status` and a reader of one file's anchors are, makes of a missing
/// anchor: it does not resolve in this tree, stale, pending or never
/// written alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unasked;

/// A [`Kind`] without its data, in the order findings sort by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum KindName {
    Stale,
    Unresolved,
    Malformed,
    NotTest,
    Ambiguous,
    Replaced,
    Unverified,
    Weak,
    Pending,
}

impl KindName {
    pub(crate) const ALL: [Self; 9] = [
        Self::Stale,
        Self::Unresolved,
        Self::Malformed,
        Self::NotTest,
        Self::Ambiguous,
        Self::Replaced,
        Self::Unverified,
        Self::Weak,
        Self::Pending,
    ];

    /// Whether an anchor of this kind counts as not resolving in the
    /// calling tree: stale or unresolved, whatever its decision's status,
    /// or another kind `check` fails on. A pending anchor resolves in
    /// another worktree, a replaced one here; an unverified or weak one is
    /// no fault of the anchor.
    pub(crate) const fn is_not_resolving(self) -> bool {
        match self {
            Self::Stale | Self::Unresolved | Self::Malformed | Self::NotTest | Self::Ambiguous => {
                true
            }
            Self::Replaced | Self::Pending | Self::Unverified | Self::Weak => false,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Stale => "stale",
            Self::Unresolved => "unresolved",
            Self::Malformed => "malformed",
            Self::NotTest => "not_test",
            Self::Ambiguous => "ambiguous",
            Self::Replaced => "replaced",
            Self::Unverified => "unverified",
            Self::Weak => "weak",
            Self::Pending => "pending",
        }
    }
}

/// What a judgement makes of a missing anchor, and how it says so.
pub(crate) trait Verdict: fmt::Debug {
    fn name(&self) -> KindName;

    /// The cause, as a sentence after the anchor.
    fn describe(&self, cause: &Missing, f: &mut fmt::Formatter<'_>) -> fmt::Result;

    /// The anchor a missing one is repaired as: only `check`'s stale
    /// verdict carries one.
    fn repair(&self) -> Option<&Anchor> {
        None
    }
}

impl Verdict for Checked {
    fn name(&self) -> KindName {
        match self {
            Self::Stale { .. } => KindName::Stale,
            Self::Pending(_) => KindName::Pending,
            Self::Unresolved(_) => KindName::Unresolved,
        }
    }

    fn describe(&self, cause: &Missing, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unresolved(None)
            | Self::Stale {
                unrepaired: None, ..
            } => fmt::Display::fmt(cause, f),
            Self::Unresolved(Some(removed)) => write!(f, "{cause}; {removed}"),
            Self::Stale {
                unrepaired: Some(why),
                ..
            } => write!(
                f,
                "{cause}; no repair is offered, as git's history went unread: {why}"
            ),
            Self::Pending(worktree) => {
                let path = &worktree.path;
                write!(f, "{cause} here; it resolves in the worktree at {path}")?;
                match &worktree.branch {
                    Some(branch) => write!(f, " on branch `{branch}`"),
                    None => f.write_str(", whose HEAD is detached"),
                }
            }
        }
    }

    fn repair(&self) -> Option<&Anchor> {
        match self {
            Self::Stale { repair, .. } => repair.as_ref().map(|repair| &repair.to),
            Self::Pending(_) | Self::Unresolved(_) => None,
        }
    }
}

impl Verdict for Unasked {
    fn name(&self) -> KindName {
        KindName::Unresolved
    }

    fn describe(&self, cause: &Missing, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{cause} in this tree")
    }
}

impl<V: Verdict> Kind<V> {
    pub(crate) fn name(&self) -> KindName {
        match self {
            Self::Missing(_, verdict) => verdict.name(),
            Self::Malformed(_) => KindName::Malformed,
            Self::Unverified(_) => KindName::Unverified,
            Self::NotTest(_) => KindName::NotTest,
            Self::Ambiguous(_) => KindName::Ambiguous,
            Self::Replaced(_) => KindName::Replaced,
            Self::Weak(_) => KindName::Weak,
        }
    }

    /// The anchor a missing one is repaired as, when its verdict carries
    /// one, and a replaced one, when its whole path names what it names.
    pub(crate) fn repair(&self) -> Option<&Anchor> {
        match self {
            Self::Missing(_, verdict) => verdict.repair(),
            Self::Replaced(replaced) => replaced.repair.as_ref(),
            Self::Malformed(_)
            | Self::Unverified(_)
            | Self::NotTest(_)
            | Self::Ambiguous(_)
            | Self::Weak(_) => None,
        }
    }
}

impl Kind<Checked> {
    /// How `check` reports it: a stale, malformed or ambiguous anchor, and
    /// a proof that names no test, fails it, a replaced, unverified or weak
    /// one is a warning, a pending or unresolved one a note.
    pub(crate) const fn severity(&self) -> Severity {
        match self {
            Self::Missing(_, Checked::Stale { .. })
            | Self::Malformed(_)
            | Self::NotTest(_)
            | Self::Ambiguous(_) => Severity::Error,
            Self::Replaced(_) | Self::Unverified(_) | Self::Weak(_) => Severity::Warning,
            Self::Missing(_, Checked::Pending(_) | Checked::Unresolved(_)) => Severity::Note,
        }
    }
}

/// The cause, as a sentence after the anchor.
impl<V: Verdict> fmt::Display for Kind<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(cause, verdict) => verdict.describe(cause, f),
            Self::Malformed(cause) => cause.fmt(f),
            Self::Unverified(cause) => cause.fmt(f),
            Self::NotTest(named) => named.fmt(f),
            Self::Ambiguous(paths) => paths.fmt(f),
            Self::Replaced(replaced) => write!(
                f,
                "a change of its file removed the definitions of its whole path, so its symbol \
                 now names `{}`, a path it ends",
                replaced.now
            ),
            Self::Weak(files) => {
                write!(
                    f,
                    "its symbol is one name, defined in {files} files of its kind"
                )
            }
        }
    }
}

/// One anchor of one decision that does not plainly resolve, or one its
/// proof names that is not plainly a test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finding<'s, V> {
    pub(crate) decision: &'s str,
    pub(crate) part: Part,
    pub(crate) anchor: &'s Anchor,
    pub(crate) kind: Kind<V>,
}

impl<V: Verdict> fmt::Display for Finding<'_, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let line = FindingLine {
            decision: self.decision,
            part: self.part,
            anchor: self.anchor,
            kind: self.kind.name(),
            cause: &self.kind,
            repair: self.kind.repair().map(|to| to as &dyn fmt::Display),
        };
        line.fmt(f)
    }
}

/// An anchor finding as every result keeps it, whatever judged it: its
/// kind, its cause, as a sentence after the anchor, and the repair a stale
/// anchor carries. `S` is its severity as `check` reports it, or
/// [`Unasked`] where no other worktree or history was read and no severity
/// was judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AnchorFinding<S> {
    pub(crate) kind: KindName,
    pub(crate) cause: String,
    pub(crate) severity: S,
    /// `file` or `file::symbol`.
    pub(crate) repair: Option<String>,
}

impl<S> AnchorFinding<S> {
    /// `kind`, its severity `severity`.
    pub(crate) fn of<V: Verdict>(kind: &Kind<V>, severity: S) -> Self {
        Self {
            kind: kind.name(),
            cause: kind.to_string(),
            severity,
            repair: kind.repair().map(ToString::to_string),
        }
    }
}

/// The line a finding prints, its one composer: a [`Finding`]'s, and
/// that of a finding a result keeps as its fields.
pub(crate) struct FindingLine<'l> {
    pub(crate) decision: &'l str,
    pub(crate) part: Part,
    /// `file` or `file::symbol`.
    pub(crate) anchor: &'l dyn fmt::Display,
    pub(crate) kind: KindName,
    pub(crate) cause: &'l dyn fmt::Display,
    pub(crate) repair: Option<&'l dyn fmt::Display>,
}

impl fmt::Display for FindingLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (anchor, decision) = (self.anchor, self.decision);
        let (part, name) = (self.part.as_str(), self.kind.as_str());
        write!(
            f,
            "{part} `{anchor}` of `{decision}` is {name}: {}",
            self.cause
        )?;
        match self.repair {
            Some(to) => write!(f, "; repair: `{to}`"),
            None => Ok(()),
        }
    }
}
