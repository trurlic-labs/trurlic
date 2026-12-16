//! The error every module returns. `trurlic install` returns
//! `InstallError`, which wraps this one, and a tool's CLI twin the tool's
//! `ToolError`; nothing here names either.
//!
//! A failure that comes from a file names the file: [`Error::Io`] and
//! [`Error::Toml`] carry the path, and nothing converts a bare
//! `io::Error` or TOML error into an [`Error`], so a `?` cannot drop it.

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crate::store::{
    FormatVersion, Placement, PlacementDoubt, Refusal, StorePathFault, TimestampError, visible,
};

pub(crate) type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// `path` is the file or directory the failed call was given.
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },

    #[error("{}: invalid TOML: {source}", path.display())]
    Toml {
        path: PathBuf,
        source: toml::de::Error,
    },

    /// `path` is the file the value was being serialized for.
    #[error("{}: cannot serialize as TOML: {source}", path.display())]
    TomlSerialize {
        path: PathBuf,
        source: toml::ser::Error,
    },

    /// An I/O call with no file behind it: a standard stream, the working
    /// directory, the path of the running binary. `what` names the call.
    #[error("cannot {what}: {source}")]
    System {
        what: &'static str,
        source: io::Error,
    },

    /// `path` is the `project.toml` that states `found`.
    #[error(
        "{}: format version {found} is {} the {expected} this trurlic reads; {}",
        path.display(),
        version_relation(*found, *expected),
        version_fix(*found, *expected)
    )]
    VersionMismatch {
        path: PathBuf,
        found: FormatVersion,
        expected: FormatVersion,
    },

    /// The format version is not a string of the form MAJOR.MINOR.PATCH;
    /// `text` is the value as the file has it.
    #[error("{}: format version `{text}` is not MAJOR.MINOR.PATCH", path.display())]
    BadFormatVersion { path: PathBuf, text: String },

    #[error("{}: no `format_version` key", path.display())]
    MissingFormatVersion { path: PathBuf },

    /// No chain of migration steps leads from `found` to `expected`: no
    /// trurlic wrote `found`, or this one cannot migrate it.
    #[error(
        "{}: no migration of this trurlic leads from format {found} to {expected}",
        path.display()
    )]
    NoMigration {
        path: PathBuf,
        found: FormatVersion,
        expected: FormatVersion,
    },

    /// A file trurlic reads at a fixed name (a node file, `project.toml`, the
    /// journal, a staged file, the lock, the graph repository's
    /// `info/attributes`, the ignore file `init` appends to) that is no
    /// regular file, or is a symlink where its read follows none, refused
    /// before its bytes are read.
    #[error(
        "{}: not a regular file (a directory, a FIFO, a device, a socket or a symlink), so it \
         is not read; replace it with a file or remove it",
        path.display()
    )]
    NotAFile { path: PathBuf },

    /// A directory of the graph (`components/`, `decisions/`, `.state/`,
    /// its `tmp/` or the index's cache) that is a symlink or no directory,
    /// refused before anything in it is read or written.
    #[error(
        "{}: not a directory of the graph (a symlink or a file), so nothing in it is read or \
         written; replace it with a directory or remove it",
        path.display()
    )]
    NotADirectory { path: PathBuf },

    /// An entry of a node directory whose name ends in `.toml` but is not
    /// UTF-8: no node can have it as its name.
    #[error(
        "{}: a node file's name is its node's name, and this one is not UTF-8; rename or \
         remove it",
        path.display()
    )]
    NodeFileName { path: PathBuf },

    /// A node file or `project.toml` larger than a node may be, refused
    /// before it is parsed.
    #[error("{}: larger than the {max} bytes a node file may hold", path.display())]
    NodeTooLarge { path: PathBuf, max: usize },

    /// A file trurlic reads at a fixed name, other than a node file, larger
    /// than the cap its read holds it to, refused before its bytes are
    /// read past it.
    #[error("{}: larger than the {max} bytes trurlic reads of it, so it is not read", path.display())]
    FileTooLarge { path: PathBuf, max: usize },

    /// The canonical text of a value for `path` is over the cap a load
    /// reads: nothing is written, since no later load could read it.
    #[error(
        "{}: its canonical form is {bytes} bytes, over the {max} a node file may hold, so it is \
         not written; shorten its text",
        path.display()
    )]
    CanonicalTooLarge {
        path: PathBuf,
        bytes: usize,
        max: usize,
    },

    /// The canonical text of a value for `path` is no TOML of its type.
    #[error("{}: the canonical form does not read back: {source}", path.display())]
    CanonicalUnreadable {
        path: PathBuf,
        source: toml::de::Error,
    },

    /// The canonical text of a value for `path` reads back as another value.
    #[error("{}: the canonical form reads back as another value", path.display())]
    CanonicalDrift { path: PathBuf },

    /// A file of an older format that the migration steps left in place,
    /// which the current format has no place for, or a `project.toml` the
    /// steps left without a placement.
    #[error(
        "{}: the current format has no place for this file, and no migration step removed it",
        path.display()
    )]
    Unmigrated { path: PathBuf },

    /// The step to format 0.5 writes `placement`, and git does not tell it.
    /// `store` is the store directory.
    #[error(
        "{}: cannot tell whether the project's git versions this directory: {doubt}; \
         state it with `trurlic migrate --placement tracked` when it does, or \
         `--placement shared` when the directory stays out of the project's git",
        store.display()
    )]
    PlacementUnknown {
        store: PathBuf,
        doubt: PlacementDoubt,
    },

    /// `trurlic migrate --placement` on a store whose `project.toml`
    /// states its placement, which no migration step writes again.
    #[error(
        "{}: states its placement already, and `--placement {}` decides only the placement \
         of a store before format 0.5; change `placement` in this file instead",
        path.display(),
        given.as_str()
    )]
    PlacementStated { path: PathBuf, given: Placement },

    /// Writing each `A constrains B` as `B depends_on A` would close a
    /// `depends_on` cycle among `members`, sorted.
    #[error(
        "writing each `A constrains B` of graph.toml as `B depends_on A` closes a depends_on \
         cycle among {}; remove one of the `constrains` or `depends_on` edges among them from \
         graph.toml, then migrate again",
        quoted(members)
    )]
    ConstrainsCycle { members: Vec<String> },

    #[error("cannot run `git`: it is not installed or not on PATH")]
    GitMissing,

    /// `args` are the caller's arguments, without `-C <dir>` and the options
    /// every invocation carries.
    #[error("cannot run `git {args}`: {source}")]
    GitSpawn { args: String, source: io::Error },

    /// `stderr` is git's, without its trailing whitespace.
    #[error("`git {args}` in {} failed ({status}): {stderr}", dir.display())]
    GitFailed {
        dir: PathBuf,
        args: String,
        status: ExitStatus,
        stderr: String,
    },

    /// Git exited with status 0 and printed what the runner cannot read.
    #[error("`git {args}` printed {detail}")]
    GitOutput { args: String, detail: &'static str },

    /// Git printed more than `max` bytes on its stdout, so it was killed
    /// unread.
    #[error("`git {args}` printed more than {max} bytes, the most a git command's output is read")]
    GitOutputTooLarge { args: String, max: u64 },

    /// A patch of a change held more than `max` of `what`, the most one
    /// read keeps, so it was read no further.
    #[error(
        "the change holds more than {max} {what}, the most one read of its lines keeps; review it in parts, naming paths: `trurlic review -- <path>...`"
    )]
    GitDiffTooLarge { what: &'static str, max: usize },

    /// `GIT_INDEX_FILE` names an index that is not the work tree's own nor
    /// one beside it, as a hook's is: a read of what is staged would judge
    /// a commit other than the one being made.
    #[error(
        "GIT_INDEX_FILE names {}, an index outside {}, where the index of the commit being made lies; unset it, or commit with the work tree's own index",
        index.display(),
        beside.display()
    )]
    IndexFileElsewhere { index: PathBuf, beside: PathBuf },

    /// A symlink named `.trurlic` that leads to nothing: its target is
    /// gone, or the links loop.
    #[error(
        "{}: the symlink to the graph leads nowhere: {source}; point it at a graph directory or remove it",
        link.display()
    )]
    GraphLinkBroken { link: PathBuf, source: io::Error },

    /// A `.trurlic` that is a file, or a symlink to one.
    #[error(
        "{}: not a directory; a graph is a directory named .trurlic, or a symlink to one",
        path.display()
    )]
    GraphNotDirectory { path: PathBuf },

    /// `init --placement tracked` where no git work tree holds `dir`.
    #[error(
        "placement tracked needs the project's git, and no git work tree holds {}; run \
         `git init` first, or `trurlic init --placement shared` to keep the graph out of git",
        dir.display()
    )]
    NoWorkTree { dir: PathBuf },

    /// `init --placement tracked` where an ignore rule matches the graph.
    #[error(
        "git ignores {} by the rule `{rule}` (file, line and pattern), so it cannot version a \
         tracked graph; remove that line, or run `trurlic init --placement shared`",
        visible(&path.to_string_lossy())
    )]
    GraphIgnored { path: PathBuf, rule: String },

    #[error(
        "git already tracks {} in the worktree at {}. Inspect `git status -- .trurlic` \
         there before choosing a placement",
        visible(&path.to_string_lossy()), visible(&worktree.to_string_lossy())
    )]
    SharedTracked { path: PathBuf, worktree: PathBuf },

    #[error(
        "git still sees .trurlic/. Check .gitignore and {} \
         for a rule that overrides /.trurlic/ before retrying",
        visible(&exclude.to_string_lossy())
    )]
    SharedNotIgnored { exclude: PathBuf },

    #[error(
        "a linked worktree already has a graph at {}. It would hide the shared graph. \
         Use `trurlic init --placement tracked` for separate graphs",
        visible(&graph.to_string_lossy())
    )]
    LinkedGraph { graph: PathBuf },

    /// `init --placement shared` in a work tree, away from the top of its
    /// repository's main worktree, `main`.
    #[error(
        "a shared graph lives at the top of the main worktree, which git lists as {}. \
         If git lists its metadata directory instead, use `trurlic init --placement tracked` \
         in the project root. Otherwise run `trurlic init --placement shared` at that top \
         instead of {}",
        visible(&main.to_string_lossy()),
        visible(&dir.to_string_lossy())
    )]
    SharedOffMain { dir: PathBuf, main: PathBuf },

    /// `init --placement shared` in a worktree of a bare repository.
    #[error(
        "the repository of {} is bare: it has no main worktree to hold a shared graph",
        dir.display()
    )]
    SharedInBare { dir: PathBuf },

    /// `init` where discovery finds `graph` already: a graph above, or the
    /// main worktree's shared graph in a linked worktree.
    #[error(
        "the graph {} serves this directory already; init makes no second graph within \
         its reach",
        graph.display()
    )]
    GraphServes { graph: PathBuf },

    #[error(
        "not a trurlic project (no .trurlic/ in {0} or any parent directory, and no \
         shared graph in the main worktree of its repository). In the project root, run \
         `trurlic init --placement tracked` to commit the graph with the project or \
         `trurlic init --placement shared` to keep its history separate"
    )]
    StoreNotFound(PathBuf),

    #[error(".trurlic/ already exists at {0}")]
    StoreExists(PathBuf),

    #[error("could not acquire lock within {timeout_secs}s: {detail}")]
    LockTimeout { timeout_secs: u64, detail: String },

    /// A graph file a write names changed on disk after the write read the
    /// graph, by a hand that takes no lock: the write would overwrite or
    /// delete that edit, so nothing is written.
    #[error(
        "{}: changed on disk after this write read the graph, so the write is refused and \
         nothing is written; run it again to build it on the file as it is now",
        path.display()
    )]
    ChangedSinceLoad { path: PathBuf },

    /// A failure after the commit point: the journal holds the write, and
    /// the next opener finishes it, its history commit included.
    #[error(
        "the write is recorded in {} but not finished ({source}); the next read or write \
         finishes it",
        journal.display()
    )]
    WritePending {
        journal: PathBuf,
        source: Box<Error>,
    },

    /// A shared graph's write found a lock git holds while it writes the
    /// index or a ref of the graph's repository, and wrote nothing.
    #[error(
        "{}: git holds the index or a ref of the graph's repository, or a git process that \
         stopped left this lock; the write is refused: remove the lock once no git process \
         runs there",
        lock.display()
    )]
    GraphLocked { lock: PathBuf },

    /// A write names more files than one journal holds, and wrote nothing.
    #[error(
        "the write names more files than one commit holds: its journal is {bytes} bytes, over \
         the {max} a journal may hold, so nothing is written"
    )]
    JournalTooLarge { bytes: usize, max: usize },

    #[error(
        "cannot finish the write recorded in {}: {detail}. Deleting that journal drops the \
         write and leaves every file as it is now; then run `trurlic check`",
        journal.display()
    )]
    BadJournal { journal: PathBuf, detail: String },

    /// The system clock reads an instant a `Timestamp` cannot hold.
    #[error("system clock: {source}")]
    Clock { source: TimestampError },

    /// A batch of `apply` the store refused whole, with nothing written.
    #[error("{0}")]
    Refused(Box<Refusal>),

    /// A `[quality]` pattern of the `project.toml` at `path` the lazy DFA
    /// does not run: a syntax error, classes that fold too many code points,
    /// an automaton past its limits, a Unicode word boundary. `message`
    /// says which, and the rewrite.
    #[error(
        "{}: `[quality] patterns[{index}].pattern` does not compile: {message}",
        path.display()
    )]
    QualityPattern {
        path: PathBuf,
        index: usize,
        message: String,
    },

    /// A path the store derived that breaks its own layout: a guard against
    /// a programming error, never a fault of the graph or of a request.
    #[error("{}: {fault}", path.display())]
    StorePath {
        path: PathBuf,
        fault: StorePathFault,
    },

    #[error("{0} consistency error(s) found")]
    CheckFailed(usize),

    /// The commit gate blocks and found `0` lines that refuse the commit.
    #[error(
        "the commit is refused, as `[hooks] commit = \"block\"` in project.toml asks: {0} of the \
         lines above refuse it; `trurlic review --staged` shows the decisions it touches and \
         `trurlic check` the repairs, and `git commit --no-verify` commits it unchecked"
    )]
    CommitRefused(usize),

    /// The commit gate was run on an index that holds these paths in the
    /// stages of a merge, which no commit holds.
    #[error(
        "the index holds {} unmerged, which no commit holds; resolve each and stage it",
        .0.join(", ")
    )]
    IndexUnmerged(Vec<String>),

    /// The commit gate blocks and could not judge the staged commit.
    #[error(
        "the commit is refused, as `[hooks] commit = \"block\"` in project.toml asks, since the \
         commit could not be checked: {0}; `git commit --no-verify` commits it unchecked"
    )]
    CommitUnchecked(Box<Error>),

    /// A graph file a load was handed as bytes, `file` from the graph's
    /// root, that does not read as its kind: the bytes of a side of a
    /// change, which name no file on disk.
    #[error("`{file}` does not read as its kind: {message}")]
    OverlayUnread { file: String, message: String },

    /// A graph file of a change's side after that does not read as its
    /// kind, the side and the file named: the commit gate judges no commit
    /// whose graph it cannot read.
    #[error("{0}")]
    GraphSideUnread(String),

    /// A revision of the project's repository that names no commit.
    #[error("`{revision}` names no commit of the project's repository")]
    UnknownRevision { revision: String },

    /// A revision of the shared graph's own repository that names no
    /// commit.
    #[error("`{revision}` names no commit of the graph's own history")]
    UnknownGraphRevision { revision: String },

    /// A review where no git work tree holds the code root `dir`.
    #[error(
        "a review reads the change from git, and no git work tree holds {}; \
         run it in the project's work tree",
        dir.display()
    )]
    ReviewOutsideGit { dir: PathBuf },

    /// Another server holds the port `trurlic ui` was to bind.
    #[error("port {port} of 127.0.0.1 is in use; give another with `trurlic ui --port <n>`")]
    PortInUse { port: u16 },
}

impl Error {
    /// The `map_err` adapter for an I/O call on `path`.
    pub(crate) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self + '_ {
        |source| Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }

    /// The `map_err` adapter for an I/O call that `what` names, such as
    /// "write to stdout".
    pub(crate) fn system(what: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::System { what, source }
    }

    /// The `map_err` adapter for parsing the TOML read from `path`.
    pub(crate) fn toml(path: &Path) -> impl FnOnce(toml::de::Error) -> Self + '_ {
        |source| Self::Toml {
            path: path.to_path_buf(),
            source,
        }
    }
}

/// `names`, each in backticks, comma-separated.
fn quoted(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    quoted.join(", ")
}

fn version_relation(found: FormatVersion, expected: FormatVersion) -> &'static str {
    if found > expected {
        "newer than"
    } else {
        "older than"
    }
}

fn version_fix(found: FormatVersion, expected: FormatVersion) -> &'static str {
    if found > expected {
        "upgrade trurlic"
    } else {
        "run `trurlic migrate` to upgrade the store"
    }
}
