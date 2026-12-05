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
use crate::git::graph::{FileBlobs, Log, LogCommit, Oid, Repository};
use crate::store::format::{Store, list_toml_stems, parse_decision};
use crate::store::model::{DECISIONS_DIR, Decision};

use super::history::HAND_EDIT;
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
    /// The revision of the graph's repository that holds each name's file
    /// as a tool last wrote it before a hand edit: for a stretch to the
    /// disk, the parent of the oldest `hand edit` commit of the stretch
    /// that changed it, else the newest commit that did, else the start;
    /// for an origin, the parent of its first commit that changed it. A
    /// name whose file that revision lacks has none.
    pub(crate) holders: BTreeMap<String, String>,
    /// The names whose file an `accept` of the stretch deleted: removals
    /// the owner confirmed.
    pub(crate) confirmed: BTreeSet<String>,
    /// The names whose file an `accept` of the stretch wrote or deleted,
    /// each other file of the stretch a write of another tool or a hand
    /// edit; `None` where no commit holds the history, so it tells no
    /// writer apart. After the last `accept` there is none.
    pub(crate) answered: Option<BTreeSet<String>>,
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
    /// same `log`, `diff-index` and `ls-files`; for `Origin`, a `log` of
    /// the branch. Each ends in one `cat-file` of the blobs it names. A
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
                to_disk(&repository, &start, &pathspec)?
            }
            GraphRange::SinceAccept => {
                let start = match repository.last_with_subject(Tool::Accept.as_str())? {
                    Some(start) => start,
                    None => repository.first_commit()?,
                };
                to_disk(&repository, &start, &pathspec)?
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

/// The stretch of `repository`'s history after `start` to the disk, of the
/// files under `pathspec`: a `log` of its commits, a `diff-index` and an
/// `ls-files`.
fn to_disk(repository: &Repository, start: &Oid, pathspec: &str) -> Result<(GraphHistory, Blobs)> {
    let log = repository.log(Some(start), pathspec, MAX_HISTORY_COMMITS)?;
    let differ = repository.differ_from(start, pathspec)?;
    Ok(after_start(start, &log, &differ))
}

/// The stretch after `start` to the disk: `log`, its commits, and the
/// files on disk that `differ` from `start`.
fn after_start(start: &Oid, log: &Log, differ: &[FileBlobs]) -> (GraphHistory, Blobs) {
    let mut history = GraphHistory {
        confirmed: confirmed(&log.commits),
        answered: Some(answered(&log.commits)),
        start: Some(start.to_string()),
        cut: log.cut,
        ..GraphHistory::default()
    };
    let writes = writes(&log.commits);
    let mut blobs = Blobs::default();
    for file in differ {
        let Some(name) = name(&file.path) else {
            continue;
        };
        history.changed.insert(name.to_owned());
        let holder = match writes.get(name) {
            Some(written) => written.holder(),
            None => file.before.is_some().then(|| start.to_string()),
        };
        if let Some(holder) = holder {
            history.holders.insert(name.to_owned(), holder);
        }
        // clone: the blob names outlive the diff.
        blobs
            .files
            .insert(name.to_owned(), (file.before.clone(), None));
    }
    (history, blobs)
}

/// The commits of a stretch that changed one file.
struct Written<'l> {
    /// The newest, and its change of the file.
    newest: (&'l LogCommit, &'l FileBlobs),
    /// The oldest `hand edit`, and its change of the file.
    hand: Option<(&'l LogCommit, &'l FileBlobs)>,
}

/// The commits of `log`, newest first, that changed each file, by name.
fn writes(log: &[LogCommit]) -> BTreeMap<&str, Written<'_>> {
    let mut writes: BTreeMap<&str, Written<'_>> = BTreeMap::new();
    for commit in log {
        for file in &commit.files {
            let Some(name) = name(&file.path) else {
                continue;
            };
            let written = writes.entry(name).or_insert(Written {
                newest: (commit, file),
                hand: None,
            });
            if commit.subject == HAND_EDIT {
                written.hand = Some((commit, file));
            }
        }
    }
    writes
}

impl Written<'_> {
    /// The revision that holds the file as a tool last wrote it before a
    /// hand edit: the parent of the oldest `hand edit`, else the newest
    /// commit; `None` where it holds no file there.
    fn holder(&self) -> Option<String> {
        match self.hand {
            Some((commit, file)) => file.before.is_some().then(|| format!("{}^", commit.id)),
            None => {
                let (commit, file) = self.newest;
                file.after.is_some().then(|| commit.id.to_string())
            }
        }
    }
}

/// The stretch of the commits of `log` whose `Origin:` is `origin`: each
/// name's blob before the first of them that changed it and after the
/// last, the commit's parent holding the side before.
fn of_origin(log: &[LogCommit], origin: &str, cut: bool) -> (GraphHistory, Blobs) {
    // The newest first: the first seen gives the side after, the last the
    // side before.
    let ours: Vec<&LogCommit> = log
        .iter()
        .filter(|commit| commit.origin.as_deref() == Some(origin))
        .collect();
    let mut history = GraphHistory {
        after: Some(BTreeMap::new()),
        answered: Some(answered(ours.iter().copied())),
        cut,
        ..GraphHistory::default()
    };
    let mut blobs = Blobs::default();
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
    let deleted = accepted_files(log.iter()).filter(|file| file.after.is_none());
    deleted
        .filter_map(|file| name(&file.path).map(str::to_owned))
        .collect()
}

/// The names whose file an `accept` of `log` wrote or deleted.
fn answered<'l>(log: impl IntoIterator<Item = &'l LogCommit>) -> BTreeSet<String> {
    let files = accepted_files(log.into_iter());
    files
        .filter_map(|file| name(&file.path).map(str::to_owned))
        .collect()
}

/// The files the `accept` commits of `log` changed.
fn accepted_files<'l>(
    log: impl Iterator<Item = &'l LogCommit>,
) -> impl Iterator<Item = &'l FileBlobs> {
    let accepts = log.filter(|commit| commit.subject == Tool::Accept.as_str());
    accepts.flat_map(|commit| &commit.files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oid(digit: char) -> Oid {
        Oid::try_from(digit.to_string().repeat(40)).unwrap()
    }

    fn file(name: &str, before: Option<char>, after: Option<char>) -> FileBlobs {
        FileBlobs {
            path: format!("{DECISIONS_DIR}/{name}.toml"),
            before: before.map(oid),
            after: after.map(oid),
        }
    }

    fn commit(id: char, subject: &str, files: Vec<FileBlobs>) -> LogCommit {
        LogCommit {
            id: oid(id),
            subject: subject.to_owned(),
            origin: None,
            files,
        }
    }

    /// Each file a stretch changed is held where a tool last wrote it
    /// before a hand edit: the parent of the oldest `hand edit` that
    /// changed it, else the newest commit that did, else the start; one
    /// that revision lacks, as a file a hand edit added, has no holder.
    #[test]
    fn a_holder_holds_a_file_as_a_tool_last_wrote_it_before_a_hand_edit() {
        // The newest first.
        let log = Log {
            commits: vec![
                commit(
                    '3',
                    HAND_EDIT,
                    vec![
                        file("flipped", Some('a'), Some('b')),
                        file("written", None, Some('c')),
                    ],
                ),
                commit(
                    '2',
                    Tool::Apply.as_str(),
                    vec![
                        file("flipped", None, Some('a')),
                        file("recorded", None, Some('e')),
                        file("rewritten", Some('d'), Some('e')),
                    ],
                ),
                commit(
                    '1',
                    HAND_EDIT,
                    vec![file("rewritten", Some('f'), Some('d'))],
                ),
            ],
            cut: false,
        };
        let differ: Vec<FileBlobs> = [
            ("flipped", None),
            ("recorded", None),
            ("rewritten", Some('f')),
            ("untouched", Some('f')),
            ("new", None),
            ("written", None),
        ]
        .into_iter()
        .map(|(name, before)| file(name, before, None))
        .collect();

        let (history, _) = after_start(&oid('0'), &log, &differ);

        let holders: Vec<(&str, &str)> = history
            .holders
            .iter()
            .map(|(name, holder)| (name.as_str(), holder.as_str()))
            .collect();
        let parent = |id: char| format!("{}^", oid(id));
        assert_eq!(
            holders,
            [
                ("flipped", parent('3').as_str()),
                ("recorded", oid('2').to_string().as_str()),
                ("rewritten", parent('1').as_str()),
                ("untouched", oid('0').to_string().as_str()),
            ]
        );
        assert_eq!(history.answered, Some(BTreeSet::new()));
    }
}
