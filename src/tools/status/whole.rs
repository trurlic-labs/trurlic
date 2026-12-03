//! The JSON shape of the `decision` section of `status`: one decision
//! whole ([`WholeDecision`]), its texts, its proofs, its removal and its
//! anchors as the calling tree reads them, each field with its
//! description.

use crate::lint::anchors::{AnchorFinding, Unasked};
use crate::sources::{
    self, AnchorDefinition, AnchorReading, DEFINITION_KINDS, Reading, Resolved, TargetKind,
    TestReadings,
};
use crate::store::{ASKS_FIRST, HELD_BY, ProofKind, Removal, RemovalKind, StatusName};
use crate::tools::apply::Nearest;
use crate::tools::part::Part;
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::{Output, Shown};

use super::decision::{
    AcceptedAlternative, AcceptedText, Alternative, RuleLists, StatedProof, TestName, WholeDecision,
};
use super::rules::RulesItem;

// The schema states the bound in words.
const _: () = assert!(
    sources::MAX_LISTED_DEFINITIONS == 16,
    "the `definitions` description names 16"
);

impl Output for WholeDecision {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "Its name.", &Str, |d| &d.decision);
        let key = "The key of its text: the owner's answer names it, and is refused once the \
                   text changed.";
        fields.required("key", key, &Str, |d| &d.key);
        let component = "Its component, or `project`.";
        fields.required("component", component, &Str, |d| &d.component);
        let status = Tag {
            all: &StatusName::ALL,
            name: StatusName::as_str,
        };
        fields.required("status", "Its status.", &status, |d| &d.status);
        let revised = "Whether it is a proposed revision of an accepted decision.";
        fields.required("revised", revised, &Bool, |d| &d.revised);
        let origin = "The change that last wrote its text, as `apply` was given it.";
        fields.optional("origin", origin, &Str, |d| d.origin.as_deref());
        let created = "When it was first recorded, RFC 3339 in UTC; a revision keeps it.";
        fields.required("created", created, &Str, |d| &d.created);
        fields.required("asks_first", ASKS_FIRST, &Bool, |d| &d.asks_first);
        let broken = "Whether it is broken: ever accepted, and a name breaks the rule that \
                      governs it, which `trurlic check` fails on; `rules` says where.";
        fields.required("broken", broken, &Bool, |d| &d.broken);
        fields.required("choice", "Its choice.", &Str, |d| &d.choice);
        fields.required("reason", "Its reason.", &Str, |d| &d.reason);
        let alternatives = "Its alternatives, in its file's order.";
        let kind = Items {
            item: Nested::<Alternative>::new(),
        };
        fields.required("alternatives", alternatives, &kind, |d| &d.alternatives);
        declare_proofs(fields);
        declare_edges(fields);
    }
}

/// The fields of a [`WholeDecision`]'s proofs: its own, the one that
/// governs, whether it proposes another, and the text the owner accepted.
fn declare_proofs(fields: &mut Shown<'_, WholeDecision>) {
    let proof = "What holds it beyond its text, as its file states it.";
    let kind = Nested::<StatedProof>::new();
    fields.optional("proof", proof, &kind, |d| d.proof.as_ref());
    let held_by = Tag {
        all: &ProofKind::ALL,
        name: ProofKind::as_str,
    };
    fields.optional("held_by", HELD_BY, &held_by, |d| d.held_by.as_ref());
    let governing = "The proof that governs it, whose form `held_by` names: `proof`, or on a \
                     revision of an accepted decision the accepted text's, which governs until \
                     the owner answers. Absent when nothing but its text holds it.";
    fields.optional("governing_proof", governing, &kind, |d| {
        d.governing_proof.as_ref()
    });
    let proposes = "Whether it is a revision whose own `proof`, another one or none, is not \
                    the one that governs: `rules.revised` says what a rule it proposes finds, \
                    `tests.revised` what a test it proposes names.";
    fields.required("proposes_other_proof", proposes, &Bool, |d| {
        &d.proposes_other_proof
    });
    let accepted = "With `revised`: the text the owner accepted.";
    let kind = Nested::<AcceptedText>::new();
    fields.optional("accepted_text", accepted, &kind, |d| {
        d.accepted_text.as_ref()
    });
    let removal = "The removal or merge of it that waits for the owner, who confirms it or \
                   keeps the decision.";
    let kind = Nested::<Removal>::new();
    fields.optional("removal", removal, &kind, |d| d.removal.as_ref());
    let governs = "Whether it governs: false once a removal of it stopped it when it was \
                   made (`removal.stopped`), its effects run; its file stays until the owner \
                   answers.";
    fields.required("governs", governs, &Bool, |d| &d.governs);
}

/// The fields of a [`WholeDecision`] that reach past its text: its edges,
/// its anchors and its likely duplicates.
fn declare_edges(fields: &mut Shown<'_, WholeDecision>) {
    let depends_on = "The decisions it depends on, by name.";
    fields.required("depends_on", depends_on, &Texts, |d| &d.depends_on);
    let dependents = "The decisions whose `depends_on` names it, by name, as many as the room \
                      the rest of the result leaves holds.";
    let kind = Nested::<Part<String>>::new();
    fields.required("dependents", dependents, &kind, |d| &d.dependents);
    let anchors = "Each anchor, in its file's order, with what this tree says of it; what git \
                   tells (stale or pending, a repair, weak) is `trurlic check --json`'s.";
    let kind = Items {
        item: Nested::<AnchorReading>::new(),
    };
    fields.required("anchors", anchors, &kind, |d| &d.anchors);
    let not_resolving = "Of its anchors, those that do not resolve in this tree: missing on a \
                      decision ever accepted, malformed or ambiguous, counted as a `map` list \
                      counts them.";
    fields.required("anchors_not_resolving", not_resolving, &Count, |d| {
        &d.anchors_not_resolving
    });
    let entries = "The entries of the rule that governs it, where it was ever accepted, that \
                   name no node of this tree, counted as a `map` list counts them.";
    fields.required("entries_not_resolving", entries, &Count, |d| {
        &d.entries_not_resolving
    });
    let rules = "Present when it holds a rule, governing or proposed: what each finds in this \
                 tree, as `section: \"rules\"` lists it, the rule a revision proposes apart \
                 from the one the owner accepted, and the fix prompt when it is broken.";
    let kind = Nested::<RulesItem>::new();
    fields.optional("rules", rules, &kind, |d| d.rules.as_ref());
    let tests = "Present when a proof of it names a test, governing or proposed: each read \
                 here as an anchor is and held to being a test, the test a revision proposes \
                 apart from the one the owner accepted.";
    let kind = Nested::<TestReadings>::new();
    fields.optional("tests", tests, &kind, |d| d.tests.as_ref());
    let duplicates = "Its likely duplicates, the ones `apply` lists, best first, at most three: \
                      its own nearest, whichever decisions name it among theirs.";
    let kind = Items {
        item: Nested::<Nearest>::new(),
    };
    fields.required("duplicates", duplicates, &kind, |d| &d.duplicates);
}

impl Output for Alternative {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("text", "The alternative.", &Str, |a| &a.text);
        let added = "Whether the accepted text lacks it: false on a decision with no accepted \
                     text. Texts are compared whole, each as often as it is written.";
        fields.required("added", added, &Bool, |a| &a.added);
    }
}

impl Output for AcceptedText {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("choice", "The accepted choice.", &Str, |a| &a.choice);
        fields.required("reason", "The accepted reason.", &Str, |a| &a.reason);
        let alternatives = "The accepted alternatives, in their order.";
        let kind = Items {
            item: Nested::<AcceptedAlternative>::new(),
        };
        fields.required("alternatives", alternatives, &kind, |a| &a.alternatives);
        let proof = "The accepted proof, which governs until the owner answers.";
        let kind = Nested::<StatedProof>::new();
        fields.optional("proof", proof, &kind, |a| a.proof.as_ref());
    }
}

/// A removal or merge as its decision's `[removal]` states it.
impl Output for Removal {
    fn declare(fields: &mut Shown<'_, Self>) {
        let origin = "The change that proposed it, as `apply` was given it.";
        fields.optional("origin", origin, &Str, |r| r.origin.as_deref());
        let stopped = "Whether it stopped the decision governing when it was made and ran its \
                       effects then, as for one that asked no one first; else the decision \
                       governs until the owner answers and the confirmation runs them.";
        fields.required("stopped", stopped, &Bool, |r| &r.stopped);
        let into = "On a merge: the decision it merges into.";
        fields.optional("merge_into", into, &Str, |r| match &r.kind {
            RemovalKind::Merge { into } => Some(into.as_str()),
            RemovalKind::Remove { .. } => None,
        });
        let heir = "On a remove: the decision the edges that named it point to, when one does.";
        fields.optional("repoint_to", heir, &Str, |r| match &r.kind {
            RemovalKind::Remove { repoint_to } => repoint_to.as_deref(),
            RemovalKind::Merge { .. } => None,
        });
    }
}

impl Output for StatedProof {
    fn declare(fields: &mut Shown<'_, Self>) {
        let rule = "A rule over the code tree's edges.";
        let kind = Nested::<RuleLists>::new();
        fields.optional("rule", rule, &kind, |proof| match proof {
            Self::Rule(rule) => Some(rule),
            Self::Test(_) => None,
        });
        let test = "A test of the project, named as an anchor names a definition. Trurlic \
                    never runs it.";
        let kind = Nested::<TestName>::new();
        fields.optional("test", test, &kind, |proof| match proof {
            Self::Test(test) => Some(test),
            Self::Rule(_) => None,
        });
        fields.one_of(&["rule", "test"]);
    }
}

impl Output for TestName {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("file", "The test's file.", &Str, |test| &test.file);
        let symbol = "The test's symbol, as an anchor's.";
        fields.required("symbol", symbol, &Str, |test| &test.symbol);
    }
}

impl Output for TestReadings {
    fn declare(fields: &mut Shown<'_, Self>) {
        let governing = "The test the proof that governs it names, as `anchors` reads an \
                         anchor, a finding `not_test` when it names no test.";
        let kind = Nested::<AnchorReading>::new();
        fields.optional("governing", governing, &kind, |t| t.governing.as_ref());
        let revised = "The test a revision proposes in its stead, read as a decision never \
                       accepted's: `planned` while it is not written.";
        fields.optional("revised", revised, &kind, |t| t.revised.as_ref());
    }
}

impl Output for RuleLists {
    fn declare(fields: &mut Shown<'_, Self>) {
        let nodes = "The nodes judged, sorted, or in the stated order when `ordered`.";
        fields.required("nodes", nodes, &Texts, |rule| &rule.nodes);
        let names_only = "The nodes they may name besides themselves, sorted.";
        fields.required("names_only", names_only, &Texts, |rule| &rule.names_only);
        let ordered = "Whether each node may also name the nodes before it.";
        fields.required("ordered", ordered, &Bool, |rule| &rule.ordered);
    }
}

impl Output for AcceptedAlternative {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("text", "The accepted alternative.", &Str, |a| &a.text);
        let removed = "Whether the revision lacks it. Texts are compared whole, each as often \
                       as it is written.";
        fields.required("removed", removed, &Bool, |a| &a.removed);
    }
}

impl Output for AnchorReading {
    fn declare(fields: &mut Shown<'_, Self>) {
        let anchor = "The anchor, `file` or `file::symbol`.";
        fields.required("anchor", anchor, &Str, |a| &a.anchor);
        let resolved = "When it resolves here: what it names.";
        let kind = Nested::<Resolved>::new();
        fields.optional("resolved", resolved, &kind, |a| match &a.reading {
            Reading::Resolved(resolved) => Some(resolved),
            Reading::Finding(_) => None,
        });
        let finding = "When it does not resolve here: why.";
        let kind = Nested::<AnchorFinding<Unasked>>::new();
        fields.optional("finding", finding, &kind, |a| match &a.reading {
            Reading::Finding(finding) => Some(finding),
            Reading::Resolved(_) => None,
        });
        fields.one_of(&["resolved", "finding"]);
    }
}

impl Output for Resolved {
    fn declare(fields: &mut Shown<'_, Self>) {
        let target = Tag {
            all: &TargetKind::ALL,
            name: TargetKind::as_str,
        };
        let about = "The `file` or the `directory` it names whole, or the `definitions` of the \
                     one path its symbol names.";
        fields.required("target", about, &target, |r| &r.target);
        let file = "The address of the file it names or names definitions in, as \
                    `map --frame` and the text route take it; absent for a directory, and for \
                    a file under a hidden name or a directory the walk passes over, whose \
                    text is not given.";
        fields.optional("file", file, &Str, |r| r.file.as_deref());
        let definitions = "With `target: \"definitions\"`: the first 16, in file order.";
        let kind = Items {
            item: Nested::<AnchorDefinition>::new(),
        };
        fields.optional("definitions", definitions, &kind, |r| {
            (r.target == TargetKind::Definitions).then_some(&r.definitions)
        });
        let omitted = "The definitions left out of `definitions`; `trurlic map --frame` of its \
                       file lists every one.";
        fields.optional("definitions_omitted", omitted, &Count, |r| {
            (r.omitted > 0).then_some(&r.omitted)
        });
        let files = "For a symbol that is one plain name resolved through a suffix: the walked \
                     files of its file's kind that define that name, its own among them.";
        fields.optional("files_defining_name", files, &Count, |r| {
            r.files_defining_name.as_ref()
        });
    }
}

impl Output for AnchorDefinition {
    fn declare(fields: &mut Shown<'_, Self>) {
        let kind = Tag {
            all: DEFINITION_KINDS.as_slice(),
            name: std::convert::identity,
        };
        fields.required("kind", "What it is.", &kind, |d| &d.kind);
        let test = "Whether it is test code, by its own mark or its file's.";
        fields.required("test", test, &Bool, |d| &d.test);
        let first = "The first line of its span, its attributes and doc comments included.";
        fields.required("first_line", first, &Count, |d| &d.first_line);
        fields.required("last_line", "The last line of its span.", &Count, |d| {
            &d.last_line
        });
    }
}
