//! What a shared graph's own history says of its decisions, for a review
//! of what a stretch of it changed: the decisions each side holds, the
//! commit that holds the side before, and each accepted text a hand edit
//! wrote. The stretch is the commits after a revision, those of one
//! origin, or those after the last `accept`, after the first commit where
//! none is; the side after is the graph on disk, but for an origin, whose
//! side after is each decision at the last commit of that origin. Reads
//! only: the graph repository is asked, never written.
//!
//! A commit's subject names its writer: a tool's, an `accept`'s, or else a
//! hand edit's, as a `hand edit` commit is, and so is what the disk holds
//! that the branch's commit does not. An accepted text is by hand where a
//! hand edit wrote a text its file did not hold as accepted and no step
//! since gave the file back a text that no hand edit wrote: what the
//! owner accepted, what a tool wrote from it, or what an `accept` wrote. A
//! tool's write changes no text's standing, and a move ([`Moves`])
//! carries it to the new name; the moves of the stretch's steps chain into
//! its renames. A file whose start reads as no decision, as across a
//! migration, goes unjudged. The history tells an edit of the files, never
//! a rewrite of the history itself. The walk's cost is proportional to the
//! commits and blobs of the names a hand edit touched and of those renames
//! took them to, none for a stretch without one; the moves read the blobs
//! a commit took away and added where it did both, none for a stretch
//! without a rename.

use std::collections::{BTreeMap, BTreeSet};

use crate::Result;
use crate::git::graph::{FileBlobs, Log, LogCommit, Oid, Repository};
use crate::store::format::{Store, list_toml_stems, parse_decision};
use crate::store::graph::ProjectState;
use crate::store::model::{DECISIONS_DIR, Decision, Text};

use super::history::HAND_EDIT;
use super::message::Tool;
use super::moves::{Moves, Writer, moving, name};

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
    /// By each name the side after holds a file under, the name in
    /// `before` that the stretch's moves carried it from, where the side
    /// after holds no file under that name and `before` none under this.
    pub(crate) renamed: BTreeMap<String, String>,
    /// The revision of the graph's repository that holds each name's file
    /// as a tool last wrote it before a hand edit: for a stretch to the
    /// disk, the parent of the oldest `hand edit` commit of the stretch
    /// that changed it, else the newest commit that did, or its parent
    /// where that commit took it away, else the start;
    /// for an origin, the parent of its first commit that changed it. A
    /// name whose file that revision lacks has none.
    pub(crate) holders: BTreeMap<String, String>,
    /// The names whose file an `accept` of the stretch deleted: removals
    /// the owner confirmed.
    pub(crate) confirmed: BTreeSet<String>,
    /// Each name whose accepted text a hand edit of the stretch wrote, by
    /// name, with where to restore it from: none for an origin, whose
    /// commits are its tools' alone; `None` where no commit holds the
    /// history, so it tells no writer apart.
    pub(crate) by_hand: Option<BTreeMap<String, ByHand>>,
    /// The commit the stretch starts after; `None` from the first.
    pub(crate) start: Option<String>,
    /// Whether the walk stopped at [`MAX_HISTORY_COMMITS`] before the
    /// stretch's start.
    pub(crate) cut: bool,
}

impl Store {
    /// What `range` of the graph's history changed, from its repository,
    /// `disk` the graph on disk: a `rev-parse` of the branch's commit,
    /// then for `Origin` a `log` of the branch and one `cat-file` of the
    /// blobs it names; else for `Since` one more `rev-parse` of the
    /// revision, for `SinceAccept` a `rev-list` for the last `accept` and
    /// one more for the first commit where none is, then the stretch read
    /// to the disk ([`to_disk`]). A repository with no commit holds every
    /// decision file on disk as written since. Fails where git does, or a
    /// revision names no commit.
    pub(crate) fn graph_history(
        &self,
        range: GraphRange<'_>,
        disk: &ProjectState,
    ) -> Result<GraphHistory> {
        let repository = Repository::of(&self.root);
        let head = match repository.exists()? {
            true => repository.branch_head()?,
            false => None,
        };
        let Some(head) = head else {
            return self.all_written();
        };
        let start = match range {
            GraphRange::Origin(origin) => {
                let pathspec = format!("{DECISIONS_DIR}/");
                let log = repository.log(None, &pathspec, MAX_HISTORY_COMMITS)?;
                // The newest first.
                let ours: Vec<&LogCommit> = log
                    .commits
                    .iter()
                    .filter(|commit| commit.origin.as_deref() == Some(origin))
                    .collect();
                let (history, blobs) = of_origin(&ours, log.cut);
                let moving = moving(ours.iter().copied()).map(Some);
                let read = Read::of(&repository, blobs.values().chain(moving))?;
                let moves = Moves::of_commits(ours.iter().rev().copied(), &read.decisions);
                let mut history = read.sides(history, blobs);
                history.renamed = moves.renamed(&history.before);
                return Ok(history);
            }
            GraphRange::Since(revision) => repository.commit_of(revision)?,
            GraphRange::SinceAccept => match repository.last_with_subject(Tool::Accept.as_str())? {
                Some(start) => start,
                None => repository.first_commit()?,
            },
        };
        to_disk(&repository, &start, &head, disk)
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

/// The decisions the blobs a stretch names hold, each blob read once.
struct Read {
    decisions: BTreeMap<Oid, Decision>,
}

impl Read {
    /// The decisions of `blobs` from one `cat-file` of `repository`. A blob
    /// the repository lacks, or one that is no decision, holds none.
    fn of<'b>(
        repository: &Repository,
        blobs: impl Iterator<Item = Option<&'b Oid>>,
    ) -> Result<Self> {
        let ids: BTreeSet<&Oid> = blobs.flatten().collect();
        let ids: Vec<&Oid> = ids.into_iter().collect();
        let read = repository.blobs(&ids)?;
        let parsed = read.into_iter().filter_map(|(id, bytes)| {
            let decision = parse_decision(&bytes)?;
            Some((id, decision))
        });
        Ok(Self {
            decisions: parsed.collect(),
        })
    }

    /// The file `blob` holds: none where it is `None`.
    fn file(&self, blob: Option<&Oid>) -> File<'_> {
        match blob {
            None => File::Absent,
            Some(id) => self.decisions.get(id).map_or(File::Unread, File::Decision),
        }
    }

    /// `history` with each side `blobs` names read: a file that is no
    /// decision is listed, not passed over.
    fn sides(&self, mut history: GraphHistory, blobs: Blobs) -> GraphHistory {
        // clone: the history outlives the blobs read.
        let decision = |id: &Oid| self.decisions.get(id).cloned();
        for (name, (before, after)) in blobs.files {
            if let Some(before) = before {
                // clone: the side after may key the name too.
                history.before.insert(name.clone(), decision(&before));
            }
            let after = after.and_then(|after| decision(&after));
            if let (Some(map), Some(after)) = (&mut history.after, after) {
                map.insert(name, after);
            }
        }
        history
    }
}

impl Blobs {
    fn values(&self) -> impl Iterator<Item = Option<&Oid>> {
        let sides = self.files.values();
        sides.flat_map(|(before, after)| [before.as_ref(), after.as_ref()])
    }
}

/// The stretch of `repository`'s history after `start` to the disk, `head`
/// the branch's commit and `disk` the graph on disk: a `log` of its
/// commits, a `diff-index` from `start`, one from `head` where the stretch
/// changed a decision file, an `ls-files`, and one `cat-file` of the blobs
/// the sides, the walk of the names a hand edit could have marked
/// ([`candidates`]) and the moves ([`moving`]) name.
fn to_disk(
    repository: &Repository,
    start: &Oid,
    head: &Oid,
    disk: &ProjectState,
) -> Result<GraphHistory> {
    let pathspec = format!("{DECISIONS_DIR}/");
    let log = repository.log(Some(start), &pathspec, MAX_HISTORY_COMMITS)?;
    let mut differ = repository.differ_from(start, &pathspec)?;
    let tracked = differ.len();
    differ.extend(repository.untracked(&pathspec)?);
    // With no commit in the stretch, `head` holds `start`'s decision files.
    let since_head = match log.commits.is_empty() {
        true => None,
        false => Some(repository.differ_from(head, &pathspec)?),
    };
    // What differs from `head`: an untracked file differs from any commit.
    let (from_head, untracked): (&[FileBlobs], &[FileBlobs]) = match &since_head {
        Some(files) => (files, differ.get(tracked..).unwrap_or_default()),
        None => (&differ, &[]),
    };
    let unsettled: Vec<&FileBlobs> = from_head.iter().chain(untracked).collect();
    let names = unsettled.iter().filter_map(|file| name(&file.path));
    let candidates = candidates(&log.commits, names);
    let (history, blobs) = after_start(start, &log, &differ);
    let stepped = stepped(&log.commits, &candidates);
    // The disk's step moves from the branch's commit's blobs.
    let at_head = unsettled.iter().filter_map(|file| file.before.as_ref());
    let moving = stepped.chain(moving(log.commits.iter())).chain(at_head);
    let read = Read::of(repository, blobs.values().chain(moving.map(Some)))?;
    let head = head.to_string();
    let moves = Moves::of_commits(log.commits.iter().rev(), &read.decisions).with_disk(
        &head,
        &unsettled,
        &read.decisions,
        disk,
    );
    let stretch = Stretch {
        log: &log.commits,
        differ: &differ,
        head,
        moves: &moves,
    };
    let by_hand = Walk::over(candidates).marked(&stretch, &read, disk);
    let mut history = read.sides(history, blobs);
    history.by_hand = Some(by_hand);
    history.renamed = moves.renamed(&history.before);
    Ok(history)
}

/// The stretch after `start` to the disk: `log`, its commits, and the
/// files on disk that `differ` from `start`.
fn after_start(start: &Oid, log: &Log, differ: &[FileBlobs]) -> (GraphHistory, Blobs) {
    let mut history = GraphHistory {
        confirmed: confirmed(&log.commits),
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
    /// commit, or its parent where it took the file away, as a rename
    /// does; `None` where it holds no file there.
    fn holder(&self) -> Option<String> {
        let parent = |commit: &LogCommit| format!("{}^", commit.id);
        match self.hand {
            Some((commit, file)) => file.before.is_some().then(|| parent(commit)),
            None => match self.newest {
                (commit, FileBlobs { after: Some(_), .. }) => Some(commit.id.to_string()),
                (commit, file) => file.before.is_some().then(|| parent(commit)),
            },
        }
    }
}

/// The stretch of `ours`, the commits of one origin, the newest first:
/// each name's blob before the first of them that changed it and after the
/// last, the commit's parent holding the side before.
fn of_origin(ours: &[&LogCommit], cut: bool) -> (GraphHistory, Blobs) {
    let mut history = GraphHistory {
        after: Some(BTreeMap::new()),
        by_hand: Some(BTreeMap::new()),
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
    let accepts = log
        .iter()
        .filter(|commit| commit.subject == Tool::Accept.as_str());
    let deleted = accepts.flat_map(|commit| commit.files.iter().filter(|f| f.after.is_none()));
    deleted
        .filter_map(|file| name(&file.path).map(str::to_owned))
        .collect()
}

/// Where an accepted text a hand edit wrote is restored from: the file it
/// changed as it was before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ByHand {
    /// The decision whose file the hand edit changed: the one it is listed
    /// by, or the one a tool's rename since took its text from.
    pub(crate) from: String,
    /// The revision that holds `from`'s file as it was before the hand
    /// edit; `None` where it held none.
    pub(crate) holder: Option<String>,
}

/// A decision file as a step leaves it.
#[derive(Debug, Clone, Copy)]
enum File<'d> {
    Absent,
    /// A blob that holds no decision: the text it holds is unknown.
    Unread,
    Decision(&'d Decision),
}

/// One name's file as the walk holds it.
struct Held<'d> {
    /// `Unread` only where its first blob is: a later blob that reads as
    /// no decision leaves the walk holding the last one that did.
    file: File<'d>,
    /// The hand edit that wrote its accepted text, where one did.
    by_hand: Option<ByHand>,
}

/// A step's change of one name.
struct Step<'d> {
    name: &'d str,
    /// The file before the stretch, where the walk does not yet hold it.
    start: File<'d>,
    after: File<'d>,
}

/// A stretch to the disk, as its walk reads it.
struct Stretch<'d> {
    /// Its commits, the newest first.
    log: &'d [LogCommit],
    /// The files on disk that differ from its start, each with its blob
    /// there.
    differ: &'d [FileBlobs],
    /// The branch's commit, which the disk's own step starts from.
    head: String,
    /// What each of its steps moved.
    moves: &'d Moves<'d>,
}

/// The names a hand edit of the stretch whose commits are `log`, the
/// newest first, could have marked: each a hand edit's commit changed,
/// each of `unsettled`, whose file on disk differs from the branch's
/// commit, and each a tool's commit added or took away beside one of them
/// it took away, as a mark moves with its text. A name outside them holds
/// no mark, and the walk of them alone marks what the walk of every name
/// does: what a tool's step took away beside them matters to none of them.
fn candidates<'l>(
    log: &'l [LogCommit],
    unsettled: impl Iterator<Item = &'l str>,
) -> BTreeSet<&'l str> {
    let names = |files: &'l [FileBlobs]| files.iter().filter_map(|file| name(&file.path));
    let mut candidates: BTreeSet<&str> = unsettled.collect();
    let (mut tools, mut hands) = (Vec::new(), Vec::new());
    for commit in log {
        match Tool::of_subject(&commit.subject) {
            None => hands.push(commit),
            Some(Tool::Init | Tool::Fmt | Tool::Migrate | Tool::Apply) => tools.push(commit),
            // An `accept` carries no mark: what it writes is the owner's.
            Some(Tool::Accept) => {}
        }
    }
    candidates.extend(hands.iter().flat_map(|commit| names(&commit.files)));
    // Each round follows one more link of a chain of renames.
    loop {
        let before = candidates.len();
        for commit in &tools {
            let moved: Vec<&FileBlobs> = commit
                .files
                .iter()
                .filter(|file| file.before.is_none() || file.after.is_none())
                .collect();
            let takes = moved.iter().any(|file| {
                file.after.is_none() && name(&file.path).is_some_and(|n| candidates.contains(n))
            });
            if takes {
                candidates.extend(moved.iter().filter_map(|file| name(&file.path)));
            }
        }
        if candidates.len() == before {
            return candidates;
        }
    }
}

/// The blobs of each change `log` holds of a name of `candidates`, each
/// side.
fn stepped<'l>(log: &'l [LogCommit], candidates: &BTreeSet<&str>) -> impl Iterator<Item = &'l Oid> {
    let files = log.iter().flat_map(|commit| &commit.files);
    let files = files.filter(|file| name(&file.path).is_some_and(|n| candidates.contains(n)));
    let blobs: Vec<&Oid> = files
        .flat_map(|file| [file.before.as_ref(), file.after.as_ref()])
        .flatten()
        .collect();
    blobs.into_iter()
}

/// The walk of a stretch's steps over its candidate names, the oldest
/// first: what each leaves of each name's file and of its accepted text's
/// standing.
struct Walk<'d> {
    /// The names walked: no other name's file is held or read.
    candidates: BTreeSet<&'d str>,
    held: BTreeMap<&'d str, Held<'d>>,
    /// By name, each accepted text no hand edit wrote: its start's, each
    /// a step left that was not by hand, and from an `accept` on, that
    /// one's alone.
    sound: BTreeMap<&'d str, Vec<Text<'d>>>,
}

impl<'d> Walk<'d> {
    fn over(candidates: BTreeSet<&'d str>) -> Self {
        Self {
            candidates,
            held: BTreeMap::new(),
            sound: BTreeMap::new(),
        }
    }

    /// Each candidate whose file holds an accepted text a hand edit of
    /// `stretch` wrote, by name, its blobs read from `read` and `disk` the
    /// graph on disk: its commits, the oldest first, then the step from
    /// its branch's commit to the disk. With no candidate there is no walk.
    fn marked(
        mut self,
        stretch: &Stretch<'d>,
        read: &'d Read,
        disk: &'d ProjectState,
    ) -> BTreeMap<String, ByHand> {
        if self.candidates.is_empty() {
            return BTreeMap::new();
        }
        for commit in stretch.log.iter().rev() {
            self.commit(commit, read, stretch.moves.of_commit(&commit.id));
        }
        self.disk(stretch, read, disk);
        self.by_hand()
    }

    /// The step of `commit`, its files of the candidates read from `read`,
    /// which moved what `moved` names.
    fn commit(
        &mut self,
        commit: &'d LogCommit,
        read: &'d Read,
        moved: Option<&BTreeMap<&'d str, &'d str>>,
    ) {
        let steps = commit.files.iter().filter_map(|file| {
            let name = name(&file.path).filter(|name| self.candidates.contains(name))?;
            Some(Step {
                name,
                start: read.file(file.before.as_ref()),
                after: read.file(file.after.as_ref()),
            })
        });
        let steps: Vec<Step<'d>> = steps.collect();
        if !steps.is_empty() {
            self.step(&Writer::of(commit), &steps, moved);
        }
    }

    /// The step from the branch's commit of `stretch` to `disk`, the graph
    /// on disk, of each candidate the walk holds or whose file on disk
    /// differs from the stretch's start, that start read from `read`.
    fn disk(&mut self, stretch: &Stretch<'d>, read: &'d Read, disk: &'d ProjectState) {
        let differ = stretch.differ.iter().filter_map(|file| {
            let name = name(&file.path).filter(|name| self.candidates.contains(name))?;
            Some((name, read.file(file.before.as_ref())))
        });
        let mut starts: BTreeMap<&'d str, File<'d>> = differ.collect();
        for name in self.held.keys() {
            starts.entry(name).or_insert(File::Absent);
        }
        let steps: Vec<Step<'d>> = starts
            .into_iter()
            .map(|(name, start)| Step {
                name,
                start,
                after: disk
                    .decision_file(name)
                    .map_or(File::Absent, File::Decision),
            })
            .collect();
        // clone: a hand edit's writer owns the revision its mark restores
        // from.
        let parent = stretch.head.clone();
        self.step(
            &Writer::Hand { parent },
            &steps,
            Some(stretch.moves.of_disk()),
        );
    }

    /// The step `steps` of `writer`, which moved what `moved` names.
    fn step(
        &mut self,
        writer: &Writer,
        steps: &[Step<'d>],
        moved: Option<&BTreeMap<&'d str, &'d str>>,
    ) {
        for step in steps {
            if !self.held.contains_key(step.name) {
                self.start(step.name, step.start);
            }
        }
        // By each decision the step took away, its standing, which the file
        // it moved to carries on.
        let gone: BTreeMap<&str, Option<ByHand>> = steps
            .iter()
            .filter(|step| matches!(step.after, File::Absent))
            .filter_map(|step| {
                let held = self.held.get(step.name)?;
                let File::Decision(_) = held.file else {
                    return None;
                };
                // clone: the text's standing passes to the file it moves to.
                Some((step.name, held.by_hand.clone()))
            })
            .collect();
        for step in steps {
            let held = match step.after {
                // The walk holds the last file that read.
                File::Unread => continue,
                File::Absent => Held {
                    file: File::Absent,
                    by_hand: None,
                },
                File::Decision(decision) => {
                    let from = moved.and_then(|moved| moved.get(step.name));
                    let carried = from.and_then(|from| gone.get(from));
                    self.written(writer, step.name, decision, carried)
                }
            };
            self.held.insert(step.name, held);
        }
    }

    /// `name`'s file `start`, as the stretch's start holds it: its
    /// accepted text, where it reads, no hand edit wrote.
    fn start(&mut self, name: &'d str, start: File<'d>) {
        if let File::Decision(decision) = start {
            self.sound
                .entry(name)
                .or_default()
                .extend(Text::accepted(decision));
        }
        let held = Held {
            file: start,
            by_hand: None,
        };
        self.held.insert(name, held);
    }

    /// `name`'s file once a step of `writer` wrote `decision` to it,
    /// `carried` the standing of the decision the step moved it from.
    fn written(
        &mut self,
        writer: &Writer,
        name: &'d str,
        decision: &'d Decision,
        carried: Option<&Option<ByHand>>,
    ) -> Held<'d> {
        let by_hand = self.standing(writer, name, decision, carried);
        if let (None, Some(text)) = (&by_hand, Text::accepted(decision)) {
            let sound = self.sound.entry(name).or_default();
            if *writer == Writer::Accept {
                sound.clear();
            }
            sound.push(text);
        }
        Held {
            file: File::Decision(decision),
            by_hand,
        }
    }

    /// The hand edit that wrote the accepted text of `decision`, written to
    /// `name`'s file by a step of `writer`, `carried` the standing of the
    /// decision the step moved it from; `None` where none did.
    fn standing(
        &self,
        writer: &Writer,
        name: &str,
        decision: &Decision,
        carried: Option<&Option<ByHand>>,
    ) -> Option<ByHand> {
        let text = Text::accepted(decision)?;
        let sound = self
            .sound
            .get(name)
            .is_some_and(|texts| texts.contains(&text));
        if *writer == Writer::Accept || sound {
            return None;
        }
        let held = self.held.get(name)?;
        // clone: each mark passes on to the file the step leaves, and the
        // walk keeps the one it read.
        match (writer, held.file) {
            // A start that reads as no decision leaves nothing to judge by.
            (_, File::Unread) | (Writer::Accept, _) => None,
            (Writer::Tool, File::Decision(_)) => held.by_hand.clone(),
            (Writer::Tool | Writer::Hand { .. }, File::Absent) if carried.is_some() => {
                carried.cloned().flatten()
            }
            (Writer::Tool, File::Absent) => None,
            (Writer::Hand { parent }, File::Absent | File::Decision(_)) => {
                held.by_hand.clone().or_else(|| {
                    let present = matches!(held.file, File::Decision(_));
                    Some(ByHand {
                        from: name.to_owned(),
                        holder: present.then(|| parent.to_owned()),
                    })
                })
            }
        }
    }

    /// Each name whose file holds an accepted text a hand edit wrote, by
    /// name.
    fn by_hand(self) -> BTreeMap<String, ByHand> {
        let held = self.held.into_iter().filter_map(|(name, held)| {
            let File::Decision(decision) = held.file else {
                return None;
            };
            Text::accepted(decision)?;
            Some((name.to_owned(), held.by_hand?))
        });
        held.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::{AcceptedText, Status};
    use crate::store::seeded::SplitMix64;
    use crate::store::testing::{empty_state, sample_decision};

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
    /// changed it, else the newest commit that did, or its parent where
    /// that commit took it away, else the start; one that revision lacks,
    /// as a file a hand edit added, has no holder.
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
                        file("moved", Some('b'), None),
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
            ("moved", Some('b')),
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
                ("moved", parent('2').as_str()),
                ("recorded", oid('2').to_string().as_str()),
                ("rewritten", parent('1').as_str()),
                ("untouched", oid('0').to_string().as_str()),
            ]
        );
    }

    /// A decision of the choice `choice`, accepted where `accepted`, else
    /// a proposal never accepted.
    fn decision(choice: &str, accepted: bool) -> Decision {
        let mut decision = sample_decision("project");
        decision.choice = choice.to_owned();
        if !accepted {
            decision.status = Status::Proposed {
                accepted_text: None,
            };
        }
        decision
    }

    /// The names `log`, newest first, then the disk `disk`, leave by hand,
    /// each blob of `decisions` read as its decision; no file on disk
    /// differs from the branch's commit, nor from the stretch's start but
    /// those the log changed.
    fn walked(
        log: &[LogCommit],
        decisions: Vec<(char, Decision)>,
        disk: &ProjectState,
    ) -> BTreeMap<String, ByHand> {
        let read = Read {
            decisions: decisions.into_iter().map(|(id, d)| (oid(id), d)).collect(),
        };
        let head = oid('f').to_string();
        let moves = Moves::of_commits(log.iter().rev(), &read.decisions).with_disk(
            &head,
            &[],
            &read.decisions,
            disk,
        );
        let stretch = Stretch {
            log,
            differ: &[],
            head,
            moves: &moves,
        };
        Walk::over(candidates(log, std::iter::empty())).marked(&stretch, &read, disk)
    }

    /// A seeded history of a few names: a start, commits of hand edits,
    /// tools and `accept`s that rewrite files, delete them and move a text
    /// to a new name, some as a rename with a repair keeps its `created`,
    /// then a disk that differs from the branch's commit; a blob of
    /// [`UNREAD`] holds no decision.
    struct History {
        log: Vec<LogCommit>,
        differ: Vec<FileBlobs>,
        /// The files on disk that differ from the branch's commit, each
        /// with its blob there.
        unsettled: Vec<FileBlobs>,
        read: Read,
        disk: ProjectState,
    }

    /// The blob that reads as no decision.
    const UNREAD: usize = 99;

    impl History {
        const NAMES: [&str; 5] = ["a", "b", "c", "d", "e"];

        /// The decision blob `blob` holds: one of two choices and two
        /// `created`, accepted, a proposal, or a revision keeping the
        /// accepted text.
        fn decision(blob: usize) -> Decision {
            let mut decision = sample_decision("project");
            decision.choice = format!("choice {}", blob % 3);
            if blob / 3 % 2 == 1 {
                decision.created = "2025-07-01T10:00:00Z".parse().unwrap();
            }
            decision.status = match blob / 6 {
                0 => Status::Accepted { via: None },
                1 => Status::Proposed {
                    accepted_text: None,
                },
                _ => Status::Proposed {
                    accepted_text: Some(AcceptedText {
                        choice: "choice 0".to_owned(),
                        reason: decision.reason.clone(),
                        alternatives: Vec::new(),
                        via: None,
                        proof: None,
                    }),
                },
            };
            decision
        }

        fn blob(blob: usize) -> Oid {
            Oid::try_from(format!("{:040x}", blob + 1)).unwrap()
        }

        fn seeded(rng: &mut SplitMix64) -> Self {
            let draw = |rng: &mut SplitMix64| match rng.below(8) {
                0 => None,
                1 if (rng.below(3) == 0) => Some(UNREAD),
                _ => Some(rng.below(18)),
            };
            let start: Vec<Option<usize>> = Self::NAMES.iter().map(|_| draw(rng)).collect();
            let mut now = start.clone();
            let mut log = Vec::new();
            for id in 0..rng.within(&(1..=10)) {
                let subject = [HAND_EDIT, "apply", "accept", "migrate", "a commit by hand"];
                let subject = subject[rng.below(subject.len())];
                let mut after = now.clone();
                let from = rng.below(Self::NAMES.len());
                let to = rng.below(Self::NAMES.len());
                let beside = rng.below(Self::NAMES.len());
                match (rng.below(3), now[from]) {
                    // A move, its text kept or rewritten with its `created`,
                    // and at times another file taken away beside it.
                    (0, Some(blob)) if blob != UNREAD && now[to].is_none() => {
                        after[from] = None;
                        after[to] = Some(match rng.below(2) == 0 {
                            true => blob,
                            false => blob / 3 * 3 + (blob + 1) % 3,
                        });
                        if beside != to && rng.below(2) == 0 {
                            after[beside] = None;
                            // The new file may hold the other one's text.
                            if let Some(text) = now[beside].filter(|&blob| blob != UNREAD) {
                                after[to] = Some(text);
                            }
                        }
                    }
                    _ => after[from] = draw(rng),
                }
                let files = Self::changed(&now, &after);
                if files.is_empty() {
                    continue;
                }
                let id = Oid::try_from(format!("{:040x}", 1000 + id)).unwrap();
                log.insert(
                    0,
                    LogCommit {
                        id,
                        subject: subject.to_owned(),
                        origin: None,
                        files,
                    },
                );
                now = after;
            }
            let mut on_disk = now.clone();
            for name in 0..Self::NAMES.len() {
                if rng.below(3) == 0 {
                    on_disk[name] = draw(rng).filter(|&blob| blob != UNREAD);
                }
                if on_disk[name] == Some(UNREAD) {
                    on_disk[name] = now[name].filter(|&blob| blob != UNREAD);
                }
            }
            let mut disk = empty_state();
            for (name, blob) in Self::NAMES.iter().zip(&on_disk) {
                if let Some(blob) = blob {
                    disk.place((*name).to_owned(), Self::decision(*blob));
                }
            }
            let unsettled = Self::changed(&now, &on_disk);
            let differ = Self::changed(&start, &on_disk);
            let decisions = (0..18).map(|blob| (Self::blob(blob), Self::decision(blob)));
            Self {
                log,
                differ,
                unsettled,
                read: Read {
                    decisions: decisions.collect(),
                },
                disk,
            }
        }

        /// The files whose blob differs between `before` and `after`.
        fn changed(before: &[Option<usize>], after: &[Option<usize>]) -> Vec<FileBlobs> {
            let names = Self::NAMES.iter().zip(before.iter().zip(after));
            let changed = names.filter(|(_, (before, after))| before != after);
            changed
                .map(|(name, (before, after))| FileBlobs {
                    path: format!("{DECISIONS_DIR}/{name}.toml"),
                    before: before.map(Self::blob),
                    after: after.map(Self::blob),
                })
                .collect()
        }

        /// What the walk over `names` marks.
        fn marked(&self, names: BTreeSet<&str>) -> BTreeMap<String, ByHand> {
            let head = "head".to_owned();
            let unsettled: Vec<&FileBlobs> = self.unsettled.iter().collect();
            let moves = Moves::of_commits(self.log.iter().rev(), &self.read.decisions);
            let moves = moves.with_disk(&head, &unsettled, &self.read.decisions, &self.disk);
            let stretch = Stretch {
                log: &self.log,
                differ: &self.differ,
                head,
                moves: &moves,
            };
            Walk::over(names).marked(&stretch, &self.read, &self.disk)
        }
    }

    /// The walk over the candidates alone marks what the walk over every
    /// name marks, over seeded histories of hand edits, tools' writes,
    /// renames by text and by `created`, `accept`s, blobs that read as no
    /// decision and a disk that differs from the branch's commit.
    #[test]
    fn the_walk_over_the_candidates_marks_what_the_walk_over_every_name_does() {
        let mut rng = SplitMix64::new(11);
        let (mut marked, mut narrowed) = (0, 0);
        for round in 0..10_000 {
            let history = History::seeded(&mut rng);
            let unsettled = history.unsettled.iter().filter_map(|file| name(&file.path));
            let candidates = candidates(&history.log, unsettled);

            let every = history.marked(History::NAMES.into_iter().collect());

            marked += usize::from(!every.is_empty());
            narrowed += usize::from(candidates.len() < History::NAMES.len());
            assert_eq!(history.marked(candidates), every, "round {round}");
        }
        assert!(marked > 100 && narrowed > 100, "{marked} {narrowed}");
    }

    /// A stretch with no hand edit, its disk as its branch's commit holds
    /// it, has no candidate: no blob of its commits is read and no walk
    /// runs.
    #[test]
    fn a_stretch_with_no_hand_edit_reads_no_blob_of_its_commits() {
        let log = [
            commit(
                '2',
                Tool::Apply.as_str(),
                vec![file("a", Some('b'), Some('c'))],
            ),
            commit(
                '1',
                Tool::Migrate.as_str(),
                vec![file("a", Some('a'), Some('b'))],
            ),
            commit('0', Tool::Accept.as_str(), vec![file("b", None, Some('d'))]),
        ];

        let candidates = candidates(&log, std::iter::empty());

        assert_eq!(candidates, BTreeSet::new());
        assert_eq!(stepped(&log, &candidates).count(), 0);
    }

    /// A tool's rename carries a hand acceptance to the new name though
    /// its batch rewrote the text too, as a repair of its proof does: the
    /// file the tool added keeps the decision's `created`.
    #[test]
    fn a_tool_s_rename_carries_a_hand_acceptance_whatever_its_batch_rewrote() {
        let mut repaired = decision("p", true);
        repaired.reason = "a reason a repair of its proof stands for".to_owned();
        let log = [
            commit(
                '2',
                Tool::Apply.as_str(),
                vec![file("old", Some('b'), None), file("new", None, Some('c'))],
            ),
            commit('1', HAND_EDIT, vec![file("old", Some('a'), Some('b'))]),
        ];
        let mut disk = empty_state();
        disk.place("new".to_owned(), repaired.clone());
        let decisions = vec![
            ('a', decision("p", false)),
            ('b', decision("p", true)),
            ('c', repaired),
        ];

        let by_hand = walked(&log, decisions, &disk);

        let hand = ByHand {
            from: "old".to_owned(),
            holder: Some(format!("{}^", oid('1'))),
        };
        assert_eq!(by_hand, BTreeMap::from([("new".to_owned(), hand)]));
    }

    /// A blob that reads as no decision changes no file's standing: a hand
    /// acceptance broken by one hand edit and mended by the next is still
    /// by hand, restored from before the first.
    #[test]
    fn a_blob_that_reads_as_no_decision_keeps_its_file_s_standing() {
        let log = [
            commit('3', HAND_EDIT, vec![file("flipped", Some('c'), Some('b'))]),
            commit('2', HAND_EDIT, vec![file("flipped", Some('b'), Some('c'))]),
            commit('1', HAND_EDIT, vec![file("flipped", Some('a'), Some('b'))]),
        ];
        let mut disk = empty_state();
        disk.place("flipped".to_owned(), decision("p", true));
        let decisions = vec![('a', decision("p", false)), ('b', decision("p", true))];

        let by_hand = walked(&log, decisions, &disk);

        let hand = ByHand {
            from: "flipped".to_owned(),
            holder: Some(format!("{}^", oid('1'))),
        };
        assert_eq!(by_hand, BTreeMap::from([("flipped".to_owned(), hand)]));
    }

    /// A file whose start reads as no decision goes unjudged: no text of
    /// its start tells what a hand edit changed.
    #[test]
    fn a_file_whose_start_reads_as_no_decision_goes_unjudged() {
        let log = [commit(
            '1',
            HAND_EDIT,
            vec![file("old", Some('a'), Some('b'))],
        )];
        let mut disk = empty_state();
        disk.place("old".to_owned(), decision("o", true));
        let decisions = vec![('b', decision("o", true))];

        let by_hand = walked(&log, decisions, &disk);

        assert_eq!(by_hand, BTreeMap::new());
    }

    /// From an `accept` on, its text is the only one no hand edit wrote: a
    /// hand edit back to the text it replaced is an acceptance by hand.
    #[test]
    fn an_accept_leaves_its_text_the_only_sound_one() {
        let log = [
            commit('2', HAND_EDIT, vec![file("answered", Some('b'), Some('a'))]),
            commit(
                '1',
                Tool::Accept.as_str(),
                vec![file("answered", Some('a'), Some('b'))],
            ),
        ];
        let mut disk = empty_state();
        disk.place("answered".to_owned(), decision("first", true));
        let decisions = vec![
            ('a', decision("first", true)),
            ('b', decision("second", true)),
        ];

        let by_hand = walked(&log, decisions, &disk);

        let hand = ByHand {
            from: "answered".to_owned(),
            holder: Some(format!("{}^", oid('2'))),
        };
        assert_eq!(by_hand, BTreeMap::from([("answered".to_owned(), hand)]));
    }
}
