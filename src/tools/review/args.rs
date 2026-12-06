//! The arguments of `review` and of `trurlic review`, read into the change
//! they name or refused.

use crate::Error;
use crate::sources::Compare;
use crate::store::limits::MAX_ORIGIN_BYTES;
use crate::tools::map::MAX_ADDRESS_BYTES;
use crate::tools::message::Message;
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{Address, AnchorPath, Bool, Choice, List, Position, Text};
use crate::tools::spec::tool::Outcome;
use crate::tools::spec::{Args, Fields};

/// The arguments of `review`, and the flags of `trurlic review`.
#[derive(Debug)]
pub(crate) struct ReviewArgs {
    staged: Option<bool>,
    base: Option<String>,
    range: Option<String>,
    pub(super) paths: Option<Vec<String>>,
    pub(super) origin: Option<String>,
    pub(super) since: Option<String>,
    pub(super) section: Option<Section>,
    pub(super) from_position: Option<usize>,
    path: Option<String>,
}

impl ReviewArgs {
    /// The file whose hunks the call asks for, where it asks.
    pub(super) fn hunks(&self) -> Option<&str> {
        let asked = self.section == Some(Section::Hunks);
        self.path.as_deref().filter(|_| asked)
    }
}

/// A section a call can ask for alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Accepted,
    Files,
    Rules,
    Anchors,
    Touched,
    Interdiff,
    Nearby,
    Dependents,
    Coverage,
    Hunks,
}

const SECTIONS: [(&str, Section); 10] = [
    ("accepted_changes", Section::Accepted),
    ("files", Section::Files),
    ("rules", Section::Rules),
    ("anchors", Section::Anchors),
    ("touched", Section::Touched),
    ("interdiff", Section::Interdiff),
    ("nearby", Section::Nearby),
    ("dependents", Section::Dependents),
    ("coverage", Section::Coverage),
    ("hunks", Section::Hunks),
];

/// The names of the sections a call can ask for alone.
pub(crate) fn review_sections() -> impl Iterator<Item = &'static str> {
    SECTIONS.iter().map(|(name, _)| *name)
}

/// The bytes of a revision a call names.
const MAX_REVISION_BYTES: usize = 256;

/// The paths a call narrows the change to, at most.
const MAX_PATHS: usize = 100;

impl Args for ReviewArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let revision = Text {
            max_bytes: MAX_REVISION_BYTES,
        };
        let (paths, path) = code_paths(fields);
        Self {
            staged: fields.optional(
                "staged",
                "Review what the index stages, against HEAD or `base`.",
                &Bool,
            ),
            base: fields.optional(
                "base",
                "The commit the work tree or the index is compared with, a revision git \
                 resolves.",
                &revision,
            ),
            range: fields.optional(
                "range",
                "Two commits, `from..to`: the change is `to` against `from`.",
                &Text {
                    max_bytes: 2 * MAX_REVISION_BYTES + 2,
                },
            ),
            paths,
            origin: fields.optional(
                "origin",
                "Narrow to the change of this origin. `interdiff`: under `shared` with no \
                 `since`, every revision of the graph's commits of this origin; else the \
                 revisions the side after records it for, a decision added or whose text \
                 changed with this `origin` and a removal proposed under it (a deleted file \
                 and a change of name, anchors, edges, component or status alone record \
                 none). `accepted_changes`: what waits under it, and every deleted file and \
                 acceptance, as none records an origin; under `shared` with no `since`, the \
                 origin's commits hold no hand edit. `queue`: what waits under it, as `accept` \
                 and `status` read the queue with this `origin`.",
                &Text {
                    max_bytes: MAX_ORIGIN_BYTES,
                },
            ),
            since: fields.optional(
                "since",
                "Under `shared`: the commit of the graph's history `interdiff` starts after, \
                 a revision of the graph's repository; by default the last `accept`'s, or the \
                 first commit's before any.",
                &revision,
            ),
            section: fields.optional(
                "section",
                "The one section to return, with the whole budget.",
                &Choice { values: &SECTIONS },
            ),
            from_position: fields.optional(
                "from_position",
                "With `section`: the position of the first item to list, a previous call's \
                 `next`.",
                &Position,
            ),
            path,
        }
    }
}

/// `paths` and `path`, the arguments that name a path below the code root.
fn code_paths(fields: &mut Fields<'_, '_>) -> (Option<Vec<String>>, Option<String>) {
    let code_root = fields.code_root();
    let paths = List {
        item: AnchorPath { code_root },
        min_items: 1,
        max_items: MAX_PATHS,
    };
    let paths = fields.optional(
        "paths",
        "Review only the changes at or under these paths, relative to the code root or \
         absolute under it, `.` the code root, each read as `brief` reads `files`.",
        &paths,
    );
    let path = fields.optional(
        "path",
        "With `section: \"hunks\"`, which needs it: the changed file whose hunks to give, \
         its address as `map` gives it, read as `paths` reads a path and refused only \
         empty or outside the code root; a directory, `.` among them, has none.",
        &Address {
            max_bytes: MAX_ADDRESS_BYTES,
            code_root,
        },
    );
    (paths, path)
}

/// The change `arguments` name, the `Compare` of its form. Refused: a
/// range beside `staged` or `base`, and a range that is not two commits.
pub(super) fn compare(arguments: &ReviewArgs) -> Outcome<Compare<'_>> {
    let staged = arguments.staged.unwrap_or(false);
    let base = arguments.base.as_deref();
    match (&arguments.range, staged) {
        (None, false) => Ok(Compare::WorkTree { base }),
        (None, true) => Ok(Compare::Staged { base }),
        (Some(_), true) => Err(not_both("staged")),
        (Some(_), false) if base.is_some() => Err(not_both("base")),
        (Some(range), false) => match range.split_once("..") {
            Some((from, to))
                if !from.is_empty()
                    && !to.is_empty()
                    && !to.starts_with('.')
                    && !to.contains("..") =>
            {
                Ok(Compare::Range { from, to })
            }
            Some(_) | None => Err(ToolError::invalid("range", "a range is `from..to`")),
        },
    }
}

/// The refusal of `range` given beside `other`.
fn not_both(other: &str) -> ToolError {
    let message = Message::from("give ")
        .argument("range")
        .text(" or ")
        .argument(other)
        .text(", not both");
    ToolError::invalid("range", message)
}

/// Refused: `section: "hunks"` without `path`, `path` beside another
/// section or none, and `from_position` without the section it pages.
pub(super) fn checked(arguments: &ReviewArgs) -> Outcome<()> {
    let hunks = || {
        let message = Message::default()
            .argument("path")
            .text(" names the file of ")
            .given("section", "hunks")
            .text(", which needs it");
        ToolError::invalid("path", message)
    };
    match (arguments.section, &arguments.path, arguments.from_position) {
        (Some(Section::Hunks), None, _) => Err(hunks()),
        (Some(Section::Hunks), Some(_), _) | (Some(_), None, _) => Ok(()),
        (Some(_) | None, Some(_), _) => Err(hunks()),
        (None, None, Some(_)) => {
            let message = Message::default()
                .argument("from_position")
                .text(" pages one ")
                .argument("section")
                .text(", a previous page's `next`: give the section");
            Err(ToolError::invalid("from_position", message))
        }
        (None, None, None) => Ok(()),
    }
}

/// `error` as the call's refusal: a revision that names no commit is the
/// argument that names it, `range` where one is given, as `base` is not.
pub(super) fn refused(error: Error, arguments: &ReviewArgs) -> ToolError {
    let field = match &error {
        Error::UnknownGraphRevision { .. } => "since",
        Error::UnknownRevision { .. } if arguments.range.is_some() => "range",
        Error::UnknownRevision { .. } => "base",
        _ => return ToolError::from(error),
    };
    ToolError::invalid(field, error.to_string())
}
