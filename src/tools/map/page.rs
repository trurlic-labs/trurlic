//! A level cut into pages within the result budget. A page lists the
//! children from `from` on, in the level's order, while they fit beside
//! what it leaves out. That is the count of the children after it, the
//! address of the first of them, and the count of those no page lists.
//! A page builds the record of each child it reaches, from its first to
//! the first it leaves out, and of no other ([`Level::child`]).
//!
//! A child whose record passes a page of its own is listed with its lists
//! left out and counted: a crate's dependencies, its edges to siblings
//! and outside. A child that passes it even so, or whose address takes
//! more than [`MAX_NEXT_BYTES`], is listed by no page. The page it falls
//! on counts it in `too_large`, and `next` names a child after it. So a
//! walk from `next` to `next` lists each other child once, and counts each
//! such one once. The holder is given on every page, its dependencies left
//! out and counted when it takes more than [`MAX_NEXT_BYTES`], and with
//! its kind alone, as `holder_too_large` says, when it passes it even so.

use serde_json::Value;

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::sources::{Child, DecisionCounts, Dependencies, Level, Roles};
use crate::tools::paging::fill;
use crate::tools::result::ToolError;
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str};
use crate::tools::spec::tool::Outcome;
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::json_len;

/// The most bytes a child's address may take as JSON for `next` to name
/// it beside a page's children, and the holder's record: a quarter of the
/// result.
const MAX_NEXT_BYTES: usize = MAX_TOOL_RESULT_BYTES / 4;

/// What `map` answers: a page of the children of one level.
pub(crate) struct Page {
    /// The children of the level.
    total: usize,
    /// What the level's holder is.
    holder: Roles,
    /// Whether `holder` holds its kind alone, as it passes
    /// [`MAX_NEXT_BYTES`] with its dependencies left out.
    holder_too_large: bool,
    /// The decisions anchored at or below the level's holder.
    decisions: DecisionCounts,
    /// The page's, in the level's order.
    children: Vec<Child>,
    /// The children after the page.
    omitted: usize,
    /// The children before `next` that no page lists.
    too_large: usize,
    /// The address of the first child after the page; `None` when none is.
    next: Option<String>,
}

impl Output for Page {
    fn declare(fields: &mut Shown<'_, Self>) {
        let total = "The children of the level, on every page.";
        fields.required("total", total, &Count, |page| &page.total);
        let holder = "What the node whose level this is is beside its path, its dependencies \
                      left out and counted when it takes more than a quarter of the result.";
        fields.required("holder", holder, &Nested::<Roles>::new(), |page| {
            &page.holder
        });
        let too_large = "Present when `holder` holds its kind alone, as it passes a quarter of \
                         the result even with its dependencies left out.";
        fields.optional("holder_too_large", too_large, &Bool, |page| {
            page.holder_too_large.then_some(&page.holder_too_large)
        });
        let decisions = "The decisions anchored at or below the node whose level this is, each \
                         once; at the code root, every decision of the graph.";
        let kind = Nested::<DecisionCounts>::new();
        fields.required("decisions", decisions, &kind, |page| &page.decisions);
        let children = "The page's children, in the order of the level: directories, files, \
                        then missing nodes, each kind by name.";
        let kind = Items {
            item: Nested::<Child>::new(),
        };
        fields.required("children", children, &kind, |page| &page.children);
        let omitted = "The children after the page, when it leaves any out.";
        fields.optional("omitted", omitted, &Count, |page| {
            (page.omitted > 0).then_some(&page.omitted)
        });
        let too_large = "The children between the page's first and `next` that no page lists: \
                         one whose record passes a page of its own even with its lists left \
                         out, or whose address takes more than a quarter of the result.";
        fields.optional("too_large", too_large, &Count, |page| {
            (page.too_large > 0).then_some(&page.too_large)
        });
        let next = "The address of the first child after the page: `from` lists from it.";
        fields.optional("next", next, &Str, |page| page.next.as_deref());
    }
}

/// The page of `level` that starts at the child whose address is `from`,
/// or at the first.
pub(super) fn page(level: Level<'_>, from: Option<&str>) -> Outcome<Page> {
    let Level {
        holder,
        decisions,
        addresses,
        child,
    } = level;
    let total = addresses.len();
    let start = start(&addresses, from)?;
    let (holder, holder_too_large) = fitted_holder(holder);
    let mut page = Page {
        total,
        holder,
        holder_too_large,
        decisions,
        children: Vec::new(),
        omitted: 0,
        too_large: 0,
        next: None,
    };
    let rooms = rooms(&page, addresses.get(start..).unwrap_or_default());
    let pending = (start..).map_while(child).zip(rooms);
    let filled = fill(pending, fitted, |child, previous| {
        json_len(&to_value(child)) + usize::from(previous.is_some())
    });
    page.children = filled.listed;
    page.too_large = filled.too_large;
    page.omitted = total - (start + page.children.len() + page.too_large);
    page.next = filled.left.map(|child| child.address);
    Ok(page)
}

/// The place in `addresses`, a level's, of the child whose address is
/// `from`; the first's without it.
fn start(addresses: &[&str], from: Option<&str>) -> Outcome<usize> {
    let Some(from) = from else {
        return Ok(0);
    };
    let at = addresses.iter().position(|address| *address == from);
    at.ok_or_else(|| {
        let message = format!(
            "`{from}` is no child of this level: a page's `next` names where the next starts"
        );
        ToolError::invalid("from", message)
    })
}

/// The bytes the children of a page that starts at each child of
/// `addresses` may take, the children from a page's first on in the
/// level's order. That is the result less `empty`, a page with no child,
/// with its notes at their largest and the longest address of a child from
/// it on that `next` can name. One pass from the last child.
fn rooms(empty: &Page, addresses: &[&str]) -> Vec<usize> {
    let noted = Page {
        total: empty.total,
        // clone: a page measured with the holder every page carries.
        holder: empty.holder.clone(),
        holder_too_large: true,
        decisions: empty.decisions,
        children: Vec::new(),
        omitted: usize::MAX,
        too_large: usize::MAX,
        next: Some(String::new()),
    };
    let frame = json_len(&to_value(&noted));
    let mut longest = 0;
    let mut rooms: Vec<usize> = addresses
        .iter()
        .rev()
        .map(|address| {
            let address = json_len(&Value::from(*address));
            if address <= MAX_NEXT_BYTES {
                longest = longest.max(address);
            }
            MAX_TOOL_RESULT_BYTES.saturating_sub(frame + longest)
        })
        .collect();
    rooms.reverse();
    rooms
}

/// `holder` within [`MAX_NEXT_BYTES`]: whole, with its dependencies left
/// out and counted, or its kind alone, and whether it is that.
fn fitted_holder(mut holder: Roles) -> (Roles, bool) {
    let fits = |roles: &Roles| json_len(&to_value(roles)) <= MAX_NEXT_BYTES;
    if fits(&holder) {
        return (holder, false);
    }
    leave_out_dependencies(&mut holder);
    if fits(&holder) {
        return (holder, false);
    }
    let kind_alone = Roles {
        kind: holder.kind,
        place: None,
        doc: None,
        crate_root: None,
        module: None,
        target: None,
    };
    (kind_alone, true)
}

/// Leave out `roles`' crate dependencies, counted.
fn leave_out_dependencies(roles: &mut Roles) {
    let crate_root = roles.crate_root.as_mut();
    if let Some(tables) = crate_root.and_then(|role| role.dependencies.as_mut()) {
        let Dependencies {
            normal, dev, build, ..
        } = std::mem::take(tables);
        tables.omitted = normal.len() + dev.len() + build.len();
    }
}

/// `child` as a page lists it within `room` bytes: whole, or with its lists
/// left out and counted, its crate's dependencies and its edges, the edges
/// that carry forbidden names kept while it fits with them. `None` when it
/// passes `room` even so, or when its address takes more than
/// [`MAX_NEXT_BYTES`].
fn fitted(mut child: Child, room: usize) -> Option<Child> {
    if json_len(&Value::from(child.address.as_str())) > MAX_NEXT_BYTES {
        return None;
    }
    let fits = |child: &Child| json_len(&to_value(child)) <= room;
    if fits(&child) {
        return Some(child);
    }
    let edges = &mut child.edges;
    let siblings = std::mem::take(&mut edges.siblings).into_iter();
    let (forbidden, ordinary): (Vec<_>, Vec<_>) =
        siblings.partition(|edge| edge.forbidden_names > 0);
    edges.omitted = ordinary.len() + std::mem::take(&mut edges.outside).len();
    edges.siblings = forbidden;
    leave_out_dependencies(&mut child.roles);
    if fits(&child) {
        return Some(child);
    }
    let edges = &mut child.edges;
    edges.omitted_forbidden = std::mem::take(&mut edges.siblings).len();
    edges.omitted += edges.omitted_forbidden;
    fits(&child).then_some(child)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::code::CodeTree;
    use crate::sources::{
        CrateRole, CrateStanding, Definitions, Dependency, EndpointKind, Lines, NodeKind,
        OutsideEdge, SiblingEdge, Weights,
    };
    use crate::store::ProjectState;
    use crate::store::corpus::Corpus;
    use crate::tools::result::ToolResult;

    /// Each page of `level` as a call's text, from the first page to the
    /// last, each read back.
    fn pages(level: &Level<'_>) -> Vec<(String, Value)> {
        let mut pages = Vec::new();
        let mut from: Option<String> = None;
        loop {
            let page = page(level.clone(), from.as_deref()).unwrap();
            let text = ToolResult::structured(to_value(&page)).text().to_owned();
            from.clone_from(&page.next);
            pages.push((text, to_value(&page)));
            if from.is_none() {
                return pages;
            }
        }
    }

    /// Every level of `tree`, its pages walked from `next` to `next`: each
    /// page fits the budget uncut and counts the children after it, the
    /// pages list each child once, in the level's order, and a child whose
    /// edges a page left out counts them all, every count beside them
    /// whole. How many levels, and the most pages one level took.
    fn walk(tree: &CodeTree<'_>, state: &ProjectState) -> (usize, usize) {
        let (mut levels, mut most) = (0, 0);
        let mut pending = vec![None];
        while let Some(node) = pending.pop() {
            let level = crate::sources::level_in(tree, state, node.as_deref()).unwrap();
            let pages = level.read(|level| pages(&level));
            let whole = level.children();
            let mut listed = Vec::new();
            for (text, page) in &pages {
                assert!(
                    text.len() <= MAX_TOOL_RESULT_BYTES,
                    "{node:?}: {}",
                    text.len()
                );
                assert_eq!(page.get("truncated"), None, "{node:?}");
                assert_eq!(page.get("too_large"), None, "{node:?}");
                let children = page["children"].as_array().unwrap();
                assert!(!children.is_empty() || whole.is_empty(), "{node:?}");
                listed.extend(children.iter().cloned());
                let after = whole.len() - listed.len();
                let omitted = page.get("omitted").map_or(0, |n| n.as_u64().unwrap());
                assert_eq!(omitted, after as u64, "{node:?}");
            }
            assert_eq!(listed.len(), whole.len(), "{node:?}");
            for (shown, child) in listed.iter().zip(&whole) {
                assert_eq!(shown["address"], child.address.as_str(), "{node:?}");
                assert_edges_whole_or_counted(shown, child);
            }
            levels += 1;
            most = most.max(pages.len());
            let below = whole.into_iter();
            let below = below.filter(|child| child.roles.kind != NodeKind::File);
            pending.extend(below.map(|child| Some(child.address)));
        }
        (levels, most)
    }

    /// `shown`, `child` as a page lists it, holds its edges whole or none
    /// of them with every one counted, and the same counts as `child`.
    fn assert_edges_whole_or_counted(shown: &Value, child: &Child) {
        let whole = to_value(child);
        for key in ["lines", "definitions", "decisions", "imports"] {
            assert_eq!(shown[key], whole[key], "{}", child.address);
        }
        let edges = &shown["edges"];
        match edges.get("omitted") {
            None => assert_eq!(edges, &whole["edges"], "{}", child.address),
            Some(omitted) => {
                let kept = edges["siblings"].as_array().unwrap().len();
                let all = child.edges.siblings.len() + child.edges.outside.len();
                assert_eq!(
                    omitted.as_u64().unwrap() as usize + kept,
                    all,
                    "{}",
                    child.address
                );
                assert_eq!(edges["outside"], Value::Array(Vec::new()));
            }
        }
    }

    #[test]
    fn every_level_of_this_repository_pages_within_the_budget_each_child_once() {
        let (state, facts) = crate::sources::testing::this_graph();
        let tree = CodeTree::of(facts, crate::sources::anchor_paths(state));

        let (levels, _) = walk(&tree, state);

        assert!(levels > 50, "{levels}");
    }

    #[test]
    fn every_level_of_a_corpus_project_that_pages_pages_within_the_budget_each_child_once() {
        let tmp = TempDir::new().unwrap();
        let store = Corpus::new(Corpus::SIZES[1]).write(tmp.path()).unwrap();
        let state = store.load_state().unwrap();

        let (levels, most) =
            crate::sources::with_code_tree(&store, &state, |tree| walk(tree, &state));

        assert!(levels > 2, "{levels}");
        assert!(most > 1, "the largest level fits one page");
    }

    /// What `read` makes of a level of `children` with no decision, under
    /// a node that is `holder`.
    fn level_of<T>(holder: Roles, children: &[Child], read: impl FnOnce(Level<'_>) -> T) -> T {
        let child = |at: usize| children.get(at).cloned();
        read(Level {
            holder,
            decisions: DecisionCounts::default(),
            addresses: children
                .iter()
                .map(|child| child.address.as_str())
                .collect(),
            child: &child,
        })
    }

    /// Each page of a level of `children` with no decision, under a node
    /// that is `holder`.
    fn pages_of(holder: Roles, children: &[Child]) -> Vec<(String, Value)> {
        level_of(holder, children, |level| pages(&level))
    }

    /// The roles of a directory and no other.
    fn directory() -> Roles {
        roles(NodeKind::Directory)
    }

    /// The roles of a node of `kind` and no other.
    fn roles(kind: NodeKind) -> Roles {
        Roles {
            kind,
            place: None,
            doc: None,
            crate_root: None,
            module: None,
            target: None,
        }
    }

    /// The weights of `count` imports.
    fn imports(count: usize) -> Weights {
        Weights {
            imports: Some(crate::sources::ImportCounts {
                count,
                reexports: 0,
                test_only: false,
            }),
            dependencies: None,
            targets: None,
        }
    }

    /// A file child at `address` with `edges` edges to siblings and as
    /// many to nodes outside, each of a long address.
    fn file(address: &str, edges: usize) -> Child {
        let far = |n: usize| format!("{}/{n}.rs", "dir".repeat(20));
        let siblings = (0..edges).map(|n| SiblingEdge {
            to: far(n),
            weights: imports(1),
            forbidden_names: 0,
        });
        let outside = (0..edges).map(|n| OutsideEdge {
            node: far(n),
            uses: Some(imports(1)),
            used_by: None,
        });
        Child {
            address: address.to_owned(),
            roles: roles(NodeKind::File),
            lines: Some(Lines::default()),
            definitions: Some(Definitions::default()),
            decisions: DecisionCounts::default(),
            imports: Some(crate::sources::Imports::default()),
            undecided: false,
            forbidden: None,
            edges: crate::sources::Edges {
                siblings: siblings.collect(),
                outside: outside.collect(),
                omitted: 0,
                omitted_forbidden: 0,
            },
        }
    }

    #[test]
    fn a_child_past_a_page_keeps_its_forbidden_edges_and_leaves_out_the_rest_first() {
        let mut child = file("b", 1000);
        for edge in child.edges.siblings.iter_mut().step_by(100) {
            edge.forbidden_names = 1;
        }
        let pages = pages_of(directory(), &[file("a", 3), child]);

        let edges: Vec<&Value> = pages
            .iter()
            .flat_map(|(_, page)| page["children"].as_array().unwrap())
            .filter(|child| child["address"] == "b")
            .map(|child| &child["edges"])
            .collect();
        let [edges] = edges.as_slice() else {
            panic!("b listed once: {}", edges.len());
        };
        let kept = edges["siblings"].as_array().unwrap();
        assert_eq!(kept.len(), 10);
        assert!(kept.iter().all(|edge| edge["forbidden_names"] == 1));
        assert_eq!(
            (&edges["omitted"], edges.get("omitted_forbidden")),
            (&Value::from(1990), None)
        );
    }

    #[test]
    fn a_child_past_a_page_with_its_forbidden_edges_alone_counts_them_apart() {
        let mut child = file("b", 1000);
        for edge in &mut child.edges.siblings {
            edge.forbidden_names = 1;
        }
        let pages = pages_of(directory(), &[child]);

        let edges = &pages[0].1["children"][0]["edges"];
        assert_eq!(edges["siblings"], Value::Array(Vec::new()));
        assert_eq!(
            (&edges["omitted"], &edges["omitted_forbidden"]),
            (&Value::from(2000), &Value::from(1000))
        );
    }

    #[test]
    fn a_child_that_passes_a_page_alone_is_listed_with_its_edges_left_out_and_counted() {
        let children = [file("a", 3), file("b", 1000), file("c", 1)];

        let pages = pages_of(directory(), &children);

        let shown: Vec<Vec<(&str, usize, u64)>> = pages
            .iter()
            .map(|(text, page)| {
                assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
                let children = page["children"].as_array().unwrap().iter();
                let shown = children.map(|child| {
                    let edges = &child["edges"];
                    let listed = edges["siblings"].as_array().unwrap().len()
                        + edges["outside"].as_array().unwrap().len();
                    let omitted = edges.get("omitted").map_or(0, |n| n.as_u64().unwrap());
                    (child["address"].as_str().unwrap(), listed, omitted)
                });
                shown.collect()
            })
            .collect();
        assert_eq!(shown, [vec![("a", 6, 0), ("b", 0, 2000), ("c", 2, 0)]]);
    }

    /// The roles of a crate of 600 dependencies, each of a long path.
    fn crate_of_many_dependencies() -> Roles {
        let dependency = |n: usize| Dependency {
            endpoint: EndpointKind::Unwalked,
            value: format!("../{}/{n}", "far".repeat(20)),
        };
        Roles {
            crate_root: Some(CrateRole {
                name: None,
                standing: CrateStanding::Member,
                dependencies: Some(Dependencies {
                    normal: (0..300).map(dependency).collect(),
                    dev: (0..300).map(dependency).collect(),
                    ..Dependencies::default()
                }),
            }),
            ..roles(NodeKind::Directory)
        }
    }

    #[test]
    fn a_crate_that_passes_a_page_alone_is_listed_with_its_dependencies_left_out_and_counted() {
        let mut big = file("big", 0);
        big.roles = crate_of_many_dependencies();
        let children = [big, file("c", 1)];

        let pages = pages_of(directory(), &children);

        assert_eq!(pages.len(), 1);
        let (text, page) = &pages[0];
        assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
        let big = &page["children"][0]["crate"]["dependencies"];
        assert_eq!(big["omitted"], 600, "{big}");
        assert_eq!(
            [&big["normal"], &big["dev"]],
            [&Value::Array(Vec::new()); 2]
        );
        assert_eq!(page["children"][1]["address"], "c");
    }

    #[test]
    fn a_holder_past_a_quarter_of_the_result_has_its_dependencies_left_out_and_counted() {
        let pages = pages_of(crate_of_many_dependencies(), &[file("c", 1)]);

        let (text, page) = &pages[0];
        assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
        assert_eq!(page["holder"]["crate"]["dependencies"]["omitted"], 600);
        assert_eq!(page.get("holder_too_large"), None);
    }

    #[test]
    fn a_holder_past_a_quarter_of_the_result_even_so_is_given_by_its_kind_alone() {
        let mut holder = crate_of_many_dependencies();
        if let Some(role) = holder.crate_root.as_mut() {
            role.name = Some("p".repeat(MAX_NEXT_BYTES));
        }

        let pages = pages_of(holder, &[file("c", 1)]);

        let (text, page) = &pages[0];
        assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
        assert_eq!(page["holder"], serde_json::json!({ "kind": "directory" }));
        assert_eq!(page["holder_too_large"], true);
    }

    /// Each page of a level of `children`, each within the budget: the
    /// first 12 bytes of each address it lists, its `too_large` and its
    /// `next`.
    fn spelled(children: &[Child]) -> Vec<(Vec<String>, u64, Option<String>)> {
        let pages = pages_of(directory(), children)
            .into_iter()
            .map(|(text, page)| {
                assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
                let children = page["children"].as_array().unwrap().iter();
                let listed = children.map(|child| {
                    let address = child["address"].as_str().unwrap();
                    address.chars().take(12).collect()
                });
                let too_large = page.get("too_large").map_or(0, |n| n.as_u64().unwrap());
                let next = page
                    .get("next")
                    .map(|next| next.as_str().unwrap().to_owned());
                (listed.collect(), too_large, next)
            });
        pages.collect()
    }

    /// A file of a 13 KiB address of control characters, too long for
    /// `next` to name.
    fn unnamed() -> Child {
        file(&"\u{1}".repeat(13 * 1024), 0)
    }

    #[test]
    fn a_child_too_large_for_any_page_is_counted_and_the_page_lists_on_past_it() {
        let children = vec![file("a", 0), unnamed(), file("c", 0)];

        let pages = spelled(&children);

        let a = |name: &str| vec![name.to_owned()];
        let listed = [a("a"), a("c")].concat();
        assert_eq!(pages, [(listed, 1, None)]);
    }

    #[test]
    fn a_page_that_fills_past_a_child_too_large_for_any_page_names_the_child_after_it() {
        let children = vec![file("a", 60), unnamed(), file("c", 40)];

        let pages = spelled(&children);

        let a = |name: &str| vec![name.to_owned()];
        assert_eq!(
            pages,
            [(a("a"), 1, Some("c".to_owned())), (a("c"), 0, None)]
        );
    }

    #[test]
    fn a_child_that_fits_a_page_of_its_own_starts_one_after_a_child_of_a_long_address() {
        let deep = ["\u{1}"; 200].concat().repeat(5);
        let mut big = file("y", 0);
        big.roles = Roles {
            crate_root: Some(CrateRole {
                name: Some("p".repeat(20_000)),
                standing: CrateStanding::Member,
                dependencies: Some(Dependencies::default()),
            }),
            ..roles(NodeKind::Directory)
        };
        let children = vec![file(&deep, 0), big];

        let pages = spelled(&children);

        let first: String = deep.chars().take(12).collect();
        assert_eq!(
            pages,
            [
                (vec![first], 0, Some("y".to_owned())),
                (vec!["y".to_owned()], 0, None)
            ]
        );
    }

    /// A crate of 3000 files under `src/`, each declaring the next: the
    /// record of a child at depth `n` holds a module path of `n` segments.
    #[test]
    fn a_page_builds_the_records_of_the_children_it_reaches_and_of_no_other() {
        let chain = crate::code::testing::module_chain(3000);
        let files: Vec<(&str, &str)> = chain
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let facts = crate::code::testing::facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let state = crate::store::testing::empty_state();
        let level = crate::sources::level_in(&tree, &state, Some("src")).unwrap();

        level.read(|level| {
            let first = page(level.clone(), None).unwrap();
            let next = first.next.as_deref().unwrap();
            let left = level.addresses.iter().position(|address| *address == next);
            let left = left.unwrap();
            let reached = |at: usize| {
                assert!(at <= left, "the record of {at} built past {left}");
                (level.child)(at)
            };
            let bounded = page(
                Level {
                    child: &reached,
                    ..level.clone()
                },
                None,
            );
            assert_eq!(to_value(&bounded.unwrap()), to_value(&first));
        });
    }

    #[test]
    fn a_page_from_an_address_that_is_no_child_of_the_level_is_refused_naming_it() {
        let refused = level_of(directory(), &[file("a", 0)], |level| {
            page(level, Some("gone")).err().unwrap()
        });

        let payload = serde_json::to_value(&refused).unwrap();
        assert_eq!(payload["kind"], "invalid_argument");
        assert_eq!(payload["field"], "from");
        assert!(
            payload["message"].as_str().unwrap().contains("`gone`"),
            "{payload}"
        );
    }
}
