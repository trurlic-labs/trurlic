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
use super::decision::whole;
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
there, comparing no pair. Each list fits the result budget; one that leaves items out gives \
`omitted` and `more`, which says where the rest is. `section` returns one section \
with the whole budget. `origin` narrows the counts and the findings to the decisions \
recorded under it. `section: \"anchors\"` alone reads the code tree: the anchors that do \
not resolve here (unresolved: stale or pending, which `trurlic check` tells apart), are \
malformed, ambiguous, of a file no resolver reads (unverified), or are one name, not the \
whole path of what it names, that ten or more files define (weak). \
`section: \"queue\"` alone: the proposed decisions in the order the owner answers them, \
with their totals by flag and origin, paged by `from`. `section: \"decision\"` with \
`name`: that decision whole, its edges, anchors and likely duplicates; past the budget it is \
cut, `truncated` naming each cut, its file under .trurlic/decisions/ holding the whole. \
Where the graph sits in the project's git is reported by `trurlic check`.";

/// The arguments of `status`, and the flags of `trurlic status`.
#[derive(Debug)]
pub(crate) struct StatusArgs {
    pub(super) section: Option<Section>,
    pub(super) origin: Option<String>,
    pub(super) from: Option<String>,
    pub(super) name: Option<String>,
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
            name: fields.optional(
                "name",
                "With `section: \"decision\"`, which needs it: the decision to show whole.",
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
    let asked = asked(&arguments)?;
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
        decision: None,
    };
    alone(store, state, asked, origin, (&mut items, &mut counts))?;
    let mut report = frame(store, state, counts, &items);
    fill(&mut report, items);
    Ok(report)
}

/// What a call asks for beyond the default report: a section with what
/// only it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked<'a> {
    /// The default report, or one of its sections that takes nothing more.
    Report,
    Lint {
        from: Option<&'a str>,
    },
    Anchors,
    Queue {
        from: Option<&'a str>,
    },
    Decision {
        name: &'a str,
    },
}

/// What `arguments` ask for. Refused: `from` beside a section that does
/// not read on from a decision, `lint` and `queue` alone do; `name` beside
/// any section but `decision`, and `decision` without `name`.
fn asked(arguments: &StatusArgs) -> Outcome<Asked<'_>> {
    let from = arguments.from.as_deref();
    let asked = match (arguments.section, arguments.name.as_deref()) {
        (Some(Section::Lint), None) => Asked::Lint { from },
        (Some(Section::Queue), None) => Asked::Queue { from },
        (Some(Section::Anchors), None) => Asked::Anchors,
        (Some(Section::Decision), Some(name)) => Asked::Decision { name },
        (Some(Section::Issues | Section::History | Section::Components) | None, None) => {
            Asked::Report
        }
        (Some(Section::Decision), None) => {
            let message = "`section: \"decision\"` shows the decision `name` names: give it";
            return Err(ToolError::invalid("name", message));
        }
        (
            Some(
                Section::Issues
                | Section::History
                | Section::Components
                | Section::Lint
                | Section::Anchors
                | Section::Queue,
            )
            | None,
            Some(_),
        ) => {
            let message = "`name` names the decision `section: \"decision\"` shows: give it with \
                           that section";
            return Err(ToolError::invalid("name", message));
        }
    };
    match (asked, from) {
        (Asked::Lint { .. } | Asked::Queue { .. }, _) | (_, None) => Ok(asked),
        (Asked::Report | Asked::Anchors | Asked::Decision { .. }, Some(_)) => {
            Err(ToolError::invalid(
                "from",
                "`from` reads on from a decision, which only `section: \"lint\"` and `section: \
                 \"queue\"` page: give it with one of them",
            ))
        }
    }
}

/// Put into `items` and `counts` the section `asked` names when it is one
/// no other call holds: `anchors`, which reads every source file of the
/// tree, `queue`, which pages from `from`, and `decision`, the one `name`
/// names; `origin` narrows the first two.
fn alone(
    store: &Store,
    state: &ProjectState,
    asked: Asked<'_>,
    origin: Option<&str>,
    (items, counts): (&mut Items<'_>, &mut Counts),
) -> Outcome<()> {
    match asked {
        Asked::Anchors => {
            let (found, anchor_counts) = anchor_section(store, state, origin);
            counts.anchors = Some(anchor_counts);
            items.anchors = Some(Listed::all(found));
        }
        Asked::Queue { from } => {
            let (listed, queue_counts) = queue(state, origin, from)?;
            counts.queue = Some(queue_counts);
            items.queue = Some(listed);
        }
        Asked::Decision { name } => items.decision = Some(whole(store, state, name)?),
        // Sections of the default report.
        Asked::Report | Asked::Lint { .. } => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::tools::result::ToolResult;

    fn arguments(section: Option<Section>, from: Option<&str>, name: Option<&str>) -> StatusArgs {
        StatusArgs {
            section,
            origin: None,
            from: from.map(str::to_owned),
            name: name.map(str::to_owned),
        }
    }

    /// The field a refusal of `arguments` names.
    fn refused(arguments: &StatusArgs) -> Value {
        let refused = asked(arguments).unwrap_err();
        let text: Value = serde_json::from_str(ToolResult::refusal(&refused).text()).unwrap();
        text["error"]["field"].clone()
    }

    #[test]
    fn from_is_refused_beside_any_section_but_lint_and_queue() {
        let sections = [None, Some(Section::Issues), Some(Section::Anchors)];
        for section in sections {
            assert_eq!(refused(&arguments(section, Some("d1"), None)), "from");
        }
        let decision = arguments(Some(Section::Decision), Some("d1"), Some("d1"));
        assert_eq!(refused(&decision), "from");
        for section in [Section::Lint, Section::Queue] {
            assert!(asked(&arguments(Some(section), Some("d1"), None)).is_ok());
        }
    }

    #[test]
    fn name_goes_with_the_decision_section_alone_and_it_needs_one() {
        assert_eq!(
            refused(&arguments(Some(Section::Decision), None, None)),
            "name"
        );
        for section in [None, Some(Section::Queue), Some(Section::Issues)] {
            assert_eq!(refused(&arguments(section, None, Some("d1"))), "name");
        }
        let decision = arguments(Some(Section::Decision), None, Some("d1"));
        assert_eq!(asked(&decision).unwrap(), Asked::Decision { name: "d1" });
    }
}
