//! How `git` is run: the child process, its cleared environment, and the
//! bounds on what it prints. Every query of `git`, those of [`graph`] and
//! [`renames`] included, runs through it, read whole ([`run`], [`finish`])
//! or as it prints ([`streamed`]), ended where its reader stops.
//!
//! [`graph`]: super::graph
//! [`renames`]: super::renames

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, ErrorKind, Read, Take, Write};
use std::path::Path;
use std::process::{
    Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Output, Stdio,
};

use crate::{Error, Result};

/// The most bytes of a git command's stdout that are read: past them the
/// command is killed and its call fails with [`Error::GitOutputTooLarge`].
/// The largest outputs read are the code root's history walk, of at most
/// `MAX_WALKED_COMMITS` (`renames.rs`) commits at about 140 bytes for
/// each file a commit changes, and one batch of blobs, which
/// [`super::renames::blobs`] sizes within this bound; a git that prints
/// without end is cut off here rather than filling memory.
pub(super) const MAX_OUTPUT_BYTES: u64 = 256 * 1024 * 1024;

/// The bytes of a git command's stderr kept for its error message; the
/// rest is read and dropped, so a command that warns at length neither
/// fills memory nor blocks on a full pipe.
const MAX_STDERR_BYTES: u64 = 64 * 1024;

/// The variables cleared for every invocation, each one a way for an
/// enclosing process to redirect git. The repository, its parts and its
/// refs: `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_COMMON_DIR`,
/// `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`,
/// `GIT_QUARANTINE_PATH` and `GIT_NAMESPACE`. The configuration a parent
/// `git -c` or the environment passes down, which can set `core.worktree`
/// among anything else: `GIT_CONFIG_PARAMETERS` and `GIT_CONFIG_COUNT`
/// (without which `GIT_CONFIG_KEY_<n>` is not read). How a pathspec is
/// matched: `GIT_LITERAL_PATHSPECS`, `GIT_GLOB_PATHSPECS`,
/// `GIT_NOGLOB_PATHSPECS` and `GIT_ICASE_PATHSPECS`.
///
/// Kept: the user's and the system's configuration files and the variables
/// that choose them, and `GIT_CEILING_DIRECTORIES`, a user's bound on
/// discovery that git never sets for a child. `GIT_PREFIX` is kept too: git
/// sets it for an alias's command and reads it nowhere.
const CLEARED: [&str; 14] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_QUARANTINE_PATH",
    "GIT_NAMESPACE",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

/// The stdout of `command` with `args` appended and `input` on its stdin,
/// which must exit with status 0; `dir` is the directory a failure names.
/// Every git call that needs status 0 runs here.
pub(super) fn run(
    command: Command,
    dir: &Path,
    args: &[&OsStr],
    input: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let output = finish(command, args, input)?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(failed(dir, args, output.status, &output.stderr))
    }
}

/// `git -C <dir>` with [`CLEARED`] removed, for its caller to add to.
pub(super) fn command(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir);
    for variable in CLEARED {
        command.env_remove(variable);
    }
    command
}

/// `command` with `args` appended, run to its end, whatever its status,
/// with `input` on its stdin, or with stdin null when there is none, so no
/// child reads the caller's own stdin. Its stdout is read to at most
/// [`MAX_OUTPUT_BYTES`]: past them the child is killed and the call fails.
/// No deadline bounds the wait: a git that never returns is the user's
/// environment, as a file system that never returns is, and a deadline
/// would make what a call returns depend on the machine's load.
pub(super) fn finish(command: Command, args: &[&OsStr], input: Option<&[u8]>) -> Result<Output> {
    let finished = spawned(command, args, input, Stdout::rest)?;
    Ok(Output {
        status: finished.status,
        stdout: finished.value,
        stderr: finished.stderr,
    })
}

/// What `read` makes of the stdout of `command` with `args` appended and
/// `input` on its stdin, run as [`finish`] runs it while `read` reads: a
/// child `read` stops reading before the end of its output is killed, which
/// is no failure; one read to its end must exit with status 0. `dir` is the
/// directory a failure names.
pub(super) fn streamed<T>(
    command: Command,
    dir: &Path,
    args: &[&OsStr],
    input: Option<&[u8]>,
    read: impl FnOnce(&mut Stdout) -> T,
) -> Result<T> {
    let finished = spawned(command, args, input, read)?;
    if finished.stopped || finished.status.success() {
        return Ok(finished.value);
    }
    Err(failed(dir, args, finished.status, &finished.stderr))
}

/// A child once its reader returned: what the reader made of its stdout,
/// its status, whether the reader stopped before the end of the output, and
/// the stderr [`kept`] of it.
struct Finished<T> {
    value: T,
    status: ExitStatus,
    stopped: bool,
    stderr: Vec<u8>,
}

/// `command` run with `args` and `input` as [`finish`] states, its stdout
/// handed to `read`. The input is written, and the stderr read, each from a
/// thread of its own while `read` reads the stdout, so no pipe can fill
/// while another waits. A write git cuts short by exiting is git's failure,
/// which its status reports.
fn spawned<T>(
    command: Command,
    args: &[&OsStr],
    input: Option<&[u8]>,
    read: impl FnOnce(&mut Stdout) -> T,
) -> Result<Finished<T>> {
    let not_started = |source: std::io::Error| match source.kind() {
        ErrorKind::NotFound => Error::GitMissing,
        // Every other failure to start the process or to collect its output.
        _ => Error::GitSpawn {
            args: shown(args),
            source,
        },
    };
    let stdin = input.map_or_else(Stdio::null, |_| Stdio::piped());
    let child = Running::start(command, args, stdin).map_err(not_started)?;
    let (value, stdout, status, stderr) = std::thread::scope(|scope| {
        let mut running = child;
        let (stdin, stdout, stderr) = running.pipes();
        if let Some((bytes, mut stdin)) = input.zip(stdin) {
            scope.spawn(move || {
                let _ = stdin.write_all(bytes);
            });
        }
        let stderr = scope.spawn(move || kept(stderr));
        let mut stdout = Stdout::of(stdout);
        let value = read(&mut stdout);
        let status = running.end(&mut stdout);
        (value, stdout, status, stderr.join().unwrap_or_default())
    });
    if let Some(source) = stdout.failure {
        return Err(not_started(source));
    }
    if stdout.is_past_bound() {
        return Err(Error::GitOutputTooLarge {
            args: shown(args),
            max: MAX_OUTPUT_BYTES,
        });
    }
    Ok(Finished {
        value,
        status: status.map_err(not_started)?,
        stopped: !stdout.ended,
        stderr,
    })
}

/// A child process, killed unless it already exited and reaped when
/// dropped, so no way out of a read, a panic included, leaves a zombie or a
/// child blocked on a pipe no one reads.
struct Running(Child);

impl Running {
    /// `command` with `args` appended started, its stdout and stderr piped
    /// and `stdin` as its stdin.
    fn start(mut command: Command, args: &[&OsStr], stdin: Stdio) -> std::io::Result<Self> {
        command.args(args).stdin(stdin);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        command.spawn().map(Self)
    }

    /// The child's stdin, stdout and stderr, taken from it.
    fn pipes(&mut self) -> (Option<ChildStdin>, Option<ChildStdout>, Option<ChildStderr>) {
        let child = &mut self.0;
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    }

    /// The child's status once its reader is done with `stdout`: waited
    /// for when the reader reached the end of the output within its bound,
    /// else killed first, unless it already exited.
    fn end(&mut self, stdout: &mut Stdout) -> std::io::Result<ExitStatus> {
        // Closed first, so a process the child left behind that still
        // writes there fails rather than blocks, and lets go of the stderr.
        stdout.pipe = None;
        if !stdout.ended || stdout.is_past_bound() {
            let _ = self.0.kill();
        }
        self.0.wait()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Both are no-ops for a child already reaped.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A child's stdout as its reader takes it: read through a bound of
/// [`MAX_OUTPUT_BYTES`] and one byte more, with whether the reader reached
/// its end, which passing the bound counts as, and the failure that ended a
/// read.
pub(super) struct Stdout {
    pipe: Option<BufReader<Take<ChildStdout>>>,
    read: usize,
    ended: bool,
    failure: Option<std::io::Error>,
}

impl Stdout {
    fn of(pipe: Option<ChildStdout>) -> Self {
        Self {
            pipe: pipe.map(|pipe| BufReader::new(pipe.take(MAX_OUTPUT_BYTES + 1))),
            read: 0,
            ended: false,
            failure: None,
        }
    }

    /// The bytes up to the next NUL byte, without it; `None` at the end of
    /// the output, past the bound, or once a read failed, each of which the
    /// run reports.
    pub(super) fn token(&mut self) -> Option<Vec<u8>> {
        let mut token = Vec::new();
        let Some(pipe) = self.pipe.as_mut() else {
            self.ended = true;
            return None;
        };
        match pipe.read_until(0, &mut token) {
            Ok(0) => self.ended = true,
            Ok(read) => self.read += read,
            Err(failure) => self.failure = Some(failure),
        }
        if self.is_past_bound() {
            self.ended = true;
        }
        if self.ended || self.failure.is_some() {
            return None;
        }
        if token.last() == Some(&0) {
            token.pop();
        }
        Some(token)
    }

    /// The bytes left, to the end of the output or the bound.
    fn rest(&mut self) -> Vec<u8> {
        let mut bytes = Vec::new();
        if let Some(pipe) = self.pipe.as_mut() {
            match pipe.read_to_end(&mut bytes) {
                Ok(read) => self.read += read,
                Err(failure) => self.failure = Some(failure),
            }
        }
        self.ended = true;
        bytes
    }

    fn is_past_bound(&self) -> bool {
        u64::try_from(self.read).map_or(true, |read| read > MAX_OUTPUT_BYTES)
    }
}

/// The first [`MAX_STDERR_BYTES`] of `pipe`, the rest read and dropped: a
/// failure to read leaves what was read.
fn kept(pipe: Option<ChildStderr>) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = (&mut pipe).take(MAX_STDERR_BYTES).read_to_end(&mut bytes);
        let _ = std::io::copy(&mut pipe, &mut std::io::sink());
    }
    bytes
}

pub(super) fn failed(dir: &Path, args: &[&OsStr], status: ExitStatus, stderr: &[u8]) -> Error {
    Error::GitFailed {
        dir: dir.to_path_buf(),
        args: shown(args),
        status,
        stderr: String::from_utf8_lossy(stderr).trim_end().to_owned(),
    }
}

/// `args` as one line, for an error.
pub(super) fn shown(args: &[&OsStr]) -> String {
    args.iter()
        .map(|arg| arg.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tempfile::TempDir;

    use super::super::tracked;
    use super::*;

    #[test]
    fn a_directory_in_no_work_tree_is_a_failed_command_with_its_stderr() {
        let tmp = TempDir::new().unwrap();

        let err = tracked(tmp.path(), Path::new("store")).unwrap_err();

        let Error::GitFailed {
            dir, args, stderr, ..
        } = &err
        else {
            panic!("{err:?}");
        };
        assert_eq!(dir, tmp.path());
        assert_eq!(args, "ls-files -z -- store");
        assert!(stderr.contains("not a git repository"), "{stderr}");
        assert!(err.to_string().contains("not a git repository"), "{err}");
    }

    /// `sh -c <script>`, a child that prints as a git might.
    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    /// A reader that stops before the end of an output without end has the
    /// child killed and reaped, which is no failure: the call returns what
    /// the reader made.
    #[test]
    fn a_reader_that_stops_early_ends_the_child_without_a_failure() {
        let endless = shell("while :; do printf 'a\\0'; done");

        let read = streamed(endless, Path::new("."), &[], None, |stdout| {
            (stdout.token(), stdout.token())
        });

        let a = Some(b"a".to_vec());
        assert_eq!(read.unwrap(), (a.clone(), a));
    }

    /// A child read to its end must exit with status 0, its stderr in the
    /// failure.
    #[test]
    fn a_child_read_to_its_end_that_fails_is_a_failure() {
        let failing = shell("printf 'a\\0'; echo broken >&2; exit 3");

        let err = streamed(failing, Path::new("."), &[], None, |stdout| {
            while stdout.token().is_some() {}
        })
        .unwrap_err();

        let Error::GitFailed { stderr, .. } = &err else {
            panic!("{err:?}");
        };
        assert_eq!(stderr, "broken");
    }

    /// A reader that reads on past [`MAX_OUTPUT_BYTES`] gets no more, the
    /// child is killed, and the call fails naming the bound.
    #[test]
    fn a_streamed_output_past_the_bound_is_cut_off_and_fails() {
        let endless = shell("exec yes");

        let err = streamed(endless, Path::new("."), &[], None, |stdout| {
            let mut tokens = 0;
            while stdout.token().is_some() {
                tokens += 1;
            }
            tokens
        })
        .unwrap_err();

        assert!(
            matches!(err, Error::GitOutputTooLarge { max, .. } if max == MAX_OUTPUT_BYTES),
            "{err:?}"
        );
    }
}
