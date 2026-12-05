//! What a shared graph's own history says of its decisions, for a review
//! of what a stretch of it changed: the decisions each side holds and the
//! commit that holds the side before. The stretch is the commits after a
//! revision, those of one origin, or those after the last `accept`, after
//! the first commit where none is; the side after is the graph on disk,
//! but for an origin, whose side after is each decision at the last commit
//! of that origin. Reads only: the graph repository is asked, never
//! written.

use std::collections::{BTreeMap, BTreeSet};

use crate::Result;
use crate::git::graph::{FileBlobs, LogCommit, Oid, Repository};
use crate::store::format::{Store, list_toml_stems, parse_decision};
use crate::store::model::{DECISIONS_DIR, Decision};

use super::message::Tool;

/// The most commits of the graph's history one read walks, as the walk of
/// git's history for a rename does.
pub(crate) const MAX_HISTORY_COMMITS: usize = 10_000;

/// The stretch of a shared graph's history a review reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GraphRange<'a> {
    /// The commits after the one a revision names.
    Since(&'a str),
    /// The commits whose `Origin:` is this.
    Origin(&'a str),
    /// The commits after the last `accept`'s, or after the first commit
    /// where none is: a decision that commit holds was not written since.
    SinceAccept,
}

/// The decisions a stretch of the graph's history changed.
#[derive(Debug, Default)]
pub(crate) struct GraphHistory {
    /// By name, the decision its file held at the stretch's start; `None`
    /// where that file is no decision. A name absent had no file.
    pub(crate) before: BTreeMap<String, Option<Decision>>,
    /// Under an origin, by name, each decision its last commit of the
    /// origin left, which the side after holds; `None` elsewhere, where the
    /// side after is the graph on disk.
    pub(crate) after: Option<BTreeMap<String, Decision>>,
    /// The names whose file the stretch wrote or deleted.
    pub(crate) changed: BTreeSet<String>,
    /// The revision of the graph's repository that holds the side before
    /// of each name in `before`.
    pub(crate) holders: BTreeMap<String, String>,
    /// The names whose file an `accept` of the stretch deleted: removals
    /// the owner confirmed.
    pub(crate) confirmed: BTreeSet<String>,
    /// The commit the stretch starts after; `None` from the first.
    pub(crate) start: Option<String>,
    /// Whether the walk stopped at [`MAX_HISTORY_COMMITS`] before the
    /// stretch's start.
    pub(crate) cut: bool,
}

impl Store {
    /// What `range` of the graph's history changed, from its repository:
    /// for `Since`, a `rev-parse`, a `log` of the stretch, a `diff-index`
    /// and an `ls-files`; for `SinceAccept`, a `rev-list` for the last
    /// `accept`, one more for the first commit where none is, then the
    /// same `diff-index` and `ls-files`; for `Origin`, a `log` of the
    /// branch. Each ends in one `cat-file` of the blobs it names. A
    /// repository with no commit holds every decision file on disk as
    /// written since. Fails where git does, or a revision names no commit.
    pub(crate) fn graph_history(&self, range: GraphRange<'_>) -> Result<GraphHistory> {
        let repository = Repository::of(&self.root);
        let pathspec = format!("{DECISIONS_DIR}/");
        if !repository.exists()? || repository.status(&[&pathspec])?.head.is_none() {
            return self.all_written();
        }
        let (mut history, blobs) = match range {
            GraphRange::Origin(origin) => {
                let log = repository.log(None, &pathspec, MAX_HISTORY_COMMITS)?;
                of_origin(&log.commits, origin, log.cut)
            }
            GraphRange::Since(revision) => {
                let start = repository.commit_of(revision)?;
                let log = repository.log(Some(&start), &pathspec, MAX_HISTORY_COMMITS)?;
                let differ = repository.differ_from(&start, &pathspec)?;
                let mut since = after_start(&start, &differ);
                since.0.confirmed = confirmed(&log.commits);
                since.0.cut = log.cut;
                since
            }
            GraphRange::SinceAccept => {
                let start = match repository.last_with_subject(Tool::Accept.as_str())? {
                    Some(start) => start,
                    None => repository.first_commit()?,
                };
                after_start(&start, &repository.differ_from(&start, &pathspec)?)
            }
        };
        let ids: Vec<&Oid> = blobs.values().flatten().collect();
        let read = repository.blobs(&ids)?;
        // A blob the repository lacks reads as a file that is no decision,
        // so it is listed, not passed over.
        let parsed = |id: &Oid| read.get(id).and_then(|bytes| parse_decision(bytes));
        for (name, (before, after)) in blobs.files {
            if let Some(before) = before {
                // clone: the side after may key the name too.
                history.before.insert(name.clone(), parsed(&before));
            }
            let after = after.and_then(|after| parsed(&after));
            if let (Some(map), Some(after)) = (&mut history.after, after) {
                map.insert(name, after);
            }
        }
        Ok(history)
    }

    /// Every decision file on disk, as written with no side before.
    fn all_written(&self) -> Result<GraphHistory> {
        let names = list_toml_stems(&self.root.join(DECISIONS_DIR))?;
        Ok(GraphHistory {
            changed: names.into_iter().collect(),
            ..GraphHistory::default()
        })
    }
}

/// Each name's blob before and after a stretch.
#[derive(Default)]
struct Blobs {
    files: BTreeMap<String, (Option<Oid>, Option<Oid>)>,
}

impl Blobs {
    fn values(&self) -> impl Iterator<Item = Option<&Oid>> {
        let sides = self.files.values();
        sides.flat_map(|(before, after)| [before.as_ref(), after.as_ref()])
    }
}

/// The name of the decision whose file is `path`, from the graph's root.
fn name(path: &str) -> Option<&str> {
    let stem = path
        .strip_prefix(DECISIONS_DIR)?
        .strip_prefix('/')?
        .strip_suffix(".toml")?;
    (!stem.contains('/')).then_some(stem)
}

/// The stretch after `start` to the disk, whose files `differ` from it.
fn after_start(start: &Oid, differ: &[FileBlobs]) -> (GraphHistory, Blobs) {
    let mut history = GraphHistory {
        start: Some(start.to_string()),
        ..GraphHistory::default()
    };
    let mut blobs = Blobs::default();
    for file in differ {
        let Some(name) = name(&file.path) else {
            continue;
        };
        history.changed.insert(name.to_owned());
        if file.before.is_some() {
            history.holders.insert(name.to_owned(), start.to_string());
        }
        // clone: the blob names outlive the diff.
        blobs
            .files
            .insert(name.to_owned(), (file.before.clone(), None));
    }
    (history, blobs)
}

/// The stretch of the commits of `log` whose `Origin:` is `origin`: each
/// name's blob before the first of them that changed it and after the
/// last, the commit's parent holding the side before.
fn of_origin(log: &[LogCommit], origin: &str, cut: bool) -> (GraphHistory, Blobs) {
    let mut history = GraphHistory {
        after: Some(BTreeMap::new()),
        cut,
        ..GraphHistory::default()
    };
    let mut blobs = Blobs::default();
    // The newest first: the first seen gives the side after, the last the
    // side before.
    let ours = log
        .iter()
        .filter(|commit| commit.origin.as_deref() == Some(origin));
    for commit in ours {
        for file in &commit.files {
            let Some(name) = name(&file.path) else {
                continue;
            };
            history.changed.insert(name.to_owned());
            // clone: the blob names outlive the log.
            let entry = blobs
                .files
                .entry(name.to_owned())
                .or_insert((None, file.after.clone()));
            entry.0 = file.before.clone();
            match file.before {
                Some(_) => history
                    .holders
                    .insert(name.to_owned(), format!("{}^", commit.id)),
                None => history.holders.remove(name),
            };
        }
    }
    (history, blobs)
}

/// The names whose file an `accept` of `log` deleted.
fn confirmed(log: &[LogCommit]) -> BTreeSet<String> {
    let accepts = log
        .iter()
        .filter(|commit| commit.subject == Tool::Accept.as_str());
    let deleted = accepts.flat_map(|commit| commit.files.iter().filter(|f| f.after.is_none()));
    deleted
        .filter_map(|file| name(&file.path).map(str::to_owned))
        .collect()
}
