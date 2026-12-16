//! `trurlic status`: the `status` tool's report for a terminal, a section
//! a line or a block each; one decision whole ([`decision`]) and the rules
//! section ([`rules`]) in files of their own.

mod decision;
mod rules;

use std::path::Path;

use serde_json::{Map, Value};

use crate::Result;
use crate::console::out;
use crate::store::{PROJECT_COMPONENT, Removal, RemovalKind, visible};
use crate::tools::{
    AnchorCounts, ComponentItem, Cut, Group, GroupCounts, LintItem, OriginCount, PairCounts, Part,
    PatternCounts, QualityCounts, QueueCounts, QueueItem, Report, STATUS, ToolError, shell,
};

use super::{Format, answer};
use decision::whole;
pub(super) use rules::ruled;
use rules::rules;

/// The arguments of `status` that `trurlic status` takes as flags.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StatusFlags<'a> {
    pub(crate) section: Option<&'a str>,
    pub(crate) origin: Option<&'a str>,
    pub(crate) from: Option<&'a str>,
    pub(crate) name: Option<&'a str>,
}

/// `trurlic status`: the `status` tool, its arguments given as flags,
/// printed for a terminal or as the tool's JSON. It writes nothing, to
/// the graph's repository neither.
pub(crate) fn status(
    cwd: &Path,
    flags: StatusFlags<'_>,
    format: Format,
) -> std::result::Result<(), ToolError> {
    let mut arguments = Map::new();
    for (key, flag) in [
        ("section", flags.section),
        ("origin", flags.origin),
        ("from", flags.from),
        ("name", flags.name),
    ] {
        if let Some(flag) = flag {
            arguments.insert(key.into(), Value::from(flag));
        }
    }
    answer(STATUS.run(cwd, &arguments), format, |report| {
        print(report, flags.origin)
    })
}

fn print(report: &Report, origin: Option<&str>) -> Result<()> {
    let counts = &report.counts;
    let placement = report.placement.as_str();
    out!("project: {} ({placement})", report.project)?;
    if let (Some(graph), Some(code_root)) = (&report.graph, &report.code_root) {
        out!("graph: {graph}")?;
        out!("code root: {code_root}")?;
    }
    out!("components: {}", counts.components)?;
    let under = origin.map_or_else(String::new, |origin| format!(" under `{origin}`"));
    let (all, wide, proposed) = (counts.decisions, counts.project_wide, counts.proposed);
    let (by_rule, by_test, on_trust) = (counts.by_rule, counts.by_test, counts.on_trust);
    out!(
        "decisions{under}: {all} ({wide} project-wide, {proposed} proposed; {by_rule} with a \
         rule, {by_test} with a named test, {on_trust} on trust)"
    )?;
    out!("edges: {}", counts.edges)?;
    let changes = &counts.accepted_changes;
    if changes.revised + changes.removed + changes.merged > 0 {
        out!(
            "accepted, waiting for the owner{under}: {} revised, {} removed, {} merged",
            changes.revised,
            changes.removed,
            changes.merged
        )?;
    }
    quality(&report.quality)?;
    if counts.non_canonical > 0 {
        out!("not in canonical form: {}", counts.non_canonical)?;
    }
    if let Some(components) = &report.components {
        by_component(components)?;
    }
    issues(report)?;
    for finding in report.history.iter().flat_map(|history| &history.items) {
        out!("history: {}", visible(&finding.message))?;
    }
    lint(report)?;
    alone(report, origin)
}

/// The graph's validation issues, their count, then a line each, where it
/// has any.
fn issues(report: &Report) -> Result<()> {
    let Some(issues) = report.issues.as_ref().filter(|issues| issues.total > 0) else {
        return Ok(());
    };
    out!("issues: {}", issues.total)?;
    for issue in &issues.items {
        out!("  {}", visible(&issue.message))?;
    }
    omitted(issues)
}

/// The project-wide decisions on a line of their own, then each component
/// under `by component:`, the head where any is listed.
fn by_component(components: &Part<ComponentItem>) -> Result<()> {
    let (wide, named): (Vec<_>, Vec<_>) = components
        .items
        .iter()
        .partition(|row| row.name == PROJECT_COMPONENT);
    for row in wide {
        out!(
            "project-wide: {} ({} proposed)",
            row.decisions,
            row.proposed
        )?;
    }
    if !named.is_empty() {
        out!("by component:")?;
    }
    for row in named {
        let (name, decisions, proposed) = (&row.name, row.decisions, row.proposed);
        out!("  {name}: {decisions} ({proposed} proposed)")?;
    }
    omitted(components)
}

/// The sections a call gets only by asking for each alone.
fn alone(report: &Report, origin: Option<&str>) -> Result<()> {
    anchors(report)?;
    queue(report, origin)?;
    rules(report, origin)?;
    match &report.decision {
        Some(decision) => whole(decision),
        None => Ok(()),
    }
}

/// The queue, its totals, then a line each, when the report has the
/// section: the totals even with none waiting. The command that reads on
/// keeps the call's `origin`.
fn queue(report: &Report, origin: Option<&str>) -> Result<()> {
    let (Some(section), Some(counts)) = (&report.queue, &report.counts.queue) else {
        return Ok(());
    };
    let QueueCounts {
        accepted,
        groups,
        origins,
        next,
    } = counts;
    out!(
        "queue: {} waiting ({}); {accepted} accepted with nothing waiting",
        section.total,
        by_group(groups),
    )?;
    for item in &section.items {
        queued(item)?;
    }
    if !origins.is_empty() {
        let origins: Vec<String> = origins.iter().map(origin_count).collect();
        out!("  by origin: {}", origins.join(", "))?;
    }
    omitted(section)?;
    read_on("queue", origin, next.as_deref())
}

/// The command that lists `section` on from `next`, the decision a page
/// of it named, with the call's `origin`; nothing when no page follows.
pub(super) fn read_on(section: &str, origin: Option<&str>, next: Option<&str>) -> Result<()> {
    let Some(next) = next else {
        return Ok(());
    };
    let under = origin.map_or_else(String::new, |origin| {
        format!(" --origin {}", shell::word(origin))
    });
    let from = shell::word(next);
    out!("  `trurlic status --section {section}{under} --from {from}` lists on from `{next}`")
}

/// Each group of the queue by its word, with how many of the queue it
/// holds, in the queue's order.
pub(super) fn by_group(groups: &GroupCounts) -> String {
    let counted = Group::ALL.map(|group| format!("{} {}", group_word(group), groups.count(group)));
    counted.join(", ")
}

/// A group of the queue in words.
const fn group_word(group: Group) -> &'static str {
    match group {
        Group::AsksFirst => "ask first",
        Group::Revision => "revision",
        Group::Removal => "removal",
        Group::Proposal => "proposal",
    }
}

/// One item of the queue: its group, beside it a removal that asks first
/// or a revision that does, its name, component, when it was recorded,
/// how many depend on it and its origin, then its choice, beside a
/// revision the accepted choice where it changes it and the fields it
/// changes, beside a removal what it does, then the key the owner's
/// answer names.
fn queued(item: &QueueItem) -> Result<()> {
    let beside = match item.group {
        Group::AsksFirst if item.revised => ", revision",
        Group::Removal if item.asks_first => ", ask first",
        // The flags of every other item are its group's: a revision or a
        // proposal that asks first ranks in `AsksFirst`.
        Group::AsksFirst | Group::Revision | Group::Removal | Group::Proposal => "",
    };
    let flag = format!("{}{beside}", group_word(item.group));
    let origin = item.origin.as_ref().map_or_else(String::new, |origin| {
        format!(", origin `{}`", visible(origin))
    });
    out!(
        "  {flag} `{}` ({}, {}, {} dependent(s){origin}): {}",
        item.decision,
        item.component,
        item.created,
        item.dependent_count,
        visible(&item.choice)
    )?;
    if let Some(accepted) = &item.accepted_choice {
        out!("    accepted: {}", visible(accepted))?;
    }
    if !item.changed.is_empty() {
        out!("    changed: {}", item.changed.join("; "))?;
    }
    if let Some(removal) = &item.removal {
        out!("    {}", removal_text(removal))?;
    }
    out!("    key {}", item.key)
}

/// What a removal that waits for the owner does, in words.
pub(super) fn removal_text(removal: &Removal) -> String {
    match &removal.kind {
        RemovalKind::Merge { into } => format!("removal: merge into `{into}`"),
        RemovalKind::Remove {
            repoint_to: Some(heir),
        } => format!("removal: remove, its dependents pointed at `{heir}`"),
        RemovalKind::Remove { repoint_to: None } => "removal: remove".to_owned(),
    }
}

/// An origin and how many of the queue it holds.
fn origin_count(count: &OriginCount) -> String {
    match &count.origin {
        Some(origin) => format!("`{}` {}", visible(origin), count.proposed),
        None => format!("no origin {}", count.proposed),
    }
}

/// The anchor findings, counted by kind, then a line each, when the
/// report has the section: the count line even with none, so a clean tree
/// is told from one not asked.
fn anchors(report: &Report) -> Result<()> {
    let (Some(section), Some(counts)) = (&report.anchors, &report.counts.anchors) else {
        return Ok(());
    };
    let AnchorCounts {
        unresolved,
        malformed,
        ambiguous,
        unverified,
        not_test,
        weak,
    } = counts;
    out!(
        "anchors: {unresolved} unresolved, {malformed} malformed, {not_test} not a test, \
         {ambiguous} ambiguous, {unverified} unverified, {weak} weak"
    )?;
    for item in &section.items {
        let (kind, anchor, decision) = (item.finding.kind.as_str(), &item.anchor, &item.decision);
        let part = if item.is_proof() { "proof " } else { "" };
        out!(
            "  {kind}: {part}`{anchor}` of `{decision}`: {}",
            visible(&item.finding.cause)
        )?;
    }
    omitted(section)
}

/// The lint section's counts and findings, a line each, when it has any.
fn lint(report: &Report) -> Result<()> {
    let lint_counts = report.counts.lint.as_ref();
    if let Some(patterns) = lint_counts.and_then(|counts| counts.patterns.as_ref()) {
        unjudged(patterns, &report.quality)?;
    }
    if let Some(pairs) = lint_counts.and_then(|counts| counts.pairs.as_ref()) {
        paired(pairs)?;
    }
    let (Some(lint), Some(counts)) = (report.lint.as_ref(), report.counts.lint.as_ref()) else {
        return Ok(());
    };
    if lint.total == 0 {
        return Ok(());
    }
    let duplicates = counts.duplicates.map_or_else(
        || "likely duplicates not compared".to_owned(),
        |count| format!("{count} likely duplicate pair(s)"),
    );
    out!(
        "lint: {} ({duplicates}, {} quality finding(s), {} decision(s) with only file anchors, \
         {} anchored at a symbol with no proof)",
        lint.total,
        counts.quality,
        counts.file_anchors_only,
        counts.expect_proof
    )?;
    for item in &lint.items {
        out!("  {}", finding(item))?;
    }
    omitted(lint)
}

fn finding(item: &LintItem) -> String {
    match item {
        LintItem::Duplicate {
            decision,
            other,
            score,
        } => format!("likely duplicates ({score}): `{decision}` and `{other}`"),
        LintItem::Quality(found) => {
            let (decision, field, level) = (&found.decision, &found.field, found.level.as_str());
            let what = match (&found.limit, found.pattern) {
                (Some(limit), _) => format!(
                    "{}, {} {} against {}",
                    found.rule, limit.measured, limit.unit, limit.bound
                ),
                (None, Some(matched)) => match (matched.index, matched.at) {
                    (index, Some(at)) => {
                        format!("matches `[quality] patterns[{index}]` at byte {at}")
                    }
                    (index, None) => {
                        format!("{}, `[quality] patterns[{index}]`", found.rule)
                    }
                },
                (None, None) => found.rule.to_owned(),
            };
            format!("`{decision}` `{field}`: {what} ({level})")
        }
        LintItem::FileAnchorsOnly { decision } => {
            format!(
                "`{decision}`: only file anchors, none naming the part of its file it constrains"
            )
        }
        LintItem::ExpectProof { decision } => {
            format!("`{decision}`: anchored at a symbol, and no proof holds it (`expect_proof`)")
        }
    }
}

/// Why the `[quality]` patterns left decisions unjudged, if they did.
fn unjudged(patterns: &PatternCounts, quality: &QualityCounts) -> Result<()> {
    match &patterns.cut {
        None => Ok(()),
        Some(Cut::NotAsked) => out!(
            "lint: the limits alone; `trurlic status --section lint` judges the {} [quality] \
             pattern(s) too",
            quality.refusing + quality.warning
        ),
        Some(Cut::WorkLimit(work)) => {
            out!(
                "lint: the [quality] patterns read {} of {} decision(s), by name, within {} \
                 bytes of the {} they would read",
                patterns.judged,
                patterns.judged + patterns.unjudged,
                work.bound,
                work.measured
            )?;
            next_page(patterns)
        }
        Some(Cut::GaveUp) => {
            out!(
                "lint: the [quality] patterns read {} decision(s), by name, until a pattern's \
                 cache, or their caches together, filled",
                patterns.judged
            )?;
            next_page(patterns)
        }
        Some(Cut::Page) => {
            out!(
                "lint: this page lists the quality findings of {} decision(s) the [quality] \
                 patterns read, by name",
                patterns.judged
            )?;
            next_page(patterns)
        }
        Some(Cut::Uncompiled(uncompiled)) => out!(
            "lint: `[quality] patterns[{}]` does not compile, so no pattern was judged: {}",
            uncompiled.index,
            uncompiled.message
        ),
    }
}

/// Why the likely duplicates' pass left decisions uncompared.
fn paired(pairs: &PairCounts) -> Result<()> {
    match &pairs.work {
        Some(work) => out!(
            "lint: the likely duplicates of {} of {} decision(s), by name, within {} units of the \
             {} their pass would do; `--origin` compares only the pairs of its decisions",
            pairs.compared,
            pairs.compared + pairs.uncompared,
            work.bound,
            work.measured
        ),
        None => out!(
            "lint: likely duplicates not compared; `trurlic status --section lint` without \
             `--from` compares them"
        ),
    }
}

/// Where the next page of quality findings starts.
fn next_page(patterns: &PatternCounts) -> Result<()> {
    match &patterns.next {
        Some(next) => {
            let from = shell::word(next);
            out!("  `trurlic status --section lint --from {from}` reads on from `{next}`")
        }
        None => Ok(()),
    }
}

/// The rules `[quality]` adds, counted, or that it adds none.
fn quality(counts: &QualityCounts) -> Result<()> {
    let (limits, refusing, warning) = (counts.limits, counts.refusing, counts.warning);
    if limits + refusing + warning == 0 {
        return out!("quality: the built-in rules");
    }
    out!(
        "quality: {limits} limit(s), {refusing} refusing pattern(s) and {warning} warning(s) in \
         [quality]"
    )
}

pub(super) fn omitted<T>(part: &Part<T>) -> Result<()> {
    match &part.more {
        Some(more) => out!("  and {} more: {more}", part.omitted),
        None => Ok(()),
    }
}
