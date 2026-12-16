//! Creating an empty store: the node directories and `project.toml`, under
//! `tracked` the `.gitignore` that keeps `.state/` out of the project's
//! git, and under `shared` the graph's own repository with its first
//! commit. The store is laid out in a directory of this call's own beside
//! `.trurlic/`, flushed and renamed to `.trurlic/` last, so a failed or
//! stopped `init` leaves no graph.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::{Error, Result};

use super::durable::{PROBE_NAME, stage_at, sync_dir, temp_name};
use crate::store::format::Store;
use crate::store::model::{COMPONENTS_DIR, DECISIONS_DIR, FORMAT_VERSION, STATE_DIR, STORE_DIR};
use crate::store::model::{Hooks, Ownership, Quality};
use crate::store::model::{Placement, Project};

/// The file of a tracked graph that keeps its `.state/`, which holds the
/// lock, the journal and the index's cache, and the rename probe a stopped
/// write leaves in the graph directory or a node directory, out of the
/// project's git in every clone.
pub(crate) const GITIGNORE: &str = ".gitignore";

/// Make a directory beside the graph for one step of `init`. Its caller
/// alone may remove it or rename it into place.
pub(crate) fn stage_init(project_dir: &Path) -> Result<PathBuf> {
    let staging = project_dir.join(format!("{STORE_DIR}.init.{}", temp_name()));
    fs::create_dir(&staging).map_err(Error::io(&staging))?;
    Ok(staging)
}

impl Store {
    /// Create `.trurlic/` in `project_dir` for a project named `name`, laid
    /// out in `.trurlic.init.<pid>-<n>`, a directory no other call names,
    /// and renamed into place whole, so no failure or stop leaves a
    /// `.trurlic/`. Fails with [`Error::StoreExists`] when anything is at
    /// `.trurlic`, before the layout or at the rename. A failure removes
    /// this call's directory; a stop leaves it, and nothing reads it.
    pub(crate) fn create(project_dir: &Path, name: &str, placement: Placement) -> Result<Self> {
        let root = project_dir.join(STORE_DIR);
        fs::create_dir_all(project_dir).map_err(Error::io(project_dir))?;
        if is_taken(&root)? {
            return Err(Error::StoreExists(root));
        }
        let staging = Self::at(stage_init(project_dir)?);
        let placed = staging
            .lay_out(name, placement)
            .and_then(|()| staging.place_at(&root));
        if let Err(e) = placed {
            let _ = fs::remove_dir_all(staging.root());
            return Err(e);
        }
        sync_dir(project_dir).map_err(Error::io(project_dir))?;
        Ok(Self::at(root))
    }

    /// Fill this call's new staging directory: first the repository of a
    /// shared graph, so a missing `git` fails before any graph file is
    /// written. No other call names the directory, so its lock referees
    /// nothing: it proves the writes it allows and ends with this layout.
    fn lay_out(&self, name: &str, placement: Placement) -> Result<()> {
        let lock = self.lock()?;
        for dir in [COMPONENTS_DIR, DECISIONS_DIR] {
            let dir = self.root.join(dir);
            fs::create_dir_all(&dir).map_err(Error::io(&dir))?;
        }
        let tmp_dir = self.tmp_dir();
        fs::create_dir_all(&tmp_dir).map_err(Error::io(&tmp_dir))?;

        match placement {
            Placement::Tracked => {
                let path = self.root.join(GITIGNORE);
                let ignored = format!("/{STATE_DIR}/\n{PROBE_NAME}\n");
                stage_at(&path, ignored.as_bytes()).map_err(Error::io(&path))?;
            }
            Placement::Shared => self.create_repository(&lock)?,
        }
        let project = Project {
            format_version: FORMAT_VERSION,
            name: name.into(),
            placement,
            quality: Quality::default(),
            ownership: Ownership::default(),
            hooks: Hooks::default(),
        };
        self.write_atomic(&lock, &self.project_path(), &project)?;
        if placement == Placement::Shared {
            self.commit_init(&lock)?;
        }
        Ok(())
    }

    /// Flush the entries of the laid-out store and rename it to `root`,
    /// refused as [`Error::StoreExists`] when anything came to be there
    /// since the check before the layout. An empty directory there is
    /// the exception: the rename replaces it.
    fn place_at(&self, root: &Path) -> Result<()> {
        sync_dir(&self.root).map_err(Error::io(&self.root))?;
        let Err(source) = fs::rename(&self.root, root) else {
            return Ok(());
        };
        match is_taken(root)? {
            true => Err(Error::StoreExists(root.to_path_buf())),
            false => Err(Error::Io {
                path: root.to_path_buf(),
                source,
            }),
        }
    }
}

/// Whether anything is at `path`, a symlink included and never followed.
fn is_taken(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(source) => Err(Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// The names of the entries of `dir`, sorted.
    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn create_lays_out_an_empty_store_that_loads_without_issues() {
        let tmp = TempDir::new().unwrap();
        let store = Store::create(tmp.path(), "demo", Placement::Shared).unwrap();

        for dir in [COMPONENTS_DIR, DECISIONS_DIR] {
            assert!(store.root().join(dir).is_dir(), "{dir}");
        }
        assert!(store.root().join(STATE_DIR).join("tmp").is_dir());
        assert!(!store.root().join("graph.toml").exists());
        let state = store.load_state().unwrap();
        assert_eq!(state.project.name, "demo");
        assert_eq!(state.project.placement, Placement::Shared);
        assert_eq!(state.project.format_version, FORMAT_VERSION);
        assert_eq!(state.validate(), []);
        assert_eq!(state.non_canonical, []);
    }

    /// A second `create` after the first refuses as existing and leaves
    /// no staging directory of its own.
    #[test]
    fn a_second_create_refuses_an_existing_store_and_leaves_nothing() {
        let tmp = TempDir::new().unwrap();
        Store::create(tmp.path(), "demo", Placement::Tracked).unwrap();

        let err = Store::create(tmp.path(), "demo", Placement::Tracked).unwrap_err();

        assert!(matches!(err, Error::StoreExists(_)), "{err:?}");
        assert_eq!(entries(tmp.path()), [STORE_DIR]);
    }

    /// An empty `.trurlic` directory, which a rename onto it would replace
    /// on Unix, is refused as existing before the layout.
    #[test]
    fn an_empty_trurlic_directory_is_refused_as_existing() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(STORE_DIR)).unwrap();

        let err = Store::create(tmp.path(), "demo", Placement::Tracked).unwrap_err();

        assert!(matches!(err, Error::StoreExists(_)), "{err:?}");
        assert_eq!(entries(tmp.path()), [STORE_DIR]);
    }
}
