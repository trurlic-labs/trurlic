//! The report of `review` within the result budget. Every item is made to
//! fit a page alone ([`Fitted`]): its lists shortened from their ends with
//! a count of the entries left out, then its texts cut. A call with no
//! `section` serves the decisions touched and the accepted decisions
//! changed first, within [`FIRST_SHARE`], each touched one cut to
//! [`MAX_TOUCHED_BYTES`] so that the first is listed whatever else the
//! change holds; the other sections share the rest at one level of bytes
//! ([`budget::level`]), each part naming the call that lists the rest. A
//! call with `section` lists that section's items from a position through
//! the crate's one paging ([`page_from`]), naming in `next` the first it
//! leaves out and in `too_large` one no page holds.
//! `trurlic review --json --full` lists every item, unfitted.

use crate::budget::{self, MAX_TOOL_RESULT_BYTES};
use crate::lint::Severity;
use crate::tools::paging::{Entries, Shortened, cut_to_fit, page_from, shortened};
use crate::tools::part::{Listed, Part, Sizes, note};
use crate::tools::spec::tool::Outcome;
use crate::tools::spec::{Output, to_value};
use crate::tools::status::{AnchorItem, RulesItem};
use crate::tools::truncate::json_len;

use super::args::Section;
use super::code::{CoverageReport, HunkItem, UncoveredItem};
use super::report::{
    AcceptedItem, DependentItem, FileItem, QueueCounts, Report, RevisionItem, Summary, TouchedItem,
};

/// The bytes of a report with no `section` that the decisions touched and
/// the accepted decisions changed are served from before any other
/// section, as they are what a review is for; the rest shares what is
/// left, so the rules and the anchors are never crowded out.
const FIRST_SHARE: usize = MAX_TOOL_RESULT_BYTES / 2;

/// The most bytes one decision touched takes of a report with no
/// `section`, its note of what is left out included: half the first share,
/// which the level of the two sections served first never falls under, so
/// the first touched is listed beside any accepted change.
const MAX_TOUCHED_BYTES: usize = FIRST_SHARE / 2;

/// How a report is fitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fit {
    /// Within the result budget.
    Budget,
    /// Every item, unfitted: the CLI's alone.
    Full,
}

/// The items of every section, before the budget cuts them.
pub(super) struct Items {
    pub(super) accepted_changes: Vec<AcceptedItem>,
    pub(super) files: Vec<FileItem>,
    pub(super) rules: Vec<RulesItem>,
    pub(super) anchors: Vec<AnchorItem<Severity>>,
    pub(super) touched: Vec<TouchedItem>,
    pub(super) interdiff: Vec<RevisionItem>,
    pub(super) nearby: Vec<TouchedItem>,
    pub(super) dependents: Vec<DependentItem>,
    pub(super) coverage: Vec<UncoveredItem>,
    pub(super) hunks: Option<Vec<HunkItem>>,
    pub(super) queue: QueueCounts,
}

impl Section {
    /// Where the items a part leaves out are.
    const fn more(self) -> &'static str {
        match self {
            Self::Accepted => "the same call with `section: \"accepted_changes\"` lists them",
            Self::Files => "the same call with `section: \"files\"` lists them",
            Self::Rules => "the same call with `section: \"rules\"` lists them",
            Self::Anchors => "the same call with `section: \"anchors\"` lists them",
            Self::Touched => "the same call with `section: \"touched\"` lists them",
            Self::Interdiff => "the same call with `section: \"interdiff\"` lists them",
            Self::Nearby => "the same call with `section: \"nearby\"` lists them",
            Self::Dependents => "the same call with `section: \"dependents\"` lists them",
            Self::Coverage => "the same call with `section: \"coverage\"` lists them",
            Self::Hunks => "the same call with `from_position` set to `next` lists them",
        }
    }
}

/// An item of a section, made to fit a page alone.
pub(super) trait Fitted: Output + Sized {
    /// Itself cut toward `room` bytes, as far as its lists and texts allow.
    fn shortened(self, room: usize) -> Self;
}

/// `item` within `room` bytes, or `None` where it passes them even cut.
fn fitted<T: Fitted>(item: T, room: usize) -> Option<T> {
    let item = item.shortened(room);
    (bytes(&item) <= room).then_some(item)
}

fn bytes<T: Output>(item: &T) -> usize {
    json_len(&to_value(item))
}

impl Fitted for AcceptedItem {
    fn shortened(self, room: usize) -> Self {
        cut_to_fit(self, room, Self::texts, bytes)
    }
}

impl AcceptedItem {
    /// The texts a page may cut; never its restore, a command.
    fn texts(&mut self) -> Vec<&mut String> {
        std::iter::once(&mut self.accepted_choice)
            .chain(&mut self.choice)
            .collect()
    }
}

impl Fitted for FileItem {
    /// A path is never cut: one names a file, and its bytes are bounded.
    fn shortened(self, _: usize) -> Self {
        self
    }
}

impl Fitted for RulesItem {
    fn shortened(self, room: usize) -> Self {
        cut_to_fit(self, room, Self::paths, bytes)
    }
}

impl Fitted for AnchorItem<Severity> {
    /// An anchor finding is never cut: its texts are an anchor's and a
    /// decision's names, bounded by the store.
    fn shortened(self, _: usize) -> Self {
        self
    }
}

impl Fitted for TouchedItem {
    fn shortened(self, room: usize) -> Self {
        shortened(self, room, bytes)
    }
}

impl Shortened for TouchedItem {
    fn lists(&mut self) -> Vec<&mut dyn Entries> {
        vec![&mut self.touches, &mut self.alternatives]
    }

    fn omitted(&mut self) -> &mut usize {
        &mut self.omitted
    }

    fn texts(&mut self) -> Vec<&mut String> {
        std::iter::once(&mut self.choice)
            .chain(&mut self.accepted_choice)
            .chain(&mut self.alternatives)
            .collect()
    }
}

impl Fitted for RevisionItem {
    fn shortened(self, room: usize) -> Self {
        shortened(self, room, bytes)
    }
}

impl Shortened for RevisionItem {
    fn lists(&mut self) -> Vec<&mut dyn Entries> {
        vec![
            &mut self.alternatives_added,
            &mut self.alternatives_removed,
            &mut self.anchors_added,
            &mut self.anchors_removed,
            &mut self.depends_on_added,
            &mut self.depends_on_removed,
        ]
    }

    fn omitted(&mut self) -> &mut usize {
        &mut self.omitted
    }

    fn texts(&mut self) -> Vec<&mut String> {
        [&mut self.choice, &mut self.choice_before]
            .into_iter()
            .flatten()
            .collect()
    }
}

impl Fitted for DependentItem {
    fn shortened(self, room: usize) -> Self {
        cut_to_fit(self, room, Self::texts, bytes)
    }
}

impl DependentItem {
    fn texts(&mut self) -> Vec<&mut String> {
        vec![&mut self.choice]
    }
}

impl Fitted for UncoveredItem {
    fn shortened(self, room: usize) -> Self {
        shortened(self, room, bytes)
    }
}

impl Shortened for UncoveredItem {
    fn lists(&mut self) -> Vec<&mut dyn Entries> {
        vec![&mut self.definitions]
    }

    fn omitted(&mut self) -> &mut usize {
        &mut self.omitted
    }
}

impl Fitted for HunkItem {
    fn shortened(self, room: usize) -> Self {
        shortened(self, room, bytes)
    }
}

impl Shortened for HunkItem {
    fn lists(&mut self) -> Vec<&mut dyn Entries> {
        vec![&mut self.uncovered]
    }

    fn omitted(&mut self) -> &mut usize {
        &mut self.omitted
    }
}

/// What a review found of a change, before it is fitted: the summary, the
/// items of each section and the coverage's counts.
pub(super) struct Judged {
    pub(super) summary: Summary,
    pub(super) items: Items,
    pub(super) coverage: CoverageReport,
}

/// The report of `judged`, fitted by `fit`: with `section`, that section
/// alone from `from`. Refused: a position past the section's last item.
pub(super) fn fitted_report(
    judged: Judged,
    fit: Fit,
    section: Option<Section>,
    from: Option<usize>,
) -> Outcome<Report> {
    let Judged {
        summary,
        items,
        coverage,
    } = judged;
    let mut report = Report {
        summary,
        accepted_changes: None,
        files: None,
        rules: None,
        anchors: None,
        touched: None,
        interdiff: None,
        nearby: None,
        dependents: None,
        coverage: None,
        hunks: None,
        queue: None,
        next: None,
        too_large: None,
    };
    match (fit, section) {
        (Fit::Full, _) => whole(&mut report, items, coverage),
        (Fit::Budget, None) => budgeted(&mut report, items, coverage),
        (Fit::Budget, Some(section)) => alone(&mut report, items, coverage, section, from)?,
    }
    Ok(report)
}

/// Every item of every section.
fn whole(report: &mut Report, items: Items, mut coverage: CoverageReport) {
    report.accepted_changes = Some(all(items.accepted_changes, Section::Accepted));
    report.files = Some(all(items.files, Section::Files));
    report.rules = Some(all(items.rules, Section::Rules));
    report.anchors = Some(all(items.anchors, Section::Anchors));
    report.touched = Some(all(items.touched, Section::Touched));
    report.interdiff = Some(all(items.interdiff, Section::Interdiff));
    report.nearby = Some(all(items.nearby, Section::Nearby));
    report.dependents = Some(all(items.dependents, Section::Dependents));
    coverage.files = all(items.coverage, Section::Coverage);
    report.coverage = Some(coverage);
    report.hunks = items.hunks.map(|hunks| all(hunks, Section::Hunks));
    report.queue = Some(items.queue);
}

/// Every one of `items`, the items of `section`.
fn all<T>(items: Vec<T>, section: Section) -> Part<T> {
    Listed::all(items).cut(None, section.more())
}

/// The leading items of `accepted` and `touched`, at one level within
/// [`FIRST_SHARE`], each touched decision first cut to fit
/// [`MAX_TOUCHED_BYTES`].
fn served_first(report: &mut Report, accepted: Vec<AcceptedItem>, touched: Vec<TouchedItem>) {
    let room = MAX_TOUCHED_BYTES.saturating_sub(note(Section::Touched.more()));
    let touched = touched.into_iter().map(|item| item.shortened(room));
    let accepted = Listed::all(accepted);
    let touched = Listed::all(touched);
    let first = [
        sizes(Section::Accepted, &accepted),
        sizes(Section::Touched, &touched),
    ];
    let level = budget::level(&first, 0, FIRST_SHARE).unwrap_or(0);
    report.accepted_changes = Some(Sizes::part(&first, Section::Accepted, accepted, level));
    report.touched = Some(Sizes::part(&first, Section::Touched, touched, level));
}

/// The leading items of every section but the hunks: the touched and the
/// accepted changes at one level within [`FIRST_SHARE`], then the others
/// at one level within what is left.
fn budgeted(report: &mut Report, items: Items, mut coverage: CoverageReport) {
    served_first(report, items.accepted_changes, items.touched);
    let files = Listed::all(items.files);
    let rules = Listed::all(items.rules);
    let anchors = Listed::all(items.anchors);
    let interdiff = Listed::all(items.interdiff);
    let nearby = Listed::all(items.nearby);
    let dependents = Listed::all(items.dependents);
    let uncovered = Listed::all(items.coverage);
    let rest = [
        sizes(Section::Files, &files),
        sizes(Section::Rules, &rules),
        sizes(Section::Anchors, &anchors),
        sizes(Section::Interdiff, &interdiff),
        sizes(Section::Nearby, &nearby),
        sizes(Section::Dependents, &dependents),
        sizes(Section::Coverage, &uncovered),
    ];
    report.files = Some(files.frame());
    report.rules = Some(rules.frame());
    report.anchors = Some(anchors.frame());
    report.interdiff = Some(interdiff.frame());
    report.nearby = Some(nearby.frame());
    report.dependents = Some(dependents.frame());
    coverage.files = uncovered.frame();
    report.coverage = Some(coverage);
    report.queue = Some(items.queue);
    let fixed = bytes(&*report);
    let level = budget::level(&rest, fixed, MAX_TOOL_RESULT_BYTES).unwrap_or(0);
    report.files = Some(Sizes::part(&rest, Section::Files, files, level));
    report.rules = Some(Sizes::part(&rest, Section::Rules, rules, level));
    report.anchors = Some(Sizes::part(&rest, Section::Anchors, anchors, level));
    report.interdiff = Some(Sizes::part(&rest, Section::Interdiff, interdiff, level));
    report.nearby = Some(Sizes::part(&rest, Section::Nearby, nearby, level));
    report.dependents = Some(Sizes::part(&rest, Section::Dependents, dependents, level));
    if let Some(coverage) = &mut report.coverage {
        coverage.files = Sizes::part(&rest, Section::Coverage, uncovered, level);
    }
}

fn sizes<T: Output>(section: Section, listed: &Listed<T>) -> Sizes<Section> {
    Sizes::of(section, section.more(), listed)
}

/// `section` alone, from position `from`, while its items fit the budget
/// beside the summary.
fn alone(
    report: &mut Report,
    items: Items,
    mut coverage: CoverageReport,
    section: Section,
    from: Option<usize>,
) -> Outcome<()> {
    match section {
        Section::Accepted => page(report, items.accepted_changes, from, section, |r, part| {
            r.accepted_changes = Some(part);
        }),
        Section::Files => page(report, items.files, from, section, |r, part| {
            r.files = Some(part);
        }),
        Section::Rules => page(report, items.rules, from, section, |r, part| {
            r.rules = Some(part);
        }),
        Section::Anchors => page(report, items.anchors, from, section, |r, part| {
            r.anchors = Some(part);
        }),
        Section::Touched => page(report, items.touched, from, section, |r, part| {
            r.touched = Some(part);
        }),
        Section::Interdiff => page(report, items.interdiff, from, section, |r, part| {
            r.interdiff = Some(part);
        }),
        Section::Nearby => page(report, items.nearby, from, section, |r, part| {
            r.nearby = Some(part);
        }),
        Section::Dependents => page(report, items.dependents, from, section, |r, part| {
            r.dependents = Some(part);
        }),
        Section::Coverage => {
            coverage.files = Listed::all(Vec::new()).frame();
            report.coverage = Some(coverage);
            page(report, items.coverage, from, section, |r, part| {
                if let Some(coverage) = &mut r.coverage {
                    coverage.files = part;
                }
            })
        }
        Section::Hunks => {
            let hunks = items.hunks.unwrap_or_default();
            page(report, hunks, from, section, |r, part| r.hunks = Some(part))
        }
    }
}

/// The page of `items`, the items of `section`, from position `from`, put
/// in `report` by `place`: the room is what the report leaves with the
/// page's counts at their widest.
fn page<T: Fitted>(
    report: &mut Report,
    items: Vec<T>,
    from: Option<usize>,
    section: Section,
    place: fn(&mut Report, Part<T>),
) -> Outcome<()> {
    let total = items.len();
    let more = section.more();
    let widest = Part {
        total,
        items: Vec::new(),
        omitted: usize::MAX,
        more: Some(more),
    };
    place(report, widest);
    (report.next, report.too_large) = (Some(usize::MAX), Some(usize::MAX));
    let room = MAX_TOOL_RESULT_BYTES.saturating_sub(bytes(&*report));
    let paged = page_from(items, from, room, fitted, |item, previous| {
        bytes(item) + usize::from(previous.is_some())
    })?;
    let omitted = total - paged.listed.len();
    let part = Part {
        total,
        items: paged.listed,
        omitted,
        more: (omitted > 0).then_some(more),
    };
    place(report, part);
    report.next = paged.next;
    report.too_large = (paged.too_large > 0).then_some(paged.too_large);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::StatusName;
    use crate::tools::result::ToolResult;
    use crate::tools::review::code::{DefinitionItem, RunItem};
    use crate::tools::review::report::TouchItem;
    use crate::tools::status::GroupCounts;

    fn summary() -> Summary {
        Summary {
            compared: "work_tree",
            base: Some("0".repeat(40)),
            at_head: true,
            changed: 1,
            graph_files: 0,
            unread_paths: 0,
            interdiff_read: true,
            interdiff_cause: None,
            graph_since: None,
            history_cut: false,
            decisions_today: false,
        }
    }

    fn counts() -> CoverageReport {
        CoverageReport {
            definitions: 0,
            uncovered: 0,
            test_definitions: 0,
            outside: 0,
            not_code: 0,
            unindexed: 0,
            path_dependency: 0,
            passed_over: 0,
            files: Listed::all(Vec::new()).frame(),
        }
    }

    /// A decision touched through `anchors` symbol anchors on paths of
    /// `path` bytes, its texts of `text` bytes.
    fn touched(name: usize, anchors: usize, path: usize, text: usize) -> TouchedItem {
        let touch = |at: usize| TouchItem {
            anchor: format!("{}{at}.rs::f", "p".repeat(path)),
            proof: false,
            how: "code_changed",
            cause: None,
            was: None,
            now: None,
            paths: None,
        };
        TouchedItem {
            decision: format!("decision-{name}"),
            status: StatusName::Accepted,
            revised: false,
            asks_first: false,
            removal: false,
            held_by: None,
            origin: None,
            touches: (0..anchors).map(touch).collect(),
            choice: "c".repeat(text),
            accepted_choice: None,
            alternatives: vec!["a".repeat(text); 3],
            omitted: 0,
        }
    }

    /// A file with `definitions` uncovered definitions.
    fn uncovered(name: usize, definitions: usize) -> UncoveredItem {
        let definition = |at: usize| DefinitionItem {
            name: format!("function_{at}"),
            kind: "function",
            first_line: at,
            last_line: at,
            written: true,
        };
        UncoveredItem {
            path: format!("src/file_{name}.rs"),
            added: true,
            outside_lines: 0,
            definitions: (0..definitions).map(definition).collect(),
            omitted: 0,
            unindexed: None,
        }
    }

    fn file(name: usize, path: usize) -> FileItem {
        FileItem {
            path: format!("{}{name}", "f".repeat(path)),
            edit: "modified",
            graph: false,
            unread: false,
        }
    }

    fn accepted(name: usize) -> AcceptedItem {
        AcceptedItem {
            decision: format!("accepted-{name}"),
            origin: None,
            change: "revised",
            accepted_choice: "x".repeat(200),
            choice: Some("y".repeat(200)),
            changed: vec!["choice".to_owned()],
            into: None,
            governs: None,
            commit: None,
            restore: Some(format!("trurlic accept accepted-{name}")),
            answer: Some("reject"),
        }
    }

    fn hunk(runs: usize) -> HunkItem {
        let run = |at: usize| RunItem {
            start: 2 * at + 1,
            count: 1,
        };
        HunkItem {
            start: 1,
            count: 2 * runs,
            uncovered: (0..runs).map(run).collect(),
            omitted: 0,
            left_out: None,
        }
    }

    fn items() -> Items {
        Items {
            accepted_changes: Vec::new(),
            files: Vec::new(),
            rules: Vec::new(),
            anchors: Vec::new(),
            touched: Vec::new(),
            interdiff: Vec::new(),
            nearby: Vec::new(),
            dependents: Vec::new(),
            coverage: Vec::new(),
            hunks: None,
            queue: QueueCounts {
                waiting: 0,
                groups: GroupCounts::default(),
                more: "",
            },
        }
    }

    fn result_bytes(report: &Report) -> usize {
        ToolResult::structured(to_value(report)).text().len()
    }

    fn report(items: Items, section: Option<Section>, from: Option<usize>) -> Report {
        let judged = Judged {
            summary: summary(),
            items,
            coverage: counts(),
        };
        fitted_report(judged, Fit::Budget, section, from).unwrap()
    }

    /// Each page of `section` from the first to the last: every page fits
    /// the budget and lists an item, none is too large, and the walk lists
    /// `total` items.
    fn walk(
        make: impl Fn() -> Items,
        section: Section,
        total: usize,
        listed: fn(&Report) -> usize,
    ) {
        let (mut met, mut from) = (0, None);
        loop {
            let page = report(make(), Some(section), from);
            assert!(result_bytes(&page) <= MAX_TOOL_RESULT_BYTES);
            assert_eq!(page.too_large, None);
            assert!(listed(&page) > 0, "a page from {from:?} listed nothing");
            met += listed(&page);
            let Some(next) = page.next else { break };
            from = Some(next);
        }
        assert_eq!(met, total);
    }

    #[test]
    fn an_item_past_a_page_is_listed_with_its_lists_cut_and_counted() {
        let make = || Items {
            touched: vec![touched(0, 2, 40, 100), touched(1, 100, 400, 100)],
            coverage: vec![uncovered(0, 3_000), uncovered(1, 2)],
            hunks: Some(vec![hunk(4_000), hunk(1)]),
            ..items()
        };

        walk(make, Section::Touched, 2, |page| {
            page.touched.as_ref().map_or(0, |part| part.items.len())
        });
        walk(make, Section::Coverage, 2, |page| {
            let coverage = page.coverage.as_ref();
            coverage.map_or(0, |coverage| coverage.files.items.len())
        });
        walk(make, Section::Hunks, 2, |page| {
            page.hunks.as_ref().map_or(0, |part| part.items.len())
        });
        let page = report(make(), Some(Section::Touched), Some(1));
        let listed = page.touched.map(|part| part.items).unwrap_or_default();
        let large = listed.iter().find(|item| item.decision == "decision-1");
        let large = large.unwrap();
        assert!(large.omitted > 0);
        assert_eq!(large.touches.len() + large.omitted, 100);
    }

    #[test]
    fn with_no_section_the_touched_are_served_first_and_one_is_listed_however_large() {
        let heavy = |listed: Vec<TouchedItem>| Items {
            accepted_changes: (0..40).map(accepted).collect(),
            files: (0..400).map(|at| file(at, 80)).collect(),
            touched: listed,
            coverage: (0..200).map(|at| uncovered(at, 20)).collect(),
            nearby: (0..60).map(|at| touched(at, 2, 40, 140)).collect(),
            ..items()
        };
        let many: Vec<TouchedItem> = (0..30).map(|at| touched(at, 3, 40, 140)).collect();
        let one = vec![touched(0, 100, 400, 2_000)];

        for items in [heavy(many), heavy(one)] {
            let report = report(items, None, None);

            assert!(result_bytes(&report) <= MAX_TOOL_RESULT_BYTES);
            let touched = report.touched.as_ref().unwrap();
            let accepted = report.accepted_changes.as_ref().unwrap();
            assert!(!touched.items.is_empty());
            let first = bytes(touched) + bytes(accepted);
            assert!(first <= FIRST_SHARE, "{first}");
            // More than an even share of the six sections beside them.
            assert!(
                bytes(touched) > MAX_TOOL_RESULT_BYTES / 8,
                "{}",
                bytes(touched)
            );
            assert!(!report.files.as_ref().unwrap().items.is_empty());
        }
    }

    /// Over sections of every size, from empty to past the budget, the
    /// report with no `section` fits the budget.
    #[test]
    fn every_report_with_no_section_fits_the_budget() {
        let mut seed: u64 = 11;
        let mut draw = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            usize::try_from((seed >> 33) % below).unwrap()
        };
        for _ in 0..60 {
            let sizes = [draw(30), draw(300), draw(12), draw(40), draw(20)];
            let [accepted_n, files_n, touched_n, coverage_n, nearby_n] = sizes;
            let listed: Vec<TouchedItem> = (0..touched_n)
                .map(|at| touched(at, draw(120), 300, 200))
                .collect();
            let coverage: Vec<UncoveredItem> =
                (0..coverage_n).map(|at| uncovered(at, draw(500))).collect();
            let items = Items {
                accepted_changes: (0..accepted_n).map(accepted).collect(),
                files: (0..files_n).map(|at| file(at, 60)).collect(),
                touched: listed,
                coverage,
                nearby: (0..nearby_n).map(|at| touched(at, 2, 40, 120)).collect(),
                ..items()
            };

            assert!(result_bytes(&report(items, None, None)) <= MAX_TOOL_RESULT_BYTES);
        }
    }
}
