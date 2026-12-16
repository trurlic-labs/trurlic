//! Both `--skills` and Claude Code's profile check every skill before
//! writing or removing any. Only the profile needs the home directory
//! and the `claude` CLI. Registration follows the writes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::console::out;
use crate::store::{is_dir_at, make_dir, replace_file, visible};

use super::claude::{Claude, Entry};
use super::protocol::{self, PROTOCOL_SKILL, SKILLS};
use super::{InstallError, read};

/// The client's file in a skill's directory.
const SKILL_FILE: &str = "SKILL.md";

/// The home directory, where every `claude` child runs, and Claude
/// Code's configuration directory: `CLAUDE_CONFIG_DIR` when that is set
/// and not empty, as Claude Code reads it, else `~/.claude`.
struct Profile {
    home: PathBuf,
    skills: Skills,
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
        let skills = read_skills(dir.join("skills"))?;
        Ok(Self { home, skills })
    }

    /// The profile owns its empty skills directory. A directory explicitly
    /// named by `--skills` always stays.
    fn remove_skills(&self) -> Result<(), InstallError> {
        self.skills.remove()?;
        if self.skills.found.iter().any(Option::is_some) {
            remove_if_empty(&self.skills.root)?;
        }
        Ok(())
    }
}

/// Write the skills, then register `binary serve` when the user scope
/// holds no entry; an entry of another command is refused first.
pub(super) fn install(binary: &str) -> Result<(), InstallError> {
    let profile = Profile::find()?;
    let claude = Claude::find(&profile.home).ok_or(InstallError::ClaudeCliNotFound)?;
    let entry = claude.entry(binary)?;
    if entry == Entry::Owners {
        return Err(InstallError::EntryOwned {
            binary: binary.to_owned(),
        });
    }
    profile.skills.write()?;
    if entry == Entry::This {
        return Ok(out!(
            "the MCP server trurlic is registered already: `{binary} serve`"
        )?);
    }
    let protocol = profile
        .skills
        .root
        .join(PROTOCOL_SKILL.name)
        .join(SKILL_FILE);
    claude.register(binary, &protocol)?;
    Ok(out!(
        "registered the MCP server trurlic with Claude Code at user scope: `{binary} serve`"
    )?)
}

/// Remove the entry when it is this binary's, then the skills. With no
/// `claude` CLI the entry is not checked and the skills are removed alone.
pub(super) fn uninstall(binary: &str) -> Result<(), InstallError> {
    let profile = Profile::find()?;
    let Some(claude) = Claude::find(&profile.home) else {
        out!("the MCP server trurlic is not checked: no `claude` CLI")?;
        return profile.remove_skills();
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
    profile.remove_skills()
}

/// A directory checked for install or removal. Each entry holds the bytes
/// of the corresponding file in `SKILLS`, or `None` if absent.
pub(super) struct Skills {
    root: PathBuf,
    found: Vec<Option<Vec<u8>>>,
}

pub(super) fn read_skills(root: PathBuf) -> Result<Skills, InstallError> {
    let found = SKILLS
        .iter()
        .map(|skill| read_skill(&root.join(skill.name)))
        .collect::<Result<_, _>>()?;
    Ok(Skills { root, found })
}

/// The owner chooses the root, which may itself be a link. Neither a
/// skill directory below it nor the file in that directory may be one.
fn read_skill(dir: &Path) -> Result<Option<Vec<u8>>, InstallError> {
    if !is_dir_at(dir).map_err(skill_directory_error)? {
        return Ok(None);
    }
    let path = dir.join(SKILL_FILE);
    let found = read(&path, InstallError::SkillNotAFile)?;
    match found {
        Some(bytes) if !protocol::is_generated_skill(&bytes) => {
            Err(InstallError::SkillOwned { path })
        }
        Some(_) | None => Ok(found),
    }
}

/// Name a refused skill directory as such in place of a graph directory.
fn skill_directory_error(error: Error) -> InstallError {
    match error {
        Error::NotADirectory { path } => InstallError::SkillNotADirectory(path),
        other => other.into(),
    }
}

impl Skills {
    /// Write only missing or outdated files.
    pub(super) fn write(&self) -> Result<(), InstallError> {
        fs::create_dir_all(&self.root).map_err(Error::io(&self.root))?;
        for (skill, found) in SKILLS.iter().zip(&self.found) {
            let dir = self.root.join(skill.name);
            let path = dir.join(SKILL_FILE);
            let text = skill.file();
            if found.as_deref() == Some(text.as_bytes()) {
                out!("{}: current", visible(&path.to_string_lossy()))?;
                continue;
            }
            make_dir(&dir).map_err(skill_directory_error)?;
            replace_file(&dir, SKILL_FILE, text.as_bytes())?;
            out!("{}: written", visible(&path.to_string_lossy()))?;
        }
        Ok(())
    }

    /// Keep each skill directory that holds anything else.
    pub(super) fn remove(&self) -> Result<(), InstallError> {
        for (skill, found) in SKILLS.iter().zip(&self.found) {
            let dir = self.root.join(skill.name);
            let path = dir.join(SKILL_FILE);
            if found.is_none() {
                out!("{}: none to remove", visible(&path.to_string_lossy()))?;
                continue;
            }
            is_dir_at(&dir).map_err(skill_directory_error)?;
            fs::remove_file(&path).map_err(Error::io(&path))?;
            remove_if_empty(&dir)?;
            out!("{}: removed", visible(&path.to_string_lossy()))?;
        }
        Ok(())
    }
}

/// A symlink to a skills directory stays, even when its target is empty.
fn remove_if_empty(dir: &Path) -> Result<(), InstallError> {
    use io::ErrorKind::{DirectoryNotEmpty, NotADirectory};

    match fs::remove_dir(dir) {
        Ok(()) => Ok(()),
        Err(error) if matches!(error.kind(), DirectoryNotEmpty | NotADirectory) => Ok(()),
        Err(error) => Err(Error::io(dir)(error).into()),
    }
}

fn home_dir() -> Result<PathBuf, InstallError> {
    #[cfg(windows)]
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"));
    #[cfg(not(windows))]
    let home = std::env::var("HOME");
    home.map(PathBuf::from).map_err(InstallError::HomeNotFound)
}
