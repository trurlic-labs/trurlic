use std::fmt::Display;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::builder::PossibleValuesParser;
use clap::{Parser, Subcommand};

use crate::console::diag;
use crate::store::{Placement, visible_lines};
use crate::tools::{self, ToolError};
use crate::{Error, Result, commands};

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

/// The scope `trurlic install` writes, named by a client, `--project` or
/// both, or by `--git-hook` alone, and whether it removes instead.
#[derive(clap::Args, Debug)]
#[command(group(clap::ArgGroup::new("scope").args(["client", "project", "git_hook"]).required(true).multiple(true)))]
struct InstallCommand {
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
    fn scope(&self) -> commands::Scope {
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

/// The agents `install` delivers to.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum Client {
    /// Claude Code: the MCP entry through `claude mcp add`, a skill and
    /// `CLAUDE.md`
    ClaudeCode,
}

/// The commands that act on the project's `.trurlic/`, found from the
/// working directory.
#[derive(Subcommand, Debug)]
enum ProjectCommand {
    /// Initialize a new `.trurlic/` directory in the current project.
    Init {
        /// Whether the project's git versions `.trurlic/` (`tracked`) or
        /// `.trurlic/` stays out of it (`shared`).
        #[arg(long, value_enum)]
        placement: PlacementArg,
    },

    /// Start the MCP server for AI coding agent integration.
    Serve,

    /// Serve the owner's page on 127.0.0.1 and print its address; Ctrl-C
    /// stops it.
    Ui {
        /// The port to serve on; 0 for one the system picks.
        #[arg(long, default_value_t = commands::DEFAULT_PORT)]
        port: u16,
    },

    /// Rewrite every file of `.trurlic/` that is not in canonical form.
    Fmt,

    /// Migrate `.trurlic/` to the current format version.
    Migrate {
        /// Show what would change without writing.
        #[arg(long)]
        dry_run: bool,

        /// The placement to write: `tracked` when the project's git
        /// versions `.trurlic/`, `shared` when it stays out of it. Without
        /// it, git tells: `tracked` when it tracks every file of
        /// `.trurlic/`, `shared` when it tracks none.
        #[arg(long, value_enum)]
        placement: Option<PlacementArg>,
    },
}

/// The commands that run a tool's own code on the project's graph and
/// print its result, `--json` as the tool returns it: the CLI twins of the
/// MCP tools; `map`, a tool no MCP client lists; and `check`, whose result
/// no tool returns.
#[derive(Subcommand, Debug)]
enum ToolCommand {
    /// Print, as JSON, the decisions that bind files, or those of one
    /// component, those that ask the owner first first, paged within the
    /// result budget.
    Brief(BriefCommand),

    /// Apply a batch of ops to the graph, all or none, in one commit.
    ///
    /// The file holds the JSON object the `apply` tool takes: `ops`, and an
    /// optional `origin`.
    Apply {
        /// The batch file, or `-` for stdin.
        file: PathBuf,

        /// Print the tool's JSON result instead of a line per op.
        #[arg(long)]
        json: bool,
    },

    /// Put what waits for your answer to you, form by form, and write
    /// your answers: the one way the tools accept a decision.
    ///
    /// It needs a terminal on stdin and stdout, and is refused without
    /// one, so an ordinary call from a script or an agent's shell does not
    /// accept by mistake; `trurlic ui` answers on a page.
    Accept {
        /// The decisions to ask about, by name.
        #[arg(required_unless_present = "origin", conflicts_with = "origin")]
        names: Vec<String>,

        /// Ask about every decision waiting under this origin, the change
        /// that proposed them.
        #[arg(long)]
        origin: Option<String>,

        /// Print the tool's JSON result instead of a line per answer.
        #[arg(long)]
        json: bool,
    },

    /// Show the graph at a glance: counts, issues, history, components;
    /// asked for, the anchor findings, the queue of proposed decisions,
    /// what the decisions' rules find or one decision whole.
    Status {
        /// Show this section alone, with the whole result budget.
        #[arg(long, value_parser = PossibleValuesParser::new(tools::section_names()))]
        section: Option<String>,

        /// Count only the decisions whose origin is this.
        #[arg(long)]
        origin: Option<String>,

        /// With `--section lint`: the quality findings of the decisions
        /// named this or after, where a call whose page ended said to read
        /// on; such a call compares no likely duplicate pair. With
        /// `--section queue`: the queue from this decision on. With
        /// `--section rules`: the decisions named this or after.
        #[arg(long)]
        from: Option<String>,

        /// With `--section decision`, which needs it: the decision to show
        /// whole.
        #[arg(long)]
        name: Option<String>,

        /// Print the tool's JSON result.
        #[arg(long)]
        json: bool,
    },

    /// Print what a change did to the architecture: the decisions whose
    /// code it touched, each with how, its choice and what it rejected,
    /// the rules it breaks, the anchors it leaves unresolved, what it did
    /// to the decisions themselves, those near it and depending on it, and
    /// the changed definitions no decision covers. The change is the work
    /// tree, untracked files included, against where its branch forked
    /// from the main work tree's (`HEAD` itself there). It fails for
    /// nothing it finds: the exit status is 0 unless the review could not
    /// run.
    Review {
        /// Review what the index stages, against `HEAD` or `--base`.
        #[arg(long, conflicts_with = "range")]
        staged: bool,

        /// The commit the work tree or the index is compared with.
        #[arg(long, conflicts_with = "range")]
        base: Option<String>,

        /// Two commits, `from..to`: review `to` against `from`.
        #[arg(long)]
        range: Option<String>,

        /// Narrow the accepted decisions changed, the interdiff and the
        /// queue to this origin; under `shared` with no `--since`, read the
        /// interdiff from the graph's commits of this origin.
        #[arg(long)]
        origin: Option<String>,

        /// Under `shared`: the commit of the graph's history the interdiff
        /// starts after, by default the last `accept`'s.
        #[arg(long)]
        since: Option<String>,

        /// Show this section alone, with the whole result budget.
        #[arg(long, value_parser = PossibleValuesParser::new(tools::review_sections()))]
        section: Option<String>,

        /// With `--section`: the position of the first item to list, a
        /// page's `next`.
        #[arg(long, value_name = "N", requires = "section")]
        from_position: Option<usize>,

        /// With `--section hunks`, which needs it: the changed file whose
        /// hunks to show.
        #[arg(long)]
        path: Option<String>,

        /// Print the tool's JSON result.
        #[arg(long)]
        json: bool,

        /// With `--json`: every item of every section, past the result
        /// budget, for a renderer.
        #[arg(long, requires = "json")]
        full: bool,

        /// Review only the changes at or under these paths, relative to
        /// the code root.
        paths: Vec<String>,
    },

    /// Validate `.trurlic/`, its placement in git, its anchors in the code
    /// and the rules its decisions hold, and report each file not in
    /// canonical form.
    Check {
        /// Print the whole verdict as JSON, paged within the result budget:
        /// each item in the part it belongs to, the counts by severity and
        /// the exit status.
        #[arg(long)]
        json: bool,

        /// The position of the first item to list: a JSON page's `next`.
        #[arg(long, value_name = "N", requires = "json")]
        from_position: Option<usize>,

        /// With `--json`, which it needs: the anchor findings of this one
        /// decision alone, with their severity and repair and the prompt
        /// that applies those repairs, and nothing else of the verdict.
        /// It fails when one of them is an error.
        #[arg(
            long,
            value_name = "NAME",
            requires = "json",
            conflicts_with = "from_position"
        )]
        decision: Option<String>,
    },

    /// Print the code tree as JSON: one level, the nodes one node holds
    /// with the lines, definitions and decisions in and under each and the
    /// imports between them; with `--decisions`, the decisions at and under
    /// a node; with `--frame`, one file; with `--search`, the nodes and
    /// definitions a text finds.
    Map(MapCommand),
}

/// The paths or component of `trurlic brief`, its depth and where its
/// page starts.
#[derive(clap::Args, Debug)]
struct BriefCommand {
    /// Paths relative to the code root, which need not exist: the
    /// decisions anchored at a symbol in each, at it, and at each
    /// directory above it.
    files: Vec<String>,

    /// The component whose decisions to print, `project` for the
    /// project-wide rules, in place of files.
    #[arg(long)]
    component: Option<String>,

    /// How much of each decision to print: its choice, or its reason
    /// and alternatives too.
    #[arg(long, value_parser = PossibleValuesParser::new(tools::depth_names()))]
    depth: Option<String>,

    /// The position of the first decision to list: a page's `next`.
    #[arg(long, value_name = "N")]
    from_position: Option<usize>,

    /// Print the tool's JSON result, the one form `brief` prints.
    #[arg(long, required = true)]
    json: bool,
}

impl BriefCommand {
    fn flags(&self) -> commands::BriefFlags<'_> {
        commands::BriefFlags {
            files: &self.files,
            component: self.component.as_deref(),
            depth: self.depth.as_deref(),
            from_position: self.from_position,
        }
    }
}

/// The argument and flags of `trurlic map`: one unit, a level, a node's
/// decisions, a frame or a search, and where its page starts.
#[derive(clap::Args, Debug)]
#[command(group(clap::ArgGroup::new("item_unit").args(["decisions", "frame", "search"])))]
struct MapCommand {
    /// The address of the node whose children, or with `--decisions`
    /// decisions, to list: its path from the code root, as a level gives
    /// it, `.` for the code root, which is listed without it.
    #[arg(conflicts_with_all = ["frame", "search"])]
    node: Option<String>,

    /// The decisions anchored at or under the node, each with its choice
    /// and the children it lies in; every decision without a node.
    #[arg(long, conflicts_with_all = ["frame", "search"])]
    decisions: bool,

    /// The address of a file node, its path from the code root, as a level
    /// gives it: its frame, its lines, definitions and the decisions on each
    /// line range.
    #[arg(long, value_name = "ADDRESS", conflicts_with = "search")]
    frame: Option<String>,

    /// A text to find in the names and paths of the tree's nodes and
    /// definitions.
    #[arg(long, value_name = "QUERY")]
    search: Option<String>,

    /// The address of the first child of a level to list: a level page's
    /// `next`.
    #[arg(long, value_name = "ADDRESS", conflicts_with = "item_unit")]
    from: Option<String>,

    /// The position of the first item of a node's decisions, a frame or a
    /// search to list: such a page's `next`.
    #[arg(long, value_name = "N", requires = "item_unit")]
    from_position: Option<usize>,

    /// Print the tool's JSON result, the one form `map` prints.
    #[arg(long, required = true)]
    json: bool,
}

impl MapCommand {
    /// The unit these name, with where its page starts: clap admits
    /// `--from` with a level alone and `--from-position` with a node's
    /// decisions, a frame or a search alone.
    fn unit(&self) -> commands::MapUnit<'_> {
        let from = self.from_position;
        let node = self.node.as_deref();
        match (self.frame.as_deref(), self.search.as_deref()) {
            (Some(file), _) => commands::MapUnit::Frame { file, from },
            (None, Some(query)) => commands::MapUnit::Search { query, from },
            (None, None) if self.decisions => commands::MapUnit::Decisions { node, from },
            (None, None) => commands::MapUnit::Level {
                node,
                from: self.from.as_deref(),
            },
        }
    }
}

/// Where the graph is versioned, as `init` and `migrate` take it.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum PlacementArg {
    /// The project's git versions `.trurlic/`.
    Tracked,
    /// `.trurlic/` stays out of the project's git.
    Shared,
}

impl From<PlacementArg> for Placement {
    fn from(placement: PlacementArg) -> Self {
        match placement {
            PlacementArg::Tracked => Self::Tracked,
            PlacementArg::Shared => Self::Shared,
        }
    }
}

/// Parse the arguments and run the command, reporting a failure on stderr.
pub fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Project(command) => report(run(command)),
        Command::Tool(command) => report(run_tool(command)),
        Command::Install(install) => report(run_install(&install)),
        Command::Hook(HookCommand::PreCommit) => commands::pre_commit(),
    }
}

fn run_install(install: &InstallCommand) -> std::result::Result<(), commands::InstallError> {
    let cwd = std::env::current_dir().map_err(Error::system("read the working directory"))?;
    if install.remove {
        commands::uninstall(&cwd, install.scope())
    } else {
        commands::install(&cwd, install.scope())
    }
}

fn run_tool(command: ToolCommand) -> std::result::Result<(), ToolError> {
    let cwd = std::env::current_dir().map_err(Error::system("read the working directory"))?;
    let format = |json: bool| {
        if json {
            commands::Format::Json
        } else {
            commands::Format::Text
        }
    };
    match command {
        // `--json` is required: the JSON is the one form `brief` prints.
        ToolCommand::Brief(brief) => commands::brief(&cwd, brief.flags()),
        ToolCommand::Review {
            staged,
            base,
            range,
            origin,
            since,
            section,
            from_position,
            path,
            json,
            full,
            paths,
        } => commands::review(
            &cwd,
            commands::ReviewFlags {
                staged,
                base: base.as_deref(),
                range: range.as_deref(),
                origin: origin.as_deref(),
                since: since.as_deref(),
                section: section.as_deref(),
                from_position,
                path: path.as_deref(),
                paths: &paths,
            },
            match full {
                true => commands::ReviewFormat::Full,
                false => commands::ReviewFormat::Fitted(format(json)),
            },
        ),
        ToolCommand::Apply { file, json } => commands::apply(&cwd, &file, format(json)),
        ToolCommand::Accept {
            names,
            origin,
            json,
        } => commands::accept(&cwd, &names, origin.as_deref(), format(json)),
        ToolCommand::Status {
            section,
            origin,
            from,
            name,
            json,
        } => commands::status(
            &cwd,
            commands::StatusFlags {
                section: section.as_deref(),
                origin: origin.as_deref(),
                from: from.as_deref(),
                name: name.as_deref(),
            },
            format(json),
        ),
        ToolCommand::Check {
            decision: Some(name),
            ..
        } => commands::check_decision(&cwd, &name),
        ToolCommand::Check {
            json,
            from_position,
            decision: None,
        } => commands::check(&cwd, format(json), from_position),
        // `--json` is required: the JSON is the one form `map` prints.
        ToolCommand::Map(map) => commands::map(&cwd, map.unit()),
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

fn run(command: ProjectCommand) -> Result<()> {
    let cwd = std::env::current_dir().map_err(Error::system("read the working directory"))?;
    match command {
        ProjectCommand::Init { placement } => commands::init(&cwd, placement.into()),
        ProjectCommand::Serve => commands::serve(&cwd),
        ProjectCommand::Ui { port } => commands::ui(&cwd, port),
        ProjectCommand::Fmt => commands::fmt(&cwd),
        ProjectCommand::Migrate { dry_run, placement } => {
            let mode = if dry_run {
                commands::DryRun::Yes
            } else {
                commands::DryRun::No
            };
            commands::migrate(&cwd, mode, placement.map(Placement::from))
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::Cli;
    use crate::commands::code_spans;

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
