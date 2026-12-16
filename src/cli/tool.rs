//! The tool twins on the command line: the arguments of each command that
//! runs a tool's own code on the project's graph, and its run.

use std::path::PathBuf;

use clap::Subcommand;
use clap::builder::PossibleValuesParser;

use crate::tools::{self, ToolError};
use crate::{Error, commands};

/// The commands that run a tool's own code on the project's graph and
/// print its result, `--json` as the tool returns it: the CLI twins of the
/// MCP tools; `map`, a tool no MCP client lists; and `check`, whose result
/// no tool returns.
#[derive(Subcommand, Debug)]
pub(super) enum ToolCommand {
    /// List decisions for files or one component in pages of JSON,
    /// starting with those that ask the owner first.
    Brief(BriefCommand),

    /// Apply a batch of ops to the graph, all or none, in one commit.
    ///
    /// The file holds the JSON object the `apply` tool takes: `ops`, and an
    /// optional `origin`.
    #[command(group(clap::ArgGroup::new("batch").args(["file", "schema"]).required(true)))]
    Apply {
        /// The batch file, or `-` for stdin.
        file: Option<PathBuf>,

        /// Print the batch's JSON Schema without reading a batch or a graph.
        #[arg(long, conflicts_with = "json")]
        schema: bool,

        /// Print the tool's JSON result instead of a line per op.
        #[arg(long)]
        json: bool,
    },

    /// Put what waits for your answer to you, form by form, and write
    /// your answers: the one way the tools accept a decision.
    ///
    /// It needs a terminal on stdin and stdout, and is refused without
    /// one, so an ordinary call from a script or an agent's shell does not
    /// accept by mistake; `trurlic ui` answers on a page. Names or an origin
    /// under which nothing waits are refused.
    #[command(group(clap::ArgGroup::new("asked").args(["names", "origin"]).required(true)))]
    Accept {
        /// The decisions to ask about, by name.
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

        /// Narrow to this origin, in the graph as it stands: the counts and
        /// findings to the decisions whose `origin`, the change that last
        /// wrote their text, is this; the queue and the accepted decisions
        /// changed to what waits for the owner under it, a removal under its
        /// own, as `accept` asks it. `review --origin` lists what the
        /// change did instead.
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

        /// Narrow to the change of this origin. The interdiff: under
        /// `shared` with no `--since`, every revision of the graph's commits
        /// of this origin; else the revisions the side after records it
        /// for, a decision added or whose text changed with this `origin`
        /// and a removal proposed under it (a deleted file and a change of
        /// name, anchors, edges, component or status alone record none).
        /// The accepted decisions changed: what waits under it, and every
        /// deleted file and acceptance, as none records an origin; under
        /// `shared` with no `--since`, the origin's commits hold no hand
        /// edit. The queue: what waits under it, as `accept` and `status`
        /// read the queue.
        #[arg(long)]
        origin: Option<String>,

        /// Under `shared`: the commit of the graph's history the interdiff
        /// starts after, by default the last `accept`'s, or the first commit's
        /// before any.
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
        /// hunks to show, relative to the working directory.
        #[arg(long)]
        path: Option<PathBuf>,

        /// Print the tool's JSON result.
        #[arg(long)]
        json: bool,

        /// With `--json`: every item of every section, past the result
        /// budget, for a renderer.
        #[arg(long, requires = "json")]
        full: bool,

        /// Review only the changes at or under these paths, relative to
        /// the working directory.
        paths: Vec<PathBuf>,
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

        /// The anchor findings of this one decision alone, as JSON, with
        /// their severity and repair and the prompt that applies those
        /// repairs, and nothing else of the verdict. It fails when one of
        /// them is an error.
        #[arg(long, value_name = "NAME", conflicts_with = "from_position")]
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
pub(super) struct BriefCommand {
    /// Paths relative to the working directory, or absolute under the
    /// code root, which need not exist: the decisions anchored at a symbol
    /// in each, at it, and at each directory above it; `file::symbol`
    /// names its file.
    files: Vec<PathBuf>,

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

    /// Print the tool's JSON result: the one form `brief` prints, with
    /// the flag or without it.
    #[arg(long)]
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
#[command(group(clap::ArgGroup::new("item_unit").args(["decisions", "file", "query"])))]
pub(super) struct MapCommand {
    /// The node whose children, or with `--decisions` decisions, to list:
    /// its path relative to the working directory, `.` for it. Without it,
    /// the code root's children, or every decision.
    #[arg(conflicts_with_all = ["file", "query"])]
    node: Option<PathBuf>,

    /// The decisions anchored at or under the node, each with its choice
    /// and the children it lies in; every decision without a node.
    #[arg(long, conflicts_with_all = ["file", "query"])]
    decisions: bool,

    /// A file node, its path relative to the working directory: its
    /// frame, its lines, definitions and the decisions on each line range.
    #[arg(
        id = "file",
        long = "frame",
        value_name = "ADDRESS",
        conflicts_with = "query"
    )]
    frame: Option<PathBuf>,

    /// A text to find in the names and paths of the tree's nodes and
    /// definitions.
    #[arg(id = "query", long = "search", value_name = "QUERY")]
    search: Option<String>,

    /// The address of the first child of a level to list: a level page's
    /// `next`.
    #[arg(long, value_name = "ADDRESS", conflicts_with = "item_unit")]
    from: Option<String>,

    /// The position of the first item of a node's decisions, a frame or a
    /// search to list: such a page's `next`.
    #[arg(long, value_name = "N", requires = "item_unit")]
    from_position: Option<usize>,

    /// Print the tool's JSON result: the one form `map` prints, with the
    /// flag or without it.
    #[arg(long)]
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

/// Run the tool twin on the project found from the working directory.
pub(super) fn run_tool(command: ToolCommand) -> std::result::Result<(), ToolError> {
    let cwd = std::env::current_dir().map_err(Error::system("read the working directory"))?;
    let format = |json: bool| {
        if json {
            commands::Format::Json
        } else {
            commands::Format::Text
        }
    };
    match command {
        // JSON is the one form `brief` prints, with `--json` or without.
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
        // The required group admits no missing file except with --schema.
        ToolCommand::Apply { file: None, .. } => Ok(commands::apply_schema()?),
        ToolCommand::Apply {
            file: Some(file),
            json,
            ..
        } => commands::apply(&cwd, &file, format(json)),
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
        // JSON is the one form `map` prints, with `--json` or without.
        ToolCommand::Map(map) => commands::map(&cwd, map.unit()),
    }
}
