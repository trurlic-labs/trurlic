//! The graph of a change: where it is read from, by what the project's
//! git holds of it; the decision files the project's diff changed, with
//! their blobs at the base, and the graph files the side after holds
//! otherwise than the disk; the side after's graph read with those in
//! place, or the disk's where one does not read as its kind, held to how
//! strictly the side before's `project.toml` judges a commit; the graph's
//! two sides, from that diff or, under `shared`, from its own history.

use std::collections::{BTreeMap, BTreeSet};

use crate::git::renames::{Blobs, at_revision};
use crate::git::{DiffFacts, Held, Mode, PathChange, Side};
use crate::review::GraphSides;
use crate::store::{
    CommitGate, DECISIONS_DIR, Decision, GraphRange, Overlay, PROJECT_FILE, Placement,
    ProjectState, STORE_DIR, Store, Strictness, parse_decision,
};
use crate::{Error, Result};

use super::change::Compare;
use super::sides::read_blobs;

/// Where a change's graph is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Placed {
    /// The project's diff holds the graph's files: the project's git holds
    /// the code root's own graph on a side of the change, whatever its
    /// `placement` states, or on neither and the disk states `tracked`.
    /// `left` where the change takes it out of the project's git: the side
    /// after holds no graph, and the disk's judges it.
    Diff { left: bool },
    /// The graph's own history holds its changes: the disk states `shared`,
    /// and the project's git holds the graph on neither side or it is not
    /// the code root's own.
    Shared,
    /// The disk's graph alone, its two sides unread: one that is not the
    /// code root's own and is not `shared`, or that states no placement.
    Disk,
}

impl Placed {
    /// Whether the graph's two sides are read from the project's diff: it
    /// holds the graph, and the change does not take it out.
    pub(super) const fn reads_diff(self) -> bool {
        match self {
            Self::Diff { left } => !left,
            Self::Shared | Self::Disk => false,
        }
    }
}

/// Where the change `diff` makes, `held` its side after where it is not
/// the disk, reads the graph of `store` from. Whether the project's git
/// holds the graph is a fact of git, which no change can edit, so a
/// `placement` the disk or the change states decides only where git holds
/// the graph on neither side.
pub(super) fn placed(store: &Store, diff: &DiffFacts, held: Option<&Held>) -> Result<Placed> {
    let local = store.is_local();
    if let Some(placed) = local.then(|| in_git(diff, held)).flatten() {
        return Ok(placed);
    }
    Ok(match store.stated_placement()? {
        Some(Placement::Tracked) if local => Placed::Diff { left: false },
        Some(Placement::Shared) => Placed::Shared,
        Some(Placement::Tracked) | None => Placed::Disk,
    })
}

/// [`Placed::Diff`] where the project's git holds the graph's
/// `project.toml` as a file at the base of `diff` or on its side after,
/// `held` where that is not the disk; `None` where it holds it on neither
/// as far as the diff tells. A side after on disk holds it where git
/// tracks it and the change changed it: a file the work tree did not
/// change is the base's own, and so is the `placement` it states.
fn in_git(diff: &DiffFacts, held: Option<&Held>) -> Option<Placed> {
    let changed = project_changed(diff);
    let after = match held {
        Some(held) => held
            .tracked
            .contains(&format!("{STORE_DIR}/{PROJECT_FILE}")),
        None => changed.is_some_and(|changed| git_file(changed.after)),
    };
    let before = changed.map_or(after, |changed| git_file(changed.before));
    (before || after).then_some(Placed::Diff {
        left: before && !after,
    })
}

/// What `project.toml` held on each side of `diff`, where the change
/// changed it.
fn project_changed(diff: &DiffFacts) -> Option<PathChange<'_>> {
    let project = format!("{STORE_DIR}/{PROJECT_FILE}");
    diff.paths().get(project.as_str()).copied()
}

/// Whether `side` holds a file git tracks.
fn git_file(side: &Side) -> bool {
    match side {
        Side::Blob(Mode::File { .. }, _) | Side::Disk(Mode::File { .. }) => true,
        // A link, a submodule, nothing, or no file of git's.
        Side::Blob(Mode::Link | Mode::Submodule, _)
        | Side::Disk(Mode::Link | Mode::Submodule)
        | Side::Absent
        | Side::Untracked
        | Side::Unmerged => false,
    }
}

/// The graph's two sides under `shared`, from `range` of its history and
/// `disk`, the graph on disk, with the commit it starts after and whether
/// its bound cut it; none, its history unread, where no `range` is asked.
pub(crate) fn shared_sides(
    store: &Store,
    range: Option<GraphRange<'_>>,
    disk: &ProjectState,
) -> Result<(GraphSides, Option<String>, bool)> {
    let Some(range) = range else {
        return Ok((GraphSides::default(), None, false));
    };
    let history = store.graph_history(range, disk)?;
    let sides = GraphSides {
        before: history.before,
        after: history.after,
        changed: history.changed,
        renamed: history.renamed,
        holders: history.holders,
        confirmed: history.confirmed,
        by_hand: history.by_hand,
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

/// `[hooks] commit` as `HEAD`'s `project.toml` states it, where the
/// project's git holds the graph as the code root's own `.trurlic/`: one
/// bounded read of one blob, for a commit whose sides the gate could not
/// read. `None` where `HEAD` holds no such file, under `shared` among
/// others, or git fails.
pub(crate) fn head_commit_gate(store: &Store) -> Option<CommitGate> {
    if !store.is_local() {
        return None;
    }
    let name = at_revision("HEAD", &format!("{STORE_DIR}/{PROJECT_FILE}"));
    let blobs = read_blobs(store, std::iter::once(name.as_str())).ok()?;
    blobs
        .get(&name)
        .map(|bytes| Strictness::stated_in(bytes).commit)
}

/// The blob of `project.toml` at the base of `diff`, where the change
/// changed it and the base holds a file there.
fn project_before(diff: &DiffFacts) -> Option<String> {
    project_changed(diff).and_then(|changed| file_blob(changed.before))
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
    /// it and the base holds a file there.
    project: Option<String>,
}

/// How strictly `project.toml` judges a commit on the two sides of a
/// change that changed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StrictnessChange {
    pub(crate) before: Strictness,
    /// As the side after's own file states it, before it is held to
    /// `before`.
    pub(crate) after: Strictness,
}

/// A change of where the graph is held that a change states or makes,
/// where the project's diff holds the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlacementChange {
    /// The change's `project.toml` states `after` where the base's states
    /// `before`, `None` where it states none that reads, while the
    /// project's git holds the graph on both sides: the change's graph
    /// judges it, as under `tracked`.
    Stated {
        before: Option<Placement>,
        after: Placement,
    },
    /// The change takes the graph out of the project's git: the disk's
    /// graph judges it.
    Left,
}

impl GraphFiles {
    /// The graph files `diff` changed, and those `held`, the side after
    /// where it is not the disk, holds otherwise than the disk of
    /// `store`'s graph, where `placed` reads the graph's two sides from
    /// the diff; of a change that takes the graph out of the project's
    /// git, the base's `project.toml` alone, which still holds the disk's
    /// graph that judges it; none elsewhere.
    pub(super) fn of(
        diff: &DiffFacts,
        held: Option<&Held>,
        placed: Placed,
        store: &Store,
    ) -> Result<Self> {
        let mut files = Self::default();
        match placed {
            Placed::Diff { left: false } => {
                files.changed_in(diff);
                if let Some(held) = held {
                    files.held_by(held, store)?;
                }
            }
            Placed::Diff { left: true } => files.project = project_before(diff),
            Placed::Shared | Placed::Disk => {}
        }
        Ok(files)
    }

    /// Note each decision file `diff` changed: its blob at the base under
    /// the name it had there, the names it is changed under, and a rename;
    /// and the base's blob of `project.toml`, where it changed.
    fn changed_in(&mut self, diff: &DiffFacts) {
        self.project = project_before(diff);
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
            .chain(&self.project)
            .map(String::as_str)
    }

    /// Hold `state`, the side after's graph, to how strictly the side
    /// before's `project.toml` judges a commit ([`ProjectState::hold_to`]),
    /// read from `blobs`, so no change lowers its own bar, and place it as
    /// `placed` says git holds it, so no change chooses its graph: `tracked`
    /// where the project's git holds it on the side after, whatever its
    /// `placement` states. What each side states of the two tables, `None`
    /// where the change did not change the file or the side before held
    /// none, and what the change states or makes of where the graph is
    /// held ([`PlacementChange`]). A file `blobs` did not read states
    /// nothing.
    pub(super) fn hold(
        &self,
        placed: Placed,
        state: &mut ProjectState,
        blobs: &Blobs,
    ) -> (Option<StrictnessChange>, Option<PlacementChange>) {
        let before = self.project.as_deref().map(|id| blobs.get(id));
        let strictness = before.map(|bytes| {
            let before = bytes.map_or_else(Strictness::default, Strictness::stated_in);
            let after = state.strictness();
            state.hold_to(&before);
            StrictnessChange { before, after }
        });
        let placement = match placed {
            Placed::Diff { left: false } => {
                let after = std::mem::replace(&mut state.project.placement, Placement::Tracked);
                let before = before.map(|bytes| bytes.and_then(Placement::stated_in));
                let changed = before.filter(|before| *before != Some(after));
                changed.map(|before| PlacementChange::Stated { before, after })
            }
            Placed::Diff { left: true } => Some(PlacementChange::Left),
            Placed::Shared | Placed::Disk => None,
        };
        (strictness, placement)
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
            by_hand: None,
        }
    }
}
