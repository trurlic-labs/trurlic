//! `trurlic install`: the scope its arguments name, and its run.

use std::path::PathBuf;

use crate::{Error, commands};

/// Only `--project` can combine with a client. Each call names one scope.
#[derive(clap::Args, Debug)]
#[command(group(clap::ArgGroup::new("scope").args(["client", "project", "skills", "git_hook"]).required(true).multiple(true)))]
pub(super) struct InstallCommand {
    /// The agent: without `--project`, its user profile gets the MCP entry
    /// `trurlic serve` and the skills; with it, its instruction file gets
    /// the block.
    #[arg(value_enum)]
    client: Option<Client>,

    /// Write the protocol as a marked block of the instruction file at the
    /// project's code root, `CLAUDE.md` with `claude-code` and `AGENTS.md`
    /// with no client, replacing the block it holds.
    #[arg(long)]
    project: bool,

    /// Write trurlic-protocol/SKILL.md and trurlic-design/SKILL.md
    /// under DIR without a project, client profile or MCP registration.
    #[arg(long, value_name = "DIR", conflicts_with_all = ["client", "project", "git_hook"])]
    skills: Option<PathBuf>,

    /// Write the git hooks `pre-commit` and `pre-merge-commit` that run the
    /// commit gate, where git runs this work tree's hooks from; refused
    /// where a hook of yours is there.
    #[arg(long, conflicts_with_all = ["client", "project"])]
    git_hook: bool,

    /// Delete what `install` writes in the same scope, and nothing of
    /// yours.
    #[arg(long)]
    remove: bool,
}

impl InstallCommand {
    fn scope(&self) -> commands::Scope<'_> {
        if let Some(dir) = self.skills.as_deref() {
            return commands::Scope::Skills(dir);
        }
        match (self.client, self.project, self.git_hook) {
            // `--git-hook` conflicts with the other two.
            (_, _, true) => commands::Scope::GitHook,
            (Some(Client::ClaudeCode), false, false) => commands::Scope::User,
            (Some(Client::ClaudeCode), true, false) => {
                commands::Scope::Project(commands::InstructionFile::Claude)
            }
            // The required group `scope` leaves `--project` alone here.
            (None, _, false) => commands::Scope::Project(commands::InstructionFile::Agents),
        }
    }
}

/// Write, or with `--remove` delete, what the scope names.
pub(super) fn run_install(
    install: &InstallCommand,
) -> std::result::Result<(), commands::InstallError> {
    let cwd = std::env::current_dir().map_err(Error::system("read the working directory"))?;
    if install.remove {
        commands::uninstall(&cwd, install.scope())
    } else {
        commands::install(&cwd, install.scope())
    }
}

/// The agents `install` delivers to.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum Client {
    /// Claude Code: the MCP entry through `claude mcp add`, two skills and
    /// `CLAUDE.md`
    ClaudeCode,
}
