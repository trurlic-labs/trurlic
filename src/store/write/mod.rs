//! The ways into the graph and every write to it: a read under the shared
//! lock, a [`Writer`] under the exclusive one, `init` and `migrate`, which
//! take the lock themselves, and the commit they all end in. A commit is
//! staged, made durable and journaled before anything is renamed into
//! place, and under `shared` placement it ends with a commit to the graph's
//! own git repository (`history.rs`); recovery finishes what a stopped
//! writer left, under the exclusive lock.

mod access;
mod commit;
mod create;
mod durable;
mod history;
mod journal;
mod lock;
mod message;
mod migrate;
mod moves;
mod past;
mod recovery;
mod waiters;

pub(crate) use access::Writer;
pub(in crate::store) use commit::PendingWrite;
pub(crate) use durable::{replace_file, replace_program};
#[cfg(any(test, feature = "bench"))]
pub(in crate::store) use history::History;
pub(crate) use history::HistoryFinding;
pub(super) use lock::StoreLock;
pub(in crate::store) use message::{CommitMessage, Tool};
pub(crate) use migrate::BACKUP_REPORT_FILE;
pub(crate) use past::{ByHand, GraphRange};
