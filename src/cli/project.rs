//! The commands that act on the project's `.trurlic/`: their arguments,
//! the placement `init` and `migrate` take, and their run.

use clap::Subcommand;

use crate::store::Placement;
use crate::{Error, Result, commands};

/// The commands that act on the project's `.trurlic/`, found from the
/// working directory.
#[derive(Subcommand, Debug)]
pub(super) enum ProjectCommand {
    /// Create an empty `.trurlic/` graph in the current directory.
    ///
    /// Run this in the project root. With `tracked`, run `git add .trurlic`
    /// before `trurlic check` and commit the graph with the project.
    /// With `shared`, the graph keeps its own history. In a git repository
    /// create it at the top of the main worktree for all worktrees to use.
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

/// Where the graph is versioned, as `init` and `migrate` take it.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub(super) enum PlacementArg {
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

/// Run the command on the project found from the working directory.
pub(super) fn run(command: ProjectCommand) -> Result<()> {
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
