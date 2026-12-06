//! The `rules` section of `trurlic status` as text: the decisions that
//! hold a rule counted by the governing rule's result, then each with
//! what its rules find and the severity `check` gives it.

use crate::Result;
use crate::console::out;
use crate::store::visible;
use crate::tools::{JudgmentItem, Report, RuleCounts, RulesItem};

use super::{omitted, read_on};

/// The decisions that hold a rule, counted by result, then each with what
/// its rules find, when the report has the section: the count line even
/// with none. The command that reads on keeps the call's `origin`.
pub(super) fn rules(report: &Report, origin: Option<&str>) -> Result<()> {
    let (Some(section), Some(counts)) = (&report.rules, &report.counts.rules) else {
        return Ok(());
    };
    let RuleCounts {
        broken,
        unresolved_entry,
        undecided,
        held,
        next,
    } = counts;
    out!(
        "rules: {} decision(s) hold one; governing: {broken} broken, {unresolved_entry} with an \
         unresolved entry, {undecided} undecided, {held} held",
        section.total
    )?;
    for item in &section.items {
        ruled(item)?;
    }
    omitted(section)?;
    read_on("rules", origin, next.as_deref())
}

/// One decision that holds a rule: what its governing rule finds, then
/// what a revision's rule finds.
pub(in crate::commands) fn ruled(item: &RulesItem) -> Result<()> {
    let decision = visible(&item.decision);
    if let Some(governing) = &item.governing {
        judged(&format!("`{decision}`"), governing)?;
    }
    match &item.revised {
        Some(revised) => judged(&format!("`{decision}`, revised rule"), revised),
        None => Ok(()),
    }
}

/// What a rule finds, of `label`: its result and the severity `check`
/// gives it, then a line each offence, unresolved entry and undecided name,
/// each list followed by the count of what it leaves out.
fn judged(label: &str, judged: &JudgmentItem) -> Result<()> {
    let result = judged.result.as_str();
    match judged.severity {
        Some(severity) => out!("  {result} {label} ({})", severity.as_str())?,
        None => out!("  {result} {label}")?,
    }
    for offence in &judged.offences {
        out!(
            "    `{}:{}` names `{}`, outside what `{}` may name",
            visible(&offence.file),
            offence.line,
            visible(&offence.named),
            visible(&offence.node)
        )?;
    }
    more(judged.offences_omitted, "offending names")?;
    for entry in &judged.unresolved_entries {
        out!("    `{}` holds no file the walk takes", visible(entry))?;
    }
    more(
        judged.unresolved_entries_omitted,
        "entries that hold no file the walk takes",
    )?;
    for undecided in &judged.undecided {
        let (file, cause) = (visible(&undecided.file), undecided.cause);
        match &undecided.written {
            Some(written) => out!(
                "    what `{file}:{}` names by `{}` is unknown, `{cause}`",
                written.line,
                visible(&written.name)
            )?,
            None => out!("    what `{file}` names is unknown, `{cause}`")?,
        }
    }
    more(judged.undecided_omitted, "names it cannot judge")
}

/// The line that counts `omitted` more of a list of `what`, where it
/// leaves any out.
fn more(omitted: usize, what: &str) -> Result<()> {
    match omitted {
        0 => Ok(()),
        omitted => out!("    and {omitted} more {what}: `trurlic check` lists every one"),
    }
}
