//! What `review` answers: the summary of the change, then each section's
//! items as a [`Part`], and the shape of each item.

use crate::lint::Severity;
use crate::store::{ProofKind, StatusName};
use crate::tools::part::Part;
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::{Output, Shown};
use crate::tools::status::{AnchorItem, CHANGED, RulesItem};

use super::code::{CoverageReport, HunkItem};

/// What `review` answers.
pub(crate) struct Report {
    pub(crate) summary: Summary,
    pub(crate) accepted_changes: Option<Part<AcceptedItem>>,
    pub(crate) files: Option<Part<FileItem>>,
    pub(crate) rules: Option<Part<RulesItem>>,
    pub(crate) anchors: Option<Part<AnchorItem<Severity>>>,
    pub(crate) touched: Option<Part<TouchedItem>>,
    pub(crate) interdiff: Option<Part<RevisionItem>>,
    pub(crate) nearby: Option<Part<TouchedItem>>,
    pub(crate) dependents: Option<Part<DependentItem>>,
    pub(crate) coverage: Option<CoverageReport>,
    pub(crate) hunks: Option<Part<HunkItem>>,
    pub(crate) queue: Option<QueueCounts>,
    /// The position of the first item a page of one section leaves out.
    pub(crate) next: Option<usize>,
    /// The items between a page's first and `next` that no page holds.
    pub(crate) too_large: Option<usize>,
}

/// The change compared and what each section holds.
pub(crate) struct Summary {
    /// `work_tree`, `index` or `range`.
    pub(crate) compared: &'static str,
    /// The commit compared from; absent for the empty tree.
    pub(crate) base: Option<String>,
    /// Whether `base` is the commit `HEAD` names.
    pub(crate) at_head: bool,
    /// The changed paths but the graph's own files.
    pub(crate) changed: usize,
    /// The graph's own files the change changed.
    pub(crate) graph_files: usize,
    /// Of the changed paths, those named in bytes that are not UTF-8.
    pub(crate) unread_paths: usize,
    /// Whether the graph's changes are read: under `tracked`, from the
    /// project's diff; under `shared`, from the graph's history.
    pub(crate) interdiff_read: bool,
    /// Why the graph's changes are not read, where a graph file of the
    /// side after does not read as its kind.
    pub(crate) interdiff_cause: Option<String>,
    /// Under `shared`, the commit of the graph's history the interdiff
    /// starts after: the last `accept`'s, the first commit's before any, or
    /// `since`'s.
    pub(crate) graph_since: Option<String>,
    /// Under `shared`, whether the walk of the graph's history stopped at
    /// its bound before the stretch's start.
    pub(crate) history_cut: bool,
    /// Whether the decisions that judge a range are the graph on disk
    /// today, its end holding none that reads.
    pub(crate) decisions_today: bool,
}

/// A change of a decision the owner accepted, and how to undo it.
pub(crate) struct AcceptedItem {
    pub(crate) decision: String,
    pub(crate) origin: Option<String>,
    /// `revised`, `removed` or `merged`, each waiting for the owner;
    /// `deleted`, its file gone with no removal waiting; `accepted`, an
    /// accepted text the side before did not hold, or `accepted_by_hand`,
    /// one a shared graph's history tells a hand edit wrote.
    pub(crate) change: &'static str,
    pub(crate) accepted_choice: String,
    /// A revision's choice, which replaces the accepted one if taken,
    /// where the two differ.
    pub(crate) choice: Option<String>,
    /// The fields a revision changes of the accepted text, by name.
    pub(crate) changed: Vec<String>,
    /// The decision a merge folds it into, or a removal moves its edges to.
    pub(crate) into: Option<String>,
    /// A removal's or a merge's: whether it governs until the owner
    /// answers.
    pub(crate) governs: Option<bool>,
    /// A deleted one's: the commit that still holds its file.
    pub(crate) commit: Option<String>,
    /// The command that brings the accepted text back.
    pub(crate) restore: Option<String>,
    /// The answer to give the command, where it asks.
    pub(crate) answer: Option<&'static str>,
}

/// One changed path.
pub(crate) struct FileItem {
    pub(crate) path: String,
    /// `added`, `deleted` or `modified`.
    pub(crate) edit: &'static str,
    pub(crate) graph: bool,
    /// Named in bytes that are not UTF-8: `path` is its longest directory
    /// that is.
    pub(crate) unread: bool,
}

/// A decision the change touched, or one near it.
pub(crate) struct TouchedItem {
    pub(crate) decision: String,
    pub(crate) status: StatusName,
    pub(crate) revised: bool,
    pub(crate) asks_first: bool,
    /// A removal or a merge of it waits for the owner.
    pub(crate) removal: bool,
    pub(crate) held_by: Option<ProofKind>,
    pub(crate) origin: Option<String>,
    pub(crate) touches: Vec<TouchItem>,
    pub(crate) choice: String,
    /// The accepted choice a pending revision changes, which binds until
    /// the owner answers where the decision asks first.
    pub(crate) accepted_choice: Option<String>,
    /// A touched decision's alone: what it rejected.
    pub(crate) alternatives: Vec<String>,
    /// The entries of `touches` and `alternatives` left out to fit a page.
    pub(crate) omitted: usize,
}

/// One anchor a change touched, and how.
pub(crate) struct TouchItem {
    pub(crate) anchor: String,
    /// The test a proof names, not one of the anchors.
    pub(crate) proof: bool,
    pub(crate) how: &'static str,
    /// Why the code of a symbol that cannot be judged is not.
    pub(crate) cause: Option<String>,
    /// What a replaced symbol named on the side before, as an anchor
    /// writes that path whole.
    pub(crate) was: Option<String>,
    /// What a replaced symbol names on the side after, as an anchor writes
    /// that path whole.
    pub(crate) now: Option<String>,
    /// The changed paths under a directory anchor.
    pub(crate) paths: Option<usize>,
}

/// A decision that depends on a touched one.
pub(crate) struct DependentItem {
    pub(crate) decision: String,
    pub(crate) hops: usize,
    pub(crate) on: String,
    pub(crate) choice: String,
}

/// What the change did to one decision.
#[derive(Default)]
pub(crate) struct RevisionItem {
    pub(crate) decision: String,
    pub(crate) origin: Option<String>,
    /// `added`, `removed`, `merged`, `revised` or `unread`.
    pub(crate) kind: &'static str,
    /// Its choice after the change, or before where it is gone.
    pub(crate) choice: Option<String>,
    /// A revision's choice before, where it changed.
    pub(crate) choice_before: Option<String>,
    /// A removed or merged decision's: whether the owner had accepted it.
    pub(crate) accepted: Option<bool>,
    /// A removed or merged decision's: `waits` for the owner, `confirmed`
    /// by the owner, or `deleted` with no removal waiting.
    pub(crate) removal: Option<&'static str>,
    pub(crate) merged_into: Option<String>,
    pub(crate) renamed_from: Option<String>,
    /// The other fields a revision changed, each by name.
    pub(crate) changed: Vec<String>,
    pub(crate) alternatives_added: Vec<String>,
    pub(crate) alternatives_removed: Vec<String>,
    pub(crate) anchors_added: Vec<String>,
    pub(crate) anchors_removed: Vec<String>,
    pub(crate) depends_on_added: Vec<String>,
    pub(crate) depends_on_removed: Vec<String>,
    /// The entries of its lists left out to fit a page.
    pub(crate) omitted: usize,
}

/// The owner's queue, counted.
pub(crate) struct QueueCounts {
    pub(crate) waiting: usize,
    pub(crate) asks_first: usize,
    pub(crate) revised: usize,
    pub(crate) removals: usize,
    pub(crate) more: &'static str,
}

/// What an item's `omitted` counts.
pub(super) const OMITTED: &str = "The entries of its lists left out, from their ends, so it fits a page \
                       alone.";

/// Where `status` lists the queue.
pub(super) const QUEUE_MORE: &str = "`status` with `section: \"queue\"` lists the queue";

impl Output for Report {
    fn declare(fields: &mut Shown<'_, Self>) {
        let summary = Nested::<Summary>::new();
        fields.required("summary", "The change compared.", &summary, |r| &r.summary);
        let accepted = Nested::<Part<AcceptedItem>>::new();
        let text = "The decisions the owner accepted whose file the change wrote with a \
                    revision or a removal that waits for the owner, those whose file it \
                    deleted with no removal waiting, and those whose accepted text it changed, \
                    each with the command that restores the side before, by name.";
        fields.optional("accepted_changes", text, &accepted, |r| {
            r.accepted_changes.as_ref()
        });
        let files = Nested::<Part<FileItem>>::new();
        let text = "The changed paths, by path, a renamed file's old path deleted and its new \
                    one added.";
        fields.optional("files", text, &files, |r| r.files.as_ref());
        let rules = Nested::<Part<RulesItem>>::new();
        let text = "The decisions whose rule the side after breaks or leaves undecided, as \
                    `status` section `rules` lists them.";
        fields.optional("rules", text, &rules, |r| r.rules.as_ref());
        let anchors = Nested::<Part<AnchorItem<Severity>>>::new();
        let text = "The anchor findings on the changed paths in the side after, as `check` \
                    gives them, each with its carried repair.";
        fields.optional("anchors", text, &anchors, |r| r.anchors.as_ref());
        let touched = Nested::<Part<TouchedItem>>::new();
        let text = "The decisions whose code the change touched, a symbol's or a proof's test, \
                    those that ask first first, then the nearest.";
        fields.optional("touched", text, &touched, |r| r.touched.as_ref());
        let interdiff = Nested::<Part<RevisionItem>>::new();
        let text = "What the change did to the decisions themselves, by `origin`, those under \
                    none first, then by name.";
        fields.optional("interdiff", text, &interdiff, |r| r.interdiff.as_ref());
        let nearby = Nested::<Part<TouchedItem>>::new();
        let text = "The decisions the change reached by their files or directories alone.";
        fields.optional("nearby", text, &nearby, |r| r.nearby.as_ref());
        let dependents = Nested::<Part<DependentItem>>::new();
        let text = "The decisions that depend on a touched one within 2 edges, the nearest \
                    first.";
        fields.optional("dependents", text, &dependents, |r| r.dependents.as_ref());
        let coverage = Nested::<CoverageReport>::new();
        let text = "The changed definitions no decision covers.";
        fields.optional("coverage", text, &coverage, |r| r.coverage.as_ref());
        let hunks = Nested::<Part<HunkItem>>::new();
        let text = "With `section: \"hunks\"` and `path`: that file's hunks on the side after.";
        fields.optional("hunks", text, &hunks, |r| r.hunks.as_ref());
        let queue = Nested::<QueueCounts>::new();
        let text = "The owner's queue under the call's `origin`, counted.";
        fields.optional("queue", text, &queue, |r| r.queue.as_ref());
        let text = "With `section`: the position of the first item left out, where \
                    `from_position` lists on.";
        fields.optional("next", text, &Count, |r| r.next.as_ref());
        let text = "With `section`: the items between the page's first and `next` that no \
                    page holds, each passing a page alone.";
        fields.optional("too_large", text, &Count, |r| r.too_large.as_ref());
    }
}

impl Output for Summary {
    fn declare(fields: &mut Shown<'_, Self>) {
        let text = "`work_tree`, `index` or `range`.";
        fields.required("compared", text, &Str, |s| s.compared);
        let text = "The commit compared from; absent for the empty tree.";
        fields.optional("base", text, &Str, |s| s.base.as_deref());
        let text = "Whether `base` is the commit `HEAD` names, as it is for the index by \
                    default and for the work tree in the main work tree.";
        fields.required("at_head", text, &Bool, |s| &s.at_head);
        let text = "The changed paths but the graph's own files.";
        fields.required("changed", text, &Count, |s| &s.changed);
        let text = "The graph's own files the change changed.";
        fields.required("graph_files", text, &Count, |s| &s.graph_files);
        let text = "The changed paths named in bytes that are not UTF-8, which only a \
                    directory anchor above reaches.";
        fields.required("unread_paths", text, &Count, |s| &s.unread_paths);
        let text = "Whether `interdiff` was read: under `tracked`, from the project's diff \
                    over the change; under `shared`, from the graph's history after the last \
                    `accept`, after `since`, or of `origin`.";
        fields.required("interdiff_read", text, &Bool, |s| &s.interdiff_read);
        let text = "Why `interdiff` was not read where the change holds it: a graph file of \
                    the side after that does not read as its kind, the side and the file named; \
                    the code is judged against the graph on disk.";
        fields.optional("interdiff_cause", text, &Str, |s| {
            s.interdiff_cause.as_deref()
        });
        let text = "Under `shared`, the commit of the graph's history `interdiff` starts \
                    after: the last `accept`'s, the first commit's before any, or `since`'s.";
        fields.optional("graph_since", text, &Str, |s| s.graph_since.as_deref());
        let text = "Under `shared`, whether the walk of the graph's history stopped at its \
                    bound before the stretch's start.";
        fields.required("history_cut", text, &Bool, |s| &s.history_cut);
        let text = "Present, `true`, where the decisions that judge a range are the graph on \
                    disk today, not those of the range's end: where no commit of the project \
                    holds the graph, as under `shared`, or where the end's graph does not read \
                    (`interdiff_cause`).";
        fields.optional("decisions_today", text, &Bool, |s| {
            s.decisions_today.then_some(&true)
        });
    }
}

/// What a change did to an accepted decision, as `accepted_changes` names
/// it.
pub(super) const ACCEPTED_CHANGES: [&str; 6] = [
    "revised",
    "removed",
    "merged",
    "deleted",
    "accepted",
    "accepted_by_hand",
];

/// Where a decision removed or merged is, as `interdiff` names it.
pub(super) const REMOVALS: [&str; 3] = ["waits", "confirmed", "deleted"];

/// `word` as the report writes it: a [`Tag`] of words.
pub(super) const fn word(word: &'static str) -> &'static str {
    word
}

impl Output for AcceptedItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "Its name.", &Str, |a| &a.decision);
        let text = "The `origin` of the change: a removal's own, else the decision's; none for \
                    a deleted file or an acceptance, which no origin's write makes, so every \
                    `origin` lists them.";
        fields.optional("origin", text, &Str, |a| a.origin.as_deref());
        let text = "`revised`, `removed` or `merged`, each waiting for the owner; \
                    `deleted`: its file gone with no removal waiting; `accepted`: its accepted \
                    text is one the side before did not hold, which under `tracked` an \
                    `accept` or a hand edit wrote, as the project's diff cannot tell them; \
                    `accepted_by_hand`: under `shared`, one the graph's history tells a hand \
                    edit wrote, whatever a tool wrote over it since, which `trurlic check` \
                    fails on.";
        let changes = Tag {
            all: &ACCEPTED_CHANGES,
            name: word,
        };
        fields.required("change", text, &changes, |a| &a.change);
        let text = "The choice the owner accepted; of `accepted` and `accepted_by_hand`, the \
                    one its file now holds as accepted.";
        fields.required("accepted_choice", text, &Str, |a| &a.accepted_choice);
        let text = "A revision's choice, which replaces the accepted one if taken, where the \
                    two differ.";
        fields.optional("choice", text, &Str, |a| a.choice.as_deref());
        fields.optional("changed", CHANGED, &Texts, |a| {
            (!a.changed.is_empty()).then_some(&a.changed)
        });
        let text = "The decision a merge folds it into, or a removal moves its edges to.";
        fields.optional("into", text, &Str, |a| a.into.as_deref());
        let text = "A removal's or a merge's: whether the decision governs until the owner \
                    answers.";
        fields.optional("governs", text, &Bool, |a| a.governs.as_ref());
        let text = "A deleted one's: the commit that still holds its file.";
        fields.optional("commit", text, &Str, |a| a.commit.as_deref());
        let text = "The command that brings the accepted text back, from the code root; of \
                    `accepted`, the side before's file, or its deletion where the side before \
                    held none; of `accepted_by_hand`, the file the hand edit changed as it was \
                    before, every write since undone, and the file a rename since took the \
                    text to deleted. Each path, name and revision is one shell word, quoted where a \
                    shell would read it otherwise.";
        fields.optional("restore", text, &Str, |a| a.restore.as_deref());
        let text = "The answer to give `restore` where it asks: `reject`.";
        fields.optional("answer", text, &Str, |a| a.answer);
    }
}

impl Output for FileItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("path", "Its path.", &Str, |f| &f.path);
        let text = "`added`, `deleted` or `modified`.";
        fields.required("edit", text, &Str, |f| f.edit);
        let text = "A file of the graph, which only an anchor that names it reaches.";
        fields.required("graph", text, &Bool, |f| &f.graph);
        let text = "Named in bytes that are not UTF-8: `path` is the longest directory above \
                    it that is, which only a directory anchor there reaches.";
        fields.required("unread", text, &Bool, |f| &f.unread);
    }
}

impl Output for TouchedItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "Its name.", &Str, |t| &t.decision);
        let text = "`proposed` or `accepted`.";
        fields.required("status", text, &Str, |t| t.status.as_str());
        let text = "A proposed revision of accepted text.";
        fields.required("revised", text, &Bool, |t| &t.revised);
        let text = "It asks the owner first.";
        fields.required("asks_first", text, &Bool, |t| &t.asks_first);
        let text = "A removal or a merge of it waits for the owner.";
        fields.required("removal", text, &Bool, |t| &t.removal);
        let text = "`rule` or `test`, what holds it beyond its text; absent: on trust.";
        fields.optional("held_by", text, &Str, |t| t.held_by.map(ProofKind::as_str));
        let text = "The `origin` of a proposed decision.";
        fields.optional("origin", text, &Str, |t| t.origin.as_deref());
        let touches = Items {
            item: Nested::<TouchItem>::new(),
        };
        let text = "Each anchor touched, the nearest first.";
        fields.required("touches", text, &touches, |t| &t.touches);
        fields.required("choice", "Its choice.", &Str, |t| &t.choice);
        let text = "The accepted choice a pending revision changes.";
        fields.optional("accepted_choice", text, &Str, |t| {
            t.accepted_choice.as_deref()
        });
        let text = "What it rejected; a touched decision's alone.";
        fields.required("alternatives", text, &Texts, |t| &t.alternatives);
        fields.optional("omitted", OMITTED, &Count, |t| {
            (t.omitted > 0).then_some(&t.omitted)
        });
    }
}

impl Output for TouchItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let text = "The anchor, `file` or `file::symbol`.";
        fields.required("anchor", text, &Str, |t| &t.anchor);
        let text = "The test the decision's proof names, not one of its anchors.";
        fields.required("proof", text, &Bool, |t| &t.proof);
        let text = "`code_changed`, `code_added`, `code_removed`, `code_replaced` (its symbol \
                    names the definitions of another path on each side, `was` and `now`), \
                    `unjudged`, `file_added`, `file_deleted`, `file_modified` or \
                    `under_directory`.";
        fields.required("how", text, &Str, |t| t.how);
        let text = "Why its code cannot be judged.";
        fields.optional("cause", text, &Str, |t| t.cause.as_deref());
        let text = "What its symbol named before a `code_replaced`, as an anchor writes that \
                    path whole.";
        fields.optional("was", text, &Str, |t| t.was.as_deref());
        let text = "What its symbol names after a `code_replaced`, as an anchor writes that \
                    path whole: the repair that keeps what it names now.";
        fields.optional("now", text, &Str, |t| t.now.as_deref());
        let text = "The changed paths under the directory.";
        fields.optional("paths", text, &Count, |t| t.paths.as_ref());
    }
}

impl Output for DependentItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "Its name.", &Str, |d| &d.decision);
        let text = "The `depends_on` edges to the nearest touched decision.";
        fields.required("hops", text, &Count, |d| &d.hops);
        let text = "The touched decision it depends on.";
        fields.required("on", text, &Str, |d| &d.on);
        fields.required("choice", "Its choice.", &Str, |d| &d.choice);
    }
}

impl Output for RevisionItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "Its name.", &Str, |r| &r.decision);
        let text = "The origin the side after records for it: a removal's own, else the \
                    decision's where the change added it or changed its text.";
        fields.optional("origin", text, &Str, |r| r.origin.as_deref());
        let text = "`added`, `removed`, `merged` (removed, its anchors gained by \
                    `merged_into`), `revised` or `unread` (its file before is no decision).";
        fields.required("kind", text, &Str, |r| r.kind);
        let text = "Its choice after the change, or before where it is gone.";
        fields.optional("choice", text, &Str, |r| r.choice.as_deref());
        let text = "A revision's choice before, where it changed.";
        fields.optional("choice_before", text, &Str, |r| r.choice_before.as_deref());
        let text = "Removed or merged: whether the owner had accepted it.";
        fields.optional("accepted", text, &Bool, |r| r.accepted.as_ref());
        let text = "Removed or merged: `waits` for the owner, its file keeping it; \
                    `confirmed` by the owner; or `deleted` with no removal waiting before.";
        let removals = Tag {
            all: &REMOVALS,
            name: word,
        };
        fields.optional("removal", text, &removals, |r| r.removal.as_ref());
        let text = "The decision that gained its anchors.";
        fields.optional("merged_into", text, &Str, |r| r.merged_into.as_deref());
        let text = "The name its file had.";
        fields.optional("renamed_from", text, &Str, |r| r.renamed_from.as_deref());
        let text = "The other fields a revision changed: `reason`, `proof`, `component`, \
                    `status`.";
        fields.required("changed", text, &Texts, |r| &r.changed);
        for (name, text, get) in LISTS {
            fields.required(name, text, &Texts, get);
        }
        fields.optional("omitted", OMITTED, &Count, |r| {
            (r.omitted > 0).then_some(&r.omitted)
        });
    }
}

/// The lists a revision gained and lost.
type List = (
    &'static str,
    &'static str,
    fn(&RevisionItem) -> &Vec<String>,
);
const LISTS: [List; 6] = [
    ("alternatives_added", "Alternatives added.", |r| {
        &r.alternatives_added
    }),
    ("alternatives_removed", "Alternatives removed.", |r| {
        &r.alternatives_removed
    }),
    ("anchors_added", "Anchors added.", |r| &r.anchors_added),
    ("anchors_removed", "Anchors removed.", |r| {
        &r.anchors_removed
    }),
    ("depends_on_added", "Edges added.", |r| &r.depends_on_added),
    ("depends_on_removed", "Edges removed.", |r| {
        &r.depends_on_removed
    }),
];

impl Output for QueueCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        let text = "What waits for the owner's answer: the proposed decisions, the \
                    revisions of accepted ones and the removals and merges of accepted ones, \
                    as `status` section `queue` counts them.";
        fields.required("waiting", text, &Count, |q| &q.waiting);
        let text = "Of them, the queue's group `asks_first`: those that ask the owner first \
                    but a removal.";
        fields.required("asks_first", text, &Count, |q| &q.asks_first);
        let text = "Of them, the queue's group `revised`: the proposed revisions of accepted \
                    text that do not ask first.";
        fields.required("revised", text, &Count, |q| &q.revised);
        let text = "Of them, the queue's group `removal`: the removals and merges of accepted \
                    decisions.";
        fields.required("removals", text, &Count, |q| &q.removals);
        fields.required("more", "Where the queue is listed.", &Str, |q| q.more);
    }
}
