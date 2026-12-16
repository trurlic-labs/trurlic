//! What git says about where a graph sits, gathered for the store to
//! judge: the files its index tracks and its ignore rules match, and the
//! repository's main worktree with the graphs its worktrees carry. Git runs
//! in the directory that holds the graph, never inside it, where a graph
//! kept in a repository of its own would answer for that one.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::discovery::worktree_graph;
use crate::git::{self, Head, Worktree};
use crate::store::{LinkedGraph, MainWorktree, Placement, PlacementFacts, Store, WorkTreeFacts};

/// The facts `ProjectState::placement_issues` judges for the graph of
/// `store`.
pub(super) fn facts(store: &Store) -> Result<PlacementFacts> {
    let (parent, name) = store.parent_and_name()?;
    if git::toplevel(parent)?.is_none() {
        return Ok(PlacementFacts::NoWorkTree);
    }
    let tracked = under(name, &git::tracked(parent, name)?);
    let ignored = under(name, &git::ignored(parent, name)?);
    let main = main_worktree(store.root(), git::worktrees(parent)?)?;
    Ok(PlacementFacts::WorkTree(WorkTreeFacts {
        tracked,
        ignored,
        main,
    }))
}

/// The paths under the graph directory of `store`, relative to it, that
/// the index of the repository holding that directory tracks; `None` when
/// no work tree holds it.
pub(super) fn tracked(store: &Store) -> Result<Option<BTreeSet<PathBuf>>> {
    let (parent, name) = store.parent_and_name()?;
    if git::toplevel(parent)?.is_none() {
        return Ok(None);
    }
    Ok(Some(under(name, &git::tracked(parent, name)?)))
}

/// `listing`, paths git printed relative to the graph's parent, as paths
/// relative to the graph directory `name`.
fn under(name: &Path, listing: &[PathBuf]) -> BTreeSet<PathBuf> {
    listing
        .iter()
        .filter_map(|path| path.strip_prefix(name).ok())
        .map(Path::to_path_buf)
        .collect()
}

/// The main worktree as it bears on the graph at `graph`: whether its
/// `.trurlic` leads to this graph, and if so the other graphs the linked
/// worktrees carry, else whether it holds a shared graph of its own.
fn main_worktree(graph: &Path, worktrees: Vec<Worktree>) -> Result<MainWorktree> {
    let mut worktrees = worktrees.into_iter();
    let Some(main) = worktrees.next() else {
        return Ok(MainWorktree::Bare);
    };
    if main.head == Head::Bare {
        return Ok(MainWorktree::Bare);
    }
    let main_graph = worktree_graph(&main.path)?;
    if main_graph.as_deref() == Some(graph) {
        return Ok(MainWorktree::Here {
            linked: linked_graphs(graph, worktrees)?,
        });
    }
    let shared = match main_graph {
        // clone: `Store::at` keeps the path it is given and gives none
        // back; the fact keeps the path too.
        Some(other) if Store::at(other.clone()).stated_placement()? == Some(Placement::Shared) => {
            Some(other)
        }
        Some(_) | None => None,
    };
    Ok(MainWorktree::Elsewhere {
        top: main.path,
        shared,
    })
}

/// Worktrees git lists with a checkout it has not marked for pruning.
pub(super) fn is_active(worktree: &Worktree) -> bool {
    !worktree.prunable && worktree.head != Head::Bare
}

/// The graphs that hide `graph` in a linked worktree.
fn linked_graphs(
    graph: &Path,
    worktrees: impl Iterator<Item = Worktree>,
) -> Result<Vec<LinkedGraph>> {
    let mut others = Vec::new();
    for worktree in worktrees.filter(is_active) {
        if let Some(other) = worktree_graph(&worktree.path)?
            && other != graph
        {
            others.push(LinkedGraph {
                graph: other,
                worktree: worktree.path,
                branch: match worktree.head {
                    Head::Branch(branch) => Some(branch),
                    Head::Detached | Head::Bare => None,
                },
            });
        }
    }
    Ok(others)
}
