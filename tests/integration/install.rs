//! `trurlic install` against a stand-in `claude` that keeps one MCP entry
//! in a file of the profile and runs `mcp add`, `get` and `remove` as
//! Claude Code 2.1 does, with `PATH`, `HOME` and `CLAUDE_CONFIG_DIR` in a
//! scratch directory. The skills scope takes a directory alone, and
//! `install --project` runs in a project's tree.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

use crate::golden::assert_golden;
use crate::harness::{Project, trurlic, trurlic_ok, trurlic_refused};

/// The stand-in: `add` refuses a name it holds, `get` reports the entry
/// as Claude Code prints it, a local scope entry of the directory it runs
/// in (`.local-entry`) first, `remove` deletes it. `FAKE_ADD_FAILS`
/// and `FAKE_GET_FAILS` make those fail with their text.
const CLAUDE: &str = r#"
entry="$CLAUDE_CONFIG_DIR/.claude.json"
report() {
    printf '%s:\n  Scope: %s\n  Type: stdio\n  Command: %s\n  Args: serve\n' trurlic "$1" "$(cat "$2")"
}
case "$1 $2" in
'mcp add')
    if [ -n "$FAKE_ADD_FAILS" ]; then echo "$FAKE_ADD_FAILS" >&2; exit 1; fi
    if [ -e "$entry" ]; then echo "MCP server $3 already exists in user config" >&2; exit 1; fi
    printf '%s\n' "$7" > "$entry"
    echo "Added stdio MCP server $3 with command: $7 $8 to user config";;
'mcp get')
    if [ -n "$FAKE_GET_FAILS" ]; then echo "$FAKE_GET_FAILS" >&2; exit 1; fi
    if [ -e .local-entry ]; then report 'Local config (private to you in this project)' .local-entry; exit 0; fi
    if [ ! -e "$entry" ]; then echo "No MCP server named \"$3\". Run \`claude mcp add\` to add one." >&2; exit 1; fi
    report 'User config (available in all your projects)' "$entry";;
'mcp remove')
    rm "$entry"
    echo "Removed MCP server $3 from user config";;
esac
"#;

/// A scratch `HOME` holding `bin/`, first on `PATH`, with the stand-in
/// `claude`, and an empty Claude Code profile, `CLAUDE_CONFIG_DIR`.
struct Agent {
    home: TempDir,
}

impl Agent {
    fn new() -> Self {
        let agent = Self {
            home: TempDir::new().unwrap(),
        };
        fs::create_dir(agent.home.path().join("bin")).unwrap();
        fs::create_dir(agent.profile()).unwrap();
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n{CLAUDE}",
            agent.log().display()
        );
        let claude = agent.home.path().join("bin/claude");
        fs::write(&claude, script).unwrap();
        fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
        agent
    }

    fn profile(&self) -> PathBuf {
        self.home.path().join("profile")
    }

    fn skill(&self) -> PathBuf {
        self.profile().join("skills/trurlic-protocol/SKILL.md")
    }

    fn design_skill(&self) -> PathBuf {
        self.profile().join("skills/trurlic-design/SKILL.md")
    }

    fn entry(&self) -> PathBuf {
        self.profile().join(".claude.json")
    }

    fn log(&self) -> PathBuf {
        self.home.path().join("claude.log")
    }

    /// `trurlic install <args>` run in `dir` with this agent's environment.
    fn command(&self, dir: &Path, args: &[&str]) -> Command {
        let mut command = trurlic(dir);
        command
            .arg("install")
            .args(args)
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.home.path().join("bin").display()),
            )
            .env("HOME", self.home.path())
            .env("CLAUDE_CONFIG_DIR", self.profile());
        command
    }

    fn install(&self, args: &[&str]) -> Output {
        self.command(self.home.path(), args).output().unwrap()
    }

    fn install_ok(&self, args: &[&str]) {
        let output = self.install(args);
        assert!(output.status.success(), "{output:?}");
    }

    fn install_refused(&self, args: &[&str]) -> String {
        let output = self.install(args);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.log()).unwrap_or_default()
    }
}

/// What one entry of a directory is, as [`snapshot`] records it.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    Dir,
    /// A regular file's bytes and inode, so a file written again with the
    /// same bytes differs.
    File(Vec<u8>, u64),
    /// A symlink, its target unread.
    Link(PathBuf),
    /// A FIFO, a socket or a device, never opened.
    Special,
}

/// Every entry under `dir`, by its path below it, read without following
/// a symlink or opening a FIFO.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Found> {
    let mut entries = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            let below = path.strip_prefix(dir).unwrap().to_path_buf();
            let metadata = fs::symlink_metadata(&path).unwrap();
            let found = if metadata.is_dir() {
                pending.push(path);
                Found::Dir
            } else if metadata.is_symlink() {
                Found::Link(fs::read_link(&path).unwrap())
            } else if metadata.is_file() {
                Found::File(fs::read(&path).unwrap(), metadata.ino())
            } else {
                Found::Special
            };
            entries.insert(below, found);
        }
    }
    entries
}

fn trurlic_binary() -> String {
    let binary = fs::canonicalize(env!("CARGO_BIN_EXE_trurlic")).unwrap();
    binary.to_str().unwrap().to_owned()
}

#[test]
fn install_claude_code_registers_the_entry_and_writes_the_skill() {
    let agent = Agent::new();

    agent.install_ok(&["claude-code"]);

    let binary = trurlic_binary();
    assert_eq!(
        agent.calls(),
        format!("mcp get trurlic\nmcp add trurlic -s user -- {binary} serve\n")
    );
    assert_golden(
        "install_skill.md",
        &fs::read_to_string(agent.skill()).unwrap(),
    );
    assert_golden(
        "install_design_skill.md",
        &fs::read_to_string(agent.design_skill()).unwrap(),
    );
}

#[test]
fn skills_installs_both_files_without_a_graph_or_profile() {
    let project = Project::without_store();
    let root = project.path().join(".agents/skills");
    let install = || {
        let output = project
            .command()
            .env_clear()
            .env("PATH", "")
            .args(["install", "--skills", ".agents/skills"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };

    install();

    for (skill, golden) in [
        ("trurlic-protocol", "install_skill.md"),
        ("trurlic-design", "install_design_skill.md"),
    ] {
        let file = root.join(skill).join("SKILL.md");
        assert_golden(golden, &fs::read_to_string(file).unwrap());
    }
    let installed = snapshot(project.path());
    install();
    assert_eq!(snapshot(project.path()), installed);
}

#[test]
fn skills_remove_keeps_the_named_directory_even_when_empty() {
    let agent = Agent::new();
    let dir = agent.home.path().join("my skills");
    let root = dir.to_str().unwrap();
    agent.install_ok(&["--skills", root]);

    agent.install_ok(&["--skills", root, "--remove"]);
    agent.install_ok(&["--skills", root, "--remove"]);

    assert!(snapshot(&dir).is_empty());
    assert_eq!(agent.calls(), "");
    assert!(snapshot(&agent.profile()).is_empty());
}

#[test]
fn skills_remove_keeps_other_files_in_the_skill_directory() {
    let agent = Agent::new();
    let dir = agent.home.path().join("skills");
    let other = dir.join("trurlic-design/notes.md");
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other, "mine").unwrap();
    let before = snapshot(&dir);
    agent.install_ok(&["--skills", "skills"]);

    agent.install_ok(&["--remove", "--skills", "skills"]);

    assert_eq!(snapshot(&dir), before);
}

#[test]
fn a_linked_skill_directory_refuses_both_files_before_any_change() {
    let agent = Agent::new();
    agent.install_ok(&["--skills", "skills"]);
    let dir = agent.home.path().join("skills");
    let design = dir.join("trurlic-design");
    let first = dir.join("trurlic-protocol/SKILL.md");
    let installed = fs::read_to_string(&first).unwrap();
    fs::write(first, format!("{installed}Previous instructions\n")).unwrap();
    let outside = agent.home.path().join("outside");
    fs::rename(&design, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &design).unwrap();
    let before = snapshot(agent.home.path());

    for args in [
        &["--skills", "skills"][..],
        &["--skills", "skills", "--remove"],
    ] {
        let stderr = agent.install_refused(args);

        assert!(
            stderr.contains("trurlic-design: a skill directory cannot be a symlink"),
            "{stderr}"
        );
        assert_eq!(snapshot(agent.home.path()), before);
    }
}

#[test]
fn a_second_install_changes_no_file() {
    let agent = Agent::new();
    agent.install_ok(&["claude-code"]);
    let installed = snapshot(&agent.profile());

    agent.install_ok(&["claude-code"]);

    assert_eq!(snapshot(&agent.profile()), installed);
}

#[test]
fn install_refreshes_a_marked_skill() {
    let agent = Agent::new();
    agent.install_ok(&["claude-code"]);
    let path = agent.skill();
    let installed = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{installed}Previous instructions\n")).unwrap();

    agent.install_ok(&["claude-code"]);

    assert_eq!(fs::read_to_string(path).unwrap(), installed);
}

#[test]
fn install_upgrades_and_removes_skills_with_the_previous_claude_marker() {
    let agent = Agent::new();
    let path = agent.skill();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let old = "<!-- Generated by `trurlic install claude-code`, which replaces this file; \
               `trurlic install claude-code --remove` deletes it. -->\r\n";
    fs::write(&path, old).unwrap();

    agent.install_ok(&["claude-code"]);
    let upgraded = fs::read_to_string(&path).unwrap();
    assert_golden("install_skill.md", &upgraded);
    fs::write(&path, old).unwrap();
    agent.install_ok(&["claude-code", "--remove"]);

    assert!(!path.exists());
}

#[test]
fn without_claude_config_dir_the_skill_is_written_under_home() {
    let agent = Agent::new();

    let output = agent
        .command(agent.home.path(), &["claude-code"])
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    let skill = agent
        .home
        .path()
        .join(".claude/skills/trurlic-protocol/SKILL.md");
    assert!(skill.is_file());
}

/// A file of the owner's at either skill's path refuses install and
/// remove before any skill is written or removed.
#[test]
fn a_skill_file_of_the_owner_s_is_refused_and_nothing_is_written() {
    for skill in [Agent::skill, Agent::design_skill] {
        let agent = Agent::new();
        let mine = skill(&agent);
        fs::create_dir_all(mine.parent().unwrap()).unwrap();
        fs::write(&mine, "---\nname: mine\n---\nmine\n").unwrap();
        let before = snapshot(&agent.profile());

        for args in [
            &["claude-code"][..],
            &["claude-code", "--remove"],
            &["--skills", "profile/skills"],
            &["--skills", "profile/skills", "--remove"],
        ] {
            let stderr = agent.install_refused(args);

            let named = format!("{}: a file install did not write", mine.display());
            assert!(stderr.contains(&named), "{args:?}: {stderr}");
            assert_eq!(snapshot(&agent.profile()), before, "{args:?}");
        }
    }
}

/// What puts an entry at the skill's path.
type Put = fn(&Path);

#[test]
fn a_symlink_a_directory_or_a_fifo_at_the_skill_s_path_is_refused_and_kept() {
    let make: [(&str, Put); 3] = [
        ("symlink", |skill| {
            let target = skill.with_file_name("elsewhere.md");
            fs::write(&target, "mine\n").unwrap();
            std::os::unix::fs::symlink(target, skill).unwrap();
        }),
        ("directory", |skill| fs::create_dir(skill).unwrap()),
        ("fifo", crate::harness::fifo),
    ];
    for (kind, put) in make {
        let agent = Agent::new();
        fs::create_dir_all(agent.skill().parent().unwrap()).unwrap();
        put(&agent.skill());
        let before = snapshot(&agent.profile());

        let stderr = agent.install_refused(&["claude-code"]);

        let named = format!("{}: not a regular file", agent.skill().display());
        assert!(stderr.contains(&named), "{kind}: {stderr}");
        assert_eq!(snapshot(&agent.profile()), before, "{kind}");
    }
}

#[test]
fn an_mcp_entry_of_the_owner_s_is_refused_and_kept() {
    let agent = Agent::new();
    fs::write(agent.entry(), "/opt/elsewhere/trurlic\n").unwrap();

    let stderr = agent.install_refused(&["claude-code"]);

    assert!(
        stderr.contains("claude mcp remove trurlic -s user"),
        "{stderr}"
    );
    assert_eq!(
        fs::read_to_string(agent.entry()).unwrap(),
        "/opt/elsewhere/trurlic\n"
    );
    assert!(!agent.skill().exists());
}

#[test]
fn remove_leaves_the_profile_as_it_was() {
    let agent = Agent::new();
    let empty = snapshot(&agent.profile());
    agent.install_ok(&["claude-code"]);

    agent.install_ok(&["claude-code", "--remove"]);

    assert_eq!(snapshot(&agent.profile()), empty);
}

/// A `skills` directory that links elsewhere, as a dotfiles checkout
/// keeps it, holds the skill and outlives its removal.
#[test]
fn remove_keeps_a_skills_directory_that_is_a_symlink() {
    let agent = Agent::new();
    let elsewhere = agent.home.path().join("dotfiles-skills");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, agent.profile().join("skills")).unwrap();
    agent.install_ok(&["claude-code"]);
    assert!(elsewhere.join("trurlic-protocol/SKILL.md").is_file());

    agent.install_ok(&["claude-code", "--remove"]);

    assert_eq!(
        fs::read_link(agent.profile().join("skills")).unwrap(),
        elsewhere
    );
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn remove_refuses_an_mcp_entry_of_the_owner_s_and_removes_nothing() {
    let agent = Agent::new();
    agent.install_ok(&["claude-code"]);
    fs::write(agent.entry(), "/opt/elsewhere/trurlic\n").unwrap();
    let before = snapshot(&agent.profile());

    let stderr = agent.install_refused(&["claude-code", "--remove"]);

    assert!(
        stderr.contains("claude mcp remove trurlic -s user"),
        "{stderr}"
    );
    assert_eq!(snapshot(&agent.profile()), before);
}

#[test]
fn install_with_no_client_and_no_project_is_refused_with_its_usage() {
    let agent = Agent::new();

    let output = agent.install(&[]);

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage: trurlic install"), "{stderr}");
    assert_eq!(agent.calls(), "");
}

#[test]
fn project_with_no_client_writes_the_block_into_a_new_agents_md() {
    let project = Project::shared();

    trurlic_ok(project.path(), &["install", "--project"]);

    let written = fs::read_to_string(project.path().join("AGENTS.md")).unwrap();
    assert_golden("install_block.md", &written);
}

#[test]
fn claude_code_project_writes_the_block_into_claude_md_and_nothing_else() {
    let agent = Agent::new();
    let project = Project::shared();
    let profile = snapshot(&agent.profile());

    let output = agent
        .command(project.path(), &["claude-code", "--project"])
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    let written = fs::read_to_string(project.path().join("CLAUDE.md")).unwrap();
    assert_golden("install_block.md", &written);
    assert!(!project.path().join("AGENTS.md").exists());
    assert_eq!(snapshot(&agent.profile()), profile);
    assert_eq!(agent.calls(), "");
}

#[test]
fn project_from_a_subdirectory_writes_at_the_code_root() {
    let project = Project::shared();
    project.source("src/lib.rs", "");

    trurlic_ok(&project.path().join("src"), &["install", "--project"]);

    assert!(project.path().join("AGENTS.md").is_file());
    assert!(!project.path().join("src/AGENTS.md").exists());
}

#[test]
fn remove_project_removes_the_block_and_keeps_every_other_byte() {
    let project = Project::shared();
    let agents = project.path().join("AGENTS.md");
    let owned = "# Intro\r\n\r\nText of the owner's.\r\n";
    fs::write(&agents, owned).unwrap();
    trurlic_ok(project.path(), &["install", "--project"]);

    trurlic_ok(project.path(), &["install", "--project", "--remove"]);

    assert_eq!(fs::read_to_string(&agents).unwrap(), owned);
}

#[test]
fn malformed_markers_are_refused_and_the_file_kept() {
    let project = Project::shared();
    let agents = project.path().join("AGENTS.md");
    trurlic_ok(project.path(), &["install", "--project"]);
    let block = fs::read_to_string(&agents).unwrap();
    let cut = format!("# Intro\n{}\nrule\n", block.lines().next().unwrap());
    fs::write(&agents, &cut).unwrap();

    let stderr = trurlic_refused(project.path(), &["install", "--project"]);

    assert!(
        stderr.contains("the trurlic-protocol markers are begin lines [2] and end lines []"),
        "{stderr}"
    );
    assert_eq!(fs::read_to_string(&agents).unwrap(), cut);
}

/// A local scope entry of the project install is called from is out of
/// view: `claude` runs in the profile directory.
#[test]
fn a_local_scope_entry_of_the_calling_project_hides_nothing() {
    let agent = Agent::new();
    let project = agent.home.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join(".local-entry"), "/opt/local/trurlic\n").unwrap();
    let run = |args: &[&str]| {
        let output = agent.command(&project, args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
    };

    run(&["claude-code"]);
    run(&["claude-code"]);
    run(&["claude-code", "--remove"]);

    assert!(!agent.entry().exists());
    assert!(!agent.skill().exists());
}

#[test]
fn a_get_that_fails_for_another_reason_refuses_remove_and_keeps_the_skill() {
    let agent = Agent::new();
    agent.install_ok(&["claude-code"]);

    let output = agent
        .command(agent.home.path(), &["claude-code", "--remove"])
        .env("FAKE_GET_FAILS", "config file corrupt")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("`claude mcp get` failed: config file corrupt"),
        "{stderr}"
    );
    assert!(agent.skill().is_file());
    assert!(agent.entry().is_file());
}

/// The skill is written before the entry is added, so a skill that
/// cannot be written leaves no entry behind.
#[test]
fn a_skill_that_cannot_be_written_registers_no_entry() {
    let agent = Agent::new();
    std::os::unix::fs::symlink(
        agent.home.path().join("gone"),
        agent.profile().join("skills"),
    )
    .unwrap();

    agent.install_refused(&["claude-code"]);

    assert!(!agent.entry().exists());
    assert!(!agent.calls().contains("mcp add"), "{}", agent.calls());
}

#[test]
fn a_failed_add_says_the_skill_is_written_and_the_entry_is_not() {
    let agent = Agent::new();

    let output = agent
        .command(agent.home.path(), &["claude-code"])
        .env("FAKE_ADD_FAILS", "scope refused")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let said = format!(
        "not registered while {} is written: scope refused",
        agent.skill().display()
    );
    assert!(stderr.contains(&said), "{stderr}");
    assert!(agent.skill().is_file());
}

#[test]
fn remove_without_the_claude_cli_removes_the_skill_and_says_the_entry_is_unchecked() {
    let agent = Agent::new();
    agent.install_ok(&["claude-code"]);

    let output = agent
        .command(agent.home.path(), &["claude-code", "--remove"])
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("the MCP server trurlic is not checked"),
        "{stdout}"
    );
    assert!(!agent.skill().exists());
}

#[test]
fn an_empty_home_is_refused_and_nothing_is_written_under_the_calling_directory() {
    let agent = Agent::new();

    let output = agent
        .command(agent.home.path(), &["claude-code"])
        .env("HOME", "")
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            ": the home directory or Claude Code's configuration directory is not an absolute path"
        ),
        "{stderr}"
    );
    assert!(!agent.home.path().join(".claude").exists());
}

#[test]
fn an_instruction_file_the_block_would_take_past_the_cap_is_refused_and_kept() {
    let project = Project::shared();
    let agents = project.path().join("AGENTS.md");
    let full = "a".repeat((1 << 20) - 1) + "\n";
    fs::write(&agents, &full).unwrap();

    let stderr = trurlic_refused(project.path(), &["install", "--project"]);

    assert!(
        stderr.contains("would hold more than the 1048576 bytes"),
        "{stderr}"
    );
    assert_eq!(fs::read_to_string(&agents).unwrap(), full);
}

#[test]
fn a_claude_md_linking_to_agents_md_is_refused_naming_install_project() {
    let project = Project::shared();
    fs::write(project.path().join("AGENTS.md"), "# Agents\n").unwrap();
    std::os::unix::fs::symlink("AGENTS.md", project.path().join("CLAUDE.md")).unwrap();

    let stderr = trurlic_refused(project.path(), &["install", "claude-code", "--project"]);

    assert!(
        stderr.contains("`trurlic install --project` writes the block there"),
        "{stderr}"
    );
}

/// An entry of another scope that wins in the home directory hides the
/// user scope's from `claude mcp get`: install and `--remove` refuse, and
/// neither writes nor removes anything.
#[test]
fn an_entry_of_another_scope_in_the_home_directory_is_refused_and_nothing_changes() {
    let agent = Agent::new();
    agent.install_ok(&["claude-code"]);
    fs::write(
        agent.home.path().join(".local-entry"),
        "/opt/local/trurlic\n",
    )
    .unwrap();
    let before = snapshot(&agent.profile());

    let removed = agent.install_refused(&["claude-code", "--remove"]);
    let installed = agent.install_refused(&["claude-code"]);

    for stderr in [removed, installed] {
        assert!(stderr.contains("shows the scope \"Local config (private to you in this project)\", which hides the user scope's entry"), "{stderr}");
        assert!(
            stderr.contains("run `claude mcp remove trurlic -s local` in the home directory"),
            "{stderr}"
        );
    }
    assert_eq!(snapshot(&agent.profile()), before);
}

/// A refusal leaves no profile directory behind, which install makes only
/// to write the skill.
#[test]
fn a_refusal_makes_no_profile_directory() {
    let agent = Agent::new();
    fs::remove_dir(agent.profile()).unwrap();
    fs::write(
        agent.home.path().join(".local-entry"),
        "/opt/local/trurlic\n",
    )
    .unwrap();

    agent.install_refused(&["claude-code"]);

    assert!(!agent.profile().exists());
}

/// With no profile directory the user scope's entry is still checked:
/// under Claude Code's default layout it lives in `~/.claude.json`.
#[test]
fn remove_with_no_profile_directory_checks_the_entry() {
    let agent = Agent::new();
    fs::remove_dir(agent.profile()).unwrap();

    agent.install_ok(&["claude-code", "--remove"]);

    assert_eq!(agent.calls(), "mcp get trurlic\n");
}

#[test]
fn an_agents_md_linking_to_claude_md_is_refused_naming_install_claude_code_project() {
    let project = Project::shared();
    fs::write(project.path().join("CLAUDE.md"), "# Claude\n").unwrap();
    std::os::unix::fs::symlink("CLAUDE.md", project.path().join("AGENTS.md")).unwrap();

    let stderr = trurlic_refused(project.path(), &["install", "--project"]);

    assert!(
        stderr.contains("`trurlic install claude-code --project` writes the block there"),
        "{stderr}"
    );
}

#[test]
fn a_home_that_is_no_directory_is_refused_by_install_and_remove() {
    let agent = Agent::new();
    let absent = agent.home.path().join("absent");

    for args in [&["claude-code"][..], &["claude-code", "--remove"]] {
        let output = agent
            .command(agent.home.path(), args)
            .env("HOME", &absent)
            .output()
            .unwrap();

        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let said = format!("{}: HOME is not a directory", absent.display());
        assert!(stderr.contains(&said), "{stderr}");
    }
    assert_eq!(agent.calls(), "");
}
