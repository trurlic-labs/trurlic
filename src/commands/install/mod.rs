//! `trurlic install`: the protocol and the MCP server delivered to an
//! agent, one scope a call. At user scope, for Claude Code, the MCP entry
//! through the `claude` CLI and the skills `trurlic-protocol` and
//! `trurlic-design` as files of the profile. With `--skills`, just the
//! skills in a directory of the owner's choice. At project scope, the
//! protocol's block in the project's instruction file. With `--git-hook`,
//! the hooks that run the commit gate. Each file has a marker,
//! so `--remove` deletes exactly that and no manifest is kept; a file or
//! an entry of the owner's where `install` would write is refused, never
//! replaced. A second run writes nothing that is current.

mod block;
mod claude;
mod hook;
mod protocol;
mod user;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::console::out;
use crate::discovery::discover;
use crate::store::{ReadFailure, read_regular_nofollow, replace_file};

#[cfg(test)]
pub(crate) use protocol::{code_spans, written_texts};

/// The largest file `install` reads or writes, a skill or an instruction
/// file: either holds prose a person reads whole.
const MAX_FILE_BYTES: usize = 1 << 20;

/// What one call of `install` writes or removes.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Scope<'a> {
    /// Claude Code's user profile: the MCP entry and the skills.
    User,
    /// The skills alone, under the directory the owner named.
    Skills(&'a Path),
    /// The protocol's block in the instruction file of the project the
    /// call is made in.
    Project(InstructionFile),
    /// The git hooks that run the commit gate, where git runs the hooks of
    /// the work tree the call is made in.
    GitHook,
}

/// The instruction file of a project that holds the protocol's block.
#[derive(Debug, Clone, Copy)]
pub(crate) enum InstructionFile {
    /// `CLAUDE.md`, which Claude Code reads.
    Claude,
    /// `AGENTS.md`, which other agents read.
    Agents,
}

impl InstructionFile {
    fn name(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE.md",
            Self::Agents => "AGENTS.md",
        }
    }

    /// Where the block goes when this file is a link to the other one.
    fn linked(self) -> &'static str {
        match self {
            Self::Claude => {
                "when it links to AGENTS.md, `trurlic install --project` writes the block there"
            }
            Self::Agents => {
                "when it links to CLAUDE.md, `trurlic install claude-code --project` writes the \
                 block there"
            }
        }
    }
}

/// A failure of `trurlic install`. It is not a variant of [`crate::Error`];
/// [`Io`](Self::Io) carries the failures the two share.
#[derive(Debug, thiserror::Error)]
pub(crate) enum InstallError {
    #[error("cannot determine home directory ({0}); set $HOME")]
    HomeNotFound(std::env::VarError),

    /// `HOME` names no directory, where every `claude` child runs.
    #[error("{}: HOME is not a directory; set HOME to your home directory", .0.display())]
    HomeNotADirectory(PathBuf),

    /// The home directory or Claude Code's configuration directory, from
    /// `HOME` or `CLAUDE_CONFIG_DIR`, is no absolute path.
    #[error(
        "{}: the home directory or Claude Code's configuration directory is not an absolute \
         path; set HOME, and CLAUDE_CONFIG_DIR when you use it, to one",
        .0.display()
    )]
    NotAbsolute(PathBuf),

    #[error("binary path is not valid UTF-8: {}", .0.display())]
    InvalidBinaryPath(PathBuf),

    #[error("`claude` CLI not found in PATH; install Claude Code first")]
    ClaudeCliNotFound,

    /// `claude <command>` exited unsuccessfully; `stderr` is trimmed.
    #[error("`claude {command}` failed: {stderr}")]
    ClaudeFailed {
        command: &'static str,
        stderr: String,
    },

    /// `claude mcp add` failed after the skill was written.
    #[error(
        "`claude mcp add` failed, so the MCP server trurlic is not registered while {} is \
         written: {stderr}; run install again once it can add",
        skill.display()
    )]
    RegisterFailed { skill: PathBuf, stderr: String },

    /// Claude Code holds an MCP server named `trurlic` that is not
    /// `binary serve` at user scope.
    #[error(
        "Claude Code has an MCP server named trurlic that is not `{binary} serve` at user \
         scope, and install neither replaces nor removes an entry it did not write; remove \
         it with `claude mcp remove trurlic -s user`, then run install again"
    )]
    EntryOwned { binary: String },

    /// `claude mcp get`, run in the home directory, shows an entry named
    /// `trurlic` of another scope than the user's, which hides the user
    /// scope's; `scope` is the scope it shows, `remove` the command that
    /// removes that entry when run in the home directory.
    #[error(
        "`claude mcp get trurlic`, run in the home directory, shows the scope {scope:?}, which \
         hides the user scope's entry from it, so install neither writes nor removes \
         anything; run {remove} in the home directory, the one place it removes that entry \
         from, then run install again"
    )]
    EntryHidden { scope: String, remove: &'static str },

    /// A file `install` did not write is where it writes a skill.
    #[error(
        "{}: a file install did not write, since none of its first lines is install's \
         marker; install replaces no file of yours, so move it away and run install again",
        path.display()
    )]
    SkillOwned { path: PathBuf },

    /// No regular file is where `install` writes a skill: a symlink, a
    /// directory, a FIFO, a device or a socket.
    #[error(
        "{}: not a regular file (a symlink, a directory, a FIFO, a device or a socket), \
         which install neither follows nor replaces; move it away and run install again",
        .0.display()
    )]
    SkillNotAFile(PathBuf),

    #[error(
        "{}: a skill directory cannot be a symlink or a file. Move it away and run install again",
        .0.display()
    )]
    SkillNotADirectory(PathBuf),

    /// No regular file is where `install --project` writes the block;
    /// `file` is the instruction file the call names.
    #[error(
        "{}: not a regular file (a symlink, a directory, a FIFO, a device or a socket), \
         which install neither follows nor replaces; {}",
        path.display(),
        file.linked()
    )]
    InstructionNotAFile {
        path: PathBuf,
        file: InstructionFile,
    },

    /// The instruction file with the block would be larger than install
    /// reads.
    #[error(
        "{}: with the protocol block it would hold more than the {max} bytes install reads",
        path.display()
    )]
    InstructionTooLarge { path: PathBuf, max: usize },

    /// The protocol's marker lines in an instruction file are not one
    /// begin line before one end line; the fields are their lines,
    /// counted from 1.
    #[error(
        "{}: the trurlic-protocol markers are begin lines {begins:?} and end lines {ends:?}, \
         and install needs one begin line before one end line, or neither; fix them by hand",
        path.display()
    )]
    Markers {
        path: PathBuf,
        begins: Vec<usize>,
        ends: Vec<usize>,
    },

    /// `install --git-hook` where no git work tree holds the code root.
    #[error(
        "{}: no git work tree holds it, so there is no git hook to write; run install in the \
         project's work tree",
        .0.display()
    )]
    HookOutsideGit(PathBuf),

    /// A hook `install` did not write is where it writes one; `line` is
    /// what the owner's hook runs to judge the commit.
    #[error(
        "{}: a hook install did not write, since none of its first lines is install's marker; \
         install replaces no hook of yours, so add the line `{line}` to it where it runs, or \
         move it away and run install again",
        path.display()
    )]
    HookOwned { path: PathBuf, line: String },

    /// The code root's path from the top of its work tree holds a byte the
    /// hook's shell script could read otherwise.
    #[error(
        "{}: the graph's directory from the top of the work tree holds a character other than a \
         letter, a digit or . _ - + @ /, which the git hook would have to quote; install writes \
         no path a shell could misread, so move the graph or name the hook's line by hand",
        .0.display()
    )]
    HookDirUnquotable(PathBuf),

    /// No regular file is where `install --git-hook` writes a hook.
    #[error(
        "{}: not a regular file (a symlink, a directory, a FIFO, a device or a socket), \
         which install neither follows nor replaces; move it away and run install again",
        .0.display()
    )]
    HookNotAFile(PathBuf),

    /// Locating the binary or a file, reading or writing one, starting
    /// `claude` or writing to stdout failed; the error names the file or
    /// the call.
    #[error(transparent)]
    Io(#[from] Error),
}

/// Only the project and hook scopes require a graph.
pub(crate) fn install(cwd: &Path, scope: Scope<'_>) -> Result<(), InstallError> {
    match scope {
        Scope::User => user::install(&binary()?),
        Scope::Skills(dir) => user::read_skills(cwd.join(dir))?.write(),
        Scope::Project(file) => write_block(&code_root(cwd)?, file),
        Scope::GitHook => hook::install(&code_root(cwd)?),
    }
}

/// Remove what `install` wrote in `scope` and nothing else.
pub(crate) fn uninstall(cwd: &Path, scope: Scope<'_>) -> Result<(), InstallError> {
    match scope {
        Scope::User => user::uninstall(&binary()?),
        Scope::Skills(dir) => user::read_skills(cwd.join(dir))?.remove(),
        Scope::Project(file) => remove_block(&code_root(cwd)?, file),
        Scope::GitHook => hook::uninstall(&code_root(cwd)?),
    }
}

/// Write the protocol's block into the instruction file `file` of
/// `root`, creating it when absent.
fn write_block(root: &Path, file: InstructionFile) -> Result<(), InstallError> {
    let path = root.join(file.name());
    let found = read(&path, |path| InstallError::InstructionNotAFile {
        path,
        file,
    })?;
    let old = found.as_deref().unwrap_or_default();
    let new = block::with_block(old).map_err(|malformed| markers(&path, malformed))?;
    if new == old {
        return Ok(out!("{}: the protocol block is current", path.display())?);
    }
    if new.len() > MAX_FILE_BYTES {
        return Err(InstallError::InstructionTooLarge {
            path,
            max: MAX_FILE_BYTES,
        });
    }
    replace_file(root, file.name(), &new)?;
    Ok(out!("{}: wrote the protocol block", path.display())?)
}

/// Remove the protocol's block from the instruction file `file` of
/// `root`, which stays, however little is left in it.
fn remove_block(root: &Path, file: InstructionFile) -> Result<(), InstallError> {
    let path = root.join(file.name());
    let kept = match read(&path, |path| InstallError::InstructionNotAFile {
        path,
        file,
    })? {
        Some(found) => {
            block::without_block(&found).map_err(|malformed| markers(&path, malformed))?
        }
        None => None,
    };
    let Some(kept) = kept else {
        return Ok(out!("{}: no protocol block to remove", path.display())?);
    };
    replace_file(root, file.name(), &kept)?;
    Ok(out!("{}: removed the protocol block", path.display())?)
}

fn markers(path: &Path, malformed: block::Malformed) -> InstallError {
    InstallError::Markers {
        path: path.to_path_buf(),
        begins: malformed.begins,
        ends: malformed.ends,
    }
}

/// The bytes of the regular file at `path`, `None` when nothing is there;
/// anything else at its name, a symlink included, never followed, is
/// refused as `not_a_file` names it.
fn read(
    path: &Path,
    not_a_file: impl FnOnce(PathBuf) -> InstallError,
) -> Result<Option<Vec<u8>>, InstallError> {
    match read_regular_nofollow(path, MAX_FILE_BYTES) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(ReadFailure::Io(source)) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(ReadFailure::NotAFile) => Err(not_a_file(path.to_path_buf())),
        Err(failure) => Err(failure.at(path).into()),
    }
}

/// The code root of the project `cwd` is in, as discovery finds it with
/// its graph.
fn code_root(cwd: &Path) -> Result<PathBuf, InstallError> {
    Ok(discover(cwd)?.code_root().to_path_buf())
}

/// The running binary's canonical path, which the MCP entry runs.
fn binary() -> Result<String, InstallError> {
    let exe = std::env::current_exe().map_err(Error::system("locate the trurlic binary"))?;
    let path = fs::canonicalize(&exe).map_err(Error::io(&exe))?;
    let text = path.into_os_string().into_string();
    text.map_err(|path| InstallError::InvalidBinaryPath(PathBuf::from(path)))
}
