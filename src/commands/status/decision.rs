//! One decision whole as `trurlic status --section decision` prints it.

use crate::Result;
use crate::console::out;
use crate::sources::TestReadings;
use crate::store::visible;
use crate::tools::{AcceptedText, StatedProof, WholeDecision};

use super::rules::ruled;
use super::{omitted, removal_text};

/// One decision whole: a line of its facts, the key of its text, the
/// removal that waits for the owner, its text, the accepted text beside a
/// revision, its edges, its anchors, what its rules find, the tests its
/// proofs name, its likely duplicates.
pub(super) fn whole(decision: &WholeDecision) -> Result<()> {
    out!("{}", heading(decision))?;
    out!("  key {}", decision.key)?;
    if let Some(removal) = &decision.removal {
        let origin = removal.origin.as_ref().map_or_else(String::new, |origin| {
            format!(" (origin `{}`)", visible(origin))
        });
        out!("  {}{origin}", removal_text(removal))?;
    }
    text(decision)?;
    out!("  depends on: {}", listed(&decision.depends_on))?;
    out!("  depended on by: {}", listed(&decision.dependents.items))?;
    omitted(&decision.dependents)?;
    for anchor in &decision.anchors {
        out!("  anchor {anchor}")?;
    }
    if let Some(rules) = &decision.rules {
        ruled(rules)?;
    }
    if let Some(tests) = &decision.tests {
        tested(tests)?;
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

/// The line of `decision`'s facts: its name, component, status, whether
/// revised, when recorded, its origin, and whether it asks first, is
/// broken or no longer governs.
fn heading(decision: &WholeDecision) -> String {
    let origin = decision.origin.as_ref().map_or_else(String::new, |origin| {
        format!(", origin `{}`", visible(origin))
    });
    let flag = |on: bool, text: &'static str| if on { text } else { "" };
    format!(
        "decision `{}` ({}, {}{}, {}{origin}{}{}{})",
        decision.decision,
        decision.component,
        decision.status.as_str(),
        flag(decision.revised, ", revised"),
        decision.created,
        flag(decision.asks_first, ", asks first"),
        flag(decision.broken, ", broken"),
        flag(!decision.governs, ", no longer governs"),
    )
}

/// The decision's text, the alternatives the accepted text lacks marked,
/// then the text the owner accepted.
fn text(decision: &WholeDecision) -> Result<()> {
    out!("  choice: {}", visible(&decision.choice))?;
    out!("  reason: {}", visible(&decision.reason))?;
    for alternative in &decision.alternatives {
        let mark = if alternative.added { " (added)" } else { "" };
        out!("  alternative{mark}: {}", visible(&alternative.text))?;
    }
    if let Some(proof) = &decision.proof {
        out!("  {}", stated(proof))?;
    }
    match &decision.accepted_text {
        Some(accepted) => accepted_text(accepted),
        None => Ok(()),
    }
}

/// The text the owner accepted, the alternatives the revision dropped
/// marked.
fn accepted_text(accepted: &AcceptedText) -> Result<()> {
    out!("  accepted choice: {}", visible(&accepted.choice))?;
    out!("  accepted reason: {}", visible(&accepted.reason))?;
    for alternative in &accepted.alternatives {
        let mark = if alternative.removed {
            " (removed)"
        } else {
            ""
        };
        out!(
            "  accepted alternative{mark}: {}",
            visible(&alternative.text)
        )?;
    }
    match &accepted.proof {
        Some(proof) => out!("  accepted {}", stated(proof)),
        None => Ok(()),
    }
}

/// The test the governing proof names and the one a revision proposes,
/// each as this tree reads it.
fn tested(tests: &TestReadings) -> Result<()> {
    if let Some(governing) = &tests.governing {
        out!("  test {governing}")?;
    }
    if let Some(revised) = &tests.revised {
        out!("  revised test {revised}")?;
    }
    Ok(())
}

/// A proof in one line: a rule's nodes, whether in order, and the nodes
/// they may name besides; a test by its anchor.
fn stated(proof: &StatedProof) -> String {
    match proof {
        StatedProof::Rule(rule) => {
            let order = if rule.ordered { " in order" } else { "" };
            let names = match rule.names_only.is_empty() {
                true => "nothing".to_owned(),
                false => format!("only {}", listed(&rule.names_only)),
            };
            format!(
                "rule: nodes {}{order}, naming {names} besides",
                listed(&rule.nodes)
            )
        }
        StatedProof::Test(test) => format!("test: `{}::{}`", test.file, test.symbol),
    }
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
