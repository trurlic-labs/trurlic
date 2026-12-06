//! `trurlic review`: the `review` tool, its arguments given as flags,
//! printed for a terminal, as the tool's JSON, or with `--json --full`
//! as the whole report, every item of every section, for a renderer.
//!
//! The text is a block a section, after a header that names the change:
//! the accepted decisions whose change waits for the owner or that the
//! change deleted, each with its restore; each decision touched with its
//! marks, how each anchor was touched, its
//! choice and what it rejected; the rules broken or undecided; the anchor
//! findings; what the change did to the decisions; those near it and
//! those depending on the touched; the changed definitions no decision
//! covers; and the queue. A section the budget cut names the call that
//! lists the rest.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::Result;
use crate::console::out;
use crate::store::visible;
use crate::tools::{
    LeftOutCause, Part, REVIEW, ReviewReport, ReviewSummary as Summary, ToolError, full_review,
    to_value,
};

use super::status::ruled;
use super::{Format, answer, arguments, from_cwd, list_from_cwd};

mod items;

use items::{
    accepted_change, anchor, decision, dependent, file, hunk, nearby_item, revision, uncovered,
};

/// The arguments of `review` that `trurlic review` takes as flags.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ReviewFlags<'a> {
    pub(crate) staged: bool,
    pub(crate) base: Option<&'a str>,
    pub(crate) range: Option<&'a str>,
    pub(crate) origin: Option<&'a str>,
    pub(crate) since: Option<&'a str>,
    pub(crate) section: Option<&'a str>,
    pub(crate) from_position: Option<usize>,
    /// Read from the working directory, as each of `paths` is.
    pub(crate) path: Option<&'a Path>,
    /// None given is no `paths`.
    pub(crate) paths: &'a [PathBuf],
}

/// How `trurlic review` prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReviewFormat {
    /// The tool's result, as text or as its JSON.
    Fitted(Format),
    /// Every item of every section, as JSON.
    Full,
}

/// `trurlic review`: the `review` tool, run on the flags. It writes
/// nothing but the index cache, and fails only when the review cannot
/// run: its exit status says nothing of what it found.
pub(crate) fn review(
    cwd: &Path,
    flags: ReviewFlags<'_>,
    format: ReviewFormat,
) -> std::result::Result<(), ToolError> {
    let arguments = |code_root: &Path| {
        let paths = list_from_cwd(code_root, cwd, "paths", flags.paths)?;
        Ok(arguments([
            ("staged", flags.staged.then_some(Value::Bool(true))),
            ("base", flags.base.map(Value::from)),
            ("range", flags.range.map(Value::from)),
            ("paths", paths),
            ("origin", flags.origin.map(Value::from)),
            ("since", flags.since.map(Value::from)),
            ("section", flags.section.map(Value::from)),
            ("from_position", flags.from_position.map(Value::from)),
            ("path", from_cwd(code_root, cwd, "path", flags.path)?),
        ]))
    };
    match format {
        ReviewFormat::Fitted(format) => answer(REVIEW.run_under(cwd, arguments), format, print),
        ReviewFormat::Full => {
            let report = full_review(cwd, arguments)?;
            Ok(out!("{}", to_value(&report))?)
        }
    }
}

fn print(report: &ReviewReport) -> Result<()> {
    header(report)?;
    let accepted = "\naccepted decisions changed, waiting for the owner, deleted or accepted:";
    section(
        &report.accepted_changes,
        accepted,
        "accepted_changes",
        accepted_change,
    )?;
    if let Some(touched) = &report.touched {
        for item in &touched.items {
            decision(item)?;
        }
        cut(touched, "touched")?;
    }
    let rules = "\nrules broken or undecided in the side after:";
    section(&report.rules, rules, "rules", ruled)?;
    let anchors = "\nanchor findings on the changed paths:";
    section(&report.anchors, anchors, "anchors", anchor)?;
    let changed = "\nthe decisions the change changed:";
    section(&report.interdiff, changed, "interdiff", revision)?;
    let nearby = "\nnearby, reached by a file or a directory anchor alone:";
    section(&report.nearby, nearby, "nearby", nearby_item)?;
    let dependents = "\ndepending on a touched decision:";
    section(&report.dependents, dependents, "dependents", dependent)?;
    // The header counts the paths; a call for the section alone lists them.
    if report.touched.is_none() {
        section(&report.files, "\nchanged paths:", "files", file)?;
    }
    coverage(report)?;
    if let Some(hunks) = &report.hunks {
        out!("\nhunks on the side after:")?;
        for item in &hunks.items {
            hunk(item)?;
        }
        cut(hunks, "hunks")?;
    }
    queue(report)?;
    page_end(report)
}

/// Each item of `part`, under `title`, when the report has the section
/// and it holds any, then the line that names the call for those cut.
fn section<T>(
    part: &Option<Part<T>>,
    title: &str,
    name: &str,
    each: impl Fn(&T) -> Result<()>,
) -> Result<()> {
    let Some(part) = part.as_ref().filter(|part| part.total > 0) else {
        return Ok(());
    };
    out!("{title}")?;
    for item in &part.items {
        each(item)?;
    }
    cut(part, name)
}

/// `text`, a path or a text of the graph or of the change, as the
/// terminal is shown it: a character that would move the cursor or
/// reorder the line as its code point.
fn v(text: &str) -> Cow<'_, str> {
    visible(text)
}

/// The owner's queue, counted, where anything waits.
fn queue(report: &ReviewReport) -> Result<()> {
    let Some(queue) = report.queue.as_ref().filter(|queue| queue.waiting > 0) else {
        return Ok(());
    };
    out!(
        "\nqueue: {} waiting for the owner ({} asking first, {}, {}); trurlic status --section \
         queue lists it",
        queue.waiting,
        queue.asks_first,
        count(queue.revised, "revision"),
        count(queue.removals, "removal"),
    )
}

/// What a page of one section leaves: the items no page holds, and where
/// the next page starts.
fn page_end(report: &ReviewReport) -> Result<()> {
    if let Some(too_large) = report.too_large {
        let items = count(too_large, "item");
        out!(
            "\n{items} passing a page alone, not listed: trurlic review --json --full lists them"
        )?;
    }
    match report.next {
        Some(next) => {
            out!("\nmore from position {next}: the same call with --from-position {next}")
        }
        None => Ok(()),
    }
}

/// `, and N <noun>s left out` where a page cut entries of an item's lists.
fn left_out(omitted: usize, noun: &str) -> String {
    match omitted {
        0 => String::new(),
        omitted => format!(", {} left out", count(omitted, noun)),
    }
}

/// The first line: the change compared and what it touched.
fn header(report: &ReviewReport) -> Result<()> {
    let summary = &report.summary;
    let compared = match summary.compared {
        "index" => "the staged changes",
        "range" => "the range",
        _ => "the working tree",
    };
    let base = match (summary.base.as_deref(), summary.at_head) {
        (None, _) => "the empty tree",
        (Some(_), true) => "HEAD",
        (Some(base), false) => short(base),
    };
    let changed = match summary.changed {
        0 => "no changed path".to_owned(),
        changed => count(changed, "changed path"),
    };
    // A section asked alone carries no `touched` to count.
    let touched = report.touched.as_ref().map(|part| part.total);
    let found = match (summary.changed + summary.graph_files, touched) {
        (0, _) => "no change".to_owned(),
        (_, None) => changed,
        (_, Some(0)) => format!("{changed}, no decision touched"),
        (_, Some(touched)) => format!("{changed}, {} touched", count(touched, "decision")),
    };
    out!("Review of {compared} against {base}: {found}.")?;
    notes(summary)
}

/// The lines under the first: what of the graph or of the change was not
/// read, or read only so far, and a range judged by today's decisions.
fn notes(summary: &Summary) -> Result<()> {
    match (summary.interdiff_read, &summary.interdiff_cause) {
        (true, _) => {}
        (false, Some(cause)) => out!("The graph's changes are not read: {}.", v(cause))?,
        (false, None) => out!("The graph's changes are not read.")?,
    }
    if summary.graph_files > 0 {
        let files = count(summary.graph_files, "file");
        out!("Besides: {files} of the graph, which only an anchor that names it reaches.")?;
    }
    if let Some(since) = &summary.graph_since {
        out!("The graph's history is read after {}.", short(since))?;
    }
    if summary.history_cut {
        out!("The graph's history is read no further than its bound.")?;
    }
    if summary.decisions_today {
        out!("The decisions on disk today judge it, not those of the range's end.")?;
    }
    if summary.unread_paths > 0 {
        let paths = count(summary.unread_paths, "path");
        out!(
            "Of them: {paths} named in bytes that are not UTF-8, which only a directory anchor \
             above reaches."
        )?;
    }
    Ok(())
}

/// A commit's first 12 digits.
fn short(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
}

fn coverage(report: &ReviewReport) -> Result<()> {
    let Some(coverage) = &report.coverage else {
        return Ok(());
    };
    if coverage.files.total == 0 {
        return Ok(());
    }
    out!(
        "\n{} of {} under no decision; {} apart",
        coverage.uncovered,
        count(coverage.definitions, "changed definition"),
        count(coverage.test_definitions, "test definition")
    )?;
    let left_out = [
        (coverage.not_code, LeftOutCause::NotCode),
        (coverage.unindexed, LeftOutCause::Unindexed),
        (coverage.path_dependency, LeftOutCause::PathDependency),
        (coverage.passed_over, LeftOutCause::PassedOver),
    ];
    let left_out: Vec<String> = left_out
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, cause)| format!("{n} {}", left_out_words(cause)))
        .collect();
    if !left_out.is_empty() {
        out!("  left out: {}", left_out.join(", "))?;
    }
    for file in &coverage.files.items {
        uncovered(file)?;
    }
    cut(&coverage.files, "coverage")
}

/// Why the coverage leaves a file out, in the words of the text.
const fn left_out_words(cause: LeftOutCause) -> &'static str {
    match cause {
        LeftOutCause::NotCode => "not code",
        LeftOutCause::Unindexed => "unindexed",
        LeftOutCause::PathDependency => "under a path dependency",
        LeftOutCause::PassedOver => "passed over by the walk",
    }
}

/// The line that counts what `part` left out and names the call.
fn cut<T>(part: &Part<T>, section: &str) -> Result<()> {
    match part.omitted {
        0 => Ok(()),
        omitted => out!(
            "  {} not shown within the result budget; trurlic review --section {section}",
            count(omitted, "more item")
        ),
    }
}

/// `n` and `noun`, plural but for one.
fn count(n: usize, noun: &str) -> String {
    match n {
        1 => format!("1 {noun}"),
        n => format!("{n} {noun}s"),
    }
}
