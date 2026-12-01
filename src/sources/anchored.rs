//! One decision's anchors as the calling tree reads them, git not asked,
//! as `status` shows a decision whole: what each resolves to, its
//! definitions with their kind, test role and lines, or its finding as
//! [`anchors::in_tree`] judges it, the finding a map frame gives an
//! anchor it cannot span. Nothing another worktree or git's history
//! tells, which `check` alone asks.

use std::fmt;
use std::path::Path;

use crate::code::{CodeFacts, Member, Role, Target, file_address};
use crate::lint::anchors::{self, InTree, Kind, KindName};
use crate::store::{Anchor, Decision, Store};

use super::findings::calling_facts;
use super::listed::anchors_not_resolving;
use super::walk::is_walked_place;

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
    Finding(TreeFinding),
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

/// Why an anchor does not resolve in the calling tree, git not asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TreeFinding {
    /// One of [`KindName::IN_TREE`].
    pub(crate) kind: KindName,
    /// What makes it one, a sentence.
    pub(crate) cause: String,
    /// Whether it counts as not resolving ([`Kind::is_not_resolving`]).
    pub(crate) not_resolving: bool,
}

impl TreeFinding {
    pub(super) fn of(kind: &Kind<InTree>) -> Self {
        Self {
            kind: kind.name(),
            cause: kind.to_string(),
            not_resolving: kind.is_not_resolving(),
        }
    }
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Readings {
    /// In the decision's order.
    pub(crate) anchors: Vec<AnchorReading>,
    /// Those that do not resolve ([`anchors_not_resolving`]).
    pub(crate) not_resolving: usize,
}

/// Each anchor of `decision`, named `name`, in its order, as the tree at
/// `store`'s code root reads it. It reads every source file the walk
/// takes, and fills the index's cache.
pub(crate) fn anchor_readings(store: &Store, name: &str, decision: &Decision) -> Readings {
    if decision.anchors.is_empty() {
        return Readings {
            anchors: Vec::new(),
            not_resolving: 0,
        };
    }
    let facts = calling_facts(store, &[(name, decision)]);
    let spread = facts.spread(&decision.anchors);
    let read = |anchor: &Anchor| {
        let walked = is_walked_place(store.code_root(), Path::new(anchor.file()));
        let file = walked.then(|| file_address(anchor.file()));
        AnchorReading {
            anchor: anchor.to_string(),
            reading: reading(&facts, anchor, decision, spread.get(anchor).copied(), file),
        }
    };
    Readings {
        anchors: decision.anchors.iter().map(read).collect(),
        not_resolving: anchors_not_resolving(&facts, decision),
    }
}

/// What `anchor` of `decision` is in `facts`, its symbol's name defined in
/// `files_defining_name` files, its file's address `file` when its text is
/// given.
fn reading(
    facts: &CodeFacts,
    anchor: &Anchor,
    decision: &Decision,
    files_defining_name: Option<usize>,
    file: Option<String>,
) -> Reading {
    let resolution = facts.resolve(anchor);
    let target = match anchors::in_tree(&resolution, &decision.status) {
        Ok(target) => target,
        Err(kind) => return Reading::Finding(TreeFinding::of(&kind)),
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
