//! The shape of `review`'s items of the code: the changed definitions no
//! decision covers, by file, and the hunks of one file.

use crate::tools::part::Part;
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str, Tag};
use crate::tools::spec::{Output, Shown};

use super::report::OMITTED;

/// The changed definitions no decision covers.
pub(crate) struct CoverageReport {
    pub(crate) definitions: usize,
    pub(crate) uncovered: usize,
    pub(crate) test_definitions: usize,
    pub(crate) outside: usize,
    pub(crate) not_code: usize,
    pub(crate) unindexed: usize,
    pub(crate) path_dependency: usize,
    pub(crate) passed_over: usize,
    pub(crate) files: Part<UncoveredItem>,
}

/// A changed file's code no decision covers.
pub(crate) struct UncoveredItem {
    pub(crate) path: String,
    pub(crate) added: bool,
    pub(crate) outside_lines: usize,
    pub(crate) definitions: Vec<DefinitionItem>,
    /// The entries of `definitions` left out to fit a page.
    pub(crate) omitted: usize,
    /// Why the index holds none of it, a sentence; `None` where it holds
    /// it.
    pub(crate) unindexed: Option<String>,
}

/// A changed definition no decision covers.
pub(crate) struct DefinitionItem {
    pub(crate) name: String,
    pub(crate) kind: &'static str,
    pub(crate) first_line: usize,
    pub(crate) last_line: usize,
    pub(crate) written: bool,
}

/// One hunk of a file's side after.
pub(crate) struct HunkItem {
    pub(crate) start: usize,
    pub(crate) count: usize,
    pub(crate) uncovered: Vec<RunItem>,
    /// The entries of `uncovered` left out to fit a page.
    pub(crate) omitted: usize,
    /// Why the coverage leaves its file out; `None` where its lines are
    /// judged.
    pub(crate) left_out: Option<LeftOutCause>,
}

/// Lines `start..start + count`.
pub(crate) struct RunItem {
    pub(crate) start: usize,
    pub(crate) count: usize,
}

/// Why the coverage leaves a file out, each named by the key of its count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeftOutCause {
    NotCode,
    Unindexed,
    PathDependency,
    PassedOver,
}

impl LeftOutCause {
    const ALL: [Self; 4] = [
        Self::NotCode,
        Self::Unindexed,
        Self::PathDependency,
        Self::PassedOver,
    ];

    /// The key of its count.
    const fn key(self) -> &'static str {
        match self {
            Self::NotCode => "not_code",
            Self::Unindexed => "unindexed",
            Self::PathDependency => "path_dependency",
            Self::PassedOver => "passed_over",
        }
    }
}

/// A count of the coverage: its key, its text and where it is.
type Counted = (&'static str, &'static str, fn(&CoverageReport) -> &usize);

/// The counts of the coverage, in their order.
const COUNTS: [Counted; 8] = [
    (
        "definitions",
        "The changed definitions of code that is not a test.",
        |c| &c.definitions,
    ),
    (
        "uncovered",
        "Of them, those no symbol anchor covers.",
        |c| &c.uncovered,
    ),
    (
        "test_definitions",
        "The changed definitions of test code.",
        |c| &c.test_definitions,
    ),
    (
        "outside",
        "The files with a changed line outside every definition.",
        |c| &c.outside,
    ),
    (
        "not_code",
        "The changed paths of a kind the index reads as data or prose.",
        |c| &c.not_code,
    ),
    (
        "unindexed",
        "The changed files the index holds none of, each listed in `files` with why: \
         of a kind no resolver reads, or of code the index refused.",
        |c| &c.unindexed,
    ),
    (
        "path_dependency",
        "The changed files under a crate depended on by path.",
        |c| &c.path_dependency,
    ),
    (
        "passed_over",
        "The changed files of code the walk passes over.",
        |c| &c.passed_over,
    ),
];

impl Output for CoverageReport {
    fn declare(fields: &mut Shown<'_, Self>) {
        for (name, text, get) in COUNTS {
            fields.required(name, text, &Count, get);
        }
        let files = Nested::<Part<UncoveredItem>>::new();
        let text = "Each file with uncovered code, by path, then each unindexed, by path.";
        fields.required("files", text, &files, |c| &c.files);
    }
}

impl Output for UncoveredItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("path", "Its path.", &Str, |u| &u.path);
        fields.required("added", "The change added it.", &Bool, |u| &u.added);
        let text = "Its changed lines outside every definition.";
        fields.required("outside_lines", text, &Count, |u| &u.outside_lines);
        let definitions = Items {
            item: Nested::<DefinitionItem>::new(),
        };
        let text = "Its uncovered definitions, those the change wrote whole first.";
        fields.required("definitions", text, &definitions, |u| &u.definitions);
        fields.optional("omitted", OMITTED, &Count, |u| {
            (u.omitted > 0).then_some(&u.omitted)
        });
        let text = "Why the index holds none of it, a sentence; absent where it holds it. No \
                    line of it is judged, so it lists no definition and no line outside one.";
        fields.optional("unindexed", text, &Str, |u| u.unindexed.as_deref());
    }
}

impl Output for DefinitionItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let text = "Its path in the file, as a symbol anchor names it.";
        fields.required("name", text, &Str, |d| &d.name);
        fields.required("kind", "Its kind.", &Str, |d| d.kind);
        fields.required("first_line", "Its first line.", &Count, |d| &d.first_line);
        fields.required("last_line", "Its last line.", &Count, |d| &d.last_line);
        let text = "Every line of it is the change's.";
        fields.required("written", text, &Bool, |d| &d.written);
    }
}

impl Output for HunkItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let text = "Its first line on the side after; where `count` is 0, the line before \
                    which lines were taken out.";
        fields.required("start", text, &Count, |h| &h.start);
        fields.required("count", "Its lines on the side after.", &Count, |h| {
            &h.count
        });
        let runs = Items {
            item: Nested::<RunItem>::new(),
        };
        let text = "The runs of it no decision covers.";
        fields.required("uncovered", text, &runs, |h| &h.uncovered);
        fields.optional("omitted", OMITTED, &Count, |h| {
            (h.omitted > 0).then_some(&h.omitted)
        });
        let text = "Why the coverage leaves its file out, so no line of it is judged and \
                    `uncovered` is empty, as the key of its count; absent where its lines are \
                    judged.";
        let causes = Tag {
            all: &LeftOutCause::ALL,
            name: LeftOutCause::key,
        };
        fields.optional("left_out", text, &causes, |h| h.left_out.as_ref());
    }
}

impl Output for RunItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("start", "Its first line.", &Count, |r| &r.start);
        fields.required("count", "Its lines.", &Count, |r| &r.count);
    }
}
