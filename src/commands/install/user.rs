//! The user scope of `install`, Claude Code's profile: the MCP entry,
//! kept through the `claude` CLI, and the skill files. All are judged
//! before any is written or removed, the profile's directories are made
//! only to write a skill, the skills are written before the entry is
//! added, and the entry is added only when the user scope holds none, so
//! a refusal changes nothing and a failed write registers nothing.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::console::out;
use crate::store::replace_file;

use super::claude::{Claude, Entry};
use super::protocol::{self, PROTOCOL_SKILL, SKILLS, Skill};
use super::{InstallError, read};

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

    /// The directory of `skill`, `skills/<name>/`.
    fn skill_dir(&self, skill: &Skill) -> PathBuf {
        self.dir.join("skills").join(skill.name)
    }

    fn skill(&self, skill: &Skill) -> PathBuf {
        self.skill_dir(skill).join(SKILL_FILE)
    }
}

/// Write the skills, then register `binary serve` when the user scope
/// holds no entry; an entry of another command is refused first.
pub(super) fn install(binary: &str) -> Result<(), InstallError> {
    let profile = Profile::find()?;
    let found = read_skills(&profile)?;
    let claude = Claude::find(&profile.home).ok_or(InstallError::ClaudeCliNotFound)?;
    let entry = claude.entry(binary)?;
    if entry == Entry::Owners {
        return Err(InstallError::EntryOwned {
            binary: binary.to_owned(),
        });
    }
    for (skill, found) in SKILLS.iter().zip(&found) {
        write_skill(&profile, skill, found.as_deref())?;
    }
    if entry == Entry::This {
        return Ok(out!(
            "the MCP server trurlic is registered already: `{binary} serve`"
        )?);
    }
    claude.register(binary, &profile.skill(&PROTOCOL_SKILL))?;
    Ok(out!(
        "registered the MCP server trurlic with Claude Code at user scope: `{binary} serve`"
    )?)
}

/// Write the file of `skill` unless `found`, its bytes, are current.
fn write_skill(profile: &Profile, skill: &Skill, found: Option<&[u8]>) -> Result<(), InstallError> {
    let path = profile.skill(skill);
    let text = skill.file();
    if found == Some(text.as_bytes()) {
        return Ok(out!("{}: current", path.display())?);
    }
    let dir = profile.skill_dir(skill);
    fs::create_dir_all(&dir).map_err(Error::io(&dir))?;
    replace_file(&dir, SKILL_FILE, text.as_bytes())?;
    Ok(out!("{}: written", path.display())?)
}

/// Remove the entry when it is this binary's, then the skills. With no
/// `claude` CLI the entry is not checked and the skills are removed alone.
pub(super) fn uninstall(binary: &str) -> Result<(), InstallError> {
    let profile = Profile::find()?;
    let found = read_skills(&profile)?;
    let Some(claude) = Claude::find(&profile.home) else {
        out!("the MCP server trurlic is not checked: no `claude` CLI")?;
        return remove_skills(&profile, &found);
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
    remove_skills(&profile, &found)
}

/// The bytes of each skill's file, in the order of [`SKILLS`], each
/// judged before any is written or removed.
fn read_skills(profile: &Profile) -> Result<Vec<Option<Vec<u8>>>, InstallError> {
    let skills = SKILLS.iter();
    skills
        .map(|skill| read_skill(&profile.skill(skill)))
        .collect()
}

/// Remove each skill's file that `found` says is there.
fn remove_skills(profile: &Profile, found: &[Option<Vec<u8>>]) -> Result<(), InstallError> {
    for (skill, found) in SKILLS.iter().zip(found) {
        remove_skill(&profile.skill(skill), found.is_some())?;
    }
    Ok(())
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
