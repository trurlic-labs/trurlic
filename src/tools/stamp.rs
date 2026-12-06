//! The change stamp: one opaque value that moves when a file a command's
//! answer stands on moves, so a reader that keeps a result requests it again.
//! It says nothing else and is never a cache key.
//!
//! It folds the path, length and modification time of every file the
//! walk of the code tree takes and of every file a load of the graph
//! reads, never `.state/`, so a read that only writes the code index's
//! cache leaves it still; the path alone of every file the walk reaches
//! and does not take, which `map` lists, so one that comes or goes moves
//! it and no write to one does; and what `commands` gathered of the
//! project's git: the commit `HEAD` names, or why there is none, and the
//! length and modification time of the index. Another worktree is not folded, on
//! which `check`'s pending verdict stands. No tool returns it: no MCP
//! client lists it, and the UI's server serves it.

use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::sources;
use crate::store::Store;
use crate::tools::spec::output::Str;
use crate::tools::spec::tool::Outcome;
use crate::tools::spec::{Args, Fields, Output, Shown};

/// The bytes of the BLAKE3 hash a stamp writes, as hex: 128 bits, so two
/// states of a tree fold to one stamp by chance alone with no odds worth
/// stating.
const STAMP_BYTES: usize = 16;

/// The stamp's arguments: none, so a call that gives one is refused.
#[derive(Debug)]
pub(crate) struct StampArgs;

impl Args for StampArgs {
    fn declare(_: &mut Fields<'_, '_>) -> Self {
        Self
    }
}

/// The stamp, as the UI's server serves it.
pub(crate) struct Stamp {
    stamp: String,
}

/// What `commands` gathered of the project's git for a stamp.
pub(crate) struct GitFacts<'g> {
    /// The commit `HEAD` names, or a sentence saying why there is none: no
    /// repository, no commit yet, or git's failure.
    pub(crate) head: &'g str,
    /// The index file, where git named one.
    pub(crate) index: Option<&'g Path>,
}

/// The stamp of the graph and the code tree of `store`, and of `git`.
pub(crate) fn stamp(store: &Store, git: &GitFacts<'_>) -> Outcome<Stamp> {
    let mut hasher = blake3::Hasher::new();
    for file in store.graph_files()? {
        fold(&mut hasher, &file);
    }
    let root = store.code_root();
    sources::tree_files(root, |path, kind| match kind {
        Some(_) => fold(&mut hasher, &root.join(path)),
        None => fold_path(&mut hasher, &root.join(path)),
    });
    if let Some(index) = git.index {
        fold(&mut hasher, index);
    }
    hasher.update(git.head.as_bytes());
    let stamp = hasher
        .finalize()
        .as_bytes()
        .iter()
        .take(STAMP_BYTES)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(Stamp { stamp })
}

/// Fold the path of `file`, its length and its modification time, in
/// nanoseconds since the epoch; a file that cannot be looked at folds its
/// path alone.
fn fold(hasher: &mut blake3::Hasher, file: &Path) {
    fold_path(hasher, file);
    let Ok(metadata) = file.metadata() else {
        return;
    };
    let modified = metadata.modified().ok();
    let since = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    hasher.update(&metadata.len().to_le_bytes());
    hasher.update(&since.unwrap_or_default().as_nanos().to_le_bytes());
}

/// Fold the path of `file` alone, looking nothing up.
fn fold_path(hasher: &mut blake3::Hasher, file: &Path) {
    hasher.update(file.as_os_str().as_encoded_bytes());
    hasher.update(&[0]);
}

impl Output for Stamp {
    fn declare(fields: &mut Shown<'_, Self>) {
        let stamp = "An opaque value that moves when a file the commands' answers stand on \
                     moves: `project.toml`, a node file, a file the walk of the code tree \
                     takes, the commit `HEAD` names or the index; and when a file the walk \
                     reaches and does not take comes or goes. A reader that holds an \
                     answer requests it again when it moves; it says nothing else, and no other \
                     worktree is in it.";
        fields.required("stamp", stamp, &Str, |stamp| &stamp.stamp);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::{GitFacts, stamp};
    use crate::store::testing::setup_store;

    /// A file the walk reaches and does not take is folded by its path
    /// alone: the stamp moves when one comes, and a write to it, of
    /// another length, leaves the stamp still.
    #[test]
    fn a_file_the_walk_does_not_take_moves_the_stamp_by_its_path_alone() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let git = GitFacts {
            head: "no repository",
            index: None,
        };
        let stamped = || stamp(&store, &git).unwrap().stamp;
        let before = stamped();
        fs::write(tmp.path().join("logo.png"), b"").unwrap();
        let came = stamped();

        fs::write(tmp.path().join("logo.png"), b"written").unwrap();

        assert_ne!(came, before);
        assert_eq!(stamped(), came);
    }
}
