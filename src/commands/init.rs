//! `trurlic init`: a new graph, placed as the owner states and as git
//! allows, and refused where discovery finds a graph already, so one graph
//! serves a tree. A tracked graph needs a work tree whose git does not
//! ignore it, and keeps its `.state/` out of git with a `.gitignore` of its
//! own; a shared one is a git repository of its own, which holds its
//! history, and in a work tree sits at the top of the main worktree, where
//! linked worktrees find it, kept out of the project's git through the
//! common dir's `info/exclude`, which every worktree reads.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::console::out;
use crate::discovery::{discover, same_dir, worktree_graph};
use crate::git::{self, DotGit, Head};
use crate::store::{
    GITIGNORE, PROJECT_FILE, Placement, ReadFailure, STORE_DIR, Store, read_regular, stage_init,
    visible,
};
use crate::{Error, Result};

/// The `info/exclude` entry of a shared graph, anchored at the top of the
/// work tree.
const SHARED_ENTRY: &str = "/.trurlic/";

/// The largest `info/exclude` `init` reads to append its entry: it holds a
/// pattern a line, and tens of thousands of them fit.
const MAX_IGNORE_FILE_BYTES: usize = 1 << 20;

/// Create `.trurlic/` in `cwd`, versioned as `placement` says.
pub(crate) fn init(cwd: &Path, placement: Placement) -> Result<()> {
    let dir = cwd.canonicalize().map_err(Error::io(cwd))?;
    check_no_graph_serves(&dir)?;
    let top = git::toplevel(&dir)?;
    let exclude = match placement {
        Placement::Tracked => {
            tracked_allowed(&dir, top.as_deref())?;
            None
        }
        Placement::Shared if top.is_some() => Some(shared_exclude(&dir)?),
        Placement::Shared => None,
    };
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("my-project");
    Store::create(&dir, name, placement)?;
    match (placement, exclude) {
        (Placement::Tracked, _) => out!(
            "Initialized .trurlic/ (tracked). Run `git add .trurlic` before `trurlic check` \
             and commit the graph with the project."
        ),
        (Placement::Shared, None) => {
            out!("Initialized .trurlic/ (shared), its history in .trurlic/.git")
        }
        (Placement::Shared, Some(path)) => out!(
            "Initialized .trurlic/ (shared), its history in .trurlic/.git: kept out of the \
             project's git by {}",
            visible(&path.to_string_lossy())
        ),
    }
}

/// Git skips a symlink at `.gitignore` but waits on a FIFO there.
/// The file can still change before git opens it.
fn ignore_file(dir: &Path) -> Result<Option<&'static str>> {
    let path = dir.join(GITIGNORE);
    match fs::symlink_metadata(&path) {
        Ok(found) if found.is_file() => Ok(Some(GITIGNORE)),
        Ok(found) if found.is_symlink() => Ok(None),
        Ok(_) => Err(Error::NotAFile { path }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Io { path, source }),
    }
}

/// Refuse a graph in `dir` where discovery finds one already, which it
/// names: a graph above, or the main worktree's shared graph that serves
/// this linked worktree. Every call from `dir` would read the nearer graph
/// and none of that one's decisions. Refuse even a local directory before
/// a shared init can hide it from git.
fn check_no_graph_serves(dir: &Path) -> Result<()> {
    match discover(dir) {
        Ok(graph) if graph.root() == dir.join(STORE_DIR) => {
            Err(Error::StoreExists(graph.root().to_path_buf()))
        }
        Ok(graph) => Err(Error::GraphServes {
            graph: graph.root().to_path_buf(),
        }),
        Err(Error::StoreNotFound(_)) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Refuse a tracked graph in `dir` that no git can version: no work tree
/// holds `dir`, or an ignore rule matches the graph.
fn tracked_allowed(dir: &Path, top: Option<&Path>) -> Result<()> {
    let Some(top) = top else {
        return Err(Error::NoWorkTree {
            dir: dir.to_path_buf(),
        });
    };
    for ancestor in dir.ancestors().take_while(|path| path.starts_with(top)) {
        ignore_file(ancestor)?;
    }
    for file in [PROJECT_FILE, GITIGNORE] {
        let path = Path::new(STORE_DIR).join(file);
        if let Some(rule) = git::ignoring_rule(dir, &path)? {
            return Err(Error::GraphIgnored {
                path: dir.join(path),
                rule,
            });
        }
    }
    Ok(())
}

/// Exclude the graph before creating it, so even a stop after the rename
/// leaves a graph that git ignores.
fn shared_exclude(dir: &Path) -> Result<PathBuf> {
    let mut worktrees = git::worktrees(dir)?.into_iter();
    let Some(main) = worktrees.next().filter(|main| main.head != Head::Bare) else {
        return Err(Error::SharedInBare {
            dir: dir.to_path_buf(),
        });
    };
    if !same_dir(&main.path, dir) {
        return Err(Error::SharedOffMain {
            dir: dir.to_path_buf(),
            main: main.path,
        });
    }
    check_untracked(dir)?;
    for linked in worktrees.filter(super::placement::is_active) {
        if let Some(graph) = worktree_graph(&linked.path)? {
            return Err(Error::LinkedGraph { graph });
        }
        // A locked worktree can be offline. Never ask a parent repository
        // for its index when the worktree has no checkout here.
        if git::dot_git_in(&linked.path)? != DotGit::Absent {
            check_untracked(&linked.path)?;
        }
    }
    let ignore = ignore_file(dir)?;
    let exclude = git::common_dir(dir)?.join("info").join("exclude");
    exclude_graph(&exclude)?;
    if !probe_exclusion(dir, ignore)? {
        return Err(Error::SharedNotIgnored { exclude });
    }
    Ok(exclude)
}

/// The common exclude file applies even in a checkout where the indexed
/// graph has disappeared from disk.
fn check_untracked(dir: &Path) -> Result<()> {
    if let Some(path) = git::tracked(dir, Path::new(STORE_DIR))?.into_iter().next() {
        return Err(Error::SharedTracked {
            path,
            worktree: dir.to_path_buf(),
        });
    }
    Ok(())
}

/// Probe with a real directory before placing the graph. For a missing
/// `.trurlic/`, `git check-ignore` can match a rule on its contents even
/// when a negation exposes the directory itself.
fn probe_exclusion(dir: &Path, ignore: Option<&str>) -> Result<bool> {
    let probe = stage_init(dir)?;
    let graph = probe.join(STORE_DIR);
    let ignored = fs::create_dir(&graph)
        .map_err(Error::io(&graph))
        .and_then(|()| git::ignores_directory(&probe, STORE_DIR, ignore));
    fs::remove_dir_all(&probe).map_err(Error::io(&probe))?;
    ignored
}

/// Append [`SHARED_ENTRY`] as a line of the `info/exclude` at `path`,
/// creating the file and its directory when absent, unless a line already
/// holds it. The file is read once ([`read_regular`]), so a FIFO at its
/// name is refused, never waited on; a symlink there is followed, as git
/// follows it to read the file.
fn exclude_graph(path: &Path) -> Result<()> {
    let bytes = match read_regular(path, MAX_IGNORE_FILE_BYTES) {
        Ok(bytes) => bytes,
        Err(ReadFailure::Io(source)) if source.kind() == io::ErrorKind::NotFound => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(Error::io(parent))?;
            }
            return fs::write(path, format!("{SHARED_ENTRY}\n")).map_err(Error::io(path));
        }
        Err(failure) => return Err(failure.at(path)),
    };
    let content = String::from_utf8(bytes).map_err(|error| Error::Io {
        path: path.to_path_buf(),
        source: io::Error::new(io::ErrorKind::InvalidData, error),
    })?;
    if content.lines().any(|line| line.trim() == SHARED_ENTRY) {
        return Ok(());
    }
    let separator = if content.is_empty() || content.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    fs::OpenOptions::new()
        .append(true)
        .open(path)
        .and_then(|mut file| writeln!(file, "{separator}{SHARED_ENTRY}"))
        .map_err(Error::io(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn exclude(dir: &Path) -> PathBuf {
        dir.join("info/exclude")
    }

    #[test]
    fn exclude_graph_creates_the_file_when_absent() {
        let tmp = TempDir::new().unwrap();
        let path = exclude(tmp.path());

        exclude_graph(&path).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "/.trurlic/\n");
    }

    #[test]
    fn exclude_graph_appends_after_a_line_break_it_adds_when_missing() {
        let tmp = TempDir::new().unwrap();
        let path = exclude(tmp.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "/target/").unwrap();

        exclude_graph(&path).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "/target/\n/.trurlic/\n");
    }

    #[cfg(unix)]
    #[test]
    fn exclude_graph_refuses_a_fifo_at_once() {
        use crate::store::testing::{fifo, within_bound};

        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("exclude");
        fifo(&path);

        let appending = path.clone();
        let refused = within_bound(move || exclude_graph(&appending));

        assert!(
            matches!(&refused, Err(Error::NotAFile { path: named }) if *named == path),
            "{refused:?}"
        );
    }

    #[test]
    fn exclude_graph_does_not_duplicate_its_entry() {
        let tmp = TempDir::new().unwrap();
        let path = exclude(tmp.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "/target/\n/.trurlic/\n").unwrap();

        exclude_graph(&path).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "/target/\n/.trurlic/\n");
    }
}
