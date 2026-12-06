//! What a decision of the brief shows, and how one is made to fit a page.
//!
//! A decision shows its name, component, status, the marks of its status
//! and of what holds it, its choice, its anchors, and with files the anchor
//! that reached one; at `full` depth its reason and alternatives too. A proposed decision
//! carries the `origin` that proposed it, a proposed revision the choice
//! the owner accepted, and one whose removal waits for the owner that
//! removal.
//!
//! One that passes a page alone has its longest texts cut until it fits,
//! each ending in the marker [`cut`] writes; when cutting them cannot make
//! it fit, it leaves out its alternatives, then its anchors but the one
//! that matched, counting each. What is left is bounded far below a page
//! ([`BriefItem::fitted`]), so every decision a brief selects is listed
//! with its name, status and choice.

use std::cmp::Reverse;

use serde_json::Value;

use crate::store::{ASKS_FIRST, Decision, HELD_BY, Label, ProofKind, Removal, StatusName};
use crate::tools::paging::{DecisionsPage, PagedDecision, cut};
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::json_len;

/// A page of a brief: its decisions, and what it says of the paths asked
/// beside them, the same on every page.
pub(crate) struct BriefPage {
    pub(super) decisions: DecisionsPage<BriefItem>,
    pub(super) paths: PathNotes,
}

/// What a brief of files says of its paths beside the decisions that
/// reach them; nothing on a brief of a component.
#[derive(Debug, Default)]
pub(super) struct PathNotes {
    /// The positions in `files` of the paths that name nothing under the
    /// code root.
    pub(super) missing: Vec<usize>,
    /// Each path with decisions anchored below it.
    pub(super) below: Vec<Below>,
    /// The decisions of `project`, on a brief that lists none, where any.
    pub(super) project_wide: Option<usize>,
}

/// A path asked, by its position in `files`, and the decisions anchored
/// below it.
#[derive(Debug)]
pub(super) struct Below {
    pub(super) position: usize,
    pub(super) decisions: usize,
}

/// How much of each decision a brief shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Depth {
    /// Its choice, status and anchors.
    Choices,
    /// Its reason and alternatives too.
    Full,
}

/// A decision as the brief shows it.
#[derive(Debug, Clone)]
pub(crate) struct BriefItem {
    decision: String,
    component: String,
    status: StatusName,
    asks_first: bool,
    revised: bool,
    held_by: Option<ProofKind>,
    /// On a proposed decision alone.
    origin: Option<String>,
    choice: String,
    /// On a proposed revision alone.
    accepted_choice: Option<String>,
    /// The removal or merge that waits for the owner.
    removal: Option<Removal>,
    /// At `full` depth alone, as `alternatives`.
    reason: Option<String>,
    alternatives: Option<Vec<String>>,
    /// The alternatives left out to fit a page.
    alternatives_omitted: usize,
    /// Each anchor, `file` or `file::symbol`, in its file's order.
    anchors: Vec<String>,
    /// The anchors left out to fit a page.
    anchors_omitted: usize,
    /// With files alone.
    matched: Option<Matched>,
}

/// The anchor of a decision that reaches one of the files asked nearest.
#[derive(Debug, Clone)]
pub(super) struct Matched {
    pub(super) path: String,
    pub(super) anchor: String,
}

impl BriefItem {
    /// `decision`, named `name`, as a brief of `depth` shows it.
    pub(super) fn new(name: &str, decision: &Decision, asks_first: bool, depth: Depth) -> Self {
        let label = Label::of(decision, asks_first);
        let full = depth == Depth::Full;
        // clone: the page outlives the state it reads.
        Self {
            decision: name.to_owned(),
            component: decision.component.clone(),
            status: label.status,
            asks_first,
            revised: label.revised,
            held_by: label.held_by,
            origin: label.origin.map(str::to_owned),
            choice: decision.choice.clone(),
            accepted_choice: label.accepted_choice.map(str::to_owned),
            removal: label.removal.cloned(),
            reason: full.then(|| decision.reason.clone()),
            alternatives: full.then(|| decision.alternatives.clone()),
            alternatives_omitted: 0,
            anchors: decision.anchors.iter().map(ToString::to_string).collect(),
            anchors_omitted: 0,
            matched: None,
        }
    }

    /// The item with the anchor that reached a file.
    pub(super) fn matched(self, matched: Matched) -> Self {
        Self {
            matched: Some(matched),
            ..self
        }
    }

    /// The texts a page may cut: each but its name, a status and an
    /// anchor, which their limits bound.
    fn texts(&mut self) -> Vec<&mut String> {
        let alternatives = self.alternatives.iter_mut().flatten();
        let removal = self
            .removal
            .as_mut()
            .and_then(|removal| removal.origin.as_mut());
        let optional = [
            &mut self.origin,
            &mut self.accepted_choice,
            &mut self.reason,
        ];
        [&mut self.component, &mut self.choice]
            .into_iter()
            .chain(optional.into_iter().flatten())
            .chain(removal)
            .chain(alternatives)
            .collect()
    }

    /// Cut the texts, the longest first, until the item fits `room` bytes
    /// or a cut saves nothing; whether it fits. A cut's saving is measured
    /// on its text alone, so the cost is the item's size.
    fn cut_texts(&mut self, room: usize) -> bool {
        let mut over = json_len(&to_value(&*self)).saturating_sub(room);
        let mut texts = self.texts();
        texts.sort_by_key(|text| Reverse(text.len()));
        for text in texts {
            if over == 0 {
                break;
            }
            let before = json_len(&Value::from(text.as_str()));
            cut(text, over);
            let saved = before.saturating_sub(json_len(&Value::from(text.as_str())));
            if saved == 0 {
                break;
            }
            over = over.saturating_sub(saved);
        }
        json_len(&to_value(&*self)) <= room
    }

    /// Leave out the alternatives, counting them.
    fn shed_alternatives(&mut self) {
        if let Some(alternatives) = &mut self.alternatives {
            self.alternatives_omitted = alternatives.len();
            alternatives.clear();
        }
    }

    /// Leave out the anchors but the one that matched, once, counting
    /// them: two anchors may share a spelling (`a::b::c` is the file `a`
    /// with the symbol `b::c`, or the file `a::b` with `c`), so the anchor
    /// kept is the matched one, never those spelt like it.
    fn shed_anchors(&mut self) {
        let before = self.anchors.len();
        // clone: the matched anchor is shown in `anchors` too.
        self.anchors = self
            .matched
            .iter()
            .map(|matched| matched.anchor.clone())
            .collect();
        self.anchors_omitted = before.saturating_sub(self.anchors.len());
    }
}

impl PagedDecision for BriefItem {
    const TOTAL: &'static str = "The decisions selected, on every page.";
    const ORDER: &'static str = "The page's, in their order: those that ask the owner first, \
                                 then by the anchor that reaches a file (a symbol in it, the \
                                 file, a directory above it, the nearer first), then by name.";

    /// The decision whole, or its texts cut; when that cannot fit it, its
    /// alternatives left out, then its anchors but the matched one, and
    /// its texts cut again; `None` when it passes `room` even so. For a
    /// decision the store loads that is unreachable: so made, it is a name
    /// of at most 255 bytes, its marks, one anchor and the matched path of
    /// at most 500 + 2 + 200 and 500 bytes, each at most doubled by JSON's
    /// escapes, and six texts cut to a marker of at most 36 bytes, under
    /// 6 KiB beside a page's room of over 19 KiB, which the notes of 100
    /// paths ([`PathNotes`]) leave it.
    fn fitted(mut self, room: usize) -> Option<Self> {
        if json_len(&to_value(&self)) <= room {
            return Some(self);
        }
        for shed in [Self::shed_alternatives, Self::shed_anchors] {
            // clone: the texts are cut only where cutting them alone fits.
            let mut cut = self.clone();
            if cut.cut_texts(room) {
                return Some(cut);
            }
            shed(&mut self);
        }
        self.cut_texts(room).then_some(self)
    }
}

impl Output for BriefItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let decision = "Its name, the stem of its file under .trurlic/decisions/.";
        fields.required("decision", decision, &Str, |item| &item.decision);
        let component = "Its component, or `project`.";
        fields.required("component", component, &Str, |item| &item.component);
        let status = Tag {
            all: &StatusName::ALL,
            name: StatusName::as_str,
        };
        let about = "`accepted` once the owner accepted it, else `proposed`: a proposed one that \
                     asks first may not be built on.";
        fields.required("status", about, &status, |item| &item.status);
        fields.required("asks_first", ASKS_FIRST, &Bool, |item| &item.asks_first);
        let revised = "Whether it is a proposed revision of an accepted decision.";
        fields.required("revised", revised, &Bool, |item| &item.revised);
        let held_by = Tag {
            all: &ProofKind::ALL,
            name: ProofKind::as_str,
        };
        fields.optional("held_by", HELD_BY, &held_by, |item| item.held_by.as_ref());
        let origin = "On a proposed decision: the change that proposed it, as `apply` was given \
                      it.";
        fields.optional("origin", origin, &Str, |item| item.origin.as_deref());
        let choice = "Its choice as its file holds it: on a revision, the proposed one. Cut \
                      with the marker `... [N bytes cut]` on a page it passes alone, as each \
                      text is.";
        fields.required("choice", choice, &Str, |item| &item.choice);
        let accepted = "On a revision: the choice the owner accepted. Where the decision asks \
                        the owner first it binds until the owner answers; elsewhere `choice` \
                        binds.";
        fields.optional("accepted_choice", accepted, &Str, |item| {
            item.accepted_choice.as_deref()
        });
        let removal = "The removal or merge of it that waits for the owner: it binds until the \
                       owner confirms the removal; one that stopped its decision is in no brief.";
        let kind = Nested::<Removal>::new();
        fields.optional("removal", removal, &kind, |item| item.removal.as_ref());
        declare_lists(fields);
        let matched = "With `files`: the anchor that reaches one of them nearest, and that file.";
        let kind = Nested::<Matched>::new();
        fields.optional("matched", matched, &kind, |item| item.matched.as_ref());
    }
}

/// The fields of a [`BriefItem`] a page may leave out to fit: its reason
/// and alternatives, its anchors, and how many of each it left out.
fn declare_lists(fields: &mut Shown<'_, BriefItem>) {
    let reason = "With `depth: \"full\"`: its reason.";
    fields.optional("reason", reason, &Str, |item| item.reason.as_deref());
    let alternatives = "With `depth: \"full\"`: its alternatives, in its file's order.";
    fields.optional("alternatives", alternatives, &Texts, |item| {
        item.alternatives.as_ref()
    });
    let alternatives_omitted = "The alternatives left out, as they pass a page alone: its \
                                file holds them.";
    fields.optional(
        "alternatives_omitted",
        alternatives_omitted,
        &Count,
        |item| (item.alternatives_omitted > 0).then_some(&item.alternatives_omitted),
    );
    let anchors = "Its anchors, `file` or `file::symbol`, in its file's order.";
    fields.required("anchors", anchors, &Texts, |item| &item.anchors);
    let anchors_omitted = "The anchors left out, as they pass a page alone: `anchors` holds \
                           the matched one alone, or none, and its file holds them all.";
    fields.optional("anchors_omitted", anchors_omitted, &Count, |item| {
        (item.anchors_omitted > 0).then_some(&item.anchors_omitted)
    });
}

impl Output for BriefPage {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.inline(|page| &page.decisions);
        fields.inline(|page| &page.paths);
    }
}

impl Output for PathNotes {
    fn declare(fields: &mut Shown<'_, Self>) {
        let missing = "With `files`, where any: the positions in `files`, from 0, of the paths \
                       that name nothing under the code root, a file not yet written or a \
                       misspelt one; a path that differs from a file's in case is one, and so \
                       is one through a symlink, which the walk does not follow, so no anchor \
                       lies there.";
        let kind = Items { item: Count };
        fields.optional("missing", missing, &kind, |notes| {
            (!notes.missing.is_empty()).then_some(&notes.missing)
        });
        let below = "With `files`, where any: each path with decisions anchored below it, a \
                     directory, which no brief lists: `trurlic map --json --decisions <path>` \
                     lists them, with those at it.";
        let kind = Items {
            item: Nested::<Below>::new(),
        };
        fields.optional("below", below, &kind, |notes| {
            (!notes.below.is_empty()).then_some(&notes.below)
        });
        let project_wide = "With `files`, on a brief that lists no decision: the project-wide \
                            decisions, of the component `project`, which no file's brief lists \
                            unless one is anchored on it; `component: \"project\"` lists them. \
                            Absent where there is none.";
        fields.optional("project_wide", project_wide, &Count, |notes| {
            notes.project_wide.as_ref()
        });
    }
}

impl Output for Below {
    fn declare(fields: &mut Shown<'_, Self>) {
        let position = "The path's position in `files`, from 0.";
        fields.required("position", position, &Count, |below| &below.position);
        let decisions = "The decisions with an anchor below the path.";
        fields.required("decisions", decisions, &Count, |below| &below.decisions);
    }
}

impl Output for Matched {
    fn declare(fields: &mut Shown<'_, Self>) {
        let path = "The file or directory asked, in an anchor's spelling.";
        fields.required("path", path, &Str, |matched| &matched.path);
        let anchor = "The anchor, `file` or `file::symbol`: at a symbol in the path, at the \
                      path, or at a directory above it.";
        fields.required("anchor", anchor, &Str, |matched| &matched.anchor);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::budget::MAX_TOOL_RESULT_BYTES;
    use crate::store::testing::{sample_decision, wide};
    use crate::store::{AcceptedText, Anchor, Status};
    use crate::tools::paging::decisions_page;
    use crate::tools::result::ToolResult;

    /// The one page of `item` alone, read back: it fits the budget uncut.
    fn alone(item: BriefItem) -> Value {
        let page = decisions_page(vec![item], None, 0).unwrap();
        let text = ToolResult::structured(to_value(&page)).text().to_owned();
        assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
        let page: Value = serde_json::from_str(&text).unwrap();
        assert!(page.get("truncated").is_none(), "{page}");
        page["decisions"][0].clone()
    }

    /// A decision too large for a page alone is listed all the same, with
    /// its name, status and choice: a long choice cut, long alternatives
    /// cut, many alternatives left out and counted, and many long anchors
    /// left out but the matched one and counted, the choice kept whole.
    #[test]
    fn a_decision_too_large_for_a_page_alone_is_listed_cut_or_counted() {
        let mut long_choice = sample_decision("store");
        long_choice.choice = "c".repeat(MAX_TOOL_RESULT_BYTES);
        let item = alone(BriefItem::new("d", &long_choice, false, Depth::Choices));
        assert!(item["choice"].as_str().unwrap().ends_with(" bytes cut]"));

        let mut long_alternatives = sample_decision("store");
        long_alternatives.alternatives = vec!["a".repeat(1_000); 100];
        let item = alone(BriefItem::new("d", &long_alternatives, false, Depth::Full));
        assert_eq!(item["alternatives"].as_array().unwrap().len(), 100);

        let mut many = sample_decision("store");
        many.alternatives = vec!["a".into(); 10_000];
        let item = alone(BriefItem::new("d", &many, false, Depth::Full));
        assert_eq!(item["alternatives_omitted"], 10_000, "{item}");

        let anchored = wide();
        let matched = Matched {
            path: "src/lib.rs".into(),
            anchor: "src/lib.rs".into(),
        };
        for depth in [Depth::Choices, Depth::Full] {
            let item = BriefItem::new("d", &anchored, false, depth).matched(matched.clone());
            let item = alone(item);
            assert_eq!(
                [&item["anchors"], &item["anchors_omitted"], &item["choice"]],
                [&json!(["src/lib.rs"]), &json!(100), &json!(anchored.choice)]
            );
        }
    }

    /// Anchors that share one spelling, the file `src/...` with each tail
    /// of `::b::b...` as its symbol and the whole as a file, pass a page
    /// together: the shed keeps the matched one once, so the decision fits.
    #[test]
    fn anchors_of_one_spelling_are_shed_to_the_matched_one_once() {
        let spelling = format!("src/{}{}", "a".repeat(290), "::b".repeat(66));
        let splits = spelling.match_indices("::").map(|(at, _)| at);
        let mut anchors: Vec<Anchor> = splits
            .map(|at| Anchor::new(spelling[..at].into(), Some(spelling[at + 2..].into())))
            .map(Result::unwrap)
            .collect();
        anchors.push(Anchor::new(spelling.clone(), None).unwrap());
        let mut decision = sample_decision("store");
        decision.anchors = anchors.into_iter().collect();
        assert_eq!(decision.anchors.len(), 67);
        let matched = Matched {
            path: "src".into(),
            anchor: spelling.clone(),
        };

        let item = alone(BriefItem::new("d", &decision, false, Depth::Choices).matched(matched));

        assert_eq!(
            [&item["anchors"], &item["anchors_omitted"]],
            [&json!([spelling]), &json!(66)]
        );
    }

    /// A decision of `status`, its text the owner's when `accepted_choice`
    /// is given, written by the change `origin`.
    fn labelled(accepted_choice: Option<&str>, proposed: bool) -> Decision {
        let mut decision = sample_decision("store");
        decision.origin = Some("the change".into());
        decision.status = match (proposed, accepted_choice) {
            (false, _) => Status::Accepted { via: None },
            (true, accepted) => Status::Proposed {
                accepted_text: accepted.map(|choice| AcceptedText {
                    choice: choice.into(),
                    reason: "Accepted reason".into(),
                    alternatives: Vec::new(),
                    via: None,
                    proof: None,
                }),
            },
        };
        decision
    }

    /// The labels of `decision` as the brief shows them: its status, its
    /// mark of a revision, its origin, its choice and its accepted choice.
    fn labels(decision: &Decision, asks_first: bool) -> Value {
        let item = to_value(&BriefItem::new("d", decision, asks_first, Depth::Choices));
        let keys = ["status", "revised", "origin", "choice", "accepted_choice"];
        keys.map(|key| item.get(key).cloned().unwrap_or_default())
            .into()
    }

    /// A decision whose removal waits shows it, with the change that
    /// proposed it: it binds until the owner answers.
    #[test]
    fn a_decision_whose_removal_waits_is_labelled_with_it() {
        let mut decision = labelled(None, false);
        decision.removal = Some(Removal {
            origin: Some("one decision".into()),
            stopped: false,
            kind: crate::store::RemovalKind::Merge {
                into: "survivor".into(),
            },
        });

        let item = to_value(&BriefItem::new("d", &decision, true, Depth::Choices));

        let shown = json!({ "origin": "one decision", "stopped": false, "merge_into": "survivor" });
        assert_eq!(item["removal"], shown);
        assert_eq!(item["status"], "accepted");
    }

    /// Accepted: no origin. Proposed: its origin. A revision: marked, with
    /// its origin, the proposed choice and the accepted one, whether or not
    /// it asks first, which `asks_first` tells.
    #[test]
    fn a_decision_is_labelled_by_its_status_and_its_revision() {
        let accepted = labelled(None, false);
        let proposed = labelled(None, true);
        let revision = labelled(Some("Accepted choice"), true);
        let choice = "Choice of the sample";
        let revised = json!(["proposed", true, "the change", choice, "Accepted choice"]);
        let cases = [
            (&accepted, json!(["accepted", false, null, choice, null])),
            (
                &proposed,
                json!(["proposed", false, "the change", choice, null]),
            ),
            (&revision, revised),
        ];
        for (decision, expected) in cases {
            for asks_first in [false, true] {
                assert_eq!(labels(decision, asks_first), expected, "{asks_first}");
            }
        }
    }
}
