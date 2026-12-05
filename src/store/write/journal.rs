//! The commit journal, `.state/txn.toml`.
//!
//! A commit stages its files, writes the journal, then applies it: each
//! staged file renamed onto its target, the deleted files removed, the
//! directories flushed, the history commit made when the journal carries
//! its step (a `shared` graph's), the journal removed. The journal's
//! rename into place is the commit point. From then on the write lands: if
//! the writer stops or fails before the journal is gone, the next process
//! to take the exclusive lock finishes it before it loads, its history
//! commit included.
//!
//! The journal records what the writer read at each file it names, and a
//! replay acts only on what it finds there. A write whose target holds its
//! staged bytes is done, and a removed file that is gone is done; any
//! other step finds the bytes the writer read, or the replay is refused
//! with nothing done. A history commit `HEAD` is at has landed already.
//! Once the files are in place, a history commit that fails narrows the
//! journal to the history step alone, so no later read refuses a file
//! re-created since; a narrowing that fails is a warning, and the file step
//! runs again. The journal's deletion is flushed before the writer returns
//! and releases the lock; a deletion or a flush that fails is a warning,
//! and the finished write is replayed again.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::console::diag;
use crate::failpoint::{self, Site};
use crate::git::graph::Oid;
use crate::{Error, Result};

use super::commit::{Changes, PendingWrite};
use super::durable::{place, sync_dir};
use super::history::HistoryStep;
use super::lock::StoreLock;
use super::message::CommitMessage;
use crate::store::format::{FileHashes, Store, StorePathFault};
use crate::store::format::{ReadFailure, read_regular_nofollow};
use crate::store::model::limits::{MAX_JOURNAL_BYTES, MAX_NODE_FILE_BYTES};

/// A write's file operations and its history commit. Paths are relative to
/// the store root.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Journal {
    /// Renamed in order.
    #[serde(default, rename = "write", skip_serializing_if = "Vec::is_empty")]
    writes: Vec<StagedWrite>,
    /// Removed after every write is in place.
    #[serde(default, rename = "remove", skip_serializing_if = "Vec::is_empty")]
    removes: Vec<RemovedFile>,
    /// The commit to the graph's own repository, made once the files are
    /// in place; `None` under `tracked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    history: Option<HistoryStep>,
}

/// A staged file and where it goes. A replay renames it only onto the
/// bytes `replaced` names, and counts it renamed only where its target
/// holds the staged bytes: any other target is a tree the write was not
/// made on, as another branch's checkout or a hand edit leaves it.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StagedWrite {
    temp: PathBuf,
    target: PathBuf,
    /// BLAKE3 of the staged bytes. A temp name recurs once process ids
    /// wrap, so a replay renames only the bytes this commit staged.
    blake3: String,
    /// BLAKE3 of the bytes the target held when the writer read it; `None`
    /// where it held no file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaced: Option<String>,
}

/// A file a write removes, and the BLAKE3 of the bytes it held when the
/// writer read it: a replay removes those bytes and no others.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RemovedFile {
    path: PathBuf,
    blake3: String,
}

/// What a replay of a leftover journal did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Replayed {
    /// No journal was left.
    Nothing,
    /// The write is finished: its files in place, its history commit made
    /// when it has one, the journal gone.
    Finished,
    /// The write's files are in place, and its history commit could not
    /// be made: a journal of that commit alone, or the whole journal when
    /// narrowing it failed, stays for the next writer.
    HistoryWaits,
}

/// What a recovery does when the history commit of the write it finishes
/// fails, with the write's files in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingHistory {
    /// Fail: a writer must not journal over a write not finished.
    Fail,
    /// Warn and keep the journal for the next writer: a read sees the
    /// files whole, and the commit waits.
    Keep,
}

impl Journal {
    /// Each file the file step changes, relative to the store root: a
    /// write's target with its staged file, in the order they are renamed,
    /// then each file it removes, with `None`.
    pub(super) fn files(&self) -> impl Iterator<Item = (&Path, Option<&Path>)> {
        let writes = self.writes.iter();
        let removes = self.removes.iter();
        writes
            .map(|write| (write.target.as_path(), Some(write.temp.as_path())))
            .chain(removes.map(|removed| (removed.path.as_path(), None)))
    }

    /// The first path that is not a plain path below the store root.
    fn escaping_path(&self) -> Option<&Path> {
        self.writes
            .iter()
            .flat_map(|write| [&write.temp, &write.target])
            .chain(self.removes.iter().map(|removed| &removed.path))
            .map(PathBuf::as_path)
            .find(|path| {
                let mut components = path.components().peekable();
                components.peek().is_none()
                    || !components.all(|component| matches!(component, Component::Normal(_)))
            })
    }

    /// The directories the file step renames into or removes from, each
    /// once, relative to the store root.
    fn dirs(&self) -> BTreeSet<&Path> {
        self.writes
            .iter()
            .map(|write| &write.target)
            .chain(self.removes.iter().map(|removed| &removed.path))
            .filter_map(|path| path.parent())
            .collect()
    }

    /// Each file the file step names, with the BLAKE3 of the bytes the
    /// writer read there, `None` where it read no file.
    fn as_read(&self) -> impl Iterator<Item = (&Path, Option<&str>)> {
        let writes = self.writes.iter();
        let removes = self.removes.iter();
        writes
            .map(|write| (write.target.as_path(), write.replaced.as_deref()))
            .chain(removes.map(|removed| (removed.path.as_path(), Some(removed.blake3.as_str()))))
    }
}

/// The bytes of the file at `path`, `None` when it is gone, refused when
/// it is no regular file or a symlink, or holds more than `max` bytes
/// ([`read_regular_nofollow`]): a replay reads names a stopped writer
/// left, which anyone could have replaced since.
fn read_if_regular(path: &Path, max: usize) -> Result<Option<Vec<u8>>> {
    match read_regular_nofollow(path, max) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(ReadFailure::Io(source)) if source.kind() == ErrorKind::NotFound => Ok(None),
        Err(failure) => Err(failure.at(path)),
    }
}

/// What a journal that does not parse says: the parser's message and the
/// byte it stopped at, never the line it quotes, which a journal can make
/// as long as [`MAX_JOURNAL_BYTES`].
fn unparsed(error: &toml::de::Error) -> String {
    match error.span() {
        Some(span) => format!("{} at byte {}", error.message(), span.start),
        None => error.message().to_owned(),
    }
}

/// Why a replay refuses a step whose file at `path` holds other bytes than
/// the writer read there, and how to let it finish the write.
fn changed_since_read(path: &Path) -> String {
    format!(
        "`{}` changed since the write read it: put it back as it was, as by checking out \
         the branch the write was made on, to finish the write",
        path.display()
    )
}

/// BLAKE3 of `bytes`, as lowercase hex.
fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

impl Store {
    pub(super) fn journal_path(&self) -> PathBuf {
        self.state_dir().join("txn.toml")
    }

    /// Whether an interrupted commit left a journal to apply.
    pub(super) fn has_journal(&self) -> Result<bool> {
        let path = self.journal_path();
        path.try_exists().map_err(Error::io(&path))
    }

    /// Stage the writes of `changes` and describe them, with its removals
    /// and what `hashes` says each file held when the writer read it, in a
    /// journal that is not written yet ([`Store::removed_files`]). A
    /// rename into each directory the journal changes is proven
    /// ([`Store::check_renames_into`]): a directory that refuses one fails
    /// the commit here, not after its commit point, where every later read
    /// would fail on it. On failure nothing stays staged.
    pub(super) fn stage_commit(
        &self,
        lock: &StoreLock,
        changes: Changes<'_>,
        hashes: &FileHashes,
    ) -> Result<Journal> {
        let tmp_dir = self.tmp_dir();
        fs::create_dir_all(&tmp_dir).map_err(Error::io(&tmp_dir))?;
        let mut journal = Journal {
            writes: Vec::with_capacity(changes.writes.len()),
            removes: self.removed_files(changes.removes, hashes)?,
            history: None,
        };
        // In parallel: each staged file waits for its flush, and a commit
        // such as a migration's stages hundreds. The journal keeps the
        // order of the writes.
        let staged: Vec<Result<StagedWrite>> = changes
            .writes
            .par_iter()
            .map(|write| self.stage_write(write, hashes.get(&write.target)))
            .collect();
        let mut failure = None;
        for staged in staged {
            match staged {
                Ok(staged) => journal.writes.push(staged),
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        }
        if let Some(e) = failure {
            self.discard(lock, &journal);
            return Err(e);
        }
        // The journal must not name a staged file a power loss can take back.
        let proven = sync_dir(&tmp_dir)
            .map_err(Error::io(&tmp_dir))
            .and_then(|()| {
                let mut dirs = journal.dirs().into_iter();
                dirs.try_for_each(|dir| self.check_renames_into(&self.root.join(dir)))
            });
        if let Err(e) = proven {
            self.discard(lock, &journal);
            return Err(e);
        }
        Ok(journal)
    }

    /// Give `journal` the history step of a write to a `shared` graph whose
    /// commit goes on `parent`: the commit built from its staged files. On
    /// failure nothing stays staged.
    pub(super) fn attach_history(
        &self,
        lock: &StoreLock,
        journal: &mut Journal,
        message: &CommitMessage,
        parent: Option<Oid>,
    ) -> Result<()> {
        match self.history_step(lock, message, parent, journal) {
            Ok(step) => {
                journal.history = Some(step);
                Ok(())
            }
            Err(e) => {
                self.discard(lock, journal);
                Err(e)
            }
        }
    }

    /// The journal's entry of each file of `removes` that `hashes` holds.
    /// One it lacks, which the writer found absent, has nothing to remove:
    /// it is left out once it is found absent still, and refused as
    /// [`Error::ChangedSinceLoad`] where a file stands there now.
    fn removed_files(&self, removes: &[PathBuf], hashes: &FileHashes) -> Result<Vec<RemovedFile>> {
        let mut removed = Vec::with_capacity(removes.len());
        for path in removes {
            let relative = self.relative(path)?;
            match hashes.get(path) {
                Some(hash) => removed.push(RemovedFile {
                    path: relative,
                    blake3: hash.to_hex().to_string(),
                }),
                None => self.check_holds(&relative, None)?,
            }
        }
        Ok(removed)
    }

    /// Stage `write`, whose target held the bytes of `replaced` when the
    /// writer read it, or no file where it is `None`.
    fn stage_write(
        &self,
        write: &PendingWrite,
        replaced: Option<&blake3::Hash>,
    ) -> Result<StagedWrite> {
        let target = self.relative(&write.target)?;
        if let Some(parent) = write.target.parent() {
            fs::create_dir_all(parent).map_err(Error::io(parent))?;
        }
        let temp = self.stage(write.content.as_bytes())?;
        Ok(StagedWrite {
            temp: self.relative(&temp)?,
            target,
            blake3: hash_bytes(write.content.as_bytes()),
            replaced: replaced.map(|hash| hash.to_hex().to_string()),
        })
    }

    /// Refuse, with what `journal` staged discarded, at the first file it
    /// names that does not hold what the writer read there:
    /// [`Error::ChangedSinceLoad`]. A hand edit takes no lock, so only this
    /// read tells an edit made since the writer read the graph, which the
    /// commit would overwrite or delete.
    pub(super) fn check_unchanged(&self, lock: &StoreLock, journal: &Journal) -> Result<()> {
        let mut read = journal.as_read();
        read.try_for_each(|(path, blake3)| self.check_holds(path, blake3))
            .inspect_err(|_| self.discard(lock, journal))
    }

    /// Refuse unless the file at `path`, relative to the store root, holds
    /// the bytes of `blake3`, or no file is there where it is `None`:
    /// [`Error::ChangedSinceLoad`].
    fn check_holds(&self, path: &Path, blake3: Option<&str>) -> Result<()> {
        if self.hash_at(path)?.as_deref() == blake3 {
            return Ok(());
        }
        Err(Error::ChangedSinceLoad {
            path: self.root.join(path),
        })
    }

    /// Remove what a commit staged, when it stops before its journal is in
    /// place. A file left behind goes at the next recovery.
    pub(super) fn discard(&self, _lock: &StoreLock, journal: &Journal) {
        for write in &journal.writes {
            let _ = fs::remove_file(self.root.join(&write.temp));
        }
    }

    /// Put `journal` in place, which commits it. Before the rename a failure
    /// discards the staged files; after it the write is decided, and a
    /// failure is [`Error::WritePending`].
    pub(super) fn write_journal(&self, lock: &StoreLock, journal: &Journal) -> Result<()> {
        if let Err(e) = self.place_journal(journal) {
            self.discard(lock, journal);
            return Err(e);
        }
        let state_dir = self.state_dir();
        sync_dir(&state_dir).map_err(|e| self.pending(Error::io(&state_dir)(e)))
    }

    /// `journal` staged and renamed onto `.state/txn.toml`, not flushed;
    /// refused past [`MAX_JOURNAL_BYTES`], which a read of it holds it to.
    fn place_journal(&self, journal: &Journal) -> Result<()> {
        let path = self.journal_path();
        let text = toml::to_string(journal).map_err(|source| Error::TomlSerialize {
            // clone: `path` is still needed for the rename below.
            path: path.clone(),
            source,
        })?;
        if text.len() > MAX_JOURNAL_BYTES {
            return Err(Error::JournalTooLarge {
                bytes: text.len(),
                max: MAX_JOURNAL_BYTES,
            });
        }
        place(&self.stage(text.as_bytes())?, &path)
    }

    /// Apply `journal`, land its history commit, then remove it. A failure
    /// leaves a journal of the steps still to do for the next read or
    /// write.
    pub(super) fn apply_journal(&self, lock: &StoreLock, journal: &Journal) -> Result<()> {
        self.apply(lock, journal).map_err(|e| self.pending(e))?;
        self.finish(lock, journal)
    }

    /// The history commit of the write whose files are in place, when it
    /// has one, then the journal removed. When the commit fails, the
    /// journal is narrowed to the history step.
    fn finish(&self, lock: &StoreLock, journal: &Journal) -> Result<()> {
        failpoint::hit(Site::Placed);
        if let Some(step) = &journal.history {
            if let Err(e) = self.commit_history(lock, step) {
                self.narrow(step);
                return Err(self.pending(e));
            }
            failpoint::hit(Site::HistoryCommitted);
        }
        let journal = self.journal_path();
        if let Err(e) = failpoint::fail(Site::Forget).and_then(|()| fs::remove_file(&journal)) {
            // The journal stays naming no step, so whoever opens next
            // deletes it and does nothing else.
            if let Err(emptied) = self.replace_journal(None) {
                diag!(
                    "warning: the write is applied, but {} remains: {e}; it cannot be \
                     emptied either ({emptied}), and the next opener repeats its steps",
                    journal.display()
                );
            }
            return Ok(());
        }
        // Flushed under the lock: no writer or reader after this one can
        // act before the deletion is on disk.
        let state_dir = self.state_dir();
        if let Err(e) = failpoint::fail(Site::Forgotten).and_then(|()| sync_dir(&state_dir)) {
            diag!(
                "warning: the write is applied, but the deletion of {} is not flushed: {e}; \
                 after a power loss it would be finished again",
                journal.display()
            );
        }
        failpoint::hit(Site::Finished);
        Ok(())
    }

    /// Replace the journal with one of `step` alone, flushed, so whoever
    /// finishes the write makes its history commit and touches no file. A
    /// failure leaves the whole journal, whose file step then runs again.
    fn narrow(&self, step: &HistoryStep) {
        match self.replace_journal(Some(step)) {
            Ok(()) => failpoint::hit(Site::Narrowed),
            Err(e) => diag!(
                "warning: {}: cannot narrow the journal to its history commit: {e}; the next \
                 opener puts the write's files in place again",
                self.journal_path().display()
            ),
        }
    }

    /// Put in place, flushed, a journal of `history` alone, or of no step.
    fn replace_journal(&self, history: Option<&HistoryStep>) -> Result<()> {
        let left = Journal {
            writes: Vec::new(),
            removes: Vec::new(),
            // clone: the journal is written from its own copy of the step.
            history: history.cloned(),
        };
        let state_dir = self.state_dir();
        self.place_journal(&left)
            .and_then(|()| sync_dir(&state_dir).map_err(Error::io(&state_dir)))
    }

    fn apply(&self, _lock: &StoreLock, journal: &Journal) -> Result<()> {
        for write in &journal.writes {
            let target = self.root.join(&write.target);
            failpoint::fail(Site::Rename)
                .and_then(|()| fs::rename(self.root.join(&write.temp), &target))
                .map_err(Error::io(&target))?;
            failpoint::hit(Site::Applied);
        }
        for removed in &journal.removes {
            let path = self.root.join(&removed.path);
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(source) => return Err(Error::Io { path, source }),
            }
            failpoint::hit(Site::Applied);
        }
        for dir in journal.dirs() {
            let dir = self.root.join(dir);
            sync_dir(&dir).map_err(Error::io(&dir))?;
        }
        Ok(())
    }

    /// Finish the write an interrupted commit left, if there is one, and
    /// report what was done. `pending` says what a history commit that
    /// fails then does.
    pub(super) fn replay_journal(
        &self,
        lock: &StoreLock,
        pending: PendingHistory,
    ) -> Result<Replayed> {
        let Some(journal) = self.read_journal()? else {
            return Ok(Replayed::Nothing);
        };
        let unapplied = self.unapplied(journal)?;
        self.apply(lock, &unapplied).map_err(|e| self.pending(e))?;
        match self.finish(lock, &unapplied) {
            Ok(()) => Ok(Replayed::Finished),
            Err(e) if pending == PendingHistory::Keep => {
                diag!("warning: {e}");
                Ok(Replayed::HistoryWaits)
            }
            Err(e) => Err(e),
        }
    }

    /// The journal a stopped writer left, `None` when there is none; one
    /// past [`MAX_JOURNAL_BYTES`], which no write leaves, is refused unread.
    fn read_journal(&self) -> Result<Option<Journal>> {
        let path = self.journal_path();
        let bytes = match read_regular_nofollow(&path, MAX_JOURNAL_BYTES) {
            Ok(bytes) => bytes,
            Err(ReadFailure::Io(source)) if source.kind() == ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(ReadFailure::TooLarge { bytes, max }) => {
                let detail = format!("it holds {bytes} bytes, past the {max} a journal may hold");
                return Err(self.bad_journal(detail));
            }
            Err(failure) => return Err(failure.at(&path)),
        };
        let journal: Journal =
            toml::from_slice(&bytes).map_err(|e| self.bad_journal(unparsed(&e)))?;
        if let Some(path) = journal.escaping_path() {
            return Err(self.bad_journal(format!("`{}` leaves the store", path.display())));
        }
        Ok(Some(journal))
    }

    /// `journal` without the steps already done: a write whose target holds
    /// its staged bytes, and a removal whose file is gone. Every other step
    /// must find what the writer read: a write its staged file and the
    /// bytes it replaces, a removal the bytes it removes. Anything else is
    /// [`Error::BadJournal`], with nothing done: a staged file a cleanup
    /// took, a hand edit since the stop, or another branch's checkout,
    /// which the write was not made on.
    fn unapplied(&self, journal: Journal) -> Result<Journal> {
        let mut writes = Vec::with_capacity(journal.writes.len());
        for write in journal.writes {
            let found = self.hash_at(&write.target)?;
            let staged = self.hash_at(&write.temp)?.as_ref() == Some(&write.blake3);
            if staged && found == write.replaced {
                writes.push(write);
            } else if found.as_ref() != Some(&write.blake3) {
                let (temp, target) = (write.temp.display(), write.target.display());
                return Err(self.bad_journal(match staged {
                    true => changed_since_read(&write.target),
                    false => format!(
                        "neither `{temp}` nor `{target}` holds the bytes the write staged: \
                         bring `{target}` back to them, as by checking out the branch the \
                         write was made on, to finish the write"
                    ),
                }));
            }
        }
        let mut removes = Vec::with_capacity(journal.removes.len());
        for removed in journal.removes {
            match self.hash_at(&removed.path)? {
                None => {}
                Some(found) if found == removed.blake3 => removes.push(removed),
                Some(_) => return Err(self.bad_journal(changed_since_read(&removed.path))),
            }
        }
        Ok(Journal {
            writes,
            removes,
            ..journal
        })
    }

    /// The BLAKE3 of the file at `path`, relative to the store root, as
    /// lowercase hex; `None` when it is gone. A staged file and a target
    /// are read within a node file's cap.
    fn hash_at(&self, path: &Path) -> Result<Option<String>> {
        let bytes = read_if_regular(&self.root.join(path), MAX_NODE_FILE_BYTES)?;
        Ok(bytes.map(|bytes| hash_bytes(&bytes)))
    }

    /// `path` relative to the store root, as the journal records it.
    fn relative(&self, path: &Path) -> Result<PathBuf> {
        match path.strip_prefix(&self.root) {
            Ok(relative) => Ok(relative.to_path_buf()),
            // The prefix is all the error would say.
            Err(_) => Err(Error::StorePath {
                path: path.to_path_buf(),
                fault: StorePathFault::Outside,
            }),
        }
    }

    fn pending(&self, source: Error) -> Error {
        Error::WritePending {
            journal: self.journal_path(),
            source: Box::new(source),
        }
    }

    fn bad_journal(&self, detail: String) -> Error {
        Error::BadJournal {
            journal: self.journal_path(),
            detail,
        }
    }
}

#[cfg(test)]
impl Store {
    /// The journal of `writes` and `removes`, staged by a writer that read
    /// each file as the disk holds it now.
    pub(super) fn stage_as_read(
        &self,
        lock: &StoreLock,
        writes: &[PendingWrite],
        removes: &[PathBuf],
    ) -> Journal {
        let targets = writes.iter().map(|write| &write.target);
        let read = targets.chain(removes).filter_map(|path| {
            let bytes = fs::read(path).ok()?;
            // clone: the hashes own the paths they hold.
            Some((path.clone(), blake3::hash(&bytes)))
        });
        let changes = Changes { writes, removes };
        self.stage_commit(lock, changes, &read.collect()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::super::history::HistoryFinding;
    use super::super::message::Tool;
    use super::*;
    use crate::store::Placement;
    use crate::store::graph::NodeFile;
    use crate::store::model::limits::{MAX_JOURNAL_BYTES, MAX_LISTED_NAME_BYTES, MAX_NAME_BYTES};
    use crate::store::testing::{
        changed_in, files, graph_git, graph_log, sample_component, setup_store, shared_store,
        write_node,
    };
    use tempfile::TempDir;

    /// A journal of every part: a write, a removal, and the history step
    /// with its parent and its commit.
    const FULL: &str = r#"[[write]]
temp = ".state/tmp/4242-0"
target = "components/auth.toml"
blake3 = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
replaced = "d74981efa70a0c880b8d8c1985d075dbcbf679b99a5f9914e5aaf96b831a9e24"

[[remove]]
path = "decisions/use-jwt.toml"
blake3 = "4a2b1c3d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f809"

[history]
parent = "0123456789abcdef0123456789abcdef01234567"
commit = "89abcdef0123456789abcdef0123456789abcdef"
"#;

    #[test]
    fn a_journal_reads_back_as_it_was_written_with_and_without_its_parts() {
        let full: Journal = toml::from_str(FULL).unwrap();
        assert_eq!(toml::to_string(&full).unwrap(), FULL);
        assert!(!full.writes.is_empty() && !full.removes.is_empty());

        let narrowed = Journal {
            writes: vec![],
            removes: vec![],
            history: full.history.clone(),
        };
        let text = toml::to_string(&narrowed).unwrap();
        assert!(text.starts_with("[history]\n"), "{text}");
        assert_eq!(toml::from_str::<Journal>(&text).unwrap(), narrowed);

        let tracked = Journal {
            history: None,
            ..toml::from_str(FULL).unwrap()
        };
        let text = toml::to_string(&tracked).unwrap();
        assert!(!text.contains("history"), "{text}");
        assert_eq!(toml::from_str::<Journal>(&text).unwrap(), tracked);
    }

    /// The journal of a write and a removal at the longest name a load
    /// lists, each of its characters one the journal escapes in six bytes,
    /// with the longest temp name.
    fn widest_journal_entries() -> usize {
        let name = "\u{1}".repeat(MAX_LISTED_NAME_BYTES / 4);
        let path = format!("decisions/{name}.toml");
        let escaped = toml::Value::String(path.clone()).to_string();
        let hash = "f".repeat(64);
        let text = format!(
            "[[write]]\ntemp = \".state/tmp/{}-{}\"\ntarget = {escaped}\nblake3 = \"{hash}\"\n\
             replaced = \"{hash}\"\n\n[[remove]]\npath = {escaped}\nblake3 = \"{hash}\"\n",
            u32::MAX,
            u64::MAX,
        );
        let journal: Journal = toml::from_str(&text).unwrap();
        assert_eq!(journal.writes[0].target, PathBuf::from(&path));
        toml::to_string(&journal).unwrap().len()
    }

    /// A journal's history step under `shared`, one a journal whatever its
    /// files, at the longest object names (SHA-256).
    fn widest_history_step() -> usize {
        let hash = "f".repeat(64);
        let text = format!("[history]\nparent = \"{hash}\"\ncommit = \"{hash}\"\n");
        let journal: Journal = toml::from_str(&text).unwrap();
        assert!(journal.history.is_some());
        toml::to_string(&journal).unwrap().len()
    }

    #[test]
    fn a_write_of_9000_files_and_9000_removals_at_the_longest_names_fits_the_journal_cap() {
        let bytes = widest_journal_entries() * 9_000 + widest_history_step();

        assert!(bytes <= MAX_JOURNAL_BYTES, "{bytes} bytes");
    }

    /// A journal past the cap, sparse as a file a crash or a hand leaves,
    /// is refused unread: its bytes would be held whole and parsed.
    #[test]
    fn a_journal_past_the_cap_is_refused_unread() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let past = u64::try_from(MAX_JOURNAL_BYTES).unwrap() + 1;
        fs::File::create(store.journal_path())
            .unwrap()
            .set_len(past)
            .unwrap();

        let err = store
            .replay_journal(&store.lock().unwrap(), PendingHistory::Fail)
            .unwrap_err();

        assert!(
            matches!(&err, Error::BadJournal { detail, .. } if detail.contains(&MAX_JOURNAL_BYTES.to_string())),
            "{err}"
        );
    }

    /// A write whose journal would pass the cap is refused before its
    /// commit point, with nothing staged left.
    #[test]
    fn a_journal_past_the_cap_is_not_written() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let name = "r".repeat(MAX_NAME_BYTES);
        let removed = || RemovedFile {
            path: PathBuf::from(format!("decisions/{name}.toml")),
            blake3: "f".repeat(64),
        };
        let mut journal = stage_component(&store, "auth");
        journal.removes = (0..MAX_JOURNAL_BYTES / MAX_NAME_BYTES)
            .map(|_| removed())
            .collect();
        let lock = store.lock().unwrap();

        let err = store.write_journal(&lock, &journal).unwrap_err();

        assert!(
            matches!(err, Error::JournalTooLarge { bytes, max: MAX_JOURNAL_BYTES } if bytes > MAX_JOURNAL_BYTES),
            "{err}"
        );
        assert!(!store.has_journal().unwrap());
        assert_eq!(fs::read_dir(store.tmp_dir()).unwrap().count(), 0);
    }

    /// A journal names paths and object names that reach the file system
    /// and git: each one that is no plain path below the store, or no
    /// object name, is refused before anything is applied.
    #[test]
    fn a_journal_path_outside_the_store_or_a_forged_object_name_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let forged = [
            FULL.replace(
                "path = \"decisions/use-jwt.toml\"",
                "path = \"../outside.toml\"",
            ),
            FULL.replace(
                "target = \"components/auth.toml\"",
                "target = \"/etc/passwd\"",
            ),
            FULL.replace(
                "parent = \"0123456789abcdef0123456789abcdef01234567\"",
                "parent = \"--output=x\"",
            ),
            FULL.replace("commit = \"89ab", "commit = \"89AB"),
            FULL.replace("[history]\n", "[history]\nextra = 1\n"),
        ];
        for text in forged {
            fs::write(store.journal_path(), &text).unwrap();

            let err = store
                .replay_journal(&store.lock().unwrap(), PendingHistory::Fail)
                .unwrap_err();

            assert!(matches!(err, Error::BadJournal { .. }), "{text}: {err}");
            assert!(err.to_string().contains("txn.toml"), "{err}");
        }
    }

    /// Stage a component write, as a commit would, and return its journal.
    fn stage_component(store: &Store, name: &str) -> Journal {
        let write = store
            .prepare_write(&store.component_path(name), &sample_component())
            .unwrap();
        store.stage_as_read(&store.lock().unwrap(), &[write], &[])
    }

    /// The component `old` renamed to `new`, journaled and not applied.
    fn journaled_rename(store: &Store) -> Journal {
        write_node(
            store,
            &NodeFile::Component("old".into()),
            &sample_component(),
        );
        let write = store
            .prepare_write(&store.component_path("new"), &sample_component())
            .unwrap();
        let lock = store.lock().unwrap();
        let journal = store.stage_as_read(&lock, &[write], &[store.component_path("old")]);
        store.write_journal(&lock, &journal).unwrap();
        journal
    }

    /// A staged file a cleanup took, as `git clean -X` does under
    /// `tracked`: the replay renames nothing in its place and removes
    /// nothing, so the rename keeps its old file.
    #[test]
    fn a_replay_whose_staged_file_is_gone_and_not_in_place_removes_nothing() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        journaled_rename(&store);
        fs::remove_dir_all(store.tmp_dir()).unwrap();
        let before = files(&store);

        let err = store
            .replay_journal(&store.lock().unwrap(), PendingHistory::Fail)
            .unwrap_err();

        assert!(matches!(err, Error::BadJournal { .. }), "{err}");
        assert_eq!(files(&store), before);
        assert!(store.has_journal().unwrap());
    }

    /// The journal waits, and the target holds other bytes than the write
    /// read there, as another branch's checkout leaves it under `tracked`:
    /// the replay puts nothing over them.
    #[test]
    fn a_replay_onto_a_target_changed_since_the_write_read_it_is_refused() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        journaled_rename(&store);
        fs::write(store.component_path("old"), "description = \"Elsewhere\"\n").unwrap();
        fs::write(store.component_path("new"), "description = \"Elsewhere\"\n").unwrap();
        let before = files(&store);

        let err = store
            .replay_journal(&store.lock().unwrap(), PendingHistory::Fail)
            .unwrap_err();

        assert!(matches!(err, Error::BadJournal { .. }), "{err}");
        assert_eq!(files(&store), before);
    }

    #[test]
    fn a_staged_commit_applies_and_leaves_no_journal() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let journal = stage_component(&store, "auth");
        let lock = store.lock().unwrap();

        store.write_journal(&lock, &journal).unwrap();
        store.apply_journal(&lock, &journal).unwrap();

        assert!(store.component_path("auth").exists());
        assert!(!store.has_journal().unwrap());
        assert_eq!(fs::read_dir(store.tmp_dir()).unwrap().count(), 0);
    }

    /// A replay renames what is still staged and skips what is in place.
    #[test]
    fn replay_finishes_a_partly_applied_commit() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let mut journal = stage_component(&store, "auth");
        journal
            .writes
            .extend(stage_component(&store, "billing").writes);
        let lock = store.lock().unwrap();
        store.write_journal(&lock, &journal).unwrap();
        let first = &journal.writes[0];
        fs::rename(store.root.join(&first.temp), store.root.join(&first.target)).unwrap();

        assert_eq!(
            store.replay_journal(&lock, PendingHistory::Fail).unwrap(),
            Replayed::Finished
        );

        assert!(store.component_path("auth").exists());
        assert!(store.component_path("billing").exists());
        assert!(!store.has_journal().unwrap());
        assert_eq!(
            store.replay_journal(&lock, PendingHistory::Fail).unwrap(),
            Replayed::Nothing
        );
    }

    /// The journal of an applied commit reappears, and its temp name now
    /// holds another write's leftover: the commit is in place, so the replay
    /// leaves the target alone.
    #[test]
    fn replay_skips_a_write_in_place_whose_temp_name_was_reused() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let journal = stage_component(&store, "auth");
        let lock = store.lock().unwrap();
        store.write_journal(&lock, &journal).unwrap();
        let write = &journal.writes[0];
        let target = store.root.join(&write.target);
        fs::rename(store.root.join(&write.temp), &target).unwrap();
        let committed = fs::read(&target).unwrap();
        fs::write(store.root.join(&write.temp), "another write").unwrap();

        assert_eq!(
            store.replay_journal(&lock, PendingHistory::Fail).unwrap(),
            Replayed::Finished
        );

        assert_eq!(fs::read(&target).unwrap(), committed);
        assert!(!store.has_journal().unwrap());
    }

    #[test]
    fn replay_refuses_a_staged_file_with_other_bytes() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let journal = stage_component(&store, "auth");
        let lock = store.lock().unwrap();
        store.write_journal(&lock, &journal).unwrap();
        fs::write(store.root.join(&journal.writes[0].temp), "another write").unwrap();

        let err = store
            .replay_journal(&lock, PendingHistory::Fail)
            .unwrap_err();

        assert!(matches!(err, Error::BadJournal { .. }), "{err}");
        assert!(!store.component_path("auth").exists());
        assert!(store.has_journal().unwrap());
    }

    fn traced() -> CommitMessage {
        CommitMessage::new(Tool::Fmt, Some("the signing plan".into())).unwrap()
    }

    /// A write of the component `auth` to a shared store, stopped with its
    /// files in place and its history commit not made.
    fn stopped_after_its_renames(store: &Store) -> Journal {
        let lock = store.lock().unwrap();
        let parent = store.prepare_history(&lock).unwrap();
        let write = store
            .prepare_write(&store.component_path("auth"), &sample_component())
            .unwrap();
        let mut journal = store.stage_as_read(&lock, &[write], &[]);
        store
            .attach_history(&lock, &mut journal, &traced(), parent)
            .unwrap();
        store.write_journal(&lock, &journal).unwrap();
        store.apply(&lock, &journal).unwrap();
        journal
    }

    /// The bytes the write of [`stopped_after_its_renames`] put in place.
    fn written() -> String {
        crate::store::format::canonical(&sample_component())
    }

    #[test]
    fn the_next_opener_makes_the_history_commit_with_the_original_trailer() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        stopped_after_its_renames(&store);

        store.load_state().unwrap();

        assert!(!store.has_journal().unwrap());
        assert_eq!(
            graph_log(&store),
            ["fmt\n\nOrigin: the signing plan", "init"]
        );
    }

    /// The commit landed before the stop: the opener finds `HEAD` at it
    /// and lands nothing again.
    #[test]
    fn a_history_commit_landed_before_the_stop_lands_once() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        let journal = stopped_after_its_renames(&store);
        let step = journal.history.as_ref().unwrap();
        store.commit_history(&store.lock().unwrap(), step).unwrap();

        drop(store.begin_write().unwrap());

        assert!(!store.has_journal().unwrap());
        assert_eq!(
            graph_log(&store),
            ["fmt\n\nOrigin: the signing plan", "init"]
        );
    }

    /// `HEAD` moved after the stop, by a commit by hand of another file:
    /// the write's commit no longer lands, and the opener drops it, commits
    /// nothing and leaves `.git/index` as that commit left it, so only the
    /// write's file is reported uncommitted.
    #[test]
    fn a_history_commit_whose_head_moved_since_is_dropped() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        stopped_after_its_renames(&store);
        let project = fs::read_to_string(store.project_path()).unwrap();
        fs::write(
            store.project_path(),
            project.replace("test-project", "by hand"),
        )
        .unwrap();
        graph_git(
            &store,
            &["commit", "--quiet", "-m", "by hand", "project.toml"],
        );

        drop(store.begin_write().unwrap());

        assert!(!store.has_journal().unwrap());
        assert_eq!(graph_log(&store), ["by hand", "init"]);
        assert_eq!(
            store.history_findings(Placement::Shared).unwrap(),
            [HistoryFinding::Uncommitted {
                graph: store.root().to_path_buf(),
                files: vec![PathBuf::from("components/auth.toml")],
            }]
        );
    }

    /// A hand edit of the write's file while its history commit waits, the
    /// journal narrowed to it, is not the write's: its commit holds the
    /// bytes the write staged, and the edit is left uncommitted for the
    /// next `hand edit` commit.
    #[test]
    fn a_hand_edit_after_the_stop_stays_out_of_the_write_s_commit() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        let journal = stopped_after_its_renames(&store);
        store.narrow(journal.history.as_ref().unwrap());
        fs::write(store.component_path("auth"), "description = \"by hand\"\n").unwrap();

        store.load_state().unwrap();

        assert_eq!(
            graph_git(&store, &["show", "HEAD:components/auth.toml"]),
            written()
        );
        assert_eq!(
            store.history_findings(Placement::Shared).unwrap(),
            [HistoryFinding::Uncommitted {
                graph: store.root().to_path_buf(),
                files: vec![PathBuf::from("components/auth.toml")],
            }]
        );
    }

    /// The write's commit is gone before the opener runs, pruned by a gc,
    /// or the repository with it: the opener drops the commit, and the
    /// write's file waits for the next write's commit, a `hand edit` or
    /// the first commit of a repository made again.
    #[test]
    fn a_write_whose_commit_or_repository_is_gone_leaves_its_files_to_the_next_write() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        stopped_after_its_renames(&store);
        graph_git(&store, &["gc", "--quiet", "--prune=now"]);

        store.load_state().unwrap();

        assert!(!store.has_journal().unwrap());
        assert_eq!(graph_log(&store), ["init"]);
        assert_eq!(
            store.history_findings(Placement::Shared).unwrap(),
            [HistoryFinding::Uncommitted {
                graph: store.root().to_path_buf(),
                files: vec![PathBuf::from("components/auth.toml")],
            }]
        );

        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        stopped_after_its_renames(&store);
        fs::remove_dir_all(store.root().join(".git")).unwrap();

        store.load_state().unwrap();

        assert!(!store.has_journal().unwrap());
        assert_eq!(
            store.history_findings(Placement::Shared).unwrap(),
            [HistoryFinding::Missing {
                repository: store.root().join(".git")
            }]
        );
        let mut writer = store.begin_write().unwrap();
        let write = store
            .prepare_write(&store.component_path("billing"), &sample_component())
            .unwrap();
        writer.commit(&[write], &[], &traced()).unwrap();
        assert_eq!(graph_log(&store), ["fmt\n\nOrigin: the signing plan"]);
        assert_eq!(
            changed_in(&store, "HEAD"),
            [
                "components/auth.toml",
                "components/billing.toml",
                "project.toml"
            ]
        );
    }

    /// A replay that puts the files in place and cannot make the history
    /// commit says so, and narrows the journal to that commit; once the
    /// commit can be made, the replay finishes the write.
    #[test]
    fn a_replay_tells_a_finished_write_from_one_whose_commit_waits() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        stopped_after_its_renames(&store);
        let head_lock = store.root().join(".git/HEAD.lock");
        fs::write(&head_lock, "").unwrap();
        let lock = store.lock().unwrap();

        let replayed = store.replay_journal(&lock, PendingHistory::Keep).unwrap();

        assert_eq!(replayed, Replayed::HistoryWaits);
        let left = store.read_journal().unwrap().unwrap();
        assert!(
            left.writes.is_empty() && left.removes.is_empty(),
            "{left:?}"
        );
        assert!(left.history.is_some());
        fs::remove_file(&head_lock).unwrap();
        let replayed = store.replay_journal(&lock, PendingHistory::Keep).unwrap();
        assert_eq!(replayed, Replayed::Finished);
        assert!(!store.has_journal().unwrap());
    }

    /// A read finds the history commit cannot be made: it sees the write's
    /// files and leaves the journal, which refuses the next writer until
    /// the commit can be made.
    #[test]
    fn a_read_goes_on_past_a_history_commit_that_waits_and_a_writer_does_not() {
        let tmp = TempDir::new().unwrap();
        let store = shared_store(tmp.path());
        stopped_after_its_renames(&store);
        let head_lock = store.root().join(".git/HEAD.lock");
        fs::write(&head_lock, "").unwrap();

        let state = store.load_state().unwrap();

        assert!(state.components.contains_key("auth"));
        assert!(store.has_journal().unwrap());
        let err = store.begin_write().map(drop).unwrap_err();
        assert!(matches!(err, Error::WritePending { .. }), "{err}");
        fs::remove_file(&head_lock).unwrap();
        drop(store.begin_write().unwrap());
        assert!(!store.has_journal().unwrap());
        assert_eq!(graph_log(&store).len(), 2);
    }
}
