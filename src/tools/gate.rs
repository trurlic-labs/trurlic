//! The commit gate: what the commit the index stages breaks or touches of
//! the decisions, judged once on the staged side, which `sources` reads as
//! a staged review reads it. The graph is the one the commit holds, and
//! its code tree the one the index stages. Of them the gate gives all
//! `check` would find were that side the calling tree, but the placement
//! and what a shared graph's history lacks ([`check::commit_verdict`]):
//! under `shared`, an accepted text a hand edit wrote is an error. It adds
//! each decision that asks the owner first whose pending change the commit
//! touches, and, under `tracked`, each change of an accepted decision the
//! commit makes, as the review lists them with their restore: a revision,
//! a removal or a merge waiting for the owner, a file deleted, or an
//! accepted text the side before did not hold. An error of `check` and a
//! pending change refuse the commit where `[hooks] commit` blocks.
//!
//! What refuses is the stricter of what `HEAD`'s and the commit's
//! `project.toml` state ([`ProjectState::hold_to`]): the stricter mode, and
//! a decision asks the owner first where either side's `[ownership]
//! ask_first` lists its component. So no commit lowers its own bar. Nor
//! does a commit choose its graph by its `placement`: where the project's
//! git holds the graph at `HEAD` or in the commit, the graph is judged as
//! under `tracked`, and the disk's judges a commit that takes it out.

use std::collections::BTreeSet;

use crate::Error;
use crate::lint::Severity;
use crate::review::{self, Touched, Unread};
use crate::sources::{
    self, ChangeFacts, ChangeSources, Compare, PlacementChange, StrictnessChange,
};
use crate::store::{
    CommitGate, Decision, ProjectState, RemovalKind, STORE_DIR, Store, Strictness, Waits,
};

use super::check::commit_verdict;
use super::review::{AcceptedItem, accepted_items};
use super::shell;

/// What the gate finds of a commit, a line each, in the order printed: a
/// change of where its graph is held and of what `project.toml` judges it
/// by, then `check`'s findings by severity, then the pending changes the
/// commit touches, then the accepted decisions it changed.
#[derive(Debug)]
pub(crate) struct Gate {
    /// The mode that judges the commit.
    pub(crate) mode: CommitGate,
    pub(crate) lines: Vec<GateLine>,
}

/// A commit the gate could not judge, for `error`, and the mode that
/// judges it; `None` where no mode could be read.
#[derive(Debug)]
pub(crate) struct Unjudged {
    pub(crate) mode: Option<CommitGate>,
    pub(crate) error: Box<Error>,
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
    /// The commit changes `[hooks] commit`, `[ownership] ask_first` or
    /// where its graph is held.
    Project,
    /// What `check` finds, with its severity.
    Check(Severity),
    /// A pending change of a decision that asks the owner first, which the
    /// commit touches.
    Pending,
    /// An accepted decision the commit revised, removed or merged, waiting
    /// for the owner, whose file it deleted, or whose accepted text the
    /// side before did not hold.
    Accepted,
}

impl LineKind {
    /// Whether it refuses the commit where the gate blocks: an error of
    /// `check`, or a pending change the commit would build on.
    pub(crate) const fn refuses(self) -> bool {
        match self {
            Self::Check(Severity::Error) | Self::Pending => true,
            Self::Project | Self::Check(Severity::Warning | Severity::Note) | Self::Accepted => {
                false
            }
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project.toml",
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
/// `store`'s code root stages against `HEAD`, and the mode that judges it,
/// the stricter of `HEAD`'s and the commit's. Fails as a staged review
/// fails: no git work tree holds the code root, git fails or a hook names
/// an index elsewhere, or a graph file cannot be read; and where the index
/// holds a path unmerged or a graph file that does not read as its kind.
/// A failure before the two sides are read is judged by the stricter of
/// the modes `HEAD`'s and the disk's `project.toml` state, the two left to
/// read.
pub(crate) fn gate(store: &Store) -> Result<Gate, Unjudged> {
    // The gate reports no interdiff under `shared`: its history is not read.
    let staged = Compare::Staged { base: None };
    let (facts, sources) = sources::change(store, staged, &[], None).map_err(|error| Unjudged {
        mode: store
            .commit_gate()
            .ok()
            .max(sources::head_commit_gate(store)),
        error: Box::new(error),
    })?;
    let in_force = facts.state.strictness();
    let mode = in_force.commit;
    let placed = facts.placement.map(placement_line);
    let changed = facts.strictness.as_ref();
    let changed = changed.map_or_else(Vec::new, |changed| project_lines(changed, &in_force));
    match findings(store, facts, sources) {
        Ok(found) => Ok(Gate {
            mode,
            lines: placed.into_iter().chain(changed).chain(found).collect(),
        }),
        Err(error) => Err(Unjudged {
            mode: Some(mode),
            error: Box::new(error),
        }),
    }
}

/// What the gate finds of `facts`, the staged change, from its `sources`,
/// but a change of the mode. Fails where the change is no commit the gate
/// judges ([`judgeable`]) or git cannot read the side before.
fn findings(
    store: &Store,
    facts: ChangeFacts,
    mut sources: ChangeSources,
) -> Result<Vec<GateLine>, Error> {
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
    let verdict = commit_verdict(store, &state, found)?;
    let mut lines: Vec<GateLine> = verdict
        .lines()
        .map(|(severity, line)| GateLine {
            kind: LineKind::Check(severity),
            text: line.into_owned(),
        })
        .collect();
    let reached = touches.touched.iter().chain(&touches.nearby);
    lines.extend(reached.filter_map(|touched| pending(&state, touched)));
    // Under `shared` no commit holds the graph: what its history did is
    // the review's to report, not the commit's.
    if !shared {
        let revisions = review::interdiff(&graph, &state);
        let accepted = review::accepted_changes(&state, &graph, &revisions, None);
        let items = accepted_items(store, shared, &accepted);
        lines.extend(items.iter().map(accepted_line));
    }
    Ok(lines)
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

/// The line of `change`, what the commit states or makes of where its
/// graph is held, naming the graph that judges it.
fn placement_line(change: PlacementChange) -> GateLine {
    let text = match change {
        PlacementChange::Stated { before, after } => format!(
            "the commit changes `placement` from {} to {:?}; the project's git holds the graph \
             at `HEAD` and in the commit, so the commit's graph judges it as \"tracked\"",
            before.map_or_else(
                || "none".to_owned(),
                |before| format!("{:?}", before.as_str())
            ),
            after.as_str()
        ),
        PlacementChange::Left => format!(
            "the commit takes `{STORE_DIR}/` out of the project's git; the graph on disk judges \
             it, held to `HEAD`'s `project.toml`"
        ),
    };
    GateLine {
        kind: LineKind::Project,
        text,
    }
}

/// The lines of `changed`, how strictly `project.toml` judges a commit at
/// `HEAD` and in the commit, one for each table the commit changes,
/// naming `in_force`, what judges it.
fn project_lines(changed: &StrictnessChange, in_force: &Strictness) -> Vec<GateLine> {
    let StrictnessChange { before, after } = changed;
    let mode = (before.commit != after.commit).then(|| {
        format!(
            "the commit changes `[hooks] commit` from {:?} to {:?}; the stricter, {:?}, judges it",
            before.commit.as_str(),
            after.commit.as_str(),
            in_force.commit.as_str()
        )
    });
    let listed = |names: &BTreeSet<String>| format!("{:?}", names.iter().collect::<Vec<_>>());
    let ownership = (before.ask_first != after.ask_first).then(|| {
        format!(
            "the commit changes `[ownership] ask_first` from {} to {}; the components either \
             lists, {}, ask the owner first",
            listed(&before.ask_first),
            listed(&after.ask_first),
            listed(&in_force.ask_first)
        )
    });
    let lines = mode.into_iter().chain(ownership);
    lines
        .map(|text| GateLine {
            kind: LineKind::Project,
            text,
        })
        .collect()
}

/// The line of `touched` where it asks the owner first and waits in
/// `state` for the owner's answer to its proposal, a revision, or a
/// removal or a merge; `None` where it does not.
fn pending(state: &ProjectState, touched: &Touched<'_>) -> Option<GateLine> {
    let waiting = state.waiting(touched.reached.decision)?;
    if !waiting.asks_first {
        return None;
    }
    let what = match waiting.waits {
        Waits::Removal(removal) => match &removal.kind {
            RemovalKind::Merge { into } => format!("its merge into `{into}`"),
            RemovalKind::Remove { .. } => "its removal".to_owned(),
        },
        Waits::Revision(_) => "its revision".to_owned(),
        Waits::Proposal => "its proposal".to_owned(),
    };
    let anchors: Vec<String> = touched
        .touches
        .iter()
        .map(|touch| format!("`{}`", touch.anchor))
        .collect();
    let name = touched.reached.name;
    Some(GateLine {
        kind: LineKind::Pending,
        text: format!(
            "`{name}` asks the owner first and waits for the owner's answer to {what}, while \
             the commit reaches {}; the owner answers with `trurlic accept {}`",
            anchors.join(", "),
            shell::word(name)
        ),
    })
}

/// The line of `item`, an accepted decision the commit changed, with the
/// command that restores what the owner accepted.
fn accepted_line(item: &AcceptedItem) -> GateLine {
    GateLine {
        kind: LineKind::Accepted,
        text: item.line(),
    }
}
