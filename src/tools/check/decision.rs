//! `check --json --decision`: the anchor findings of one decision, each
//! the item the whole verdict lists, in its order, the other worktrees
//! and git's history asked for that decision's anchors alone, and the
//! prompt that repairs those it shows a repair for. Nothing else of the
//! verdict is about one decision, so the result holds none of it: no
//! count, no exit code, no other part, which `check --json` gives whole.
//!
//! The result is one page, as `status` gives a decision whole: past the
//! budget it is cut as any tool result is, `truncated` naming each cut.

use serde_json::{Value, json};

use crate::lint::Severity;
use crate::lint::anchors::{Checked, Finding, KindName};
use crate::sources;
use crate::store::{Anchor, ProjectState, Store};
use crate::tools::result::ToolError;
use crate::tools::spec::output::{Items, Nested, Str};
use crate::tools::spec::{Output, Shown};
use crate::tools::status::{AnchorItem, named};

use super::verdict::{Item, UnreadItem, anchor_item, repair_prompt, unread_item, write_items};

/// What `trurlic check --json --decision` prints.
pub(crate) struct DecisionCheck {
    decision: String,
    anchors: Vec<AnchorItem<Severity>>,
    unread_worktrees: Vec<UnreadItem>,
    repair_prompt: Option<String>,
}

impl DecisionCheck {
    /// Its anchors that fail `check`: `trurlic check --decision` fails
    /// when there is one.
    pub(crate) fn errors(&self) -> usize {
        let anchors = self.anchors.iter();
        anchors
            .filter(|anchor| anchor.finding.severity == Severity::Error)
            .count()
    }
}

/// What `check` finds of the anchors of the decision of `state` named
/// `name`, in the tree at `store`'s code root and, for one missing there,
/// in the other worktrees and git's history. Refused when no decision has
/// the name; a shared graph's history that cannot be read fails it.
pub(crate) fn decision_check(
    store: &Store,
    state: &ProjectState,
    name: &str,
) -> Result<DecisionCheck, ToolError> {
    let (name, decision) = named(state, "decision", name)?;
    let refused = write_items(store, state)?.iter().any(Item::refuses_writes);
    let found = sources::checked_findings(store, [(name, decision)]);
    // clone: the result outlives the state it reads.
    Ok(DecisionCheck {
        decision: name.clone(),
        anchors: found.findings.iter().map(anchor_item).collect(),
        unread_worktrees: found.unread.iter().map(unread_item).collect(),
        repair_prompt: match refused {
            true => None,
            false => prompt(name, &found.findings),
        },
    })
}

/// The text that has an agent apply the repairs the stale anchors of
/// `findings`, of the decision `name`, carry, those alone, as a batch that
/// lists them; `None` when none carries one. A replaced anchor's repair
/// keeps what it names now, which the decision may not mean, so no prompt
/// writes it unread.
fn prompt(name: &str, findings: &[Finding<'_, Checked>]) -> Option<String> {
    let repairs: Vec<Value> = findings
        .iter()
        .filter(|finding| finding.kind.name() == KindName::Stale)
        .filter_map(|finding| {
            let to = finding.kind.repair()?;
            let (from, to) = (input(finding.anchor), input(to));
            Some(json!({ "decision": name, "from": from, "to": to }))
        })
        .collect();
    if repairs.is_empty() {
        return None;
    }
    let does = format!(
        "The op replaces each anchor `from` by `to` in that decision ({} now).",
        repairs.len()
    );
    let batch = json!({ "ops": [{ "op": "repair_anchors", "repairs": repairs }] });
    let of = format!("the decision `{name}`");
    Some(repair_prompt(&of, &batch.to_string(), &does))
}

/// `anchor` as a batch writes it.
fn input(anchor: &Anchor) -> Value {
    match anchor.symbol() {
        Some(symbol) => json!({ "file": anchor.file(), "symbol": symbol }),
        None => json!({ "file": anchor.file() }),
    }
}

impl Output for DecisionCheck {
    fn declare(fields: &mut Shown<'_, Self>) {
        let decision = "The decision `decision` names. The result holds its anchor findings \
                        alone: nothing else of the verdict, no count and no exit code, which \
                        `trurlic check --json` gives whole.";
        fields.required("decision", decision, &Str, |result| &result.decision);
        let anchors = "Its anchors that do not plainly resolve, the other worktrees asked, as \
                       the whole verdict lists them: by severity, then kind and anchor.";
        let kind = Items {
            item: Nested::<AnchorItem<Severity>>::new(),
        };
        fields.required("anchors", anchors, &kind, |result| &result.anchors);
        let unread = "The other worktrees that went unread, where an anchor of it stale here \
                      may be pending.";
        let kind = Items {
            item: Nested::<UnreadItem>::new(),
        };
        fields.required("unread_worktrees", unread, &kind, |result| {
            &result.unread_worktrees
        });
        let prompt = "The text to give an agent so it applies the repairs its stale anchors \
                      carry, those alone, through `apply`'s `repair_anchors` with each listed: \
                      present when one carries a repair and no item of the verdict refuses \
                      every write.";
        fields.optional("repair_prompt", prompt, &Str, |result| {
            result.repair_prompt.as_deref()
        });
    }
}
