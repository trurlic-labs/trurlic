//! The graph of a change: where it is read from, the decision files the
//! project's diff changed, with their blobs at the base, and the graph
//! files the side after holds otherwise than the disk; the side after's
//! graph read with those in place, or the disk's where one does not read
//! as its kind; the graph's two sides, from that diff or, under `shared`,
//! from its own history; and `[hooks] commit` on each side.

use std::collections::{BTreeMap, BTreeSet};

use crate::git::renames::Blobs;
use crate::git::{DiffFacts, Held, Mode, Side};
use crate::review::GraphSides;
use crate::store::{
    CommitGate, DECISIONS_DIR, Decision, GraphRange, Overlay, PROJECT_FILE, Placement,
    ProjectState, STORE_DIR, Store, parse_decision,
};
use crate::{Error, Result};

use super::change::Compare;

/// Whether the project's git holds the graph, local to this tree, and
/// whether the graph is `shared`.
pub(super) fn placed(store: &Store) -> Result<(bool, bool)> {
    let placement = store.stated_placement()?;
    let in_diff = store.is_local() && placement == Some(Placement::Tracked);
    Ok((in_diff, placement == Some(Placement::Shared)))
}

/// The graph's two sides under `shared`, from `range` of its history, with
/// the commit it starts after and whether its bound cut it; none, its
/// history unread, where no `range` is asked.
pub(crate) fn shared_sides(
    store: &Store,
    range: Option<GraphRange<'_>>,
) -> Result<(GraphSides, Option<String>, bool)> {
    let Some(range) = range else {
        return Ok((GraphSides::default(), None, false));
    };
    let history = store.graph_history(range)?;
    let sides = GraphSides {
        before: history.before,
        after: history.after,
        changed: history.changed,
        renamed: BTreeMap::new(),
        holders: history.holders,
        confirmed: history.confirmed,
        answered: history.answered,
    };
    Ok((sides, history.start, history.cut))
}

/// The graph of a change's side after: the disk's, with `overlay`'s bytes
/// in place of the files the side holds otherwise; and where one of them
/// does not read as its kind, the disk's alone, with why, naming the side
/// of `compare` and the file, so a review judges the code all the same.
pub(super) fn side_after(
    store: &Store,
    overlay: &Overlay,
    compare: Compare<'_>,
) -> Result<(ProjectState, Option<String>)> {
    match store.load_state_overlaid(overlay) {
        Ok(state) => Ok((state, None)),
        Err(Error::OverlayUnread { file, message }) => {
            let side = match compare {
                Compare::Range { to, .. } => format!("commit `{to}`"),
                Compare::Staged { .. } | Compare::WorkTree { .. } => "the index".to_owned(),
            };
            let cause = format!(
                "{side} holds `{STORE_DIR}/{file}`, which does not read as its kind ({message})"
            );
            Ok((store.load_state()?, Some(cause)))
        }
        Err(error) => Err(error),
    }
}

/// The blob of `side` where it holds a file; `None` where it holds none,
/// a link or a submodule.
fn file_blob(side: &Side) -> Option<String> {
    match side {
        // clone: the files outlive the diff.
        Side::Blob(Mode::File { .. }, id) => Some(id.clone()),
        Side::Blob(..) | Side::Absent | Side::Disk(_) | Side::Untracked | Side::Unmerged => None,
    }
}

/// The graph's files a change holds, where the project's diff holds them.
#[derive(Default)]
pub(super) struct GraphFiles {
    /// The blob of each decision file the change changed, at the base, by
    /// name; `None` where the base holds none or no file.
    before: BTreeMap<String, Option<String>>,
    changed: BTreeSet<String>,
    renamed: BTreeMap<String, String>,
    /// The blob of each graph file the side after holds otherwise than the
    /// disk, by path from the graph's root; `None` where it holds none.
    after: BTreeMap<String, Option<String>>,
    /// The blob of `project.toml` at the base, where the change changed
    /// it; `None` inside where the base holds no file there.
    project: Option<Option<String>>,
}

/// `[hooks] commit` on the two sides of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CommitGates {
    pub(crate) before: CommitGate,
    pub(crate) after: CommitGate,
}

impl GraphFiles {
    /// The graph files `diff` changed, and those `held`, the side after
    /// where it is not the disk, holds otherwise than the disk of
    /// `store`'s graph.
    pub(super) fn of(diff: &DiffFacts, held: Option<&Held>, store: &Store) -> Result<Self> {
        let mut files = Self::default();
        files.changed_in(diff);
        if let Some(held) = held {
            files.held_by(held, store)?;
        }
        Ok(files)
    }

    /// Note each decision file `diff` changed: its blob at the base under
    /// the name it had there, the names it is changed under, and a rename;
    /// and the base's blob of `project.toml`, where it changed.
    fn changed_in(&mut self, diff: &DiffFacts) {
        let project = format!("{STORE_DIR}/{PROJECT_FILE}");
        self.project = diff
            .paths()
            .get(project.as_str())
            .map(|changed| file_blob(changed.before));
        let decisions = format!("{STORE_DIR}/{DECISIONS_DIR}/");
        let name = |path: &str| -> Option<String> {
            let stem = path
                .strip_prefix(decisions.as_str())?
                .strip_suffix(".toml")?;
            (!stem.contains('/')).then(|| stem.to_owned())
        };
        let files = self;
        for (path, change) in &diff.files {
            let (to, from) = (name(path), change.from.as_deref().and_then(name));
            // clone: the name keys each map it is in.
            let Some(was) = from.clone().or_else(|| to.clone()) else {
                continue;
            };
            files.before.insert(was, file_blob(&change.before));
            // clone: the name keys each map it is in.
            files.changed.extend(to.clone());
            if let Some(from) = from {
                // clone: the name keys each map it is in.
                files.changed.insert(from.clone());
                if let Some(to) = to {
                    files.renamed.insert(to, from);
                }
            }
        }
    }

    /// Note each graph file `held`, the side after, holds otherwise than
    /// the disk of `store`'s graph: its blob, or none where the side holds
    /// no file there.
    fn held_by(&mut self, held: &Held, store: &Store) -> Result<()> {
        let graph = format!("{STORE_DIR}/");
        for (path, id) in &held.differ {
            if let Some(file) = path.strip_prefix(graph.as_str()) {
                // clone: the overlay keys each file by its own path.
                self.after.insert(file.to_owned(), id.clone());
            }
        }
        for file in store.graph_files()? {
            let Ok(file) = file.strip_prefix(store.root()) else {
                continue;
            };
            let file = file.to_string_lossy().replace('\\', "/");
            if !held.tracked.contains(&format!("{graph}{file}")) {
                self.after.insert(file, None);
            }
        }
        Ok(())
    }

    /// Every blob it names, for one batch.
    pub(super) fn ids(&self) -> impl Iterator<Item = &str> {
        let before = self.before.values().flatten();
        before
            .chain(self.after.values().flatten())
            .chain(self.project.iter().flatten())
            .map(String::as_str)
    }

    /// `[hooks] commit` on each side, read from `blobs`, as the side's
    /// `project.toml` states it ([`CommitGate::stated_in`]), the default
    /// where it holds none. A side whose `project.toml` is the disk's, as
    /// every side is where the project's diff does not hold the graph,
    /// states `disk`, the mode of the disk's.
    pub(super) fn commit_gates(&self, blobs: &Blobs, disk: CommitGate) -> CommitGates {
        let stated = |id: &Option<String>| {
            let bytes = id.as_deref().and_then(|id| blobs.get(id));
            bytes.map_or_else(CommitGate::default, CommitGate::stated_in)
        };
        let after = self.after.get(PROJECT_FILE).map_or(disk, stated);
        CommitGates {
            before: self.project.as_ref().map_or(after, stated),
            after,
        }
    }

    /// The bytes of the graph files of the side after, from `blobs`.
    pub(super) fn overlay(&self, blobs: &Blobs) -> Overlay {
        let files = self.after.iter().map(|(file, id)| {
            let bytes = id.as_deref().and_then(|id| blobs.get(id));
            // clone: the store reads the bytes it is handed as its own.
            (file.clone(), bytes.map(<[u8]>::to_vec))
        });
        files.collect()
    }

    /// The decisions of the side before, parsed from `blobs`, which
    /// `base` holds, and the names the change wrote.
    pub(super) fn sides(self, blobs: &Blobs, base: Option<&str>) -> GraphSides {
        let before = self.before.into_iter().filter_map(|(name, id)| {
            let decision: Option<Decision> = id
                .as_deref()
                .and_then(|id| blobs.get(id))
                .and_then(parse_decision);
            // A file the base held as no file (a link) is unread too.
            Some((name, id.map(|_| decision)?))
        });
        let before: BTreeMap<String, Option<Decision>> = before.collect();
        let holders = base.map_or_else(BTreeMap::new, |base| {
            let names = before.keys();
            // clone: each name keys the revision that holds it.
            names.map(|name| (name.clone(), base.to_owned())).collect()
        });
        GraphSides {
            before,
            after: None,
            changed: self.changed,
            renamed: self.renamed,
            holders,
            confirmed: BTreeSet::new(),
            // The project's diff holds what an `accept` wrote as it holds
            // a hand edit.
            answered: None,
        }
    }
}
