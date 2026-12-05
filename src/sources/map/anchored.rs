//! One decision's anchors as the calling tree reads them, no other
//! worktree or history read,
//! as `status` shows a decision whole: what each resolves to, its
//! definitions with their kind, test role and lines, or its finding as
//! [`anchors::in_tree`] judges it, the finding a map frame gives an
//! anchor it cannot span; and the tests its proofs name, each read as an
//! anchor and held to being a test ([`anchors::named_in_tree`]). Nothing
//! another worktree or git's history tells, which `check` alone asks.

use std::fmt;
use std::path::Path;

use crate::code::{CodeFacts, Member, Role, Target};
use crate::lint::anchors::{self, AnchorFinding, Named, Part, Unasked};
use crate::sources::anchors::calling_facts;
use crate::sources::read::is_walked_place;
use crate::store::{Decision, Store};

use super::listed::anchors_not_resolving;

/// The definitions of one anchor listed, at most: a key that each element
/// of a long array holds names thousands, and a frame of its file
/// (`trurlic map --frame`) lists every one.
pub(crate) const MAX_LISTED_DEFINITIONS: usize = 16;

/// An anchor and what the calling tree says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AnchorReading {
    /// `file` or `file::symbol`.
    pub(crate) anchor: String,
    pub(crate) reading: Reading,
}

/// What the calling tree says of an anchor: what it resolves to, or why
/// it does not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reading {
    Resolved(Resolved),
    /// Why it does not.
    Finding(AnchorFinding<Unasked>),
}

/// What a resolved anchor names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub(crate) target: TargetKind,
    /// A symbol's first [`MAX_LISTED_DEFINITIONS`], in file order; none
    /// for a file or a directory.
    pub(crate) definitions: Vec<AnchorDefinition>,
    /// Those left out of `definitions`.
    pub(crate) omitted: usize,
    /// For a symbol that is one plain name resolved through a suffix: how
    /// many walked files of its file's kind define that name, its own
    /// among them.
    pub(crate) files_defining_name: Option<usize>,
    /// The address of the file it names or names definitions in; `None`
    /// for a directory, and for a file in a place the walk passes over,
    /// whose text is not given.
    pub(crate) file: Option<String>,
}

/// What a resolved anchor names whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetKind {
    File,
    Directory,
    /// The definitions of the one path its symbol names.
    Definitions,
}

impl TargetKind {
    pub(crate) const ALL: [Self; 3] = [Self::File, Self::Directory, Self::Definitions];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Directory => "directory",
            Self::Definitions => "definitions",
        }
    }
}

/// A definition an anchor names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AnchorDefinition {
    /// One of [`DEFINITION_KINDS`](super::DEFINITION_KINDS).
    pub(crate) kind: &'static str,
    /// Test code by its own mark or its file's.
    pub(crate) test: bool,
    pub(crate) first_line: usize,
    pub(crate) last_line: usize,
}

/// The anchor in backticks, then what it names or its finding: the line
/// a terminal shows.
impl fmt::Display for AnchorReading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}`: ", self.anchor)?;
        let resolved = match &self.reading {
            Reading::Finding(finding) => {
                return write!(f, "{}: {}", finding.kind.as_str(), finding.cause);
            }
            Reading::Resolved(resolved) => resolved,
        };
        if resolved.definitions.is_empty() {
            write!(f, "the {}", resolved.target.as_str())?;
        }
        for (at, definition) in resolved.definitions.iter().enumerate() {
            let (first, last) = (definition.first_line, definition.last_line);
            let comma = if at > 0 { ", " } else { "" };
            let test = if definition.test { " (test)" } else { "" };
            write!(f, "{comma}{} lines {first}-{last}{test}", definition.kind)?;
        }
        if resolved.omitted > 0 {
            write!(f, " and {} more", resolved.omitted)?;
        }
        match resolved.files_defining_name {
            Some(files) => write!(f, "; {files} file(s) define its name"),
            None => Ok(()),
        }
    }
}

/// One decision's anchors as the calling tree reads them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Readings {
    /// In the decision's order.
    pub(crate) anchors: Vec<AnchorReading>,
    /// Those that do not resolve ([`anchors_not_resolving`]).
    pub(crate) not_resolving: usize,
    /// The tests its proofs name, where one does.
    pub(crate) tests: Option<TestReadings>,
}

/// The tests a decision's proofs name, each as an anchor is read and held
/// to being a test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TestReadings {
    /// The test the proof that governs it names.
    pub(crate) governing: Option<AnchorReading>,
    /// The test a revision of an accepted decision proposes in its stead,
    /// read as a decision never accepted's.
    pub(crate) revised: Option<AnchorReading>,
}

/// Each anchor of `decision`, named `name`, in its order, and each test
/// its proofs name, as the tree at `store`'s code root reads it. It reads
/// every source file the walk takes, and fills the index's cache.
pub(crate) fn anchor_readings(store: &Store, name: &str, decision: &Decision) -> Readings {
    if anchors::named(decision).next().is_none() {
        return Readings::default();
    }
    let facts = calling_facts(store, &[(name, decision)]);
    let named: Vec<Named<'_>> = anchors::named(decision).collect();
    let spread = facts.spread(named.iter().map(|named| named.anchor));
    let read = |named: &Named<'_>| {
        let anchor = named.anchor;
        let walked = is_walked_place(store.code_root(), Path::new(anchor.file()));
        let file = walked.then(|| anchor.file().to_owned());
        AnchorReading {
            anchor: anchor.to_string(),
            reading: reading(&facts, named, spread.get(anchor).copied(), file),
        }
    };
    let proof = |accepted: bool| {
        let test = named
            .iter()
            .find(|named| named.part == Part::Proof && named.accepted == accepted);
        test.map(read)
    };
    let (governing, revised) = match decision.status.ever_accepted() {
        true => (proof(true), proof(false)),
        false => (proof(false), None),
    };
    let anchors = named.iter().filter(|named| named.part == Part::Anchor);
    Readings {
        anchors: anchors.map(read).collect(),
        not_resolving: anchors_not_resolving(&facts, decision),
        tests: (governing.is_some() || revised.is_some())
            .then_some(TestReadings { governing, revised }),
    }
}

/// What `named` is in `facts`, its symbol's name defined in
/// `files_defining_name` files, its file's address `file` when its text is
/// given.
fn reading(
    facts: &CodeFacts,
    named: &Named<'_>,
    files_defining_name: Option<usize>,
    file: Option<String>,
) -> Reading {
    let resolution = facts.resolve(named.anchor);
    let target = match anchors::named_in_tree(&resolution, named.part) {
        Ok(target) => target,
        Err(kind) => return Reading::Finding(AnchorFinding::of(&kind, Unasked)),
    };
    let resolved = |target, file| Resolved {
        target,
        definitions: Vec::new(),
        omitted: 0,
        files_defining_name: None,
        file,
    };
    Reading::Resolved(match target {
        Target::File => resolved(TargetKind::File, file),
        Target::Directory => resolved(TargetKind::Directory, None),
        Target::Symbol(set) => Resolved {
            target: TargetKind::Definitions,
            definitions: set
                .members()
                .iter()
                .take(MAX_LISTED_DEFINITIONS)
                .map(listed)
                .collect(),
            omitted: set.members().len().saturating_sub(MAX_LISTED_DEFINITIONS),
            files_defining_name,
            file,
        },
    })
}

/// `member` as a decision's anchor lists it.
fn listed(member: &Member) -> AnchorDefinition {
    AnchorDefinition {
        kind: member.kind.name(),
        test: match member.role {
            Role::Code => false,
            Role::Test => true,
        },
        first_line: member.span.first_line,
        last_line: member.span.last_line,
    }
}
