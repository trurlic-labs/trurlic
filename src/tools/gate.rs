//! The commit gate: what the commit the index stages breaks or touches of
//! the decisions, judged once on the staged side, which `sources` reads as
//! a staged review reads it. The graph is the one the commit holds, and
//! its code tree the one the index stages. Of them the gate gives all
//! `check` would find were that side the calling tree, but the placement
//! and a shared graph's history ([`check::commit_verdict`]). It adds each
//! decision that asks the owner first whose pending change the commit
//! touches, and, under `tracked`, each change of an accepted decision the
//! commit makes, as the review lists them with their restore: a revision,
//! a removal or a merge waiting for the owner, or a file deleted. An error
//! of `check` and a pending change refuse the commit where
//! `[hooks] commit` blocks.

use std::collections::{BTreeMap, BTreeSet};

use crate::Error;
use crate::lint::Severity;
use crate::review::{self, Touched, Unread};
use crate::sources::{self, ChangeFacts, Compare};
use crate::store::{Decision, RemovalKind, Store};

use super::check::commit_verdict;
use super::review::{AcceptedItem, accepted_items};
use super::status::{QueueItem, ranked};

/// What the gate finds of a commit, a line each, in the order printed:
/// `check`'s findings by severity, then the pending changes the commit
/// touches, then the accepted decisions it changed.
#[derive(Debug)]
pub(crate) struct Gate {
    pub(crate) lines: Vec<GateLine>,
}

/// One finding of the gate.
#[derive(Debug)]
pub(crate) struct GateLine {
    pub(crate) kind: LineKind,
    pub(crate) text: String,
}

/// What a line of the gate states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineKind {
    /// What `check` finds, with its severity.
    Check(Severity),
    /// A pending change of a decision that asks the owner first, which the
    /// commit touches.
    Pending,
    /// An accepted decision the commit revised, removed or merged, waiting
    /// for the owner, or whose file it deleted.
    Accepted,
}

impl LineKind {
    /// Whether it refuses the commit where the gate blocks: an error of
    /// `check`, or a pending change the commit would build on.
    pub(crate) const fn refuses(self) -> bool {
        match self {
            Self::Check(Severity::Error) | Self::Pending => true,
            Self::Check(Severity::Warning | Severity::Note) | Self::Accepted => false,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Check(severity) => severity.as_str(),
            Self::Pending => "pending",
            Self::Accepted => "accepted",
        }
    }
}

impl Gate {
    /// The lines that refuse the commit where the gate blocks.
    pub(crate) fn refusing(&self) -> usize {
        self.lines.iter().filter(|line| line.kind.refuses()).count()
    }
}

/// What the gate finds of the commit the index of the repository holding
/// `store`'s code root stages against `HEAD`. Fails as a staged review
/// fails: no git work tree holds the code root, git fails or a hook names
/// an index elsewhere, or a graph file cannot be read; and where the index
/// holds a path unmerged or a graph file that does not read as its kind.
pub(crate) fn gate(store: &Store) -> Result<Gate, Error> {
    // The gate reports no interdiff under `shared`: its history is not read.
    let staged = Compare::Staged { base: None };
    let (facts, mut sources) = sources::change(store, staged, &[], None)?;
    judgeable(&facts)?;
    let ChangeFacts {
        mut changes,
        state,
        graph,
        shared,
        ..
    } = facts;
    // clone: the decisions on the changed paths borrow them.
    let changed: Vec<String> = changes.keys().cloned().collect();
    let candidates = review::candidates(&state, &changed, &review::submodules(&changes));
    let code_paths = review::code_paths(&candidates, &changes);
    let every: Vec<(&str, &Decision)> = state
        .decisions
        .iter()
        .map(|(name, decision)| (name.as_str(), decision))
        .collect();
    let (sides, restored) = sources.sides(store, &every, &code_paths)?;
    changes.retain(|path, _| !restored.contains(path));
    // A decision the commit records is no less one it builds on.
    let touches = review::touched(&candidates, &changes, &sides, &BTreeSet::new());
    let found = sources.checked(store, &state, &sides.after);
    sources.finish(store);
    let verdict = commit_verdict(store, &state, found);
    let mut lines: Vec<GateLine> = verdict
        .lines()
        .map(|(severity, line)| GateLine {
            kind: LineKind::Check(severity),
            text: line.into_owned(),
        })
        .collect();
    // What waits for the owner is the queue's one fact.
    let (queue, _) = ranked(&state, None);
    let waiting: BTreeMap<&str, &QueueItem> = queue
        .iter()
        .filter(|item| item.asks_first)
        .map(|item| (item.decision.as_str(), item))
        .collect();
    let reached = touches.touched.iter().chain(&touches.nearby);
    let waits = |touched: &&Touched<'_>| waiting.get(touched.reached.name).copied();
    lines.extend(reached.filter_map(|touched| Some(pending(touched, waits(&touched)?))));
    // Under `shared` no commit holds the graph: what its history did is
    // the review's to report, not the commit's.
    if !shared {
        let revisions = review::interdiff(&graph, &state);
        let accepted = review::accepted_changes(&state, &graph, &revisions, None);
        let items = accepted_items(store, shared, &accepted);
        lines.extend(items.into_iter().map(accepted_line));
    }
    Ok(Gate { lines })
}

/// Fails where `facts`, a staged change, is no commit the gate judges: its
/// graph does not read, or it holds a path unmerged.
fn judgeable(facts: &ChangeFacts) -> Result<(), Error> {
    // A review judges the code against the disk's graph; no commit is
    // judged by a graph other than its own.
    if let Some(cause) = &facts.graph_unread {
        // clone: the refusal outlives the facts.
        return Err(Error::GraphSideUnread(cause.clone()));
    }
    // No commit holds a path in stages of a merge: git refuses to make
    // one before it runs a hook, and the gate judges none.
    let unmerged: Vec<String> = facts
        .changes
        .iter()
        .filter(|(_, change)| change.unread == Some(Unread::Unmerged))
        // clone: the refusal outlives the changes.
        .map(|(path, _)| path.clone())
        .collect();
    match unmerged.is_empty() {
        true => Ok(()),
        false => Err(Error::IndexUnmerged(unmerged)),
    }
}

/// The line of `touched`, which asks the owner first and waits in the
/// queue as `item`: its proposal, a revision, or a removal or a merge.
fn pending(touched: &Touched<'_>, item: &QueueItem) -> GateLine {
    let what = match (
        item.removal.as_ref().map(|removal| &removal.kind),
        item.revised,
    ) {
        (Some(RemovalKind::Merge { into }), _) => format!("its merge into `{into}`"),
        (Some(RemovalKind::Remove { .. }), _) => "its removal".to_owned(),
        (None, true) => "its revision".to_owned(),
        (None, false) => "its proposal".to_owned(),
    };
    let anchors: Vec<String> = touched
        .touches
        .iter()
        .map(|touch| format!("`{}`", touch.anchor))
        .collect();
    let name = touched.reached.name;
    GateLine {
        kind: LineKind::Pending,
        text: format!(
            "`{name}` asks the owner first and waits for the owner's answer to {what}, while \
             the commit reaches {}; the owner answers with `trurlic accept {name}`",
            anchors.join(", ")
        ),
    }
}

/// The line of `item`, an accepted decision the commit changed, with the
/// command that restores what the owner accepted.
fn accepted_line(item: AcceptedItem) -> GateLine {
    let into = item
        .into
        .map_or_else(String::new, |into| format!(" into `{into}`"));
    let origin = item.origin.map_or_else(String::new, |origin| {
        format!(" under the origin {origin:?}")
    });
    let restore = match (item.restore, item.answer) {
        (Some(restore), Some(answer)) => format!("; `{restore}`, answered {answer}, restores it"),
        (Some(restore), None) => format!("; `{restore}` restores it"),
        (None, _) => String::new(),
    };
    GateLine {
        kind: LineKind::Accepted,
        text: format!(
            "`{}`, which the owner accepted, is {}{into}{origin}{restore}",
            item.decision, item.change
        ),
    }
}
