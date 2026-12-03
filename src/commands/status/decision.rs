//! One decision whole as `trurlic status --section decision` prints it.

use crate::Result;
use crate::console::out;
use crate::sources::TestReadings;
use crate::tools::{AcceptedText, StatedProof, WholeDecision};

use super::rules::ruled;
use super::{omitted, removal_text};

/// One decision whole: a line of its facts, the key of its text, the
/// removal that waits for the owner, its text, the accepted text beside a
/// revision, its edges, its anchors, what its rules find, the tests its
/// proofs name, its likely duplicates.
pub(super) fn whole(decision: &WholeDecision) -> Result<()> {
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
    let broken = if decision.broken { ", broken" } else { "" };
    let governs = if decision.governs {
        ""
    } else {
        ", no longer governs"
    };
    out!(
        "decision `{}` ({}, {}{revised}, {}{origin}{asks}{broken}{governs})",
        decision.decision,
        decision.component,
        decision.status.as_str(),
        decision.created
    )?;
    out!("  key {}", decision.key)?;
    if let Some(removal) = &decision.removal {
        let origin = removal
            .origin
            .as_ref()
            .map_or_else(String::new, |origin| format!(" (origin `{origin}`)"));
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

/// The decision's text, the alternatives the accepted text lacks marked,
/// then the text the owner accepted.
fn text(decision: &WholeDecision) -> Result<()> {
    out!("  choice: {}", decision.choice)?;
    out!("  reason: {}", decision.reason)?;
    for alternative in &decision.alternatives {
        let mark = if alternative.added { " (added)" } else { "" };
        out!("  alternative{mark}: {}", alternative.text)?;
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
