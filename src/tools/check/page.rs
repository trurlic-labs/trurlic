//! `check`'s verdict as JSON: a page of its items within the result
//! budget, every page carrying the exit status, the counts by severity
//! and the prompt that applies the repairs. The items are one order, the
//! order the text form prints them, errors first: a page lists them from a
//! position while they fit, each in the list of its part, and `next` names
//! the position of the first item after it, so a walk from `next` to
//! `next` lists each item once.
//!
//! No item is too large for a page. One that passes a page's room alone
//! has its longest texts cut until it fits ([`cut_to_fit`]), each ending
//! in the count of the bytes it left out, its other fields whole: those
//! are bounded, a name and a rule's paths by the file system, an anchor
//! and a repair by the anchor's limits, a rule's entry by the path
//! grammar's, a kind, a severity and a rule's cause by their names.

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::lint::Severity;
use crate::lint::rules::{RuleFinding, Undecided};
use crate::store::Placement;
use crate::tools::paging::{cut_to_fit, fill, position};
use crate::tools::result::ToolError;
use crate::tools::review::AcceptedItem;
use crate::tools::spec::output::{Count, Items, Nested, Str};
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::status::{AnchorItem, HistoryItem, IssueItem, PLACEMENT};
use crate::tools::truncate::json_len;

use super::rules::RuleItem;
use super::verdict::{Counts, FileItem, Item, Judged, PatternItem, UnreadItem, Verdict};

/// What `trurlic check --json` prints: a page of the verdict.
pub(crate) struct CheckPage {
    /// 1 when an item of the verdict is an error, else 0.
    exit_code: usize,
    placement: Placement,
    counts: Counts,
    /// The items of the verdict.
    total: usize,
    issues: Vec<Judged<IssueItem>>,
    placement_issues: Vec<Judged<IssueItem>>,
    patterns: Vec<Judged<PatternItem>>,
    history: Vec<Judged<HistoryItem>>,
    accepted: Vec<Judged<AcceptedItem>>,
    non_canonical: Vec<Judged<FileItem>>,
    anchors: Vec<AnchorItem<Severity>>,
    rules: Vec<RuleItem>,
    unread_worktrees: Vec<Judged<UnreadItem>>,
    repair_prompt: Option<String>,
    /// The items after the page.
    omitted: usize,
    /// The position of the first item after the page.
    next: Option<usize>,
}

impl CheckPage {
    /// The errors of the verdict, on every page: `trurlic check` fails
    /// when there is one.
    pub(crate) const fn errors(&self) -> usize {
        self.counts.errors
    }

    /// Add `item` to the list of its part.
    fn list(&mut self, item: Item) {
        match item {
            Item::Issue(issue) => self.issues.push(issue),
            Item::Placement(issue) => self.placement_issues.push(issue),
            Item::Pattern(pattern) => self.patterns.push(pattern),
            Item::History(finding) => self.history.push(finding),
            Item::Accepted(accepted) => self.accepted.push(accepted),
            Item::NonCanonical(file) => self.non_canonical.push(file),
            Item::Anchor(anchor) => self.anchors.push(anchor),
            Item::Rule(rule) => self.rules.push(rule),
            Item::Unread(unread) => self.unread_worktrees.push(unread),
        }
    }
}

/// The page of `verdict` from the position `from`, the flag
/// `--from-position`.
pub(crate) fn page(verdict: Verdict, from: Option<usize>) -> Result<CheckPage, ToolError> {
    let counts = verdict.counts();
    let total = verdict.items.len();
    let start = position(from, total)?;
    let mut page = CheckPage {
        exit_code: usize::from(counts.errors > 0),
        placement: verdict.placement,
        counts,
        total,
        issues: Vec::new(),
        placement_issues: Vec::new(),
        patterns: Vec::new(),
        history: Vec::new(),
        accepted: Vec::new(),
        non_canonical: Vec::new(),
        anchors: Vec::new(),
        rules: Vec::new(),
        unread_worktrees: Vec::new(),
        repair_prompt: verdict.repair_prompt(),
        // The widest values, so the room measured holds every page's notes.
        omitted: usize::MAX,
        next: Some(usize::MAX),
    };
    let room = MAX_TOOL_RESULT_BYTES.saturating_sub(json_len(&to_value(&page)));
    let items = verdict.items.into_iter().skip(start).rev();
    let mut pending: Vec<(Item, usize)> = items.map(|item| (item, room)).collect();
    let filled = fill(
        &mut pending,
        |item, room| Some(cut_to_fit(item, room, texts, bytes)),
        |item, _| bytes(item),
    );
    page.omitted = pending.len();
    let after = start + filled.listed.len();
    page.next = (page.omitted > 0).then_some(after);
    filled.listed.into_iter().for_each(|item| page.list(item));
    Ok(page)
}

/// The bytes `item` takes as JSON in its list, with a comma: one that
/// opens its list takes none, so a page may hold a few bytes less than it
/// could.
fn bytes(item: &Item) -> usize {
    let value = match item {
        Item::Issue(issue) | Item::Placement(issue) => to_value(issue),
        Item::Pattern(pattern) => to_value(pattern),
        Item::History(finding) => to_value(finding),
        Item::Accepted(accepted) => to_value(accepted),
        Item::NonCanonical(file) => to_value(file),
        Item::Anchor(anchor) => to_value(anchor),
        Item::Rule(rule) => to_value(rule),
        Item::Unread(unread) => to_value(unread),
    };
    json_len(&value) + 1
}

/// The texts of `item` a page may cut: each but a name, a path under the
/// graph, a kind, an anchor, a repair or a rule's finding but the name an
/// undecided one spells.
fn texts(item: &mut Item) -> Vec<&mut String> {
    match item {
        Item::Issue(issue) | Item::Placement(issue) => {
            vec![&mut issue.item.subject, &mut issue.item.message]
        }
        Item::Pattern(pattern) => vec![&mut pattern.item.message],
        Item::History(finding) => vec![&mut finding.item.message],
        // Never its restore, a command.
        Item::Accepted(accepted) => vec![&mut accepted.item.accepted_choice],
        Item::NonCanonical(_) => Vec::new(),
        Item::Rule(rule) => match &mut rule.finding.found {
            RuleFinding::Undecided(Undecided {
                written: Some(written),
                ..
            }) => vec![&mut written.name],
            RuleFinding::Broken(_) | RuleFinding::UnknownNode(_) | RuleFinding::Undecided(_) => {
                Vec::new()
            }
        },
        Item::Anchor(anchor) => vec![&mut anchor.finding.cause],
        Item::Unread(unread) => {
            let worktree = unread.item.worktree.as_mut();
            [Some(&mut unread.item.cause), worktree]
                .into_iter()
                .flatten()
                .collect()
        }
    }
}

impl Output for CheckPage {
    fn declare(fields: &mut Shown<'_, Self>) {
        let exit_code = "The status `trurlic check` exits with: 1 when an item is an error, \
                         else 0. On every page.";
        fields.required("exit_code", exit_code, &Count, |page| &page.exit_code);
        let placement = "The placement project.toml states, which git is held to: `tracked` \
                         when the project's git versions the graph, `shared` when the graph is \
                         a repository of its own.";
        fields.required("placement", placement, &PLACEMENT, |page| &page.placement);
        let counts = "The items of the verdict by severity, on every page.";
        let kind = Nested::<Counts>::new();
        fields.required("counts", counts, &kind, |page| &page.counts);
        let total = "The items of the verdict, on every page: the lists below, over all pages, \
                     in the order `trurlic check` prints them, errors, then warnings, then \
                     notes. An item longer than a page has its longest texts cut, each ending \
                     `... [N bytes cut]`.";
        fields.required("total", total, &Count, |page| &page.total);
        declare_graph_lists(fields);
        declare_tree_lists(fields);
        let prompt = "The text to give an agent so it applies every repair through `apply`'s \
                      `repair_anchors`: present when a stale anchor carries a repair and no \
                      item refuses every write. On every page.";
        fields.optional("repair_prompt", prompt, &Str, |page| {
            page.repair_prompt.as_deref()
        });
        let omitted = "The items after the page, when it leaves any out.";
        fields.optional("omitted", omitted, &Count, |page| {
            (page.omitted > 0).then_some(&page.omitted)
        });
        let next = "The position of the first item after the page: `--from-position` lists \
                    from it.";
        fields.optional("next", next, &Count, |page| page.next.as_ref());
    }
}

/// The lists of a [`CheckPage`] that the graph and its own history fill,
/// one a part of the verdict, each holding the page's items of that part.
fn declare_graph_lists(fields: &mut Shown<'_, CheckPage>) {
    let issues = "The graph's validation issues, sorted; each an error.";
    let kind = list::<Judged<IssueItem>>();
    fields.required("issues", issues, &kind, |page| &page.issues);
    let placement = "Each way git contradicts the placement, and a second graph beside a \
                     shared one; each an error.";
    fields.required("placement_issues", placement, &kind, |page| {
        &page.placement_issues
    });
    let patterns = "The first `[quality]` pattern that does not compile, an error: it refuses \
                    every write.";
    let kind = list::<Judged<PatternItem>>();
    fields.required("patterns", patterns, &kind, |page| &page.patterns);
    let history = "What a shared graph's own history lacks, empty under `tracked`: \
                   `locked` and `waiting` are errors, as each refuses every write, the other \
                   kinds warnings the next write mends.";
    let kind = list::<Judged<HistoryItem>>();
    fields.required("history", history, &kind, |page| &page.history);
    let accepted = "Under `shared`, each accepted text the graph's history tells a hand edit \
                    wrote, after the last `accept` or the first commit before any, with the \
                    command that restores its file as it was before that edit; each an error.";
    let kind = list::<Judged<AcceptedItem>>();
    fields.required("accepted", accepted, &kind, |page| &page.accepted);
    let non_canonical = "The graph's files not in canonical form, by path; each a warning, \
                         which `trurlic fmt` mends.";
    let kind = list::<Judged<FileItem>>();
    fields.required("non_canonical", non_canonical, &kind, |page| {
        &page.non_canonical
    });
}

/// The lists of a [`CheckPage`] that the code tree fills, as
/// [`declare_graph_lists`] declares the graph's.
fn declare_tree_lists(fields: &mut Shown<'_, CheckPage>) {
    let anchors = "The anchors that do not plainly resolve, the other worktrees asked: by \
                   severity, then kind, decision and anchor.";
    let kind = list::<AnchorItem<Severity>>();
    fields.required("anchors", anchors, &kind, |page| &page.anchors);
    let rules = "The findings of the rules the decisions hold, each decision's governing \
                 rule judged and a revision's rule apart: one item an offending name, an \
                 entry that names no node or a rule's undecided names; by severity, then \
                 decision, the governing rule first.";
    let kind = list::<RuleItem>();
    fields.required("rules", rules, &kind, |page| &page.rules);
    let unread = "The other worktrees that went unread, where an anchor stale here may be \
                  pending; each a warning.";
    let kind = list::<Judged<UnreadItem>>();
    fields.required("unread_worktrees", unread, &kind, |page| {
        &page.unread_worktrees
    });
}

/// A list of items of kind `O`.
const fn list<O: Output>() -> Items<Nested<O>> {
    Items {
        item: Nested::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::*;
    use crate::lint::anchors::{AnchorFinding, KindName, Part};
    use crate::store::{HistoryFinding, Issue, IssueKind};
    use crate::tools::result::ToolResult;
    use crate::tools::status::{history_item, issue_item};

    /// An anchor finding of decision `n`, its cause `cause`.
    fn anchor(n: usize, cause: &str) -> Item {
        let repair = n.is_multiple_of(3);
        Item::Anchor(AnchorItem {
            decision: format!("a-decision-whose-name-runs-as-long-as-most-do-{n:04}"),
            part: Part::Anchor,
            anchor: format!("crates/engine/src/transaction/gates/resolution_{n:04}.rs::Gates"),
            finding: AnchorFinding {
                kind: KindName::Stale,
                cause: cause.to_owned(),
                severity: Severity::Error,
                repair: repair.then(|| format!("crates/engine/src/moved_{n:04}.rs::Gates")),
            },
        })
    }

    /// A file of decision `n` not in canonical form.
    fn non_canonical(n: usize) -> Item {
        let file = format!("decisions/a-decision-whose-name-runs-as-long-as-most-do-{n:04}.toml");
        Item::NonCanonical(Judged {
            severity: Severity::Warning,
            item: FileItem { file },
        })
    }

    /// A verdict of `items`.
    fn verdict(items: Vec<Item>) -> Verdict {
        Verdict {
            placement: Placement::Tracked,
            items,
        }
    }

    /// Each page of `verdict` from the first to the last, as a call's
    /// text and read back.
    fn pages(verdict: impl Fn() -> Verdict) -> Vec<(String, Value)> {
        let mut pages = Vec::new();
        let mut from = None;
        loop {
            let page = page(verdict(), from).unwrap();
            let text = ToolResult::structured(to_value(&page)).text().to_owned();
            from = page.next;
            pages.push((text, to_value(&page)));
            if from.is_none() {
                return pages;
            }
        }
    }

    /// The items each page lists, in the order of the parts that list
    /// them, each within the budget and uncut by the generic fitting.
    fn listed(pages: &[(String, Value)]) -> Vec<Value> {
        let mut listed = Vec::new();
        for (text, page) in pages {
            assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
            assert_eq!(page.get("truncated"), None);
        }
        for part in PARTS {
            for (_, page) in pages {
                listed.extend(page[part].as_array().unwrap().iter().cloned());
            }
        }
        listed
    }

    /// The lists of a page, in the order [`listed`] reads them.
    const PARTS: [&str; 9] = [
        "issues",
        "placement_issues",
        "patterns",
        "history",
        "accepted",
        "non_canonical",
        "anchors",
        "rules",
        "unread_worktrees",
    ];

    /// The place in [`PARTS`] of the list that holds `item`.
    const fn part(item: &Item) -> usize {
        match item {
            Item::Issue(_) => 0,
            Item::Placement(_) => 1,
            Item::Pattern(_) => 2,
            Item::History(_) => 3,
            Item::Accepted(_) => 4,
            Item::NonCanonical(_) => 5,
            Item::Anchor(_) => 6,
            Item::Rule(_) => 7,
            Item::Unread(_) => 8,
        }
    }

    /// A verdict ten times the findings of a large project's pages from
    /// `next` to `next`: each page fits the budget uncut with the exit
    /// status and the counts of the whole, errors first, and the pages
    /// list each item once, in the verdict's order.
    #[test]
    fn a_verdict_past_one_page_pages_each_item_once_with_the_counts_on_every_page() {
        let cause = "its file defines nothing its symbol names";
        let made = || {
            let errors = (0..500).map(|n| anchor(n, cause));
            verdict(errors.chain((0..100).map(non_canonical)).collect())
        };

        let pages = pages(made);

        assert!(pages.len() > 5, "{}", pages.len());
        for (_, page) in &pages {
            assert_eq!(
                [&page["exit_code"], &page["total"]],
                [&json!(1), &json!(600)]
            );
            let counts = json!({
                "errors": 500, "warnings": 100, "notes": 0, "anchor_errors": 500,
                "broken_errors": 0, "unknown_node_errors": 0, "graph_errors": 0
            });
            assert_eq!(page["counts"], counts);
            let prompt = page["repair_prompt"].as_str().unwrap();
            assert!(prompt.contains("(167 now)"), "{prompt}");
        }
        let mut items = made().items;
        items.sort_by_key(part);
        let expected: Vec<Value> = items.into_iter().map(whole_value).collect();
        assert_eq!(listed(&pages), expected);
    }

    /// `item` as a page lists it uncut.
    fn whole_value(item: Item) -> Value {
        match item {
            Item::Issue(issue) | Item::Placement(issue) => to_value(&issue),
            Item::Pattern(pattern) => to_value(&pattern),
            Item::History(finding) => to_value(&finding),
            Item::Accepted(accepted) => to_value(&accepted),
            Item::NonCanonical(file) => to_value(&file),
            Item::Anchor(anchor) => to_value(&anchor),
            Item::Rule(rule) => to_value(&rule),
            Item::Unread(unread) => to_value(&unread),
        }
    }

    /// An item whose texts pass a page alone is listed with them cut, the
    /// longest first, each ending in the count of the bytes it left out,
    /// its other fields whole: an issue with a subject and a message
    /// longer than a page, a history finding, an anchor's cause and an
    /// unread worktree's.
    #[test]
    fn an_item_longer_than_a_page_is_listed_with_its_texts_cut() {
        let long = "m".repeat(30_000);
        let issue = Issue {
            kind: IssueKind::DependencyMissing,
            subject: format!("d -> {long} (depends_on)"),
            message: long.clone(),
        };
        let lock = PathBuf::from(format!("/{long}/HEAD.lock"));
        let made = || {
            let history = history_item(&HistoryFinding::Locked { lock: lock.clone() });
            let unread = UnreadItem {
                worktree: Some(long.clone()),
                cause: long.clone(),
            };
            let error = Severity::Error;
            verdict(vec![
                Item::Issue(Judged {
                    severity: error,
                    item: issue_item(issue.clone()),
                }),
                Item::History(Judged {
                    severity: error,
                    item: history,
                }),
                anchor(1, &long),
                Item::Unread(Judged {
                    severity: Severity::Warning,
                    item: unread,
                }),
            ])
        };

        let listed = listed(&pages(made));

        // The length of a text before its cut, and whether it was cut.
        let whole = |text: &Value| {
            let text = text.as_str().unwrap();
            match text.split_once("... [") {
                Some((kept, end)) => {
                    let omitted = end.strip_suffix(" bytes cut]").unwrap();
                    (kept.len() + omitted.parse::<usize>().unwrap(), true)
                }
                None => (text.len(), false),
            }
        };
        let message = history_item(&HistoryFinding::Locked { lock }).message;
        assert_eq!(listed.len(), 4, "{listed:?}");
        assert_eq!(
            [
                whole(&listed[0]["subject"]),
                whole(&listed[1]["message"]),
                whole(&listed[2]["finding"]["cause"]),
                whole(&listed[3]["cause"]),
            ],
            [
                (issue.subject.len(), true),
                (message.len(), true),
                (long.len(), true),
                (long.len(), true),
            ]
        );
        assert_eq!(whole(&listed[0]["message"]).0, long.len());
        assert_eq!(whole(&listed[3]["worktree"]).0, long.len());
        assert_eq!(listed[0]["kind"], "dependency_missing");
        assert_eq!(listed[2]["anchor"], whole_value(anchor(1, ""))["anchor"]);
    }
}
