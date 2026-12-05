//! The history step of the writer protocol. Under `shared` placement the
//! graph directory is a git repository of its own (`git::graph`), and each
//! write ends with one commit to it, whose message names the tool and whose
//! trailer carries `Origin:`. Under `tracked` the project's git holds the
//! history, and trurlic commits nothing.
//!
//! Every commit is built on the history index, `.state/index`, and lands
//! when `HEAD` moves to it from the commit it was built on: that move is
//! the one step that takes a lock in `.git`. `.git/index` is given the
//! history index's bytes by a rename just before it, so git in the graph
//! directory sees the new commit's tree staged, and a stop between the two
//! leaves its files staged and uncommitted, as they are. Under the
//! exclusive lock only a writer that stopped can have left the history
//! index's own lock, and the next writer removes it; a lock in `.git` of a
//! file the commit writes may be a running git's, and refuses the write
//! while it is there. A finished write then runs the repository's
//! `gc --auto`, as `git commit` did, in the foreground.
//!
//! Before a write reaches its commit point, the graph files the last commit
//! does not hold as they are on disk land as a `hand edit` commit, and the
//! write's commit is built from the blobs of its staged files, so the
//! journal carries only that commit and its parent ([`HistoryStep`]). Only
//! then is each file the write names read again, and an edit found refuses
//! the write. Between a stopped write and the opener that finishes it, a
//! hand edit of a file the journal still names refuses the replay
//! (`journal.rs`); once the journal holds the history step alone, an edit
//! stays out of the write's commit, for the next `hand edit` commit. The
//! first commit of a repository holds every graph file as well.
//!
//! An opener that finishes a stopped write finds its commit landed when
//! `HEAD` is at it. When `HEAD` is elsewhere, or the commit or the
//! repository is gone, the commit can no longer land: it is dropped with a
//! warning, and the write's files wait for the next write's commit.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::console::diag;
use crate::failpoint::{self, Site};
use crate::git::graph::{Index, Oid, Repository, Status};
use crate::{Error, Result};

use super::durable::place;
use super::journal::Journal;
use super::lock::StoreLock;
use super::message::{CommitMessage, Tool};
use crate::store::format::{ReadFailure, Store, read_regular_nofollow};
use crate::store::graph::listed;
use crate::store::model::{COMPONENTS_DIR, DECISIONS_DIR, PROJECT_FILE, Placement, STATE_DIR};

/// The subject of the commit of graph files no tool wrote.
pub(super) const HAND_EDIT: &str = "hand edit";

/// Where a commit's history goes, by the graph's placement.
#[derive(Debug, Clone, Copy)]
pub(in crate::store) enum History<'m> {
    /// `tracked`: the project's git holds the history.
    Project,
    /// `shared`: a commit to the graph's own repository.
    Graph(&'m CommitMessage),
}

impl<'m> History<'m> {
    pub(in crate::store) fn of(placement: Placement, message: &'m CommitMessage) -> Self {
        match placement {
            Placement::Tracked => Self::Project,
            Placement::Shared => Self::Graph(message),
        }
    }
}

/// A write's history commit as its journal carries it: built before the
/// commit point, so a journal that names only this step finishes the write
/// by moving `HEAD`, touching no file of the graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HistoryStep {
    /// The commit `HEAD` was at, which the write's goes on; `None` when the
    /// branch had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<Oid>,
    /// The write's commit.
    commit: Oid,
}

/// Why a step's commit needs no move of `HEAD` or can have none, when no
/// later try can do better.
enum Settled {
    /// `HEAD` is at the commit already: it landed before a stop.
    Landed,
    /// The commit can no longer land, for the reason given.
    Lost(&'static str),
}

/// What `status` and `check` report of a shared graph's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HistoryFinding {
    /// No repository holds the history; the next write makes one.
    Missing { repository: PathBuf },
    /// A lock of a file a history commit writes, which refuses every write
    /// until it is gone.
    Locked { lock: PathBuf },
    /// The journal of a write whose files are in place and whose history
    /// commit waits, which refuses every write until it lands.
    Waiting { journal: PathBuf },
    /// Graph files the last commit does not hold as they are on disk,
    /// relative to the graph directory, sorted.
    Uncommitted { graph: PathBuf, files: Vec<PathBuf> },
}

impl HistoryFinding {
    /// Whether `check` fails on it: a lock and a waiting commit refuse
    /// every write, and the next write mends the others.
    #[must_use]
    pub(crate) const fn is_error(&self) -> bool {
        match self {
            Self::Locked { .. } | Self::Waiting { .. } => true,
            Self::Missing { .. } | Self::Uncommitted { .. } => false,
        }
    }
}

impl fmt::Display for HistoryFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { repository } => write!(
                f,
                "{}: no git repository holds the history of this shared graph; the next \
                 write makes one",
                repository.display()
            ),
            Self::Locked { lock } => write!(
                f,
                "{}: git holds the index or a ref of the graph's repository, or a git \
                 process that stopped left this lock; every write is refused until it is \
                 gone: remove it once no git process runs there",
                lock.display()
            ),
            Self::Waiting { journal } => write!(
                f,
                "{}: the files of an interrupted write are in place, and its history commit \
                 waits; every write is refused until it lands: remove what stops it, a lock \
                 listed here or the failure the read's warning names, and the next read or \
                 write lands it",
                journal.display()
            ),
            Self::Uncommitted { graph, files } => {
                let names: Vec<_> = files.iter().map(|file| file.to_string_lossy()).collect();
                write!(
                    f,
                    "{}: {} file(s) differ from the last commit of the graph's history: {}; \
                     `trurlic fmt`, or the next write, commits them as `{HAND_EDIT}`",
                    graph.display(),
                    files.len(),
                    listed(&names)
                )
            }
        }
    }
}

/// The graph's files as pathspecs relative to the graph directory, one
/// level deep as a load reads them; `.state/` and any other file are never
/// matched.
fn graph_files() -> [String; 3] {
    [
        format!(":(glob){PROJECT_FILE}"),
        format!(":(glob){COMPONENTS_DIR}/*.toml"),
        format!(":(glob){DECISIONS_DIR}/*.toml"),
    ]
}

/// The locks of the files a history commit writes that are there, as
/// `status` found `HEAD`. A dangling symlink is there too: git cannot
/// create its lock over one.
fn leftover_locks(repository: &Repository, status: &Status) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for lock in repository.commit_locks(status) {
        match fs::symlink_metadata(&lock) {
            Ok(_) => found.push(lock),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(source) => return Err(Error::Io { path: lock, source }),
        }
    }
    Ok(found)
}

/// Why `step` needs no landing or can have none, when no later try can do
/// better; `None` when `HEAD` is still at the step's parent and its commit
/// is there to move to.
fn settled(repository: &Repository, step: &HistoryStep) -> Result<Option<Settled>> {
    if !repository.exists()? {
        return Ok(Some(Settled::Lost(
            "no git repository holds the graph's history any more",
        )));
    }
    let head = repository.head()?;
    if head.as_ref() == Some(&step.commit) {
        return Ok(Some(Settled::Landed));
    }
    if head != step.parent {
        return Ok(Some(Settled::Lost("HEAD moved to another commit since")));
    }
    if !repository.missing(&[&step.commit])?.is_empty() {
        return Ok(Some(Settled::Lost(
            "its commit is gone from the repository",
        )));
    }
    Ok(None)
}

impl Store {
    fn repository(&self) -> Repository {
        Repository::of(&self.root)
    }

    /// The index every history commit is built on.
    fn history_index_file(&self) -> PathBuf {
        self.state_dir().join("index")
    }

    /// The history index of `repository`, without the lock a writer that
    /// stopped left on it: under the exclusive lock no other process builds
    /// on it.
    fn history_index<'r>(
        &self,
        _lock: &StoreLock,
        repository: &'r Repository,
    ) -> Result<Index<'r>> {
        let index = repository.index(&self.history_index_file());
        let lock = index.lock();
        match fs::remove_file(&lock) {
            Ok(()) => Ok(index),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(index),
            Err(source) => Err(Error::Io { path: lock, source }),
        }
    }

    /// Make the graph's repository, with `.state/` in its `info/exclude`.
    pub(super) fn create_repository(&self, _lock: &StoreLock) -> Result<()> {
        self.repository().create(&[&format!("/{STATE_DIR}/")])
    }

    /// Make the graph's repository when there is none.
    pub(super) fn ensure_repository(&self, lock: &StoreLock) -> Result<()> {
        if self.repository().exists()? {
            return Ok(());
        }
        self.create_repository(lock)
    }

    /// Make the repository of a write's graph again when it is gone, and
    /// say so: its history starts with this write.
    fn make_again(&self, lock: &StoreLock, repository: &Repository) -> Result<()> {
        if repository.exists()? {
            return Ok(());
        }
        self.create_repository(lock)?;
        diag!(
            "warning: {}: no git repository held the history of this shared graph; made \
             one, whose history starts with this write",
            repository.git_dir().display()
        );
        Ok(())
    }

    /// The first commit of a new graph's repository, holding `project.toml`.
    pub(super) fn commit_init(&self, lock: &StoreLock) -> Result<()> {
        let repository = self.repository();
        let index = self.history_index(lock, &repository)?;
        index.reset(None)?;
        index.stage(&[PathBuf::from(PROJECT_FILE)])?;
        let message = CommitMessage::of(Tool::Init).render();
        let commit = repository.commit_tree(&index.write_tree()?, None, &message)?;
        self.land(&repository, &commit, None)
    }

    /// The history step before the commit point: the repository made again
    /// when it is gone, a leftover lock in `.git` refused, the history index
    /// set to `HEAD`'s tree, and every changed graph file landed as a
    /// `hand edit` commit. Returns the commit the write's goes on; `None`
    /// when the branch has none, every graph file then staged for the
    /// write's commit. A failure here leaves the graph as it was.
    pub(super) fn prepare_history(&self, lock: &StoreLock) -> Result<Option<Oid>> {
        let repository = self.repository();
        self.make_again(lock, &repository)?;
        let index = self.history_index(lock, &repository)?;
        let head = repository.head()?;
        index.reset(head.as_ref())?;
        let specs = graph_files();
        let status = index.status(&specs.each_ref().map(String::as_str))?;
        if let Some(lock) = leftover_locks(&repository, &status)?.into_iter().next() {
            return Err(Error::GraphLocked { lock });
        }
        if status.changed.is_empty() {
            return Ok(head);
        }
        index.stage(&status.changed)?;
        failpoint::hit(Site::HistoryStaged);
        let Some(head) = head else {
            return Ok(None);
        };
        let tree = index.write_tree()?;
        let hand_edit = repository.commit_tree(&tree, Some(&head), &format!("{HAND_EDIT}\n"))?;
        self.land(&repository, &hand_edit, Some(&head))?;
        Ok(Some(hand_edit))
    }

    /// The history step of `journal` between its staging and its commit
    /// point: each staged file written to the repository as a blob and set
    /// at its target in the history index, each removed file taken out, and
    /// the write's commit built on `parent` with `message`. No ref moves.
    pub(super) fn history_step(
        &self,
        lock: &StoreLock,
        message: &CommitMessage,
        parent: Option<Oid>,
        journal: &Journal,
    ) -> Result<HistoryStep> {
        let repository = self.repository();
        let (mut targets, mut temps, mut removes) = (Vec::new(), Vec::new(), Vec::new());
        for (path, staged) in journal.files() {
            match staged {
                Some(temp) => {
                    targets.push(path);
                    temps.push(temp);
                }
                None => removes.push(path),
            }
        }
        let ids = self.write_blobs(lock, &repository, &temps)?;
        let index = repository.index(&self.history_index_file());
        let blobs: Vec<(&Path, &Oid)> = targets.into_iter().zip(&ids).collect();
        index.set(&blobs)?;
        if !removes.is_empty() {
            index.remove(&removes)?;
        }
        let tree = index.write_tree()?;
        let commit = repository.commit_tree(&tree, parent.as_ref(), &message.render())?;
        Ok(HistoryStep { parent, commit })
    }

    /// Write the staged files `staged`, each in `.state/tmp/`, to the graph's
    /// repository as blobs, in one batch, and return their ids in order.
    fn write_blobs(
        &self,
        _lock: &StoreLock,
        repository: &Repository,
        staged: &[&Path],
    ) -> Result<Vec<Oid>> {
        let names: Vec<&OsStr> = staged.iter().filter_map(|path| path.file_name()).collect();
        let index = self.temp_path();
        let written = repository.write_blobs(&self.tmp_dir(), &names, &index);
        // A scratch index left by a failure is a temp file recovery removes.
        let _ = fs::remove_file(&index);
        written
    }

    /// The history step after the files are in place, for the writer and
    /// for an opener that finishes a stopped write alike: the step's commit
    /// landed on its parent. A commit that can no longer land is dropped
    /// with a warning, `.git/index` left as it is: `HEAD` elsewhere, or the
    /// commit or the repository gone. It is judged before the landing too,
    /// so the tree of a commit `HEAD` moved past is never given to
    /// `.git/index`. Any other failure, a lock of a file the move of `HEAD`
    /// writes among them, leaves the step to the next opener.
    pub(super) fn commit_history(&self, _lock: &StoreLock, step: &HistoryStep) -> Result<()> {
        let repository = self.repository();
        let settled = match settled(&repository, step)? {
            Some(settled) => settled,
            None => match self.land(&repository, &step.commit, step.parent.as_ref()) {
                Ok(()) => return Ok(()),
                Err(e) => settled(&repository, step)?.ok_or(e)?,
            },
        };
        if let Settled::Lost(reason) = settled {
            diag!(
                "warning: {}: the history commit of an interrupted write cannot land: \
                 {reason}; its files wait for the next write's commit, and an `accept` \
                 among them is then a hand edit: run the restore `check` names, then accept \
                 again",
                self.root.display()
            );
        }
        Ok(())
    }

    /// The repository's `gc --auto` after a finished write, as `git commit`
    /// ran it: the history commits leave loose objects that nothing else
    /// packs. Under the exclusive lock, and in the foreground, so no git of
    /// it meets the next write; a failure is a warning, never the write's.
    pub(super) fn gc_history(&self, _lock: &StoreLock) {
        if let Err(e) = self.repository().gc_auto() {
            diag!("warning: the graph's repository was not packed: {e}");
        }
    }

    /// Give `.git/index` the history index, which holds `commit`'s tree,
    /// then move `HEAD` from `parent` to `commit`. A stop or a failure
    /// between the two leaves `.git/index` ahead of `HEAD`: git and `check`
    /// find the commit's files uncommitted, as they are, and the next
    /// commit that lands, the step's again or the next write's, puts
    /// `.git/index` at `HEAD`.
    fn land(&self, repository: &Repository, commit: &Oid, parent: Option<&Oid>) -> Result<()> {
        self.place_index(repository)?;
        failpoint::hit(Site::Indexed);
        repository.update_head(commit, parent)
    }

    /// Give `.git/index` the history index's bytes, staged in `.state/tmp/`
    /// and renamed over it, so no step takes `.git/index.lock`. Nothing is
    /// placed when the history index is gone.
    fn place_index(&self, repository: &Repository) -> Result<()> {
        let file = self.history_index_file();
        // No cap: an index grows with the graph, which no limit bounds,
        // and git reads it whole at every status.
        let bytes = match read_regular_nofollow(&file, usize::MAX) {
            Ok(bytes) => bytes,
            Err(ReadFailure::Io(e)) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(failure) => return Err(failure.at(&file)),
        };
        let tmp_dir = self.tmp_dir();
        fs::create_dir_all(&tmp_dir).map_err(Error::io(&tmp_dir))?;
        place(&self.stage(&bytes)?, &repository.index_file())
    }

    /// What `status` and `check` report of the graph's history: nothing
    /// under `tracked`. Under `shared` it asks git without writing to the
    /// repository, and under the shared lock, so no write is halfway and a
    /// journal there is one whose history commit waits.
    pub(crate) fn history_findings(&self, placement: Placement) -> Result<Vec<HistoryFinding>> {
        if placement == Placement::Tracked {
            return Ok(Vec::new());
        }
        let repository = self.repository();
        if !repository.exists()? {
            return Ok(vec![HistoryFinding::Missing {
                repository: repository.git_dir().to_path_buf(),
            }]);
        }
        let _shared = self.lock_shared()?;
        let specs = graph_files();
        let status = repository.status(&specs.each_ref().map(String::as_str))?;
        let locks = leftover_locks(&repository, &status)?;
        let mut findings: Vec<HistoryFinding> = locks
            .into_iter()
            .map(|lock| HistoryFinding::Locked { lock })
            .collect();
        if self.has_journal()? {
            findings.push(HistoryFinding::Waiting {
                journal: self.journal_path(),
            });
        }
        if !status.changed.is_empty() {
            let files: BTreeSet<PathBuf> = status.changed.into_iter().collect();
            findings.push(HistoryFinding::Uncommitted {
                // clone: the finding outlives the store it names.
                graph: self.root.clone(),
                files: files.into_iter().collect(),
            });
        }
        Ok(findings)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::store::NodeFile;
    use crate::store::testing::{
        changed_in, graph_git, graph_log, sample_component, sample_decision, setup_store,
        shared_store, write_node,
    };
    use tempfile::TempDir;

    fn message(origin: &str) -> CommitMessage {
        CommitMessage::new(Tool::Fmt, Some(origin.into())).unwrap()
    }

    fn write_component(store: &Store, name: &str, message: &CommitMessage) -> Result<()> {
        let mut writer = store.begin_write()?;
        let write = store.prepare_write(&store.component_path(name), &sample_component())?;
        writer.commit(&[write], &[], message)
    }

    #[test]
    fn each_write_is_one_commit_of_its_files_with_its_origin() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());

        write_component(&store, "auth", &message("first change")).unwrap();
        write_component(&store, "billing", &message("second change")).unwrap();

        assert_eq!(
            graph_log(&store),
            [
                "fmt\n\nOrigin: second change",
                "fmt\n\nOrigin: first change",
                "init"
            ]
        );
        assert_eq!(changed_in(&store, "HEAD"), ["components/billing.toml"]);
        assert_eq!(changed_in(&store, "HEAD~1"), ["components/auth.toml"]);
        assert_eq!(changed_in(&store, "HEAD~2"), ["project.toml"]);
        assert_eq!(
            graph_git(
                &store,
                &["log", "-1", "--format=%(trailers:key=Origin,valueonly)"]
            ),
            "second change\n\n"
        );
    }

    /// The `hand edit` commit holds the edits and the write's commit its
    /// own files; git in the graph directory then finds nothing staged or
    /// changed but the file no commit takes.
    #[test]
    fn hand_edits_are_one_commit_before_the_write_which_holds_only_its_own() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        write_component(&store, "auth", &message("first change")).unwrap();
        // Edited, added and deleted by hand, and a file that is no graph
        // file, which no commit takes.
        let project = fs::read_to_string(store.project_path()).unwrap();
        fs::write(
            store.project_path(),
            project.replace("test-project", "edited"),
        )
        .unwrap();
        write_node(
            &store,
            &NodeFile::Decision("d".into()),
            &sample_decision("project"),
        );
        fs::remove_file(store.component_path("auth")).unwrap();
        fs::write(store.root().join("notes.md"), "mine").unwrap();

        write_component(&store, "billing", &message("second change")).unwrap();

        let log = graph_log(&store);
        assert_eq!(log[..2], ["fmt\n\nOrigin: second change", "hand edit"]);
        assert_eq!(changed_in(&store, "HEAD"), ["components/billing.toml"]);
        assert_eq!(
            changed_in(&store, "HEAD~1"),
            ["components/auth.toml", "decisions/d.toml", "project.toml"]
        );
        assert_eq!(store.history_findings(Placement::Shared).unwrap(), []);
        assert_eq!(
            graph_git(&store, &["status", "--porcelain"]),
            "?? notes.md\n"
        );
    }

    /// `init` makes the repository and its first commit in a directory of
    /// its own and renames it into place: neither index nor the
    /// repository's configuration names that directory, git there finds
    /// `project.toml` committed and nothing changed, and the first write
    /// lands.
    #[test]
    fn a_graph_init_made_aside_and_renamed_has_its_indexes_and_takes_a_write() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        let index = fs::read(store.root().join(".git/index")).unwrap();
        let staging = format!("{}.init.", crate::store::STORE_DIR);

        assert_eq!(fs::read(store.root().join(".state/index")).unwrap(), index);
        for file in [".git/index", ".state/index", ".git/config"] {
            let bytes = fs::read(store.root().join(file)).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(!text.contains(&staging), "{file}: {text}");
        }
        assert_eq!(graph_git(&store, &["ls-files"]), "project.toml\n");
        assert_eq!(graph_git(&store, &["status", "--porcelain"]), "");
        write_component(&store, "auth", &message("first change")).unwrap();
        assert_eq!(graph_log(&store).len(), 2);
        assert_eq!(store.history_findings(Placement::Shared).unwrap(), []);
    }

    #[test]
    fn under_tracked_a_write_makes_no_repository_and_no_commit() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());

        write_component(&store, "auth", &message("first change")).unwrap();

        assert!(store.component_path("auth").is_file());
        assert!(!store.root().join(".git").exists());
        assert_eq!(store.history_findings(Placement::Tracked).unwrap(), []);
    }

    /// A lock of each file the history commit writes, the index, `HEAD`
    /// and its branch, as a git that stopped leaves it: the write is
    /// refused naming it, with nothing written, and `check` fails on it
    /// until it is gone.
    #[test]
    fn a_leftover_lock_of_a_file_the_commit_writes_refuses_the_write_with_nothing_written() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        for name in ["index.lock", "HEAD.lock", "refs/heads/main.lock"] {
            let lock = store.root().join(".git").join(name);
            fs::write(&lock, "").unwrap();

            let err = write_component(&store, "auth", &message("first change")).unwrap_err();

            assert!(
                matches!(&err, Error::GraphLocked { lock: l } if *l == lock),
                "{err:?}"
            );
            assert!(!store.component_path("auth").exists());
            assert!(!store.has_journal().unwrap());
            let findings = store.history_findings(Placement::Shared).unwrap();
            assert_eq!(findings, [HistoryFinding::Locked { lock: lock.clone() }]);
            assert!(findings[0].is_error());
            fs::remove_file(&lock).unwrap();
        }
        write_component(&store, "auth", &message("first change")).unwrap();
        assert_eq!(graph_log(&store).len(), 2);
    }

    /// A writer stopped while git wrote the history index left its lock:
    /// the next writer, under the exclusive lock, removes it and commits.
    #[test]
    fn the_lock_a_stopped_writer_left_on_the_history_index_is_removed_by_the_next() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        let lock = store.root().join(".state/index.lock");
        fs::write(&lock, "").unwrap();

        write_component(&store, "auth", &message("first change")).unwrap();

        assert!(!lock.exists());
        assert_eq!(graph_log(&store).len(), 2);
    }

    /// A history index that does not read, empty as a power loss leaves a
    /// file git did not flush, or damaged otherwise: the next write builds
    /// on a new one and lands, and git in the graph directory finds its
    /// commit staged.
    #[test]
    fn a_history_index_that_does_not_read_is_made_again_by_the_next_write() {
        for torn in [&b""[..], b"not an index"] {
            let tmp = TempDir::new().unwrap();
            let store = shared_store(tmp.path());
            write_component(&store, "auth", &message("first change")).unwrap();
            fs::write(store.root().join(".state/index"), torn).unwrap();

            write_component(&store, "billing", &message("second change")).unwrap();

            assert_eq!(changed_in(&store, "HEAD"), ["components/billing.toml"]);
            assert_eq!(store.history_findings(Placement::Shared).unwrap(), []);
        }
    }

    /// A write stopped once its commit was built, before its journal: the
    /// history index holds the write's blobs, which the files on disk do
    /// not, and the next write sets it to `HEAD`'s tree all the same.
    #[test]
    fn a_write_stopped_before_its_commit_point_leaves_no_index_the_next_write_refuses() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        write_component(&store, "auth", &message("first change")).unwrap();
        {
            let lock = store.lock().unwrap();
            let parent = store.prepare_history(&lock).unwrap();
            let mut edited = sample_component();
            edited.description = "Edited".into();
            let write = store
                .prepare_write(&store.component_path("auth"), &edited)
                .unwrap();
            let mut journal = store.stage_as_read(&lock, &[write], &[]);
            let traced = message("second change");
            store
                .attach_history(&lock, &mut journal, &traced, parent)
                .unwrap();
        }

        write_component(&store, "billing", &message("third change")).unwrap();

        assert_eq!(changed_in(&store, "HEAD"), ["components/billing.toml"]);
        assert_eq!(store.history_findings(Placement::Shared).unwrap(), []);
    }

    /// The graph's repository past `gc --auto`'s threshold, which its own
    /// configuration sets low: 3000 loose blobs, of fixed bytes, so the
    /// directory git counts by holds enough of them.
    fn past_the_gc_threshold(store: &Store) {
        let dir = TempDir::new().unwrap();
        let files: Vec<String> = (0..3000)
            .map(|i| {
                let file = dir.path().join(i.to_string());
                fs::write(&file, format!("loose {i}\n")).unwrap();
                file.to_string_lossy().into_owned()
            })
            .collect();
        let args: Vec<&str> = ["hash-object", "-w", "--"]
            .into_iter()
            .chain(files.iter().map(String::as_str))
            .collect();
        graph_git(store, &args);
        graph_git(store, &["config", "gc.auto", "256"]);
    }

    /// A finished write runs `gc --auto`, as `git commit` did: the loose
    /// objects are packed before the write returns, so no git of it runs
    /// on, and an unreachable commit younger than two weeks stays, though
    /// the repository's own configuration would prune it now.
    #[test]
    fn a_finished_write_packs_in_the_foreground_and_prunes_no_recent_commit() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        past_the_gc_threshold(&store);
        graph_git(&store, &["config", "gc.pruneExpire", "now"]);
        let tree = graph_git(&store, &["rev-parse", "HEAD^{tree}"]);
        let built = graph_git(&store, &["commit-tree", tree.trim(), "-m", "built"]);

        write_component(&store, "auth", &message("first change")).unwrap();

        let packs = fs::read_dir(store.root().join(".git/objects/pack")).unwrap();
        let packed =
            packs.filter_map(|entry| entry.unwrap().path().extension().map(ToOwned::to_owned));
        assert!(packed.into_iter().any(|extension| extension == "pack"));
        assert!(!store.root().join(".git/gc.pid").exists());
        graph_git(&store, &["cat-file", "-e", built.trim()]);
    }

    /// A `gc --auto` that fails, here on a `packed-refs.lock` a stopped gc
    /// left, fails no write: the write lands, and that lock refuses no move
    /// of `HEAD`.
    #[test]
    fn a_gc_that_fails_after_the_write_fails_no_write() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        past_the_gc_threshold(&store);
        let lock = store.root().join(".git/packed-refs.lock");
        fs::write(&lock, "").unwrap();

        write_component(&store, "auth", &message("first change")).unwrap();
        write_component(&store, "billing", &message("second change")).unwrap();

        assert_eq!(graph_log(&store).len(), 3);
        assert!(lock.exists());
    }

    /// A write whose history commit a lock of `HEAD` keeps waiting after
    /// its files are in place: a read goes on, and the findings name the
    /// lock and the waiting journal, both errors.
    #[test]
    fn a_history_commit_a_lock_keeps_waiting_is_an_error_beside_the_lock() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        {
            let lock = store.lock().unwrap();
            let parent = store.prepare_history(&lock).unwrap();
            let write = store
                .prepare_write(&store.component_path("auth"), &sample_component())
                .unwrap();
            let mut journal = store.stage_as_read(&lock, &[write], &[]);
            let traced = message("first change");
            store
                .attach_history(&lock, &mut journal, &traced, parent)
                .unwrap();
            store.write_journal(&lock, &journal).unwrap();
        }
        let head_lock = store.root().join(".git/HEAD.lock");
        fs::write(&head_lock, "").unwrap();

        let state = store.load_state().unwrap();

        assert!(state.components.contains_key("auth"));
        let findings = store.history_findings(Placement::Shared).unwrap();
        assert_eq!(
            findings[..2],
            [
                HistoryFinding::Locked { lock: head_lock },
                HistoryFinding::Waiting {
                    journal: store.journal_path()
                }
            ]
        );
        assert!(findings[..2].iter().all(HistoryFinding::is_error));
    }

    /// Someone deleted `.git`: the write makes the repository again, and
    /// its first commit holds every graph file, the write's among them.
    #[test]
    fn a_missing_repository_is_made_again_by_the_write_whose_commit_holds_every_file() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        write_node(
            &store,
            &NodeFile::Decision("d".into()),
            &sample_decision("project"),
        );
        fs::remove_dir_all(store.root().join(".git")).unwrap();
        assert_eq!(
            store.history_findings(Placement::Shared).unwrap(),
            [HistoryFinding::Missing {
                repository: store.root().join(".git")
            }]
        );

        write_component(&store, "auth", &message("first change")).unwrap();

        assert_eq!(graph_log(&store), ["fmt\n\nOrigin: first change"]);
        assert_eq!(
            changed_in(&store, "HEAD"),
            ["components/auth.toml", "decisions/d.toml", "project.toml"]
        );
        assert_eq!(store.history_findings(Placement::Shared).unwrap(), []);
    }

    #[test]
    fn findings_list_the_uncommitted_files_and_asking_writes_nothing() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        let index = store.root().join(".git/index");
        let before = fs::read(&index).unwrap();
        write_node(
            &store,
            &NodeFile::Decision("d".into()),
            &sample_decision("project"),
        );
        // Same bytes, new stat data: a status that saves its refresh
        // rewrites the index.
        let project = fs::read(store.project_path()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(store.project_path(), &project).unwrap();

        let findings = store.history_findings(Placement::Shared).unwrap();

        assert_eq!(
            findings,
            [HistoryFinding::Uncommitted {
                graph: store.root().to_path_buf(),
                files: vec![PathBuf::from("decisions/d.toml")],
            }]
        );
        assert_eq!(fs::read(&index).unwrap(), before);
        assert!(!store.root().join(".git/index.lock").exists());
    }

    #[test]
    fn findings_name_their_files_and_only_a_lock_or_a_waiting_commit_fails_check() {
        let uncommitted = HistoryFinding::Uncommitted {
            graph: PathBuf::from("/p/.trurlic"),
            files: vec!["decisions/a.toml".into(), "project.toml".into()],
        };
        assert_eq!(
            uncommitted.to_string(),
            "/p/.trurlic: 2 file(s) differ from the last commit of the graph's history: \
             decisions/a.toml, project.toml; `trurlic fmt`, or the next write, commits them \
             as `hand edit`"
        );
        assert!(!uncommitted.is_error());
        let lock = HistoryFinding::Locked {
            lock: PathBuf::from("/p/.trurlic/.git/HEAD.lock"),
        };
        assert!(lock.to_string().starts_with("/p/.trurlic/.git/HEAD.lock: "));
        assert!(lock.is_error());
        let waiting = HistoryFinding::Waiting {
            journal: PathBuf::from("/p/.trurlic/.state/txn.toml"),
        };
        assert!(
            waiting
                .to_string()
                .starts_with("/p/.trurlic/.state/txn.toml: ")
        );
        assert!(waiting.is_error());
        assert!(
            !HistoryFinding::Missing {
                repository: PathBuf::from("/p/.trurlic/.git")
            }
            .is_error()
        );
    }

    #[test]
    fn the_graph_files_are_the_three_kinds_one_level_deep() {
        assert_eq!(
            graph_files(),
            [
                ":(glob)project.toml",
                ":(glob)components/*.toml",
                ":(glob)decisions/*.toml"
            ]
        );
    }
}
