//! The decisions at and under a node: its spec, its arguments, what a
//! decision of a list shows, and how the list is cut into pages.
//!
//! The list is the level's own tally, by name: each decision anchored in
//! the node with its choice, its status, what the owner's page marks it
//! by, and the children of the node it lies in. A page lists them from a
//! position while they fit beside what it leaves out, and `next` names
//! the position of the first after it, so a walk from `next` to `next`
//! lists each once. One that passes a page alone is listed with its choice
//! cut, and one that passes it even so, by the children it names, is
//! listed by no page and counted in `too_large`. A file's address is
//! refused: its frame lists the decisions on it.

use crate::sources::{self, ListedDecision, NodeDecision, Unlisted};
use crate::store::{ASKS_FIRST, HELD_BY, ProjectState, ProofKind, StatusName, Store};
use crate::tools::paging::{DecisionsPage, PagedDecision, cut, decisions_page};
use crate::tools::result::ToolError;
use crate::tools::shell;
use crate::tools::spec::kinds::{Address, Position};
use crate::tools::spec::output::{Bool, Count, Str, Tag, Texts};
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields, Output, Shown, to_value};
use crate::tools::truncate::json_len;

use super::tool::{MAX_ADDRESS_BYTES, no_node};

pub(crate) static DECISIONS: ToolSpec<DecisionsArgs, DecisionsPage<NodeDecision>> = ToolSpec {
    name: "map_decisions",
    title: "Map: the decisions at and under a node",
    description: "The decisions anchored at or under one node of the code tree, each with its \
                  choice and the children of the node it lies in, paged from `from_position`.",
    destructive: Destructive::No,
    access: Access::Read(decisions),
};

/// The arguments of `map_decisions`, and of `trurlic map --decisions`.
#[derive(Debug)]
pub(crate) struct DecisionsArgs {
    node: Option<String>,
    from_position: Option<usize>,
}

impl Args for DecisionsArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        Self {
            node: fields.optional(
                "node",
                "The address of the node, its path from the code root, as a level gives it, \
                 or the absolute path under it; every decision of the graph without it.",
                &Address {
                    max_bytes: MAX_ADDRESS_BYTES,
                    code_root: fields.code_root(),
                },
            ),
            from_position: fields.optional(
                "from_position",
                "The position of the first decision to list: a previous page's `next`.",
                &Position,
            ),
        }
    }
}

/// The page of the decisions at and under `arguments.node` that starts at
/// `arguments.from_position`.
fn decisions(
    store: &Store,
    state: &ProjectState,
    arguments: DecisionsArgs,
) -> Outcome<DecisionsPage<NodeDecision>> {
    let DecisionsArgs {
        node,
        from_position,
    } = arguments;
    let listed =
        sources::node_decisions(store, state, node.as_deref()).map_err(
            |unlisted| match unlisted {
                Unlisted::NoNode(address) => no_node(address),
                Unlisted::File(address) => {
                    let message = format!(
                        "`{address}` is a file: `trurlic map --json --frame {}` lists the \
                     decisions on it",
                        shell::word(address)
                    );
                    ToolError::invalid("node", message)
                }
            },
        )?;
    decisions_page(listed, from_position, 0)
}

impl PagedDecision for NodeDecision {
    const TOTAL: &'static str = "The decisions of the list, on every page: those anchored in the \
                                 node, each once; without `node`, every decision of the graph.";
    const ORDER: &'static str = "The page's, by name.";

    /// The decision whole, or its choice cut; `None` when it passes `room`
    /// even so, by the children it names.
    fn fitted(mut self, room: usize) -> Option<Self> {
        let over = json_len(&to_value(&self)).saturating_sub(room);
        if over > 0 {
            cut(&mut self.decision.choice, over);
        }
        (json_len(&to_value(&self)) <= room).then_some(self)
    }
}

impl Output for NodeDecision {
    fn declare(fields: &mut Shown<'_, Self>) {
        declare_listed(fields, |node| &node.decision);
        let children = "The addresses of the node's children it is anchored in, in the level's \
                        order, as `map` with `node` lists them; none when its anchors name the \
                        node itself alone, or at the code root when it has no anchor.";
        fields.required("children", children, &Texts, |node| &node.children);
    }
}

impl Output for ListedDecision {
    fn declare(fields: &mut Shown<'_, Self>) {
        declare_listed(fields, |decision| decision);
    }
}

/// The fields of the [`ListedDecision`] `of` reaches in a `T`.
fn declare_listed<T>(fields: &mut Shown<'_, T>, of: fn(&T) -> &ListedDecision) {
    fields.required("decision", "The decision's name.", &Str, move |t| {
        &of(t).decision
    });
    fields.required(
        "choice",
        "Its choice, cut with the marker `... [N bytes cut]` on a page it passes alone.",
        &Str,
        move |t| &of(t).choice,
    );
    let status = Tag {
        all: &StatusName::ALL,
        name: StatusName::as_str,
    };
    fields.required("status", "Its status.", &status, move |t| {
        &of(t).marks.status
    });
    fields.required("asks_first", ASKS_FIRST, &Bool, move |t| {
        &of(t).marks.asks_first
    });
    let revised = "Whether it is a proposed revision of an accepted decision.";
    fields.required("revised", revised, &Bool, move |t| &of(t).marks.revised);
    declare_held(fields, of);
}

/// The fields of what holds the [`ListedDecision`] `of` reaches in a `T`
/// and what of it does not resolve or is broken.
fn declare_held<T>(fields: &mut Shown<'_, T>, of: fn(&T) -> &ListedDecision) {
    let held_by = Tag {
        all: &ProofKind::ALL,
        name: ProofKind::as_str,
    };
    fields.optional("held_by", HELD_BY, &held_by, move |t| {
        of(t).marks.held_by.as_ref()
    });
    let broken = "Whether it is broken: ever accepted, and a name breaks the rule that \
                  governs it, which `trurlic check` fails on.";
    fields.required("broken", broken, &Bool, move |t| &of(t).marks.broken);
    let not_resolving = "Its anchors that do not resolve in this tree: missing, whatever its \
                         status, malformed or ambiguous. `check` tells a stale one from a pending \
                         one, on a decision ever accepted.";
    fields.required("anchors_not_resolving", not_resolving, &Count, move |t| {
        &of(t).marks.anchors_not_resolving
    });
    let entries = "The entries of the rule that governs it, where it was ever accepted, that \
                   hold no file the walk of this tree takes.";
    fields.required("entries_not_resolving", entries, &Count, move |t| {
        &of(t).marks.entries_not_resolving
    });
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::budget::MAX_TOOL_RESULT_BYTES;
    use crate::sources::Marks;
    use crate::tools::result::ToolResult;

    /// A decision named `name` with a choice of `choice_bytes` bytes.
    fn listed(name: &str, choice_bytes: usize) -> NodeDecision {
        NodeDecision {
            decision: ListedDecision {
                decision: name.to_owned(),
                choice: "c".repeat(choice_bytes),
                marks: Marks {
                    status: StatusName::Proposed,
                    asks_first: false,
                    revised: false,
                    held_by: None,
                    broken: false,
                    anchors_not_resolving: 0,
                    entries_not_resolving: 0,
                },
            },
            children: vec!["src/a".to_owned()],
        }
    }

    /// Each page of `list` from the first to the last, each read back: each
    /// fits the budget uncut.
    fn pages(list: &[NodeDecision]) -> Vec<Value> {
        let (mut pages, mut from) = (Vec::new(), None);
        loop {
            let page = decisions_page(list.to_vec(), from, 0).unwrap();
            let text = ToolResult::structured(to_value(&page)).text().to_owned();
            assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
            from = page.next;
            pages.push(serde_json::from_str(&text).unwrap());
            if from.is_none() {
                return pages;
            }
        }
    }

    #[test]
    fn the_pages_list_each_decision_once_a_long_choice_cut_and_count_one_too_large() {
        let mut list: Vec<NodeDecision> =
            (0..400).map(|n| listed(&format!("d{n:03}"), 150)).collect();
        list.insert(1, listed("long", MAX_TOOL_RESULT_BYTES));
        let mut wide = listed("wide", 10);
        wide.children = vec!["x".repeat(MAX_TOOL_RESULT_BYTES)];
        list.insert(3, wide);

        let pages = pages(&list);

        let listed: Vec<&Value> = pages
            .iter()
            .flat_map(|page| page["decisions"].as_array().unwrap())
            .collect();
        let names: Vec<&str> = listed
            .iter()
            .map(|d| d["decision"].as_str().unwrap())
            .collect();
        let mut expected: Vec<String> = (0..400).map(|n| format!("d{n:03}")).collect();
        expected.insert(1, "long".to_owned());
        assert!(pages.len() > 1, "one page holds them all");
        assert_eq!(names, expected);
        assert!(
            listed[1]["choice"]
                .as_str()
                .unwrap()
                .ends_with(" bytes cut]")
        );
        let too_large = pages.iter().filter_map(|page| page["too_large"].as_u64());
        assert_eq!(too_large.sum::<u64>(), 1);
    }
}
