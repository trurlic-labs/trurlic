//! The `status` tool: its spec, its arguments, and the handler that draws
//! each section asked for from the graph and fits the report to the
//! budget.

use crate::store::limits::{MAX_LISTED_NAME_BYTES, MAX_ORIGIN_BYTES};
use crate::store::{ProjectState, Store};
use crate::tools::message::Message;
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
use super::queue::queue;
use super::report::Report;
use super::rules::rules;
use super::section::{SECTIONS, Section};
use crate::tools::part::Listed;

pub(crate) static STATUS: ToolSpec<StatusArgs, Report> = ToolSpec {
    name: "status",
    title: "Status",
    description: DESCRIPTION,
    destructive: Destructive::No,
    access: Access::Read(status),
};

const DESCRIPTION: &str = "The decision graph at a glance: its counts, the `[quality]` rules (counted), its \
validation issues, what a shared graph's history lacks, the decisions of each component, \
and `lint`: each rule of the quality bar a stored decision breaks, the decisions with only \
file anchors, and the best pairs of likely duplicate decisions, counted by kind. The call \
judges the bar's limits and compares no pair. `section: \"lint\"` also compares the pairs \
within a work bound (`counts.lint.pairs`) and judges the bar's patterns, `warn` ones too, \
by decision name within a byte bound (`counts.lint.patterns.next`: where `from` reads on). \
A list past the budget gives `omitted` and `more`, where the rest is; `section` gives one \
section the whole budget. `origin` narrows counts and findings to its decisions. `section: \
\"anchors\"` alone reads the code tree: the anchors unresolved here (stale or pending; see \
`trurlic check`), malformed, not_test (a proof's test is none), ambiguous, unverified (an \
unread file or test) or weak (a bare name ten or more files define), each with its `part`, \
`anchor` or `proof`. `section: \"queue\"` alone: the proposed decisions in the owner's \
order, totals by flag and origin, paged by `from`. `section: \"rules\"` alone reads the \
code tree: each decision a rule holds, the result of its governing rule and apart a \
revised one (`broken`, by offending name; `unresolved_entry`; `undecided`, by name; `held`) \
and its `check` severity, paged by `from`. A rule reads each `cfg` branch and target \
apart, no file no resolver reads. It misses macro output, `self`/`super` in \
`macro_rules!`, 2015 paths, methods, fields, the target-to-library link and registry \
crates; reads a value a `use` binds outside the crate or file as a type, falsely held \
where a glob or outer scope binds it as one; and reads past an outside glob or a block \
macro's `use`: either may break, never hold. `section: \"decision\"` with `name`: that \
decision whole with its edges and anchors; `truncated` names each cut \
past the budget, the file holding all.";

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
                "Narrow to this origin, in the graph as it stands: the counts and findings to \
                 the decisions whose `origin`, the change that last wrote their text, is this; \
                 the queue and `accepted_changes` to what waits for the owner under it, a \
                 removal under its own, as `accept` asks it. `review`'s `origin` lists what \
                 the change did instead.",
                &Text {
                    max_bytes: MAX_ORIGIN_BYTES,
                },
            ),
            from: fields.optional(
                "from",
                "With `section: \"lint\"`: the quality findings of the decisions named this \
                 or after, the `[quality]` patterns reading on from here: a previous call's \
                 `counts.lint.patterns.next`. A call with it compares no likely duplicate pair. \
                 With `section: \"queue\"`: the queue from this decision on, a previous call's \
                 `counts.queue.next`. With `section: \"rules\"`: the decisions named this or \
                 after, a previous call's `counts.rules.next`.",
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
        rules: None,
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
    Rules {
        from: Option<&'a str>,
    },
    Decision {
        name: &'a str,
    },
}

/// What `arguments` ask for. Refused: `from` beside a section that does
/// not read on from a decision, as `lint`, `queue` and `rules` alone do;
/// `name` beside any section but `decision`, and `decision` without
/// `name`.
fn asked(arguments: &StatusArgs) -> Outcome<Asked<'_>> {
    let from = arguments.from.as_deref();
    let asked = match (arguments.section, arguments.name.as_deref()) {
        (Some(Section::Lint), None) => Asked::Lint { from },
        (Some(Section::Queue), None) => Asked::Queue { from },
        (Some(Section::Rules), None) => Asked::Rules { from },
        (Some(Section::Anchors), None) => Asked::Anchors,
        (Some(Section::Decision), Some(name)) => Asked::Decision { name },
        (Some(Section::Issues | Section::History | Section::Components) | None, None) => {
            Asked::Report
        }
        (Some(Section::Decision), None) => {
            let message = Message::default()
                .given("section", "decision")
                .text(" shows the decision ")
                .argument("name")
                .text(" names: give it");
            return Err(ToolError::invalid("name", message));
        }
        (
            Some(
                Section::Issues
                | Section::History
                | Section::Components
                | Section::Lint
                | Section::Anchors
                | Section::Queue
                | Section::Rules,
            )
            | None,
            Some(_),
        ) => {
            let message = Message::default()
                .argument("name")
                .text(" names the decision ")
                .given("section", "decision")
                .text(" shows: give it with that section");
            return Err(ToolError::invalid("name", message));
        }
    };
    check_from(asked, from)
}

/// `asked`, refused when `from` is given beside a section that pages from
/// no decision.
fn check_from<'a>(asked: Asked<'a>, from: Option<&str>) -> Outcome<Asked<'a>> {
    match (asked, from) {
        (Asked::Lint { .. } | Asked::Queue { .. } | Asked::Rules { .. }, _) | (_, None) => {
            Ok(asked)
        }
        (Asked::Report | Asked::Anchors | Asked::Decision { .. }, Some(_)) => {
            let message = Message::default()
                .argument("from")
                .text(" reads on from a decision, which only ")
                .given("section", "lint")
                .text(", ")
                .given("section", "queue")
                .text(" and ")
                .given("section", "rules")
                .text(" page: give it with one of them");
            Err(ToolError::invalid("from", message))
        }
    }
}

/// Put into `items` and `counts` the section `asked` names when it is one
/// no other call holds: `anchors` and `rules`, which read every source
/// file of the tree, `queue` and `rules`, which page from `from`, and
/// `decision`, the one `name` names; `origin` narrows all but `decision`.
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
        Asked::Rules { from } => {
            let (listed, rule_counts) = rules(store, state, origin, from);
            counts.rules = Some(rule_counts);
            items.rules = Some(listed);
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
    fn from_is_refused_beside_any_section_but_lint_queue_and_rules() {
        let sections = [None, Some(Section::Issues), Some(Section::Anchors)];
        for section in sections {
            assert_eq!(refused(&arguments(section, Some("d1"), None)), "from");
        }
        let decision = arguments(Some(Section::Decision), Some("d1"), Some("d1"));
        assert_eq!(refused(&decision), "from");
        for section in [Section::Lint, Section::Queue, Section::Rules] {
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
