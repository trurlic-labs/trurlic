//! The order in which processes waiting for the store's lock take it: first
//! come, first served.
//!
//! A process that finds the lock taken, or others waiting for it, takes a
//! ticket: an empty file in `.state/waiters/` named by one more than the
//! highest ticket there, so numbers start again at 0 once no one waits. It
//! tries the lock only once no lower ticket is left, and its ticket goes
//! once it holds the lock or gives up. So a holder that releases the lock
//! and asks again at once waits behind every process that waited before
//! it, and a reader that comes while a writer waits is served after the
//! writer.
//!
//! The tickets order the waiters; the lock alone excludes them. A ticket is
//! a regular file with a number for its name, written as [`Waiters::enter`]
//! writes it, in a directory that is no symlink; any other entry is no
//! ticket. Whatever the directory holds or refuses costs at most the order:
//! a call that cannot read it, take a ticket or find one above the highest
//! waits as if no one else did. A waiter that crashed or was stopped leaves
//! its ticket behind: a waiter that finds the lock free at every try for
//! [`STALLED_AFTER`] removes the tickets ahead of it, so an abandoned ticket
//! delays the others by that much once.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::Duration;

/// How long the lock stays free, at every try of a waiter with tickets
/// ahead of it, before those tickets are taken for abandoned: a waiter that
/// is alive takes a free lock within one poll.
pub(super) const STALLED_AFTER: Duration = Duration::from_millis(100);

/// The tickets of the processes waiting for the lock, in `.state/waiters/`.
pub(super) struct Waiters {
    dir: PathBuf,
}

/// This process's place among the waiters: its ticket's file, removed when
/// the ticket drops.
pub(super) struct Ticket {
    path: PathBuf,
    number: u64,
}

impl Waiters {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Whether no ticket waits: the first ticket found answers, and a
    /// directory that cannot be read holds none.
    pub(super) fn is_empty(&self) -> bool {
        self.tickets()
            .is_none_or(|mut tickets| tickets.next().is_none())
    }

    /// Take the ticket after the highest one held, or ticket 0; a number
    /// another process took first moves this one up. `None` leaves the call
    /// without a place in the order: so does any failure, a name Windows
    /// refuses while its file is being deleted among them.
    pub(super) fn enter(&self) -> Option<Ticket> {
        if let Err(error) = fs::create_dir(&self.dir)
            && error.kind() != ErrorKind::AlreadyExists
        {
            return None;
        }
        let mut number = match self.tickets()?.max() {
            Some(highest) => highest.checked_add(1)?,
            None => 0,
        };
        loop {
            let path = self.dir.join(number.to_string());
            match File::create_new(&path) {
                Ok(_) => return Some(Ticket { path, number }),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    number = number.checked_add(1)?;
                }
                Err(_) => return None,
            }
        }
    }

    /// The tickets below `ticket`, whose waiters take the lock first, in
    /// order.
    pub(super) fn ahead_of(&self, ticket: &Ticket) -> Vec<u64> {
        let mut ahead: Vec<u64> = self
            .tickets()
            .map(|tickets| tickets.filter(|&number| number < ticket.number).collect())
            .unwrap_or_default();
        ahead.sort_unstable();
        ahead
    }

    /// Whether ticket `number` is still held: a stat, where reading the
    /// tickets again lists the directory.
    pub(super) fn holds(&self, number: u64) -> bool {
        fs::symlink_metadata(self.dir.join(number.to_string())).is_ok_and(|entry| entry.is_file())
    }

    /// Remove the tickets `numbers` as abandoned. One already gone was
    /// removed by its own waiter or by another that passed it over.
    pub(super) fn pass_over(&self, numbers: &[u64]) {
        for number in numbers {
            let _ = fs::remove_file(self.dir.join(number.to_string()));
        }
    }

    /// The numbers of the tickets held, in no order; `None` when the
    /// directory is missing, a symlink or unreadable. An entry that is no
    /// ticket is never removed, and each listing reads past it.
    fn tickets(&self) -> Option<impl Iterator<Item = u64>> {
        if !fs::symlink_metadata(&self.dir).ok()?.is_dir() {
            return None;
        }
        let entries = fs::read_dir(&self.dir).ok()?;
        Some(entries.filter_map(|entry| {
            let entry = entry.ok()?;
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            let name = entry.file_name();
            let name = name.to_str()?;
            let number: u64 = name.parse().ok()?;
            (number.to_string() == name).then_some(number)
        }))
    }
}

impl Drop for Ticket {
    /// A ticket left behind is passed over after [`STALLED_AFTER`].
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
