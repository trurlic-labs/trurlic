//! The `status` tool: its spec, its arguments, and the handler that draws
//! each section asked for from the graph and fits the report to the
//! budget.

use crate::store::limits::{MAX_LISTED_NAME_BYTES, MAX_TRAILER_BYTES};
use crate::store::{ProjectState, Store};
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{Choice, Text};
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields};

use super::anchors::anchor_section;
use super::components::component_items;
use super::counts::{Counts, counts};
use super::fit::{Items, fill, frame};
use super::history::history_item;
use super::issues::issue_item;
use super::lint::{self, Patterns};
use super::part::Listed;
use super::queue::queue;
use super::report::Report;
use super::section::{SECTIONS, Section};

pub(crate) static STATUS: ToolSpec<StatusArgs, Report> = ToolSpec {
    name: "status",
    title: "Status",
    description: DESCRIPTION,
    destructive: Destructive::No,
    access: Access::Read(status),
};

const DESCRIPTION: &str = "The decision graph at a glance: its counts, the write rules \
`[quality]` in project.toml adds to the built-in ones (counted), the validation issues \
it holds, what a shared graph's history lacks, the decisions of each component, and \
`lint`: each rule of the quality bar a stored decision breaks, the decisions whose anchors \
all name a file and no symbol, and the best pairs of likely duplicate decisions (a TF-IDF \
cosine of choice and reason of 0.5 or more), counted by kind. The call judges the bar's \
limits and compares no pair. `section: \"lint\"` compares the pairs too, by decision name \
within a bound on the work: past it `counts.lint.pairs` says how many decisions it \
compared, and `origin` narrows it. It also judges the bar's patterns, a `warn` pattern's \
included, over the decisions by name within a bound on the bytes they read: \
`counts.lint.patterns` says how many decisions they read and names in `next` the first \
left unread, and the same call with `from` set to it reads the quality findings on from \
there, comparing no pair. Each section fits the result budget; one that leaves items out gives \
`omitted` and `more`, which says where the rest is. `section` returns one section \
with the whole budget. `origin` narrows the counts and the findings to the decisions \
recorded under it. `section: \"anchors\"` alone reads the code tree: the anchors that do \
not resolve here (unresolved: stale or pending, which `trurlic check` tells apart), are \
malformed, ambiguous, of a file no resolver reads (unverified), or are one name, not the \
whole path of what it names, that ten or more files define (weak). \
`section: \"queue\"` alone: the proposed decisions in the order the owner answers them, \
with their totals by flag and origin, paged by `from`. \
Where the graph sits in the project's git is reported by `trurlic check`.";

/// The arguments of `status`, and the flags of `trurlic status`.
#[derive(Debug)]
pub(crate) struct StatusArgs {
    pub(super) section: Option<Section>,
    pub(super) origin: Option<String>,
    pub(super) from: Option<String>,
}

impl Args for StatusArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let section = Choice { values: &SECTIONS };
        Self {
            section: fields.optional("section", "The one section to return.", &section),
            origin: fields.optional(
                "origin",
                "Count only the decisions recorded under this origin.",
                &Text {
                    max_bytes: MAX_TRAILER_BYTES,
                },
            ),
            from: fields.optional(
                "from",
                "With `section: \"lint\"`: the quality findings of the decisions named this \
                 or after, the `[quality]` patterns reading on from here: a previous call's \
                 `counts.lint.patterns.next`. A call with it compares no likely duplicate pair. \
                 With `section: \"queue\"`: the queue from this decision on, a previous call's \
                 `counts.queue.next`.",
                &Text {
                    max_bytes: MAX_LISTED_NAME_BYTES,
                },
            ),
        }
    }
}

pub(super) fn status(
    store: &Store,
    state: &ProjectState,
    arguments: StatusArgs,
) -> Outcome<Report> {
    let section = arguments.section;
    check_cursor(section, arguments.from.as_deref())?;
    let patterns = Patterns::of(section, arguments.from.as_deref());
    let shown = |shown| section.is_none_or(|asked| asked == shown);
    let origin = arguments.origin.as_deref();
    let issues = state.validate();
    let issue_count = issues.len();
    let issue_items =
        shown(Section::Issues).then(|| Listed::all(issues.into_iter().map(issue_item)));
    let history_items = shown(Section::History)
        .then(|| store.history_findings(state.project.placement))
        .transpose()?
        .map(|findings| Listed::all(findings.iter().map(history_item)));
    let component_items =
        shown(Section::Components).then(|| Listed::all(component_items(state, origin)));
    let mut counts = counts(state, origin, issue_count);
    let lint_items = shown(Section::Lint).then(|| {
        let gathered = lint::gather(state, origin, patterns);
        counts.lint = Some(gathered.counts);
        gathered.items
    });
    let mut items = Items {
        issues: issue_items,
        history: history_items,
        components: component_items,
        lint: lint_items,
        anchors: None,
        queue: None,
    };
    alone(store, state, &arguments, &mut items, &mut counts)?;
    let mut report = frame(store, state, counts, &items);
    fill(&mut report, items);
    Ok(report)
}

/// Refuse `from` beside a section that does not page by it: only `lint`
/// and `queue` read on from a decision.
fn check_cursor(section: Option<Section>, from: Option<&str>) -> Outcome<()> {
    match (section, from) {
        (Some(Section::Lint | Section::Queue), _) | (_, None) => Ok(()),
        (
            Some(Section::Issues | Section::History | Section::Components | Section::Anchors)
            | None,
            Some(_),
        ) => Err(ToolError::invalid(
            "from",
            "`from` reads on from a decision, which only `section: \"lint\"` and `section: \
             \"queue\"` page: give it with one of them",
        )),
    }
}

/// Put into `items` and `counts` the section `arguments` asks for when it
/// is one no other call holds: `anchors`, which reads every source file
/// of the tree, and `queue`, which pages from `from`.
fn alone(
    store: &Store,
    state: &ProjectState,
    arguments: &StatusArgs,
    items: &mut Items<'_>,
    counts: &mut Counts,
) -> Outcome<()> {
    let origin = arguments.origin.as_deref();
    match arguments.section {
        Some(Section::Anchors) => {
            let (found, anchor_counts) = anchor_section(store, state, origin);
            counts.anchors = Some(anchor_counts);
            items.anchors = Some(Listed::all(found));
        }
        Some(Section::Queue) => {
            let (listed, queue_counts) = queue(state, origin, arguments.from.as_deref())?;
            counts.queue = Some(queue_counts);
            items.queue = Some(listed);
        }
        // Every other section is part of the default report.
        Some(Section::Issues | Section::History | Section::Components | Section::Lint) | None => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::tools::result::ToolResult;

    #[test]
    fn from_is_refused_beside_any_section_but_lint_and_queue() {
        for section in [None, Some(Section::Issues), Some(Section::Anchors)] {
            let refused = check_cursor(section, Some("d1")).unwrap_err();

            let text: Value = serde_json::from_str(ToolResult::refusal(&refused).text()).unwrap();
            assert_eq!(text["error"]["field"], "from", "{text}");
        }
        for section in [Section::Lint, Section::Queue] {
            assert!(check_cursor(Some(section), Some("d1")).is_ok());
        }
    }
}
