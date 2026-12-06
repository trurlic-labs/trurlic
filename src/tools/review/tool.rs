//! The `review` tool: its spec, its arguments, and the handler that reads
//! a change through `sources`, judges it through `review` and lists each
//! section's items.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value};

use crate::Error;
use crate::discovery::discover;
use crate::lint::rules::{DecisionRules, RuleResult};
use crate::review::{self, AcceptedChange, AcceptedKind, Change, GraphSides};
use crate::sources::{self, ChangeFacts, ChangeSources, Compare, Written};
use crate::store::limits::MAX_ORIGIN_BYTES;
use crate::store::{Decision, GraphRange, Placement, ProjectState, Reached, Store};
use crate::tools::message::Message;
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{AnchorPath, Bool, Choice, List, Position, Text};
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields, parsed_under};
use crate::tools::status::RulesItem;

use super::fit::{Fit, Items, Judged, fitted_report};
use super::items::{
    Restorer, accepted_item, anchor_items, coverage_counts, coverage_items, decision_items,
    file_item, hunk_items, revision_item,
};
use super::report::{AcceptedItem, Report, RevisionItem, Summary};

pub(crate) static REVIEW: ToolSpec<ReviewArgs, Report> = ToolSpec {
    name: "review",
    title: "Review",
    description: DESCRIPTION,
    destructive: Destructive::No,
    access: Access::ReadSide(review),
};

const DESCRIPTION: &str = "What a change did to the architecture: run it before handing a change \
over. The change is the work tree against where its branch forked from the main work tree's (HEAD \
itself there), untracked files included; `staged` the index against HEAD; `base` another base; \
`range` `a..b` two commits. `paths` narrows it. Sections: `files`, the changed paths; `rules`, \
each decision whose rule the side after breaks or leaves undecided (as `status` section `rules` \
judges); `anchors`, the anchor findings on the changed paths as `check` gives them; `touched`, \
each decision whose code the change touched (a symbol anchor's definitions, or its proof's test, \
differ between the sides), with what holds it (`held_by`, absent: on trust), its choice and what \
it rejected; `interdiff`, what the change did to the decisions, by `origin`: under `tracked` over \
the change, under `shared` from the graph's history after the last `accept`, else its first \
commit (`since` another commit of it; `origin` alone, that origin's commits); `accepted_changes`, \
each accepted decision the change gave a revision, removal or merge that waits for the owner, or \
deleted, and each it accepted, with its restore; `nearby`, decisions reached by a file or directory \
anchor alone; `dependents`, those depending on a touched one within 2 edges; `coverage`, the \
changed definitions no symbol anchor covers, test code counted apart, and each file with no \
index; `queue`, the owner's queue as `status` counts it. `touched` and `accepted_changes` come \
first, within half the budget, a touched decision too large cut to fit, its lists' entries left \
out counted in `omitted`; the other sections share the rest. A section past the budget gives \
`omitted` and `more`; `section` gives it alone the whole budget, paged by `from_position` from \
`next`, an item no page holds counted in `too_large`. `section: \"hunks\"` with `path`: that \
file's changed lines, each with its runs no decision covers. `origin` narrows `interdiff`, \
`accepted_changes` and `queue`. Writes nothing but the index cache.";

/// The arguments of `review`, and the flags of `trurlic review`.
#[derive(Debug)]
pub(crate) struct ReviewArgs {
    staged: Option<bool>,
    base: Option<String>,
    range: Option<String>,
    paths: Option<Vec<String>>,
    origin: Option<String>,
    since: Option<String>,
    section: Option<Section>,
    from_position: Option<usize>,
    path: Option<String>,
}

impl ReviewArgs {
    /// The file whose hunks the call asks for, where it asks.
    fn hunks(&self) -> Option<&str> {
        let asked = self.section == Some(Section::Hunks);
        self.path.as_deref().filter(|_| asked)
    }
}

/// A section a call can ask for alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Accepted,
    Files,
    Rules,
    Anchors,
    Touched,
    Interdiff,
    Nearby,
    Dependents,
    Coverage,
    Hunks,
}

const SECTIONS: [(&str, Section); 10] = [
    ("accepted_changes", Section::Accepted),
    ("files", Section::Files),
    ("rules", Section::Rules),
    ("anchors", Section::Anchors),
    ("touched", Section::Touched),
    ("interdiff", Section::Interdiff),
    ("nearby", Section::Nearby),
    ("dependents", Section::Dependents),
    ("coverage", Section::Coverage),
    ("hunks", Section::Hunks),
];

/// The names of the sections a call can ask for alone.
pub(crate) fn review_sections() -> impl Iterator<Item = &'static str> {
    SECTIONS.iter().map(|(name, _)| *name)
}

/// The bytes of a revision a call names.
const MAX_REVISION_BYTES: usize = 256;

/// The paths a call narrows the change to, at most.
const MAX_PATHS: usize = 100;

impl Args for ReviewArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let revision = Text {
            max_bytes: MAX_REVISION_BYTES,
        };
        let code_root = fields.code_root();
        let paths = List {
            item: AnchorPath { code_root },
            min_items: 1,
            max_items: MAX_PATHS,
        };
        Self {
            staged: fields.optional(
                "staged",
                "Review what the index stages, against HEAD or `base`.",
                &Bool,
            ),
            base: fields.optional(
                "base",
                "The commit the work tree or the index is compared with, a revision git \
                 resolves.",
                &revision,
            ),
            range: fields.optional(
                "range",
                "Two commits, `from..to`: the change is `to` against `from`.",
                &Text {
                    max_bytes: 2 * MAX_REVISION_BYTES + 2,
                },
            ),
            paths: fields.optional(
                "paths",
                "Review only the changes at or under these paths, relative to the code root or \
                 absolute under it.",
                &paths,
            ),
            origin: fields.optional(
                "origin",
                "Narrow to the change of this origin. `interdiff`: under `shared` with no \
                 `since`, every revision of the graph's commits of this origin; else the \
                 revisions the side after records it for, a decision added or whose text \
                 changed with this `origin` and a removal proposed under it (a deleted file \
                 and a change of name, anchors, edges, component or status alone record \
                 none). `accepted_changes`: what waits under it, and every deleted file and \
                 acceptance, as none records an origin; under `shared` with no `since`, the \
                 origin's commits hold no hand edit. `queue`: what waits under it, as `accept` \
                 and `status` read the queue with this `origin`.",
                &Text {
                    max_bytes: MAX_ORIGIN_BYTES,
                },
            ),
            since: fields.optional(
                "since",
                "Under `shared`: the commit of the graph's history `interdiff` starts after, \
                 a revision of the graph's repository; by default the last `accept`'s, or the \
                 first commit's before any.",
                &revision,
            ),
            section: fields.optional(
                "section",
                "The one section to return, with the whole budget.",
                &Choice { values: &SECTIONS },
            ),
            from_position: fields.optional(
                "from_position",
                "With `section`: the position of the first item to list, a previous call's \
                 `next`.",
                &Position,
            ),
            path: fields.optional(
                "path",
                "With `section: \"hunks\"`, which needs it: the changed file whose hunks to give, \
                 relative to the code root or absolute under it.",
                &AnchorPath { code_root },
            ),
        }
    }
}

fn review(store: &Store, arguments: ReviewArgs) -> Outcome<Report> {
    reviewed(store, arguments, Fit::Budget)
}

/// The whole report of `review` called from `cwd` with the arguments
/// `arguments` gives under the code root, as [`ToolSpec::run_under`] takes
/// them, every item of every section, unfitted: what `trurlic review
/// --json --full` prints for a renderer.
pub(crate) fn full_review(
    cwd: &Path,
    arguments: impl FnOnce(&Path) -> Outcome<Map<String, Value>>,
) -> Outcome<Report> {
    let store = discover(cwd)?;
    let arguments = arguments(store.code_root())?;
    let arguments = parsed_under::<ReviewArgs>(store.code_root(), &arguments)?;
    reviewed(&store, arguments, Fit::Full)
}

/// The change `arguments` name, the `Compare` of its form. Refused: a
/// range beside `staged` or `base`, and a range that is not two commits.
fn compare(arguments: &ReviewArgs) -> Outcome<Compare<'_>> {
    let staged = arguments.staged.unwrap_or(false);
    let base = arguments.base.as_deref();
    match (&arguments.range, staged) {
        (None, false) => Ok(Compare::WorkTree { base }),
        (None, true) => Ok(Compare::Staged { base }),
        (Some(_), true) => Err(not_both("staged")),
        (Some(_), false) if base.is_some() => Err(not_both("base")),
        (Some(range), false) => match range.split_once("..") {
            Some((from, to))
                if !from.is_empty()
                    && !to.is_empty()
                    && !to.starts_with('.')
                    && !to.contains("..") =>
            {
                Ok(Compare::Range { from, to })
            }
            Some(_) | None => Err(ToolError::invalid("range", "a range is `from..to`")),
        },
    }
}

/// The refusal of `range` given beside `other`.
fn not_both(other: &str) -> ToolError {
    let message = Message::from("give ")
        .argument("range")
        .text(" or ")
        .argument(other)
        .text(", not both");
    ToolError::invalid("range", message)
}

/// The report of the change `arguments` name, fitted by `fit`.
fn reviewed(store: &Store, arguments: ReviewArgs, fit: Fit) -> Outcome<Report> {
    checked(&arguments)?;
    let compare = compare(&arguments)?;
    let paths = arguments.paths.as_deref().unwrap_or_default();
    let range = match (arguments.since.as_deref(), arguments.origin.as_deref()) {
        (Some(since), _) => GraphRange::Since(since),
        (None, Some(origin)) => GraphRange::Origin(origin),
        (None, None) => GraphRange::SinceAccept,
    };
    let (facts, sources) = sources::change(store, compare, paths, Some(range))
        .map_err(|error| refused(error, &arguments))?;
    if arguments.since.is_some() && !facts.shared {
        let message = Message::default().argument("since").text(
            " names a commit of a shared graph's history; under `tracked` the change starts the \
             interdiff at its own base",
        );
        return Err(ToolError::invalid("since", message));
    }
    let judged = judged(store, compare, facts, sources, &arguments)?;
    let (section, from) = (arguments.section, arguments.from_position);
    fitted_report(judged, fit, section, from)
}

/// Refused: `section: "hunks"` without `path`, `path` beside another
/// section or none, and `from_position` without the section it pages.
fn checked(arguments: &ReviewArgs) -> Outcome<()> {
    let hunks = || {
        let message = Message::default()
            .argument("path")
            .text(" names the file of ")
            .given("section", "hunks")
            .text(", which needs it");
        ToolError::invalid("path", message)
    };
    match (arguments.section, &arguments.path, arguments.from_position) {
        (Some(Section::Hunks), None, _) => Err(hunks()),
        (Some(Section::Hunks), Some(_), _) | (Some(_), None, _) => Ok(()),
        (Some(_) | None, Some(_), _) => Err(hunks()),
        (None, None, Some(_)) => {
            let message = Message::default()
                .argument("from_position")
                .text(" pages one ")
                .argument("section")
                .text(", a previous page's `next`: give the section");
            Err(ToolError::invalid("from_position", message))
        }
        (None, None, None) => Ok(()),
    }
}

/// `error` as the call's refusal: a revision that names no commit is the
/// argument that names it, `range` where one is given, as `base` is not.
fn refused(error: Error, arguments: &ReviewArgs) -> ToolError {
    let field = match &error {
        Error::UnknownGraphRevision { .. } => "since",
        Error::UnknownRevision { .. } if arguments.range.is_some() => "range",
        Error::UnknownRevision { .. } => "base",
        _ => return ToolError::from(error),
    };
    ToolError::invalid(field, error.to_string())
}

/// The summary and the items of the change `facts` and `sources` read,
/// of `compare`, as `arguments` narrow and page it.
fn judged(
    store: &Store,
    compare: Compare<'_>,
    facts: ChangeFacts,
    mut sources: ChangeSources,
    arguments: &ReviewArgs,
) -> Outcome<Judged> {
    let origin = arguments.origin.as_deref();
    let mut summary = summary(compare, &facts);
    let (state, mut changes) = (facts.state, facts.changes);
    // clone: the decisions on the changed paths borrow them.
    let changed: Vec<String> = changes.keys().cloned().collect();
    let candidates = review::candidates(&state, &changed, &review::submodules(&changes));
    let decisions = on_paths(&candidates);
    let code_paths = review::code_paths(&candidates, &changes);
    let (sides, restored) = sources.sides(store, &decisions, &code_paths)?;
    changes.retain(|path, _| !restored.contains(path));
    (summary.changed, summary.graph_files) = counted(&changes);
    let (accepted, interdiff, recorded) =
        graph_items(store, &state, &facts.graph, origin, facts.shared);
    let touches = review::touched(&candidates, &changes, &sides, &recorded);
    let blank = sources.blank(store, &changes);
    let written = Written {
        changes: &changes,
        lines: &facts.lines,
        blank: &blank,
        candidates: &candidates,
    };
    let side = sources::judged_side(&sides.after, &state, &written, arguments.hunks());
    let found = sources.findings(store, &decisions, &sides.after);
    sources.finish(store);
    let items = Items {
        files: changes
            .iter()
            .map(|(path, change)| file_item(path, change))
            .collect(),
        rules: rules_items(side.rules, &state),
        anchors: anchor_items(&found.findings, &changes),
        coverage: coverage_items(&side.coverage),
        hunks: side.hunks.as_ref().map(hunk_items),
        ..decision_items(&state, &touches, accepted, interdiff, origin)
    };
    Ok(Judged {
        summary,
        items,
        coverage: coverage_counts(side.coverage),
    })
}

/// How many of `changes` are paths of the code, and how many files of
/// the graph.
fn counted(changes: &BTreeMap<String, Change>) -> (usize, usize) {
    let graph_files = changes.values().filter(|change| change.graph).count();
    (changes.len() - graph_files, graph_files)
}

/// The summary of `facts`, a change of `compare`, its paths counted as
/// read before the sides are.
fn summary(compare: Compare<'_>, facts: &ChangeFacts) -> Summary {
    let (changed, graph_files) = counted(&facts.changes);
    Summary {
        compared: match compare {
            Compare::WorkTree { .. } => "work_tree",
            Compare::Staged { .. } => "index",
            Compare::Range { .. } => "range",
        },
        // clone: the summary outlives the facts it reads.
        base: facts.base.clone(),
        at_head: facts.at_head,
        changed,
        graph_files,
        unread_paths: facts.unread,
        interdiff_read: facts.graph_read,
        // clone: the summary outlives the facts it reads.
        interdiff_cause: facts.graph_unread.clone(),
        graph_since: facts.graph_start.clone(),
        history_cut: facts.history_cut,
        // Under `tracked` the graph read is its side after's; no commit of
        // the project holds a shared graph.
        decisions_today: matches!(compare, Compare::Range { .. })
            && (facts.shared || !facts.graph_read),
    }
}

/// What the change did to `store`'s graph, `shared` or not, read from
/// `graph` beside `state`: the accepted decisions changed, each with its
/// restore, those waiting under `origin`; the revisions, every one where
/// `graph` holds that origin's commits alone, else those the side after
/// records it for; and the decisions it recorded, by name.
fn graph_items<'s>(
    store: &Store,
    state: &'s ProjectState,
    graph: &'s GraphSides,
    origin: Option<&str>,
    shared: bool,
) -> (Vec<AcceptedItem>, Vec<RevisionItem>, BTreeSet<&'s str>) {
    let mut revisions = review::interdiff(graph, state);
    let accepted = review::accepted_changes(state, graph, &revisions, origin);
    let recorded = review::recorded(&revisions);
    if let Some(origin) = origin.filter(|_| !graph.is_of_one_origin()) {
        revisions.retain(|revision| revision.origin == Some(origin));
    }
    let interdiff = revisions.iter().map(revision_item).collect();
    (
        accepted_items(store, shared, &accepted),
        interdiff,
        recorded,
    )
}

/// The decisions whose rule the side after breaks or leaves undecided.
fn rules_items(rules: Vec<DecisionRules<'_>>, state: &ProjectState) -> Vec<RulesItem> {
    let shown = rules.into_iter().filter(|rules| {
        let result = rules.governing.as_ref().map(|judged| judged.result());
        matches!(result, Some(RuleResult::Broken | RuleResult::Undecided))
    });
    let items = shown.filter_map(|rules| {
        let decision = state.decisions.get(rules.decision)?;
        Some(RulesItem::of(rules, decision))
    });
    items.collect()
}

/// The items of `accepted`, the changes of accepted decisions in the graph
/// of `store`, each with the command that restores it from the graph's own
/// repository where `shared`, else from the project's.
pub(in crate::tools) fn accepted_items(
    store: &Store,
    shared: bool,
    accepted: &[AcceptedChange<'_>],
) -> Vec<AcceptedItem> {
    let graph_dir = graph_dir(store);
    let restorer = graph_dir.as_deref().map(|dir| match shared {
        true => Restorer::Graph { dir },
        false => Restorer::Project { dir },
    });
    let items = accepted
        .iter()
        .map(|change| accepted_item(change, restorer));
    items.collect()
}

/// Each accepted text of `state`, the graph of `store`, that its history,
/// where `shared`, tells a hand edit wrote: of the stretch after the last
/// `accept`, or after the first commit where none is, as a review reads
/// it by default, each with the command that restores its file as it was
/// before the hand edit. None under `tracked`, where an `accept` and a
/// hand edit write the same diff. A history that cannot be read fails it.
pub(in crate::tools) fn accepted_by_hand(
    store: &Store,
    state: &ProjectState,
) -> Result<Vec<AcceptedItem>, Error> {
    if state.project.placement != Placement::Shared {
        return Ok(Vec::new());
    }
    let (sides, _, _) = sources::shared_sides(store, Some(GraphRange::SinceAccept), state)?;
    let revisions = review::interdiff(&sides, state);
    let changes = review::accepted_changes(state, &sides, &revisions, None);
    let by_hand: Vec<AcceptedChange<'_>> = changes
        .into_iter()
        .filter(|change| match change.kind {
            AcceptedKind::AcceptedByHand(_) => true,
            // What a tool's write left waiting, and a file deleted, are
            // the review's to list: neither is an acceptance.
            AcceptedKind::Revised { .. }
            | AcceptedKind::Removed { .. }
            | AcceptedKind::Merged { .. }
            | AcceptedKind::Deleted { .. }
            | AcceptedKind::Accepted { .. } => false,
        })
        .collect();
    Ok(accepted_items(store, true, &by_hand))
}

/// The graph's directory as a command run from the code root names it:
/// its path there, or its whole path where it lies elsewhere; `None` where
/// that path is no text, which no printed command can spell.
fn graph_dir(store: &Store) -> Option<String> {
    let dir = store.root();
    let dir = dir.strip_prefix(store.code_root()).unwrap_or(dir);
    match dir.as_os_str().is_empty() {
        true => Some(".".to_owned()),
        false => dir.to_str().map(|dir| dir.replace('\\', "/")),
    }
}

/// The decisions of `candidates`, each once, by name.
fn on_paths<'s>(candidates: &[Reached<'s>]) -> Vec<(&'s str, &'s Decision)> {
    let named: BTreeMap<&str, &Decision> = candidates
        .iter()
        .map(|reached| (reached.name, reached.decision))
        .collect();
    named.into_iter().collect()
}
