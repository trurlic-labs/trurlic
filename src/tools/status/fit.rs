//! The fitting of a `status` report to the result budget: the report is
//! measured with no item shown, then each section keeps the leading items
//! that fit beside the rest of it, a kind of the `lint` section each
//! fitted on its own, and counts what it leaves out. The queue and the
//! rules, sections asked alone, are paged by decision ([`Listed::page`]).

use crate::budget::{self, MAX_TOOL_RESULT_BYTES, Shrinkable};
use crate::lint::anchors::Unasked;
use crate::store::{ProjectState, Store};
use crate::tools::spec::{Output, to_value};
use crate::tools::truncate::json_len;

use super::anchors::AnchorItem;
use super::components::ComponentItem;
use super::counts::{Counts, quality_counts};
use super::decision::WholeDecision;
use super::history::HistoryItem;
use super::issues::IssueItem;
use super::lint::{self, LintItem, LintItems, LintKind};
use super::part::{Listed, Part};
use super::queue::Queue;
use super::report::Report;
use super::rules::{self, RulesItem};
use super::section::Section;

/// The bytes a report keeps, beyond its frame, for the `truncated`
/// notice of a cut, which no report needs unless its frame alone, its
/// paths, fills the budget.
const NOTICE_BYTES: usize = 64;

/// The items of each section asked for, before the budget cuts them; the
/// `lint` section's by kind, each kind fitted on its own, so a long kind
/// does not crowd out a short one.
pub(super) struct Items<'s> {
    pub(super) issues: Option<Listed<IssueItem>>,
    pub(super) history: Option<Listed<HistoryItem>>,
    pub(super) components: Option<Listed<ComponentItem>>,
    pub(super) lint: Option<LintItems<'s>>,
    pub(super) anchors: Option<Listed<AnchorItem<Unasked>>>,
    /// Asked alone, and paged in the room the report leaves.
    pub(super) queue: Option<Queue>,
    /// Asked alone, and paged in the room the report leaves.
    pub(super) rules: Option<Listed<RulesItem>>,
    /// One decision, its dependents fitted beside the rest of it; past
    /// the budget, cut as any tool result is.
    pub(super) decision: Option<WholeDecision>,
}

/// The report of `items` with no item shown: what [`fill`] measures.
pub(super) fn frame(
    store: &Store,
    state: &ProjectState,
    counts: Counts,
    items: &Items<'_>,
) -> Report {
    let local = store.is_local();
    Report {
        // clone: the report outlives the state it reads.
        project: state.project.name.clone(),
        placement: state.project.placement,
        graph: (!local).then(|| store.root().display().to_string()),
        code_root: (!local).then(|| store.code_root().display().to_string()),
        counts,
        quality: quality_counts(&state.project.quality),
        issues: items.issues.as_ref().map(Listed::frame),
        history: items.history.as_ref().map(Listed::frame),
        components: items.components.as_ref().map(Listed::frame),
        lint: items.lint.as_ref().map(|lint| lint_frame(&lint.kinds)),
        anchors: items.anchors.as_ref().map(Listed::frame),
        queue: items.queue.as_ref().map(Queue::frame),
        rules: items.rules.as_ref().map(Listed::frame),
        decision: None,
    }
}

/// The `lint` section of `kinds` with none of its items shown.
fn lint_frame(kinds: &[(LintKind, Listed<LintItem>)]) -> Part<LintItem> {
    Part {
        total: kinds.iter().map(|(_, listed)| listed.total).sum(),
        items: Vec::new(),
        omitted: 0,
        more: None,
    }
}

/// Put into `report`, whose sections hold no item yet, each section's
/// leading items that fit the budget beside the rest of it.
pub(super) fn fill(report: &mut Report, items: Items<'_>) {
    let sizes = sizes(&items);
    let Items {
        issues,
        history,
        components,
        lint,
        anchors,
        queue,
        rules,
        decision,
    } = items;
    let reserve = lint.as_ref().map_or(0, LintItems::reserve)
        + queue.as_ref().map_or(0, Queue::reserve)
        + rules
            .as_ref()
            .map_or(0, |rules| rules.next_reserve(|item| &item.decision));
    let fixed = json_len(&to_value(&*report)) + NOTICE_BYTES + reserve;
    let level = budget::level(&sizes, fixed, MAX_TOOL_RESULT_BYTES).unwrap_or(0);
    report.issues = issues.map(|items| Sizes::part(&sizes, Slot::Issues, items, level));
    report.history = history.map(|items| Sizes::part(&sizes, Slot::History, items, level));
    report.components = components.map(|items| Sizes::part(&sizes, Slot::Components, items, level));
    report.anchors = anchors.map(|items| Sizes::part(&sizes, Slot::Anchors, items, level));
    report.decision = decision.map(|mut decision| {
        decision.fit_dependents(fixed);
        decision
    });
    report.queue = queue.map(|queue| {
        let room = MAX_TOOL_RESULT_BYTES.saturating_sub(fixed + note(Section::Queue));
        queue.page(room, report.counts.queue.as_mut())
    });
    report.rules = rules.map(|rules| {
        let room = MAX_TOOL_RESULT_BYTES.saturating_sub(fixed + note(Section::Rules));
        rules::page(rules, room, report.counts.rules.as_mut())
    });
    report.lint = lint.map(|lint| {
        let fit = |kind, listed| Sizes::part(&sizes, Slot::Lint(kind), listed, level);
        lint::fitted(lint, fit, report.counts.lint.as_mut())
    });
}

/// The sizes of each section `items` holds, a kind of the `lint` section
/// each apart.
fn sizes(items: &Items<'_>) -> Vec<Sizes> {
    let mut sizes: Vec<Sizes> = [
        items.issues.as_ref().map(|l| Sizes::of(Slot::Issues, l)),
        items.history.as_ref().map(|l| Sizes::of(Slot::History, l)),
        items
            .components
            .as_ref()
            .map(|l| Sizes::of(Slot::Components, l)),
        items.anchors.as_ref().map(|l| Sizes::of(Slot::Anchors, l)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let kinds = items.lint.iter().flat_map(|lint| &lint.kinds);
    sizes.extend(kinds.map(|(kind, listed)| Sizes::of(Slot::Lint(*kind), listed)));
    sizes
}

/// What [`Sizes`] measures: a section, or one kind of the `lint` section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Issues,
    History,
    Components,
    Lint(LintKind),
    Anchors,
}

impl Slot {
    const fn section(self) -> Section {
        match self {
            Self::Issues => Section::Issues,
            Self::History => Section::History,
            Self::Components => Section::Components,
            Self::Lint(_) => Section::Lint,
            Self::Anchors => Section::Anchors,
        }
    }
}

/// The bytes of the note of what a part of `section` leaves out:
/// `,"omitted":N,"more":"..."`, N at most 20 digits.
fn note(section: Section) -> usize {
    41 + section.more().len()
}

/// The sizes of a section's items as JSON: what [`budget::level`] cuts.
struct Sizes {
    slot: Slot,
    /// The bytes of the first `k + 1` items with the commas between them.
    ends: Vec<usize>,
    /// Whether the section has items beyond those given, so that even
    /// whole it carries the note of what it leaves out.
    beyond: bool,
}

impl Sizes {
    fn of<T: Output>(slot: Slot, listed: &Listed<T>) -> Self {
        let mut ends = Vec::with_capacity(listed.items.len());
        let mut end = 0usize;
        for (index, item) in listed.items.iter().enumerate() {
            end = end
                .saturating_add(usize::from(index > 0))
                .saturating_add(json_len(&to_value(item)));
            ends.push(end);
        }
        Self {
            slot,
            ends,
            beyond: listed.total > listed.items.len(),
        }
    }

    /// The items of `slot` kept at `level`, with the count of the rest.
    fn part<T>(all: &[Self], slot: Slot, listed: Listed<T>, level: usize) -> Part<T> {
        listed.cut(Self::kept(all, slot, level), slot.section().more())
    }

    /// How many of `slot`'s items `level` keeps; `None` when it keeps
    /// every one.
    fn kept(all: &[Self], slot: Slot, level: usize) -> Option<usize> {
        all.iter()
            .find(|sizes| sizes.slot == slot)
            .and_then(|sizes| budget::limit(sizes, level).map(|limit| sizes.count_within(limit)))
    }

    fn count_within(&self, limit: usize) -> usize {
        self.ends.partition_point(|&end| end <= limit)
    }
}

impl Shrinkable for Sizes {
    fn full(&self) -> usize {
        let items = self.ends.last().copied().unwrap_or(0);
        if self.beyond {
            items.saturating_add(self.note())
        } else {
            items
        }
    }

    fn note(&self) -> usize {
        note(self.slot.section())
    }

    fn kept(&self, limit: usize) -> usize {
        self.count_within(limit)
            .checked_sub(1)
            .and_then(|last| self.ends.get(last))
            .copied()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> ComponentItem {
        ComponentItem {
            name: name.into(),
            decisions: 0,
            proposed: 0,
        }
    }

    /// A section keeps the prefix of its items the level allows, and
    /// counts the rest with where to find them.
    #[test]
    fn a_cut_section_keeps_a_prefix_and_counts_the_rest() {
        let items = Listed::all((0..100).map(|i| item(&format!("c{i:02}"))));
        let sizes = [Sizes::of(Slot::Components, &items)];
        let whole = sizes[0].full();
        let level = budget::level(&sizes, 0, whole / 2).unwrap();

        let part = Sizes::part(&sizes, Slot::Components, items, level);

        assert_eq!(part.total, 100);
        assert!(part.items.len() < 50, "{}", part.items.len());
        assert_eq!(part.omitted, 100 - part.items.len());
        assert_eq!(part.items[0].name, "c00");
        assert_eq!(part.more, Some(Section::Components.more()));
        let one = Listed::all([item("c00")]);
        let fits = Sizes::part(&sizes, Slot::Components, one, whole);
        assert_eq!((fits.omitted, fits.more), (0, None));
    }

    /// A ranked section given its best items out of more counts the rest
    /// even when every given item fits, and its size holds that note.
    #[test]
    fn a_ranked_section_counts_what_its_selection_left_out() {
        let best = Listed {
            total: 1000,
            items: vec![item("c00"), item("c01")],
        };
        let sizes = Sizes::of(Slot::Lint(LintKind::Duplicate), &best);
        assert_eq!(sizes.full(), sizes.ends[1] + sizes.note());

        let part = Sizes::part(
            &[sizes],
            Slot::Lint(LintKind::Duplicate),
            best,
            MAX_TOOL_RESULT_BYTES,
        );

        assert_eq!((part.total, part.items.len(), part.omitted), (1000, 2, 998));
        assert_eq!(part.more, Some(Section::Lint.more()));
    }
}
