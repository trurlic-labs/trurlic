use std::path::Path;

use serde_json::{Map, Value};

use crate::Result;
use crate::console::out;
use crate::tools::{
    AcceptedText, AnchorCounts, Cut, LintItem, OriginCount, PairCounts, Part, PatternCounts,
    QualityCounts, QueueCounts, QueueItem, Report, STATUS, ToolError, WholeDecision,
};

use super::{Format, answer};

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
    out!("decisions{under}: {all} ({wide} project-wide, {proposed} proposed)")?;
    out!("edges: {}", counts.edges)?;
    quality(&report.quality)?;
    if counts.non_canonical > 0 {
        out!("not in canonical form: {}", counts.non_canonical)?;
    }
    if let Some(components) = &report.components {
        out!("by component:")?;
        for row in &components.items {
            let (name, decisions, proposed) = (&row.name, row.decisions, row.proposed);
            out!("  {name}: {decisions} ({proposed} proposed)")?;
        }
        omitted(components)?;
    }
    if let Some(issues) = report.issues.as_ref().filter(|issues| issues.total > 0) {
        out!("issues: {}", issues.total)?;
        for issue in &issues.items {
            out!("  {}", issue.message)?;
        }
        omitted(issues)?;
    }
    for finding in report.history.iter().flat_map(|history| &history.items) {
        out!("history: {}", finding.message)?;
    }
    lint(report)?;
    alone(report, origin)
}

/// The sections a call gets only by asking for each alone.
fn alone(report: &Report, origin: Option<&str>) -> Result<()> {
    anchors(report)?;
    queue(report, origin)?;
    match &report.decision {
        Some(decision) => whole(decision),
        None => Ok(()),
    }
}

/// One decision whole: a line of its facts, its text, the accepted text
/// beside a revision, its edges, its anchors, its likely duplicates.
fn whole(decision: &WholeDecision) -> Result<()> {
    let origin = decision
        .origin
        .as_ref()
        .map_or_else(String::new, |origin| format!(", origin `{origin}`"));
    let revised = if decision.revised { ", revised" } else { "" };
    let asks = if decision.asks_first {
        ", asks first"
    } else {
        ""
    };
    out!(
        "decision `{}` ({}, {}{revised}, {}{origin}{asks})",
        decision.decision,
        decision.component,
        decision.status.as_str(),
        decision.created
    )?;
    text(decision)?;
    out!("  depends on: {}", listed(&decision.depends_on))?;
    out!("  depended on by: {}", listed(&decision.dependents.items))?;
    omitted(&decision.dependents)?;
    for anchor in &decision.anchors {
        out!("  anchor {anchor}")?;
    }
    for nearest in &decision.duplicates {
        out!(
            "  likely duplicate ({}): `{}`",
            nearest.score,
            nearest.decision
        )?;
    }
    Ok(())
}

/// The decision's text, the alternatives the accepted text lacks marked,
/// then the text the owner accepted.
fn text(decision: &WholeDecision) -> Result<()> {
    out!("  choice: {}", decision.choice)?;
    out!("  reason: {}", decision.reason)?;
    for alternative in &decision.alternatives {
        let mark = if alternative.added { " (added)" } else { "" };
        out!("  alternative{mark}: {}", alternative.text)?;
    }
    match &decision.accepted_text {
        Some(accepted) => accepted_text(accepted),
        None => Ok(()),
    }
}

/// The text the owner accepted, the alternatives the revision dropped
/// marked.
fn accepted_text(accepted: &AcceptedText) -> Result<()> {
    out!("  accepted choice: {}", accepted.choice)?;
    out!("  accepted reason: {}", accepted.reason)?;
    for alternative in &accepted.alternatives {
        let mark = if alternative.removed {
            " (removed)"
        } else {
            ""
        };
        out!("  accepted alternative{mark}: {}", alternative.text)?;
    }
    Ok(())
}

/// Names in backticks, or `none`.
fn listed(names: &[String]) -> String {
    match names.is_empty() {
        true => "none".to_owned(),
        false => names
            .iter()
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(", "),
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
        asks_first,
        revised,
        origins,
        next,
    } = counts;
    out!(
        "queue: {} proposed ({asks_first} ask first, {revised} revised); {accepted} of {} \
         decision(s) accepted",
        section.total,
        report.counts.decisions
    )?;
    for item in &section.items {
        queued(item)?;
    }
    if !origins.is_empty() {
        let origins: Vec<String> = origins.iter().map(origin_count).collect();
        out!("  by origin: {}", origins.join(", "))?;
    }
    omitted(section)?;
    let Some(next) = next else {
        return Ok(());
    };
    let under = origin.map_or_else(String::new, |origin| {
        format!(" --origin '{}'", origin.replace('\'', r"'\''"))
    });
    out!("  `trurlic status --section queue{under} --from {next}` lists on from `{next}`")
}

/// One decision of the queue: its flags, name, component, when it was
/// recorded, how many depend on it and its origin, then its choice, and beside a
/// revision the accepted choice.
fn queued(item: &QueueItem) -> Result<()> {
    let flag = match (item.asks_first, item.revised) {
        (true, true) => "ask first, revised",
        (true, false) => "ask first",
        (false, true) => "revised",
        (false, false) => "proposed",
    };
    let origin = item
        .origin
        .as_ref()
        .map_or_else(String::new, |origin| format!(", origin `{origin}`"));
    out!(
        "  {flag} `{}` ({}, {}, {} dependent(s){origin}): {}",
        item.decision,
        item.component,
        item.created,
        item.dependent_count,
        item.choice
    )?;
    match &item.accepted_choice {
        Some(accepted) => out!("    accepted: {accepted}"),
        None => Ok(()),
    }
}

/// An origin and how many of the queue it holds.
fn origin_count(count: &OriginCount) -> String {
    match &count.origin {
        Some(origin) => format!("`{origin}` {}", count.proposed),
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
        weak,
    } = counts;
    out!(
        "anchors: {unresolved} unresolved, {malformed} malformed, {ambiguous} ambiguous, \
         {unverified} unverified, {weak} weak"
    )?;
    for item in &section.items {
        let (kind, anchor, decision) = (item.finding.kind.as_str(), &item.anchor, &item.decision);
        out!(
            "  {kind}: `{anchor}` of `{decision}`: {}",
            item.finding.cause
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
        "lint: {} ({duplicates}, {} quality finding(s), {} decision(s) with only file anchors)",
        lint.total,
        counts.quality,
        counts.file_anchors_only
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
            out!("  `trurlic status --section lint --from {next}` reads on from `{next}`")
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
        "quality: {limits} limit(s), {refusing} refusing and {warning} warning pattern(s) in \
         [quality]"
    )
}

fn omitted<T>(part: &Part<T>) -> Result<()> {
    match &part.more {
        Some(more) => out!("  and {} more: {more}", part.omitted),
        None => Ok(()),
    }
}
