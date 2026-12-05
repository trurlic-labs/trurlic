//! The repositories the tests of this module build.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::process::command;

/// `git -C <dir>`, isolated from the user's and the system's configuration
/// and, as every git trurlic runs, from a repository the test process's
/// environment names, as a hook that runs the tests sets it: what every
/// test of the crate builds its repositories with.
pub(crate) fn isolated(dir: &Path) -> Command {
    let mut command = command(dir);
    command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    command
}

/// `git <args>` in `dir`, [`isolated`]; it must succeed.
pub(super) fn git(dir: &Path, args: &[&str]) {
    let status = isolated(dir).args(args).status().unwrap();
    assert!(status.success(), "git {args:?}");
}

/// Every file of the work tree holding `dir` staged and committed,
/// [`isolated`].
pub(super) fn commit_all(dir: &Path) {
    git(dir, &["add", "--all"]);
    let identity = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"];
    git(
        dir,
        &[&identity[..], &["commit", "--quiet", "-m", "c"]].concat(),
    );
}

/// A repository at `dir/main` with one commit and a linked worktree at
/// `dir/linked` on branch `side`, both returned canonical.
pub(super) fn main_and_linked(dir: &Path) -> (PathBuf, PathBuf) {
    let main = dir.join("main");
    fs::create_dir(&main).unwrap();
    git(&main, &["init", "--quiet", "--initial-branch=trunk"]);
    git(
        &main,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t.invalid",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "first",
        ],
    );
    git(
        &main,
        &["worktree", "add", "--quiet", "-b", "side", "../linked"],
    );
    (
        main.canonicalize().unwrap(),
        dir.join("linked").canonicalize().unwrap(),
    )
}
