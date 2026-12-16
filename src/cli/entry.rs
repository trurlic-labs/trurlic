//! The command line as one parse: the families of commands it names, each
//! run, and the exit status a finished command gives.

use std::fmt::Display;
use std::process::ExitCode;

use clap::{ArgMatches, CommandFactory, FromArgMatches, Parser, Subcommand};

use crate::commands;
use crate::console::diag;
use crate::store::visible_lines;
use crate::tools::ToolError;

use super::install::{InstallCommand, run_install};
use super::project::{ProjectCommand, run};
use super::spoken::spoken;
use super::tool::{ToolCommand, run_tool};

#[derive(Parser, Debug)]
#[command(
    name = "trurlic",
    version,
    propagate_version = true,
    disable_help_subcommand = true,
    about = "Structured architectural decisions that constrain AI code generation.",
    long_about = "Trurlic captures architectural decisions and serves them to AI coding agents\n\
                  via MCP.\n\n\
                  Start with `trurlic init --placement tracked`, then record decisions\n\
                  with `trurlic apply <file>` or the `apply` tool, and run `trurlic check`."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    #[command(flatten)]
    Project(ProjectCommand),

    #[command(flatten)]
    Tool(ToolCommand),

    /// Deliver the protocol and the MCP server to an agent: for Claude
    /// Code, the MCP entry and the skills `trurlic-protocol` and
    /// `trurlic-design` of your user; with `--project`, the protocol as a
    /// marked block of the project's instruction file; with `--git-hook`,
    /// the commit gate as the repository's git hooks.
    Install(InstallCommand),

    /// What the git hooks `trurlic install --git-hook` writes run.
    #[command(subcommand, hide = true)]
    Hook(HookCommand),
}

/// The git hooks `trurlic install --git-hook` writes, each by the name git
/// runs it as.
#[derive(Subcommand, Debug)]
enum HookCommand {
    /// The commit gate: judge the commit the index stages by the
    /// decisions, and refuse it where `[hooks] commit = "block"`.
    PreCommit,
}

/// Parse the arguments and run the command, reporting a failure on stderr,
/// a tool twin's in the words of its flags.
pub fn main() -> ExitCode {
    let matches = Cli::command().get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    match cli.command {
        Command::Project(command) => report(run(command)),
        Command::Tool(command) => {
            report(run_tool(command).map_err(|refusal| worded(&refusal, &matches)))
        }
        Command::Install(install) => report(run_install(&install)),
        Command::Hook(HookCommand::PreCommit) => commands::pre_commit(),
    }
}

/// `refusal`, of the tool twin `matches` names, as its line words it
/// ([`spoken`]); the refusal of a batch `apply` read as it is, as it names
/// a place in the batch file, which holds the tool's own arguments.
fn worded(refusal: &ToolError, matches: &ArgMatches) -> String {
    let cli = Cli::command();
    let twin = matches.subcommand().filter(|&(name, _)| name != "apply");
    let command = twin.and_then(|(name, given)| Some((cli.find_subcommand(name)?, given)));
    match command {
        Some((command, given)) => spoken(refusal, command, given),
        None => refusal.to_string(),
    }
}

/// The exit status of a finished command, its error printed on stderr. Every
/// command's error type goes through here, so all fail with status 1 and
/// `error: <message>`, each line shown as a terminal may print it: a
/// message quotes paths and node files, a parse error their lines.
fn report(outcome: std::result::Result<(), impl Display>) -> ExitCode {
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            diag!("error: {}", visible_lines(&e.to_string()));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::Cli;
    use crate::commands::code_spans;

    #[test]
    fn apply_requires_a_batch_or_schema_and_refuses_batch_arguments_with_schema() {
        use clap::error::ErrorKind;

        for (args, kind) in [
            (vec![], ErrorKind::MissingRequiredArgument),
            (vec!["--schema", "-"], ErrorKind::ArgumentConflict),
            (vec!["--schema", "--json"], ErrorKind::ArgumentConflict),
        ] {
            let parsed = Cli::try_parse_from(["trurlic", "apply"].into_iter().chain(args));

            assert_eq!(parsed.unwrap_err().kind(), kind);
        }
    }

    /// Every command the protocol tells an agent to run parses, each
    /// placeholder such as `<file>` filled, so a command renamed or a flag
    /// dropped fails here until the protocol follows.
    #[test]
    fn every_command_the_protocol_names_parses() {
        let commands = code_spans()
            .into_iter()
            .filter(|span| span.starts_with("trurlic "));
        for command in commands {
            let words = command.split_whitespace();
            let filled = words.map(|word| if word.starts_with('<') { "x" } else { word });

            let parsed = Cli::try_parse_from(filled);

            assert!(parsed.is_ok(), "{command}: {}", parsed.unwrap_err());
        }
    }
}
