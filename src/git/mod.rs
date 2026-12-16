//! The `git` command line, run as a child process: the one way trurlic asks
//! git anything.
//!
//! Every invocation names its directory with `-C` and clears the variables
//! through which the caller's environment can point git at another
//! repository or change what the arguments mean: trurlic runs inside a
//! project's git hooks, where git exports `GIT_DIR` and `GIT_INDEX_FILE`
//! for the repository that runs the hook. Paths come from `-z` output, or
//! from `rev-parse`, which prints one path and a line break, so no name is
//! quoted or cut at a newline. Every child's stdout is read to a stated
//! bound, and none reads the caller's stdin (`process.rs`).
//!
//! The questions about the project's repository: the layout, that is the
//! top of a directory's work tree and of the one a git directory serves,
//! the common dir and the worktree list (`layout.rs`); which files the
//! index tracks and which an ignore rule matches (`files.rs`); the merge
//! base, `HEAD` and what changed since a commit (`revisions.rs`); what
//! a range of commits, the index or the work tree changed, with the lines
//! of each file (`diff.rs`, `raw.rs`, `beside.rs`, `patch.rs`); how the index, read in a hook
//! from the index of the commit being made, or a commit's tree differs
//! from the disk (`held.rs`); which files taken out of the index git
//! would stage again as `HEAD` holds them (`restored.rs`); and its history
//! ([`renames`]). "No work tree" is an
//! answer, `None`, never a parsed message; a missing binary is
//! [`Error::GitMissing`](crate::Error). None of them runs inside a graph
//! directory: the graph's own repository is [`graph`]'s alone.

mod beside;
mod diff;
mod encoding;
mod files;
mod held;
mod layout;
mod patch;
mod process;
mod raw;
mod restored;
mod revisions;
#[cfg(test)]
pub(crate) mod testing;

pub(crate) mod graph;
pub(crate) mod renames;

pub(crate) use diff::{Base, Compared, DiffFacts, Mode, PathChange, Side, diff, uncommitted};
pub(crate) use files::{ignored, ignored_places, ignores_directory, ignoring_rule, tracked};
pub(crate) use held::{Held, committed, staged_change};
pub(crate) use layout::{
    DotGit, Head, Worktree, common_dir, dot_git, dot_git_in, git_dir, hooks_dir, toplevel,
    work_tree_of, worktrees,
};
pub(crate) use patch::Lines;
pub(crate) use restored::restored;
pub(crate) use revisions::{changed_since, head, head_and_index, merge_base};
