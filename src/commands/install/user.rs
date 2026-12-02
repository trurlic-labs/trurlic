//! The user scope of `install`, Claude Code's profile: the MCP entry,
//! kept through the `claude` CLI, and the skill file. Both are judged
//! before either is written or removed, the profile's directories are
//! made only to write the skill, the skill is written before the entry is
//! added, and the entry is added only when the user scope holds none, so
//! a refusal changes nothing and a failed write registers nothing.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::console::out;
use crate::store::replace_file;

use super::claude::{Claude, Entry};
use super::{InstallError, protocol, read};

/// The client's file in a skill's directory.
const SKILL_FILE: &str = "SKILL.md";

/// The home directory, where every `claude` child runs, and Claude
/// Code's configuration directory: `CLAUDE_CONFIG_DIR` when that is set
/// and not empty, as Claude Code reads it, else `~/.claude`.
struct Profile {
    home: PathBuf,
    dir: PathBuf,
}

impl Profile {
    /// The profile of this environment, refused unless both paths are
    /// absolute and the home directory, where `claude` runs, is one: an
    /// empty or relative `HOME` or `CLAUDE_CONFIG_DIR` would put the skill,
    /// or run `claude`, under the calling directory.
    fn find() -> Result<Self, InstallError> {
        let home = home_dir()?;
        if !home.is_absolute() {
            return Err(InstallError::NotAbsolute(home));
        }
        if !home.is_dir() {
            return Err(InstallError::HomeNotADirectory(home));
        }
        let dir = match std::env::var_os("CLAUDE_CONFIG_DIR") {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            Some(_) | None => home.join(".claude"),
        };
        if !dir.is_absolute() {
            return Err(InstallError::NotAbsolute(dir));
        }
        Ok(Self { home, dir })
    }

    /// The skill's directory, `skills/trurlic-protocol/`.
    fn skill_dir(&self) -> PathBuf {
        self.dir.join("skills").join(protocol::SKILL_NAME)
    }

    fn skill(&self) -> PathBuf {
        self.skill_dir().join(SKILL_FILE)
    }
}

/// Write the skill, then register `binary serve` when the user scope
/// holds no entry; an entry of another command is refused first.
pub(super) fn install(binary: &str) -> Result<(), InstallError> {
    let profile = Profile::find()?;
    let skill = profile.skill();
    let found = read_skill(&skill)?;
    let claude = Claude::find(&profile.home).ok_or(InstallError::ClaudeCliNotFound)?;
    let entry = claude.entry(binary)?;
    if entry == Entry::Owners {
        return Err(InstallError::EntryOwned {
            binary: binary.to_owned(),
        });
    }
    let text = protocol::skill();
    if found.as_deref() == Some(text.as_bytes()) {
        out!("{}: current", skill.display())?;
    } else {
        let dir = profile.skill_dir();
        fs::create_dir_all(&dir).map_err(Error::io(&dir))?;
        replace_file(&dir, SKILL_FILE, text.as_bytes())?;
        out!("{}: written", skill.display())?;
    }
    if entry == Entry::This {
        return Ok(out!(
            "the MCP server trurlic is registered already: `{binary} serve`"
        )?);
    }
    claude.register(binary, &skill)?;
    Ok(out!(
        "registered the MCP server trurlic with Claude Code at user scope: `{binary} serve`"
    )?)
}

/// Remove the entry when it is this binary's, then the skill. With no
/// `claude` CLI the entry is not checked and the skill is removed alone.
pub(super) fn uninstall(binary: &str) -> Result<(), InstallError> {
    let profile = Profile::find()?;
    let skill = profile.skill();
    let found = read_skill(&skill)?;
    let Some(claude) = Claude::find(&profile.home) else {
        out!("the MCP server trurlic is not checked: no `claude` CLI")?;
        return remove_skill(&skill, found.is_some());
    };
    match claude.entry(binary)? {
        Entry::This => {
            claude.unregister()?;
            out!("removed the MCP server trurlic from Claude Code")?;
        }
        Entry::Owners => {
            return Err(InstallError::EntryOwned {
                binary: binary.to_owned(),
            });
        }
        Entry::Absent => out!("no MCP server trurlic at user scope to remove")?,
    }
    remove_skill(&skill, found.is_some())
}

/// The skill file's bytes, `None` when there is none, refused when the
/// owner wrote it.
fn read_skill(path: &Path) -> Result<Option<Vec<u8>>, InstallError> {
    let found = read(path, InstallError::SkillNotAFile)?;
    match found {
        Some(bytes) if !protocol::is_generated_skill(&bytes) => Err(InstallError::SkillOwned {
            path: path.to_path_buf(),
        }),
        Some(_) | None => Ok(found),
    }
}

/// Delete the skill file when there is one, then its directory and the
/// profile's `skills/` each when nothing else is left in it; a `skills`
/// that is a symlink stays.
fn remove_skill(path: &Path, exists: bool) -> Result<(), InstallError> {
    const KEPT: [io::ErrorKind; 2] = [
        io::ErrorKind::DirectoryNotEmpty,
        io::ErrorKind::NotADirectory,
    ];
    if !exists {
        return Ok(out!("{}: none to remove", path.display())?);
    }
    fs::remove_file(path).map_err(Error::io(path))?;
    for dir in path.ancestors().skip(1).take(2) {
        match fs::remove_dir(dir) {
            Ok(()) => {}
            Err(error) if KEPT.contains(&error.kind()) => break,
            Err(error) => return Err(Error::io(dir)(error).into()),
        }
    }
    Ok(out!("{}: removed", path.display())?)
}

fn home_dir() -> Result<PathBuf, InstallError> {
    #[cfg(windows)]
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"));
    #[cfg(not(windows))]
    let home = std::env::var("HOME");
    home.map(PathBuf::from).map_err(InstallError::HomeNotFound)
}
