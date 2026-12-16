//! The placement the step to format 0.5 writes, told by the owner or read
//! from the files the project's git tracks.

use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;

use crate::{Error, Result};

use super::report::PlacementBasis;
use crate::store::format::Store;
use crate::store::graph::{indexed, listed, partition};
use crate::store::model::Placement;

/// How the step to format 0.5 is told the placement it writes.
#[derive(Debug)]
pub(crate) enum PlacementSource {
    /// The owner stated it, `trurlic migrate --placement`, or the store
    /// states it already, and no step writes it.
    Stated(Placement),
    /// The paths under the store directory, relative to it, that the
    /// project's git tracks, or why git could not list them.
    Git(Result<BTreeSet<PathBuf>>),
    /// No git work tree holds the store directory.
    NoWorkTree,
}

/// Why git does not tell the placement of a store.
#[derive(Debug)]
pub enum PlacementDoubt {
    /// Git tracks some of the store's files and not the others; each list
    /// is sorted.
    Mixed {
        tracked: Vec<String>,
        untracked: Vec<String>,
    },
    /// The index holds paths at or under the graph directory but none of
    /// the graph files on disk.
    OtherPaths(BTreeSet<PathBuf>),
    /// No git work tree holds the store directory.
    NoWorkTree,
    /// Git could not list what it tracks.
    Git(Box<Error>),
}

impl fmt::Display for PlacementDoubt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mixed { tracked, untracked } => {
                let total = tracked.len() + untracked.len();
                let (side, files) = if tracked.len() <= untracked.len() {
                    ("tracked", tracked)
                } else {
                    ("not tracked", untracked)
                };
                write!(
                    f,
                    "git tracks {} of its {total} files; {side}: {}",
                    tracked.len(),
                    listed(files)
                )
            }
            Self::OtherPaths(paths) => {
                write!(f, "git tracks {} but no graph file", indexed(paths))
            }
            Self::NoWorkTree => f.write_str("no git work tree holds it"),
            Self::Git(error) => write!(f, "{error}"),
        }
    }
}

impl Store {
    /// The placement the migration is told without git: the one the store
    /// states (`Store::stated_placement`), which no store before format 0.5
    /// does, else `given`, the owner's `--placement`. `None` when git must
    /// tell it. A `given` beside a stated one is refused, naming
    /// `project.toml`.
    pub(crate) fn told_placement(
        &self,
        given: Option<Placement>,
    ) -> Result<Option<PlacementSource>> {
        match (self.stated_placement()?, given) {
            (Some(_), Some(given)) => Err(Error::PlacementStated {
                path: self.project_path(),
                given,
            }),
            (Some(placement), None) | (None, Some(placement)) => {
                Ok(Some(PlacementSource::Stated(placement)))
            }
            (None, None) => Ok(None),
        }
    }

    /// The placement `source` gives a store of `files`, paths under
    /// `.trurlic/`. Only an empty index at and under that path implies
    /// shared placement.
    pub(super) fn placement(
        &self,
        source: PlacementSource,
        files: impl Iterator<Item = String>,
    ) -> Result<(Placement, PlacementBasis)> {
        let index = match source {
            PlacementSource::Stated(placement) => return Ok((placement, PlacementBasis::Stated)),
            PlacementSource::NoWorkTree => return Err(self.doubt(PlacementDoubt::NoWorkTree)),
            PlacementSource::Git(tracked) => {
                tracked.map_err(|e| self.doubt(PlacementDoubt::Git(Box::new(e))))?
            }
        };
        let (tracked, untracked) = partition(files, &index);
        match (tracked.len(), untracked.len()) {
            (files, 0) => Ok((Placement::Tracked, PlacementBasis::AllTracked { files })),
            (0, _) if !index.is_empty() => Err(self.doubt(PlacementDoubt::OtherPaths(index))),
            (0, files) => Ok((Placement::Shared, PlacementBasis::NoneTracked { files })),
            _ => Err(self.doubt(PlacementDoubt::Mixed { tracked, untracked })),
        }
    }

    fn doubt(&self, doubt: PlacementDoubt) -> Error {
        Error::PlacementUnknown {
            // clone: the error owns the path it names.
            store: self.root.clone(),
            doubt,
        }
    }
}
