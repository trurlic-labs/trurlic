//! What `apply` returns, declared once for its output schema and its
//! JSON: each op's node and what it changed, the warnings, the batch's
//! collisions with the graph, the repairs written and the stale anchors
//! left, and the files written. The lists a batch cannot bound fill the
//! room the rest leaves ([`fit`]). The tests below hold the longest result
//! and the longest refusal of a batch to the result budget.

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::store::{
    Applied, Done, Field, OpKind, PatternNote, Pending, StatusName, Warning, WarningName,
};
use crate::tools::spec::output::{Count, Items, Nested, Str, Tag};
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::json_len;

use super::collisions::Collisions;
use super::repairs::{Left, Repaired};

/// What `apply` returns: what the store's write did, its collisions with
/// the graph it joined, and the repairs it wrote and the stale anchors it
/// left, each list as many as the budget holds.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) applied: Applied,
    pub(crate) collisions: Collisions,
    pub(crate) repaired: Vec<Repaired>,
    /// The repairs written and not listed.
    pub(crate) more_repaired: usize,
    pub(crate) left: Vec<Left>,
    /// The stale anchors left and not listed.
    pub(crate) more_left: usize,
}

impl Output for Answer {
    fn declare(fields: &mut Shown<'_, Self>) {
        let ops = Items {
            item: Nested::<Done>::new(),
        };
        fields.required("ops", "What each op did, in order.", &ops, |answer| {
            &answer.applied.ops
        });
        declare_warnings(fields);
        let collisions = "Warnings after the write about changes to accepted decisions, \
                          shared anchors, likely duplicates and references to ignored paths.";
        let kind = Nested::<Collisions>::new();
        fields.optional("collisions", collisions, &kind, |answer| {
            (!answer.collisions.is_empty()).then_some(&answer.collisions)
        });
        declare_repairs(fields);
        fields.required(
            "written",
            "Files written, a rename's new file included.",
            &Count,
            |answer| &answer.applied.written,
        );
        fields.required(
            "removed",
            "Files removed, a rename's old file included.",
            &Count,
            |answer| &answer.applied.removed,
        );
    }
}

fn declare_warnings(fields: &mut Shown<'_, Answer>) {
    let warnings = Items {
        item: Nested::<Warning>::new(),
    };
    let about = "What the batch wrote but a `warn` pattern of `[quality]` warns of: each \
                 pattern's first match per op, and the first of the origin's and of each \
                 op's, in the order of the ops and the patterns; an op's `more_warnings` \
                 counts the rest.";
    fields.optional("warnings", about, &warnings, |answer| {
        let warnings = &answer.applied.warnings;
        (!warnings.is_empty()).then_some(warnings)
    });
    let more = "The origin's warnings not listed.";
    fields.optional("more_origin_warnings", more, &Count, |answer| {
        let more = &answer.applied.more_origin_warnings;
        (*more > 0).then_some(more)
    });
    let patterns = Items {
        item: Nested::<PatternNote>::new(),
    };
    let about = "The message of each pattern a warning names, once.";
    fields.optional("patterns", about, &patterns, |answer| {
        let patterns = &answer.applied.patterns;
        (!patterns.is_empty()).then_some(patterns)
    });
}

/// The result's fields of the repairs: the lists and their counts.
fn declare_repairs(fields: &mut Shown<'_, Answer>) {
    let repaired = Items {
        item: Nested::<Repaired>::new(),
    };
    let about = "Each anchor a `repair_anchors` op replaced, with what it replaced it by.";
    fields.optional("repaired", about, &repaired, |answer| {
        (!answer.repaired.is_empty()).then_some(&answer.repaired)
    });
    let more = "Repairs written and not listed: `trurlic check` shows the anchors as they are.";
    fields.optional("more_repaired", more, &Count, |answer| {
        (answer.more_repaired > 0).then_some(&answer.more_repaired)
    });
    let left = Items {
        item: Nested::<Left>::new(),
    };
    let about = "For a `repair_anchors` op with no `repairs`: each stale anchor the tree \
                 shows no repair for, or whose repair a `[quality]` pattern refuses, left as \
                 it was.";
    fields.optional("left", about, &left, |answer| {
        (!answer.left.is_empty()).then_some(&answer.left)
    });
    let more = "Stale anchors left and not listed: `trurlic check` lists every one.";
    fields.optional("more_left", more, &Count, |answer| {
        (answer.more_left > 0).then_some(&answer.more_left)
    });
}

/// The answer of `applied` listing the leading items of each collision
/// list of `found`, then of `repaired` and `left`, that fit the result
/// budget beside it, in that order, each list cut where its next item does
/// not fit and the rest counted.
pub(super) fn fit(mut applied: Applied, found: Collisions, left: Vec<Left>) -> Answer {
    let repaired: Vec<Repaired> = std::mem::take(&mut applied.repaired)
        .into_iter()
        .map(Repaired::from)
        .collect();
    let mut answer = Answer {
        applied,
        collisions: Collisions {
            more_accepted_changed: found.accepted_changed.len(),
            more_shared_anchors: found.shared_anchors.len(),
            more_likely_duplicates: found.likely_duplicates.len(),
            more_ignored_anchors: found.ignored_anchors.len(),
            ..Collisions::default()
        },
        repaired: Vec::new(),
        more_repaired: repaired.len(),
        left: Vec::new(),
        more_left: left.len(),
    };
    // Measured with every item counted, the most the counts can take, and
    // the frames of the lists.
    let taken = json_len(&to_value(&answer)).saturating_add(LISTS * LIST_FRAME);
    let mut room = MAX_TOOL_RESULT_BYTES.saturating_sub(taken);
    let collisions = &mut answer.collisions;
    (
        collisions.accepted_changed,
        collisions.more_accepted_changed,
    ) = fitting(found.accepted_changed, &mut room);
    (collisions.shared_anchors, collisions.more_shared_anchors) =
        fitting(found.shared_anchors, &mut room);
    (
        collisions.likely_duplicates,
        collisions.more_likely_duplicates,
    ) = fitting(found.likely_duplicates, &mut room);
    (collisions.ignored_anchors, collisions.more_ignored_anchors) =
        fitting(found.ignored_anchors, &mut room);
    (answer.repaired, answer.more_repaired) = fitting(repaired, &mut room);
    (answer.left, answer.more_left) = fitting(left, &mut room);
    answer
}

/// The lists [`fit`] fills.
const LISTS: usize = 6;

/// The bytes of a list's key and brackets beyond its items, at the
/// longest key: `,"likely_duplicates":[]`.
const LIST_FRAME: usize = 23;

/// The leading `items` whose JSON fits `room`, each with the comma before
/// it, taken from `room`, and how many did not fit.
fn fitting<T: Output>(items: Vec<T>, room: &mut usize) -> (Vec<T>, usize) {
    let total = items.len();
    let mut kept = Vec::new();
    for item in items {
        let bytes = json_len(&to_value(&item)).saturating_add(1);
        if bytes > *room {
            break;
        }
        *room -= bytes;
        kept.push(item);
    }
    let more = total - kept.len();
    (kept, more)
}

const OP_KIND: Tag<OpKind> = Tag {
    all: &OpKind::ALL,
    name: OpKind::as_str,
};
const WARNING_NAME: Tag<WarningName> = Tag {
    all: &WarningName::ALL,
    name: WarningName::as_str,
};

/// A warning: the argument and the rule, as a refusal names them, and for
/// a pattern's match the pattern by its index, whose message `patterns`
/// carries. The op is the one `ops` names at the index the argument path
/// gives.
impl Output for Warning {
    fn declare(fields: &mut Shown<'_, Self>) {
        let field = "The argument, as `ops[2].reason`, `ops[2].proof` or `origin`.";
        fields.required("field", field, &Str, |warning| &warning.field);
        let rule = "The rule's name: `pattern`, a `warn` pattern of `[quality]` matched; \
                    `expect_proof`, `[quality] expect_proof` is set and the op leaves its \
                    decision anchored at a symbol with no proof, which a test or a rule would \
                    hold, or its reason says why none can.";
        fields.required("rule", rule, &WARNING_NAME, |warning| warning.kind.name());
        let pattern = "With `rule: \"pattern\"`: the pattern's index in `[quality] patterns`.";
        fields.optional("pattern", pattern, &Count, |warning| {
            warning.kind.matched().map(|matched| &matched.pattern)
        });
        let at = "With `rule: \"pattern\"`: the byte offset of the match in the argument's \
                  text.";
        fields.optional("at", at, &Count, |warning| {
            warning.kind.matched().map(|matched| &matched.at)
        });
    }
}

impl Output for PatternNote {
    fn declare(fields: &mut Shown<'_, Self>) {
        let index = "The pattern's index in `[quality] patterns`.";
        fields.required("index", index, &Count, |note| &note.index);
        fields.required("message", "What the pattern says.", &Str, |note| {
            &note.message
        });
    }
}

const CHANGED: Items<Tag<Field>> = Items {
    item: Tag {
        all: &Field::CHANGEABLE,
        name: Field::as_str,
    },
};
const PENDING: Tag<Pending> = Tag {
    all: &Pending::ALL,
    name: Pending::as_str,
};
const STATUS: Tag<StatusName> = Tag {
    all: &StatusName::ALL,
    name: StatusName::as_str,
};

impl Output for Done {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("op", "The op's kind.", &OP_KIND, |done| &done.op);
        let name = "The node it names first; a merge's survivor; the first decision a \
                    repair changed, empty when it changed none.";
        fields.required("name", name, &Str, |done| &done.name);
        fields.optional("to", "A rename's new name.", &Str, |done| {
            done.to.as_deref()
        });
        let absorbed = "A merge's removed decision.";
        fields.optional("absorbed", absorbed, &Str, |done| done.absorbed.as_deref());
        let heir = "Where a remove pointed the edges to its decision.";
        fields.optional("repoint_to", heir, &Str, |done| done.repoint_to.as_deref());
        let changed = "A revise's changed fields.";
        fields.optional("changed", changed, &CHANGED, |done| {
            (!done.changed.is_empty()).then_some(&done.changed)
        });
        let status = "The decision's new status, when the op changed it.";
        fields.optional("status", status, &STATUS, |done| done.status.as_ref());
        let removal = "On a remove or merge of a decision the owner accepted once, which keeps \
                       its file with `[removal]` until the owner answers: `governs` when it \
                       asks the owner first and governs until then, nothing else changed; \
                       `stopped` when it stopped governing and the op's effects ran.";
        fields.optional("removal", removal, &PENDING, |done| done.removal.as_ref());
        let rewrote = "Files of other nodes it rewrote: edges repointed, a component's \
                       decisions renamed, the decisions a repair changed after its first.";
        fields.optional("rewrote", rewrote, &Count, |done| {
            (done.rewrote > 0).then_some(&done.rewrote)
        });
        let more = "Its warnings not listed in `warnings`.";
        fields.optional("more_warnings", more, &Count, |done| {
            (done.more_warnings > 0).then_some(&done.more_warnings)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::MAX_TOOL_RESULT_BYTES;
    use crate::store::limits::{
        MAX_ALTERNATIVE_BYTES, MAX_BATCH_OPS, MAX_LIST_ITEMS, MAX_NAME_BYTES, MAX_TEXT_FIELD_BYTES,
    };
    use crate::store::{Anchor, GivenAnchors, WarnMatch, WarningKind};
    use crate::tools::apply::collisions::{
        AcceptedChange, Change, HOLDERS, IgnoredAnchor, SharedAnchor,
    };
    use crate::tools::apply::duplicates::{Duplicates, NEAREST, Nearest};

    /// The longest result a batch can have fits the result budget whole.
    ///
    /// The arithmetic. An op's entry is longest for a merge, two names of
    /// `MAX_NAME_BYTES`, a count of 20 digits and the removal that waits
    /// for the owner, with the count of its warnings not listed: about 370
    /// bytes, 18.5 KB for fifty. A `warn` pattern warns once per op, so
    /// fifty ops can draw 1,600 warnings, which no result lists beside the
    /// ops: each op, and the batch's origin, lists `MAX_WARNINGS_PER_OP`
    /// and counts the rest. A listed warning names its argument, the rule,
    /// the pattern by its index and the offset, at most about 82 bytes,
    /// and a merge's names the survivor's anchors, about 70: 3.6 KB for
    /// fifty merges and the origin. The message of each pattern a warning names is
    /// carried once: 32 frames of about 25 bytes and at most
    /// `MAX_WARN_MESSAGES_BYTES` of escaped messages, 2.3 KB. A likely
    /// duplicate's warning names a decision and its three nearest with
    /// their scores, about 700 bytes at `MAX_NAME_BYTES`. Fifty take 35 KB,
    /// which no result holds beside the rest; a shared anchor, a name and
    /// an anchor at their limits beside three names, takes about 1.2 KB, and
    /// a batch gives thousands. The accepted decisions changed, one per op
    /// at most (revised, removed or merged), the repairs written and the
    /// stale anchors left take more still, and so does an anchor on a path
    /// git ignores, one per anchor or test given. So these lists fill what room is
    /// left, in that order, and six counts of at most 20 digits, four in
    /// the collisions' object, count the others, about 270 bytes. About
    /// 24.4 KB of the 24 KiB: the room left holds no item of these lists,
    /// and every item is counted.
    #[test]
    fn the_longest_result_of_a_full_batch_fits_the_budget() {
        use crate::store::limits::{
            MAX_ANCHOR_PATH_BYTES, MAX_ANCHOR_SYMBOL_BYTES, MAX_QUALITY_PATTERNS,
            MAX_WARN_MESSAGES_BYTES, MAX_WARNINGS_PER_OP,
        };

        let name = || "n".repeat(MAX_NAME_BYTES);
        let unlisted = MAX_QUALITY_PATTERNS - MAX_WARNINGS_PER_OP;
        let warning = |op: Option<usize>, argument: &str| Warning {
            field: match op {
                Some(index) => format!("ops[{index}].{argument}"),
                None => "origin".into(),
            },
            op,
            kind: WarningKind::Pattern(WarnMatch {
                pattern: MAX_QUALITY_PATTERNS - 1,
                at: MAX_TEXT_FIELD_BYTES,
            }),
        };
        let alternative = format!("add_alternatives[{}]", MAX_LIST_ITEMS - 1);
        // Each op with the longest argument a warning of it may name: a
        // merge's names the survivor's anchors, and a remove writes no text.
        let (longest, argument) = OpKind::ALL
            .into_iter()
            .map(|op| {
                let mut done = Done {
                    op,
                    name: name(),
                    to: None,
                    absorbed: None,
                    repoint_to: None,
                    changed: Vec::new(),
                    status: None,
                    removal: None,
                    rewrote: usize::MAX,
                    more_warnings: unlisted,
                };
                let mut argument = Some(alternative.as_str());
                match op {
                    OpKind::Rename | OpKind::RenameComponent => done.to = Some(name()),
                    OpKind::Merge => {
                        done.absorbed = Some(name());
                        done.removal = Some(Pending::Stopped);
                        argument = Some("anchors");
                    }
                    OpKind::Remove => {
                        done.repoint_to = Some(name());
                        done.removal = Some(Pending::Stopped);
                        done.more_warnings = 0;
                        argument = None;
                    }
                    OpKind::Revise => {
                        let decision = |&field: &Field| field != Field::Description;
                        done.changed = Field::CHANGEABLE.into_iter().filter(decision).collect();
                        done.status = Some(StatusName::Proposed);
                    }
                    OpKind::ReviseComponent => done.changed = vec![Field::Description],
                    OpKind::RepairAnchors => done.changed = vec![Field::Anchors, Field::Proof],
                    OpKind::RemoveProof => done.changed = vec![Field::Proof],
                    OpKind::Record | OpKind::AddComponent | OpKind::RemoveComponent => {}
                }
                (done, argument)
            })
            .max_by_key(|(done, argument)| {
                let warned = argument.map_or(0, |argument| {
                    let warned = warning(Some(MAX_BATCH_OPS - 1), argument);
                    to_value(&warned).to_string().len()
                });
                to_value(done).to_string().len() + warned
            })
            .unwrap();
        let listed = (0..MAX_BATCH_OPS)
            .filter(|_| argument.is_some())
            .map(Some)
            .chain([None]);
        // Every `"` is written escaped, two bytes, as the bound counts it.
        let quotes = MAX_WARN_MESSAGES_BYTES / 2 / MAX_QUALITY_PATTERNS;
        let applied = Applied {
            ops: vec![longest; MAX_BATCH_OPS],
            warnings: listed
                .flat_map(|op| vec![warning(op, argument.unwrap_or_default()); MAX_WARNINGS_PER_OP])
                .collect(),
            more_origin_warnings: unlisted,
            patterns: (0..MAX_QUALITY_PATTERNS)
                .map(|index| PatternNote {
                    index,
                    message: "\"".repeat(quotes),
                })
                .collect(),
            written: usize::MAX,
            removed: usize::MAX,
            repaired: Vec::new(),
            left: Vec::new(),
            given: GivenAnchors::default(),
        };
        let anchor = || {
            let file = "f".repeat(MAX_ANCHOR_PATH_BYTES);
            Anchor::new(file, Some("s".repeat(MAX_ANCHOR_SYMBOL_BYTES))).unwrap()
        };
        let written = crate::store::Repaired {
            decision: name(),
            from: anchor(),
            to: anchor(),
        };
        let left = Left {
            decision: name(),
            anchor: anchor().to_string(),
            cause: "its file defines nothing its symbol names".into(),
        };
        let nearest = Nearest {
            decision: name(),
            score: "1.000000".into(),
        };
        let warned = Duplicates {
            decision: name(),
            nearest: vec![nearest; NEAREST],
        };
        let shared = SharedAnchor {
            decision: name(),
            anchor: anchor().to_string(),
            with: vec![name(); HOLDERS],
            more_with: usize::MAX,
        };
        let changed = AcceptedChange {
            decision: name(),
            change: Change::Revised,
        };
        let ignored = IgnoredAnchor {
            decision: name(),
            anchor: anchor().to_string(),
            path: crate::sources::IgnoredPath::Directory,
        };
        // Each op gives its decision a whole list of anchors and a test.
        let given = MAX_BATCH_OPS * MAX_LIST_ITEMS;
        let references = given + MAX_BATCH_OPS;
        let found = Collisions {
            accepted_changed: vec![changed; MAX_BATCH_OPS],
            shared_anchors: vec![shared; given],
            likely_duplicates: vec![warned; MAX_BATCH_OPS],
            ignored_anchors: vec![ignored; references],
            ..Collisions::default()
        };
        // An op with no `repairs` repairs every decision that holds
        // a stale anchor, as many as the graph holds.
        let repairs = 10_000;
        let applied = Applied {
            repaired: vec![written; repairs],
            ..applied
        };
        let answer = fit(applied, found, vec![left; repairs]);

        let bytes = to_value(&answer).to_string().len();
        assert!(bytes <= MAX_TOOL_RESULT_BYTES, "{bytes} bytes");
        let collisions = &answer.collisions;
        let accounted = [
            collisions.accepted_changed.len() + collisions.more_accepted_changed,
            collisions.shared_anchors.len() + collisions.more_shared_anchors,
            collisions.likely_duplicates.len() + collisions.more_likely_duplicates,
            collisions.ignored_anchors.len() + collisions.more_ignored_anchors,
            answer.repaired.len() + answer.more_repaired,
            answer.left.len() + answer.more_left,
        ];
        assert_eq!(
            accounted,
            [
                MAX_BATCH_OPS,
                given,
                MAX_BATCH_OPS,
                references,
                repairs,
                repairs
            ]
        );
    }

    /// The longest refusal of every rule whose message a batch bounds fits
    /// the budget uncut: names of `MAX_NAME_BYTES`, the longest argument
    /// path, an element and a quoted match at their limits. An issue's
    /// message lists what `check` names, a cycle every member, and the
    /// refusal is cut like any long payload.
    #[test]
    fn the_longest_refusal_fits_the_budget() {
        use crate::store::limits::{MAX_PATTERN_MESSAGE_BYTES, MAX_QUOTED_MATCH_BYTES};
        use crate::store::{
            NodeFile, NodeKind, OpAt, PatternMatch, QualityFault, Refusal, Rule, TextFault,
            TextField,
        };
        use crate::tools::result::ToolError;

        let name = || "n".repeat(MAX_NAME_BYTES);
        let names = || vec![name(); 1_000];
        let rules = [
            Rule::NameTaken {
                name: name(),
                holder: NodeKind::Component,
            },
            Rule::Dependents { names: names() },
            Rule::InUse { decisions: names() },
            Rule::Cycle { members: names() },
            Rule::NotHeld {
                element: "\"".repeat(MAX_ALTERNATIVE_BYTES),
            },
            Rule::Text {
                field: TextField::Reason,
                fault: TextFault::ToolMarkup {
                    found: "</function_calls".into(),
                    at: MAX_TEXT_FIELD_BYTES,
                },
            },
            Rule::Quality(QualityFault::Pattern(PatternMatch {
                index: 31,
                at: MAX_TEXT_FIELD_BYTES,
                found: format!("{}...", "\"".repeat(MAX_QUOTED_MATCH_BYTES)),
                message: "\"".repeat(MAX_PATTERN_MESSAGE_BYTES),
            })),
            Rule::FileTooLarge {
                file: NodeFile::Decision(name()),
                bytes: usize::MAX,
                max: usize::MAX,
            },
            Rule::PatternWork,
            Rule::Quality(QualityFault::GaveUp { index: usize::MAX }),
            Rule::Quality(QualityFault::CacheTotal {
                largest: usize::MAX,
            }),
        ];
        for rule in rules {
            let refusal = Refusal {
                op: Some(OpAt {
                    index: MAX_BATCH_OPS - 1,
                    kind: OpKind::RenameComponent,
                    target: name(),
                }),
                field: Some(format!("add_alternatives[{}]", MAX_LIST_ITEMS - 1)),
                rule,
            };
            let error = ToolError::from(refusal);
            let bytes = serde_json::json!({ "error": error }).to_string().len();
            assert!(bytes <= MAX_TOOL_RESULT_BYTES, "{bytes} bytes");
        }
    }
}
