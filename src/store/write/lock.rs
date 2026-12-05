//! Cross-process advisory lock on `.trurlic/`.
//!
//! Every graph write runs under the exclusive lock on `.state/lock`, and
//! [`StoreLock`] is the proof a write method takes. The holder writes its PID
//! into the lock file so a timed-out waiter can name it. A read loads under
//! the shared lock, which keeps writers out without excluding other
//! readers, or under the exclusive lock when it first finishes an
//! interrupted write.
//!
//! Locks are std's `File::try_lock` and `try_lock_shared`, tried every
//! [`LOCK_POLL_INTERVAL`] until [`LOCK_TIMEOUT`]: the blocking calls have no
//! timeout, so a hung holder would hang every waiter. Waiters take the lock
//! in the order they came, shared or exclusive alike ([`Waiters`]). std
//! maps each platform's contention error (`EWOULDBLOCK`,
//! `ERROR_LOCK_VIOLATION`) to [`TryLockError::WouldBlock`].

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::time::{Duration, Instant};

use crate::{Error, Result};

use super::waiters::{STALLED_AFTER, Waiters};
use crate::store::format::{Store, make_dir, open_nofollow};

const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// How often a waiter tries the lock: the longest the lock stays free
/// between a holder's release and the next waiter's try.
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(2);

/// Proof that this process holds the store's exclusive file lock: every
/// entry point that changes a file under `.trurlic/` takes `&StoreLock`, and a
/// [`Writer`](super::Writer) owns one. Dropping it releases the lock.
#[derive(Debug)]
#[must_use = "dropping the lock immediately releases it"]
pub(crate) struct StoreLock {
    _held: Held,
}

impl StoreLock {
    /// Wrap the file whose lock this process now holds, and record its PID.
    /// The PID is a diagnostic only, so a failed write still yields the lock.
    fn claim(mut file: File) -> Self {
        let _ = file.set_len(0);
        let _ = file.seek(SeekFrom::Start(0));
        let _ = write!(file, "{}", std::process::id());
        Self { _held: Held(file) }
    }
}

/// Proof that this process holds the store's shared file lock: no commit
/// lands while it lives. Dropping it releases the lock.
#[must_use = "dropping the lock immediately releases it"]
pub(super) struct SharedLock {
    _held: Held,
}

/// The lock file whose lock this process holds; dropping it unlocks before
/// it closes. A lock belongs to the open file, which lives on in every copy
/// of its descriptor: a child another thread forks holds one until it execs,
/// so a close alone can leave the lock held. An unlock through any copy
/// releases it.
#[derive(Debug)]
struct Held(File);

impl Drop for Held {
    /// A failed unlock leaves the release to the close that follows.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// One of std's non-blocking lock calls, exclusive or shared.
type TryLock = fn(&File) -> std::result::Result<(), TryLockError>;

impl Store {
    /// Acquire the exclusive lock after every process that waited for the
    /// lock before this one, waiting up to 5 seconds in all.
    pub(crate) fn lock(&self) -> Result<StoreLock> {
        let mut file = self.open_lock_file()?;
        self.wait_for(&mut file, File::try_lock)?;
        Ok(StoreLock::claim(file))
    }

    /// Acquire the exclusive lock when no one holds it, without waiting:
    /// `None` otherwise, this process's own shared lock included (a lock
    /// file opened twice is two holders), so a caller that still holds a
    /// read's lock always skips. For a write a read makes on the side,
    /// which skips it rather than wait. It reads no ticket, so none left
    /// behind turns the write off; a waiter it comes before tries again one
    /// poll later.
    pub(crate) fn try_lock(&self) -> Result<Option<StoreLock>> {
        let file = self.open_lock_file()?;
        Ok(self.taken(file.try_lock())?.then(|| StoreLock::claim(file)))
    }

    /// Acquire the shared lock after every process that waited for the
    /// lock before this one, waiting up to 5 seconds in all.
    pub(super) fn lock_shared(&self) -> Result<SharedLock> {
        let mut file = self.open_lock_file_to_read()?;
        self.wait_for(&mut file, File::try_lock_shared)?;
        Ok(SharedLock { _held: Held(file) })
    }

    /// The lock file opened to read and write, made where it is missing,
    /// for the holder of the exclusive lock to write its PID into. Read and
    /// write rather than append: Windows refuses to lock a handle opened
    /// for append only.
    fn open_lock_file(&self) -> Result<File> {
        let mut options = File::options();
        options.read(true).write(true).create(true).truncate(false);
        self.opened_lock_file(&mut options)
    }

    /// The lock file opened to read alone, which is all a shared lock
    /// needs: a lock file, or a `.state/` holding it, that this process may
    /// only read still serves a read. One that is missing is made as
    /// [`open_lock_file`](Self::open_lock_file) makes it, which a `.state/`
    /// this process may not write refuses.
    fn open_lock_file_to_read(&self) -> Result<File> {
        match self.opened_lock_file(File::options().read(true)) {
            Err(Error::Io { source, .. }) if source.kind() == ErrorKind::NotFound => {
                self.open_lock_file()
            }
            opened => opened,
        }
    }

    /// The lock file opened with `options`, with no FIFO waited on, and
    /// refused before it is locked or read where it is no regular file: a
    /// read of a FIFO would wait for a writer forever. A symlink at its
    /// name is refused where the platform tells one, before the holder's
    /// PID would truncate the file it leads to, and so is a `.state/` that
    /// is a symlink ([`make_dir`]), before anything is made in the
    /// directory it leads to.
    fn opened_lock_file(&self, options: &mut OpenOptions) -> Result<File> {
        make_dir(&self.state_dir())?;
        let path = self.lock_path();
        let file = open_nofollow(options, &path).map_err(|failure| failure.at(&path))?;
        if file.metadata().map_err(Error::io(&path))?.is_file() {
            Ok(file)
        } else {
            Err(Error::NotAFile { path })
        }
    }

    fn waiters(&self) -> Waiters {
        Waiters::new(self.waiters_dir())
    }

    /// Take the lock on `file` with `try_lock`: at once when no one waits,
    /// or else with a ticket, tried every [`LOCK_POLL_INTERVAL`] once no
    /// ticket is ahead of it, until [`LOCK_TIMEOUT`]; a call that gets no
    /// ticket finds none ahead of it. The tickets ahead are read again when
    /// the nearest is gone. While any are ahead, each poll takes the lock
    /// exclusive and releases it at once to learn whether it is free; free
    /// at every poll for [`STALLED_AFTER`], they are passed over.
    fn wait_for(&self, file: &mut File, try_lock: TryLock) -> Result<()> {
        let deadline = Instant::now() + LOCK_TIMEOUT;
        let waiters = self.waiters();
        if waiters.is_empty() && self.taken(try_lock(file))? {
            return Ok(());
        }
        let ticket = waiters.enter();
        let mut ahead = ticket
            .as_ref()
            .map_or_else(Vec::new, |ticket| waiters.ahead_of(ticket));
        let mut free_since = None;
        loop {
            if let Some(ticket) = &ticket
                && let Some(&nearest) = ahead.last()
                && !waiters.holds(nearest)
            {
                ahead = waiters.ahead_of(ticket);
            }
            if ahead.is_empty() {
                if self.taken(try_lock(file))? {
                    return Ok(());
                }
            } else if self.taken(file.try_lock())? {
                file.unlock().map_err(Error::io(&self.lock_path()))?;
                let since = *free_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= STALLED_AFTER {
                    waiters.pass_over(&ahead);
                    ahead.clear();
                    free_since = None;
                    continue;
                }
            } else {
                free_since = None;
            }
            if Instant::now() >= deadline {
                return Err(Error::LockTimeout {
                    timeout_secs: LOCK_TIMEOUT.as_secs(),
                    detail: holder_detail(file),
                });
            }
            std::thread::sleep(LOCK_POLL_INTERVAL);
        }
    }

    /// Whether a try took the lock: `false` when another holder has it.
    fn taken(&self, tried: std::result::Result<(), TryLockError>) -> Result<bool> {
        match tried {
            Ok(()) => Ok(true),
            Err(TryLockError::WouldBlock) => Ok(false),
            Err(TryLockError::Error(source)) => Err(Error::Io {
                path: self.lock_path(),
                source,
            }),
        }
    }
}

/// Bytes of the lock file read for the holder's PID: a `u32` in decimal
/// takes ten, and a larger file, which no holder writes, is read no further.
const MAX_HOLDER_BYTES: u64 = 32;

/// Name the holder from the PID it wrote. On Windows the holder's lock also
/// blocks this read, so the detail falls back to the generic message.
fn holder_detail(file: &mut File) -> String {
    let mut contents = String::new();
    let _ = file.seek(SeekFrom::Start(0));
    let _ = file.take(MAX_HOLDER_BYTES).read_to_string(&mut contents);
    match contents.trim().parse::<u32>() {
        Ok(pid) => format!("possibly held by PID {pid}"),
        Err(_) => "another trurlic process may be running".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::setup_store;
    use std::fs;
    use std::sync::mpsc;
    use tempfile::TempDir;

    /// Long enough for a waiter that failed fast instead of waiting to
    /// have reported, well inside the timeout.
    const PATIENCE: Duration = Duration::from_millis(300);

    /// Block until a ticket waits in `store`'s queue.
    fn until_a_ticket_waits(store: &Store) {
        let deadline = Instant::now() + LOCK_TIMEOUT;
        while store.waiters().is_empty() {
            assert!(Instant::now() < deadline, "no ticket was taken");
            std::thread::sleep(LOCK_POLL_INTERVAL);
        }
    }

    // Two handles on one lock file contend like two processes: flock and
    // LockFileEx locks belong to the open file, not to the process.
    #[test]
    fn second_lock_waits_for_the_holder_then_acquires() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let held = store.lock().unwrap();

        let (started_tx, started_rx) = mpsc::channel();
        let (acquired_tx, acquired_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                started_tx.send(()).unwrap();
                acquired_tx.send(store.lock()).unwrap();
            });
            started_rx.recv().unwrap();

            let still_waiting = acquired_rx.recv_timeout(PATIENCE);
            assert!(
                matches!(still_waiting, Err(mpsc::RecvTimeoutError::Timeout)),
                "second handle returned while the lock was held: {still_waiting:?}"
            );

            drop(held);
            let acquired = acquired_rx.recv_timeout(LOCK_TIMEOUT).unwrap();
            assert!(acquired.is_ok(), "{acquired:?}");
        });
    }

    // Without the tickets the holder's next try, at once, beat the
    // waiter's poll nearly every time.
    #[test]
    fn a_holder_that_asks_again_at_once_waits_behind_the_process_that_waited_first() {
        let tmp = TempDir::new().unwrap();
        let store = &setup_store(tmp.path());
        let held = store.lock().unwrap();

        let (acquired_tx, acquired_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let waiter = acquired_tx.clone();
            scope.spawn(move || {
                let lock = store.lock().unwrap();
                waiter.send("waiter").unwrap();
                std::thread::sleep(PATIENCE);
                drop(lock);
            });
            until_a_ticket_waits(store);

            drop(held);
            let _again = store.lock().unwrap();
            acquired_tx.send("holder").unwrap();
        });
        drop(acquired_tx);
        let order: Vec<_> = acquired_rx.iter().collect();
        assert_eq!(order, ["waiter", "holder"]);
    }

    #[test]
    fn a_reader_that_comes_while_a_writer_waits_is_served_after_it() {
        let tmp = TempDir::new().unwrap();
        let store = &setup_store(tmp.path());
        let first_reader = store.lock_shared().unwrap();

        let (acquired_tx, acquired_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let writer = acquired_tx.clone();
            scope.spawn(move || {
                let lock = store.lock().unwrap();
                writer.send("writer").unwrap();
                std::thread::sleep(PATIENCE);
                drop(lock);
            });
            until_a_ticket_waits(store);
            let reader = acquired_tx.clone();
            scope.spawn(move || {
                let _lock = store.lock_shared().unwrap();
                reader.send("reader").unwrap();
            });

            std::thread::sleep(PATIENCE);
            drop(first_reader);
        });
        drop(acquired_tx);
        let order: Vec<_> = acquired_rx.iter().collect();
        assert_eq!(order, ["writer", "reader"]);
    }

    // A process that crashed while it waited leaves its ticket's file.
    #[test]
    fn a_ticket_its_waiter_left_behind_is_passed_over_and_removed() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let left = store.waiters_dir().join("0");
        fs::create_dir_all(store.waiters_dir()).unwrap();
        fs::write(&left, "").unwrap();

        let lock = store.lock();

        assert!(lock.is_ok(), "{lock:?}");
        assert!(!left.exists());
    }

    /// Both locks taken by `store`, each while this thread holds the lock
    /// for a moment and then once more with no one holding it.
    fn taken_after_a_holder(store: &Store) -> Vec<Result<()>> {
        let tries: [fn(&Store) -> Result<()>; 2] = [
            |store| store.lock().map(drop),
            |store| store.lock_shared().map(drop),
        ];
        let mut taken = Vec::new();
        for take in tries {
            let held = store.lock().unwrap();
            std::thread::scope(|scope| {
                let waiter = scope.spawn(|| take(store));
                std::thread::sleep(Duration::from_millis(20));
                drop(held);
                taken.push(waiter.join().unwrap());
            });
            taken.push(take(store));
        }
        taken
    }

    // The highest number cannot be exceeded: the call takes no ticket.
    #[test]
    fn a_ticket_numbered_the_highest_there_is_leaves_a_waiter_without_a_place() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        fs::create_dir_all(store.waiters_dir()).unwrap();
        fs::write(store.waiters_dir().join(u64::MAX.to_string()), "").unwrap();

        let taken = taken_after_a_holder(&store);

        assert!(taken.iter().all(Result::is_ok), "{taken:?}");
    }

    /// Whatever stands at `.state/waiters/` or within it costs the order at
    /// most: each lock is taken, as before there were tickets.
    #[cfg(unix)]
    #[test]
    fn a_waiters_directory_that_cannot_hold_tickets_leaves_each_lock_taken() {
        fn mode(path: &std::path::Path, mode: u32) {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }
        type Make = fn(&Store);
        let hostile: [(&str, Make); 5] = [
            ("a file", |store| {
                fs::write(store.waiters_dir(), "").unwrap()
            }),
            ("unreadable", |store| {
                fs::create_dir(store.waiters_dir()).unwrap();
                mode(&store.waiters_dir(), 0o000);
            }),
            ("a directory named as a ticket", |store| {
                fs::create_dir_all(store.waiters_dir().join("0")).unwrap();
            }),
            ("a ticket that cannot be removed", |store| {
                fs::create_dir(store.waiters_dir()).unwrap();
                fs::write(store.waiters_dir().join("0"), "").unwrap();
                mode(&store.waiters_dir(), 0o555);
            }),
            ("in a state directory that cannot be written", |store| {
                mode(&store.state_dir(), 0o555);
            }),
        ];
        for (state, make) in hostile {
            let tmp = TempDir::new().unwrap();
            let store = setup_store(tmp.path());
            drop(store.lock().unwrap());
            make(&store);

            let taken = taken_after_a_holder(&store);

            mode(&store.state_dir(), 0o755);
            if store.waiters_dir().is_dir() {
                mode(&store.waiters_dir(), 0o755);
            }
            assert!(taken.iter().all(Result::is_ok), "{state}: {taken:?}");
        }
    }

    // Through a symlink the tickets would be counted, taken and passed over
    // among another directory's files.
    #[cfg(unix)]
    #[test]
    fn a_waiters_directory_that_is_a_symlink_is_left_alone_with_what_it_leads_to() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let outside = tmp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("0"), "kept").unwrap();
        std::os::unix::fs::symlink(&outside, store.waiters_dir()).unwrap();

        let taken = taken_after_a_holder(&store);

        assert!(taken.iter().all(Result::is_ok), "{taken:?}");
        let left: Vec<_> = fs::read_dir(&outside)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["0"]);
        assert_eq!(fs::read_to_string(outside.join("0")).unwrap(), "kept");
    }

    // The holder's PID would truncate the file the link leads to.
    #[cfg(unix)]
    #[test]
    fn a_lock_file_that_is_a_symlink_is_refused_and_what_it_leads_to_kept() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let outside = tmp.path().join("outside");
        fs::write(&outside, "kept").unwrap();
        let _ = fs::remove_file(store.lock_path());
        std::os::unix::fs::symlink(&outside, store.lock_path()).unwrap();

        let lock = store.lock();

        assert!(matches!(lock, Err(Error::NotAFile { .. })), "{lock:?}");
        assert_eq!(fs::read_to_string(&outside).unwrap(), "kept");
    }

    // Through the link a read would make its lock file, and a write its
    // temp files and journal, in the directory it leads to.
    #[cfg(unix)]
    #[test]
    fn a_state_directory_that_is_a_symlink_refuses_each_lock_and_leaves_its_target_empty() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let outside = tmp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::remove_dir(store.state_dir()).unwrap();
        std::os::unix::fs::symlink(&outside, store.state_dir()).unwrap();

        let refused = [
            store.lock_shared().map(drop),
            store.lock().map(drop),
            store.try_lock().map(drop),
        ];

        for lock in refused {
            assert!(
                matches!(&lock, Err(Error::NotADirectory { path }) if *path == store.state_dir()),
                "{lock:?}"
            );
        }
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    }

    /// A shared lock needs no write: a lock file, and a `.state/` holding
    /// it, that the process may only read still serve a read.
    #[cfg(unix)]
    #[test]
    fn a_read_takes_its_lock_where_the_lock_file_or_its_directory_is_read_only() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &std::path::Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        };
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        drop(store.lock().unwrap());
        mode(&store.lock_path(), 0o444);
        if File::options().write(true).open(store.lock_path()).is_ok() {
            // Run as root, which writes any file.
            return;
        }

        let in_file = store.lock_shared().map(drop);
        mode(&store.state_dir(), 0o555);
        let in_directory = store.lock_shared().map(drop);
        mode(&store.state_dir(), 0o755);

        assert!(in_file.is_ok(), "{in_file:?}");
        assert!(in_directory.is_ok(), "{in_directory:?}");
    }

    #[test]
    fn a_try_of_the_lock_takes_it_only_when_free() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());

        let shared = store.lock_shared().unwrap();
        assert!(store.try_lock().unwrap().is_none());
        drop(shared);
        let held = store.try_lock().unwrap();
        assert!(held.is_some());
        assert!(store.try_lock().unwrap().is_none());
    }

    #[test]
    fn shared_locks_coexist_and_exclude_a_writer() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let first = store.lock_shared().unwrap();
        let second = store.lock_shared().unwrap();

        let (acquired_tx, acquired_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| acquired_tx.send(store.lock()).unwrap());

            let still_waiting = acquired_rx.recv_timeout(PATIENCE);
            assert!(
                matches!(still_waiting, Err(mpsc::RecvTimeoutError::Timeout)),
                "writer acquired under a shared lock: {still_waiting:?}"
            );

            drop(first);
            drop(second);
            let acquired = acquired_rx.recv_timeout(LOCK_TIMEOUT).unwrap();
            assert!(acquired.is_ok(), "{acquired:?}");
        });
    }

    #[test]
    fn lock_writes_pid_to_lock_file() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());

        let _lock = store.lock().unwrap();

        let content = fs::read_to_string(store.lock_path()).unwrap();
        let pid: u32 = content
            .trim()
            .parse()
            .expect("lock file should contain PID");
        assert_eq!(pid, std::process::id());
    }

    /// A lock file with no end, as `/dev/zero` is, costs the waiter that
    /// names its holder 32 bytes, where it was read whole.
    #[cfg(unix)]
    #[test]
    fn the_holder_is_named_from_the_first_32_bytes_of_the_lock_file() {
        let detail = crate::store::testing::within_bound(|| {
            holder_detail(&mut File::open("/dev/zero").unwrap())
        });

        assert_eq!(detail, "another trurlic process may be running");
    }

    // A copy of the descriptor stands in for a child another thread forked
    // and that has not exec'd yet: it keeps the open file, and with it the
    // lock, alive past the holder's close.
    #[test]
    fn dropping_a_lock_releases_it_while_a_copy_of_its_descriptor_lives() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());

        let exclusive = store.lock().unwrap();
        let _exclusive_copy = exclusive._held.0.try_clone().unwrap();
        drop(exclusive);
        assert!(store.try_lock().unwrap().is_some());

        let shared = store.lock_shared().unwrap();
        let _shared_copy = shared._held.0.try_clone().unwrap();
        drop(shared);
        assert!(store.try_lock().unwrap().is_some());
    }
}
