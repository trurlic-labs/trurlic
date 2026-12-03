//! The shape of `review`'s items of the code: the changed definitions no
//! decision covers, by file, and the hunks of one file.

use crate::tools::part::Part;
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str};
use crate::tools::spec::{Output, Shown};

use super::report::OMITTED;

/// The changed definitions no decision covers.
pub(crate) struct CoverageReport {
    pub(crate) definitions: usize,
    pub(crate) uncovered: usize,
    pub(crate) test_definitions: usize,
    pub(crate) outside: usize,
    pub(crate) not_code: usize,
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
}

/// Lines `start..start + count`.
pub(crate) struct RunItem {
    pub(crate) start: usize,
    pub(crate) count: usize,
}

/// A count of the coverage: its key, its text and where it is.
type Counted = (&'static str, &'static str, fn(&CoverageReport) -> &usize);

impl Output for CoverageReport {
    fn declare(fields: &mut Shown<'_, Self>) {
        let counts: [Counted; 7] = [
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
                "The changed paths the index does not read as code.",
                |c| &c.not_code,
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
        for (name, text, get) in counts {
            fields.required(name, text, &Count, get);
        }
        let files = Nested::<Part<UncoveredItem>>::new();
        let text = "Each file with uncovered code, by path.";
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
    }
}

impl Output for RunItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("start", "Its first line.", &Count, |r| &r.start);
        fields.required("count", "Its lines.", &Count, |r| &r.count);
    }
}
