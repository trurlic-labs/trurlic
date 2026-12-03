//! The MCP entry of Claude Code, kept through the `claude` CLI so Claude
//! Code reads and writes its own config. Every call runs in the home
//! directory, which `install` refuses unless it exists, so no project the owner calls `install` from
//! is in view. `claude mcp get` shows the entry that wins there: one at
//! user scope is this binary's when it is `<binary> serve` and the
//! owner's otherwise, which `install` neither replaces nor removes; one of
//! another scope hides the user scope's, and `install` refuses to judge
//! what it cannot see. A call is not bounded in time: it is one command of
//! the owner's terminal, which the owner can interrupt.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::Error;

use super::InstallError;

/// The name of the MCP server in Claude Code's config.
const SERVER: &str = "trurlic";

/// How `claude mcp get` (Claude Code 2.1) begins its refusal of a name
/// no scope in view holds.
const ABSENT: &str = "No MCP server named \"trurlic\"";

/// The line of `claude mcp get`'s report that names the entry's scope.
const SCOPE: &str = "Scope: ";

/// The scope [`SCOPE`] names for the user's entry.
const USER_SCOPE: &str = "User config";

/// The `claude` CLI, found, and the directory it runs in.
pub(super) struct Claude {
    cli: PathBuf,
    dir: PathBuf,
}

/// What Claude Code's user scope holds under [`SERVER`].
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Entry {
    /// `binary serve`.
    This,
    /// Another command.
    Owners,
    /// No entry.
    Absent,
}

impl Claude {
    /// The CLI on `PATH`, else at `/usr/local/bin/claude` or
    /// `<home>/.claude/bin/claude`, to run in `home`; `None` when there is
    /// none.
    pub(super) fn find(home: &Path) -> Option<Self> {
        let found = which("claude").or_else(|| {
            let candidates = [
                PathBuf::from("/usr/local/bin/claude"),
                home.join(".claude/bin/claude"),
            ];
            candidates.into_iter().find(|candidate| candidate.is_file())
        });
        found.map(|cli| Self {
            cli,
            dir: home.to_path_buf(),
        })
    }

    /// Register `binary serve` at user scope, which the caller found
    /// empty after it wrote the skill `skill`.
    pub(super) fn register(&self, binary: &str, skill: &Path) -> Result<(), InstallError> {
        let add = ["mcp", "add", SERVER, "-s", "user", "--", binary, "serve"];
        let added = self.run(&add)?;
        if added.status.success() {
            return Ok(());
        }
        Err(InstallError::RegisterFailed {
            skill: skill.to_path_buf(),
            stderr: stderr(&added),
        })
    }

    /// What the user scope holds under the server's name, as `claude mcp
    /// get` shows it. A `get` that fails for any reason but the name's
    /// absence is [`InstallError::ClaudeFailed`], one that shows another
    /// scope's entry [`InstallError::EntryHidden`].
    pub(super) fn entry(&self, binary: &str) -> Result<Entry, InstallError> {
        let shown = self.run(&["mcp", "get", SERVER])?;
        if shown.status.success() {
            return shown_entry(&String::from_utf8_lossy(&shown.stdout), binary);
        }
        let said = stderr(&shown);
        if said.starts_with(ABSENT) {
            return Ok(Entry::Absent);
        }
        Err(InstallError::ClaudeFailed {
            command: "mcp get",
            stderr: said,
        })
    }

    /// Remove the user scope's entry, which the caller found to be this
    /// binary's.
    pub(super) fn unregister(&self) -> Result<(), InstallError> {
        let removed = self.run(&["mcp", "remove", SERVER, "-s", "user"])?;
        if removed.status.success() {
            return Ok(());
        }
        Err(InstallError::ClaudeFailed {
            command: "mcp remove",
            stderr: stderr(&removed),
        })
    }

    /// Run the CLI with `args` in the home directory, with no standard
    /// input, so a prompt cannot hold it.
    fn run(&self, args: &[&str]) -> Result<Output, InstallError> {
        let output = Command::new(&self.cli)
            .args(args)
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .output()
            .map_err(Error::io(&self.cli))?;
        Ok(output)
    }
}

/// A finished call's stderr, trimmed.
fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

/// The user scope's entry that `claude mcp get`'s report shows. A report
/// of another scope, or one whose scope is not recognised, hides the user
/// scope's entry and is refused as [`InstallError::EntryHidden`].
fn shown_entry(report: &str, binary: &str) -> Result<Entry, InstallError> {
    let lines: Vec<&str> = report.lines().map(str::trim).collect();
    let scope = lines.iter().find_map(|line| line.strip_prefix(SCOPE));
    if !scope.is_some_and(|scope| scope.starts_with(USER_SCOPE)) {
        let shown = scope.unwrap_or("none it names");
        return Err(InstallError::EntryHidden {
            scope: shown.to_owned(),
            remove: removal(shown),
        });
    }
    let command = lines.contains(&format!("Command: {binary}").as_str());
    if command && lines.contains(&"Args: serve") {
        Ok(Entry::This)
    } else {
        Ok(Entry::Owners)
    }
}

/// The command that removes the entry of the scope `get` shows, run in
/// the home directory, where `get` found it.
fn removal(scope: &str) -> &'static str {
    if scope.starts_with("Local config") {
        "`claude mcp remove trurlic -s local`"
    } else if scope.starts_with("Project config") {
        "`claude mcp remove trurlic -s project`"
    } else {
        "`claude mcp remove trurlic` with the `-s` of that scope"
    }
}

/// The first file named `name` in a `PATH` directory; on Windows also
/// `name.exe` and `name.cmd`.
fn which(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var).find_map(|dir| {
        let candidates = [
            dir.join(name),
            #[cfg(windows)]
            dir.join(format!("{name}.exe")),
            #[cfg(windows)]
            dir.join(format!("{name}.cmd")),
        ];
        candidates.into_iter().find(|candidate| candidate.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `claude mcp get trurlic` of Claude Code 2.1 for an entry it could
    /// not connect to.
    fn report(scope: &str, command: &str) -> String {
        format!(
            "trurlic:\n  Scope: {scope}\n  Status: x Failed to connect\n  Type: stdio\n  \
             Command: {command}\n  Args: serve\n  Environment:\n\n\
             To remove this server, run: claude mcp remove trurlic -s user\n"
        )
    }

    #[test]
    fn an_entry_of_this_binary_at_user_scope_is_this_binary_s() {
        let shown = report(
            "User config (available in all your projects)",
            "/bin/trurlic",
        );

        assert_eq!(shown_entry(&shown, "/bin/trurlic").unwrap(), Entry::This);
    }

    #[test]
    fn a_user_scope_entry_of_another_binary_is_the_owner_s() {
        let shown = report(
            "User config (available in all your projects)",
            "/old/trurlic",
        );

        assert_eq!(shown_entry(&shown, "/bin/trurlic").unwrap(), Entry::Owners);
    }

    /// A `.mcp.json` above the directory `get` runs in wins over the user
    /// scope's entry, which may hold this binary all the same.
    #[test]
    fn an_entry_of_another_scope_hides_the_user_scope_and_is_refused() {
        let shown = report("Project config (shared via .mcp.json)", "/bin/trurlic");

        let refused = shown_entry(&shown, "/bin/trurlic");

        assert!(
            matches!(&refused, Err(InstallError::EntryHidden { scope, remove }) if scope == "Project config (shared via .mcp.json)" && *remove == "`claude mcp remove trurlic -s project`"),
            "{refused:?}"
        );
    }

    #[test]
    fn a_report_with_no_scope_it_recognises_is_refused() {
        let shown = "trurlic:\n  Command: /bin/trurlic\n  Args: serve\n";

        let refused = shown_entry(shown, "/bin/trurlic");

        assert!(
            matches!(&refused, Err(InstallError::EntryHidden { scope, .. }) if scope == "none it names"),
            "{refused:?}"
        );
    }
}
