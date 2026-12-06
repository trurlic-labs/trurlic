//! One level of the code tree as `map` shows it. Each node one node holds
//! is listed by its address, with what it is beside its path, the sums of
//! the files the walk reaches below it, the decisions anchored in it, and
//! its edges. The level also gives what its holder is and counts the
//! decisions anchored at or below it. Its nodes are those of the one code
//! tree every unit reads ([`with_code_tree`]), its anchors judged against
//! the walk and every file one names, and git is asked nothing but what
//! the walk passes over.
//!
//! What a level sums, tallies and lays on its children is read over the
//! whole level, by the place of each child; a child's record, its roles,
//! edges and the decisions it names in words, is built only when it is
//! read ([`Level::child`]). So a level costs the nodes and links below its
//! holder, and the records a reader reads of it.
//!
//! A decision is anchored in a node when one of its anchors' paths is the
//! node's or lies below it; its symbol is not read, as a symbol names a
//! part of its file. An anchored path is a node, so it lies in exactly one
//! child of every level above it, and at its own level on the holder. A
//! decision counts once in a node however many of its anchors lie there.
//! The decisions at and under a node (`listed.rs`) are read from the tally
//! its counts are.
//!
//! What the rules that bind find (`ruled.rs`), judged in the level's own
//! tree, is laid on the level. A name that breaks one is judged on the
//! node it names, before any re-export is followed, while the edges sum
//! each import by the file it resolves to. So the name counts on the edge
//! from the child that holds its file to the child that holds the node it
//! names, an edge given with no link summed where no resolved import runs
//! that way. A child counts the forbidden names its files write and those
//! that name a node in it, with the decisions they break, so both ends of
//! a forbidden edge say so; and it holds whether a judged node at or below
//! it is left undecided.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included};

use crate::code::{self, CodeTree, Node};
use crate::sources::anchors::with_code_tree;
use crate::store::{Decision, ProjectState, Store};

use super::listed::Marks;
use super::roles::{Roles, roles};
use super::ruled::Ruled;

/// The decisions a child's forbidden names list, the rest counted.
pub(crate) const MAX_FORBIDDEN_DECISIONS: usize = 10;

/// One level as a reader takes it in: what its holder is, the decisions
/// anchored at or below it, and the address of each node it holds, whose
/// record is built only when read.
#[derive(Clone)]
pub(crate) struct Level<'l> {
    pub(crate) holder: Roles,
    /// The decisions anchored at or below the holder; at the code root,
    /// every decision of the graph.
    pub(crate) decisions: DecisionCounts,
    /// The address of each node it holds, in the level's order.
    pub(crate) addresses: Vec<&'l str>,
    /// The record of the node at a place of `addresses`, built at each
    /// call; `None` past the last.
    pub(crate) child: &'l dyn Fn(usize) -> Option<Child>,
}

/// A node of a level, as `map` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Child {
    /// Its address ([`Node::address`]).
    pub(crate) address: String,
    pub(crate) roles: Roles,
    /// `None`, as `definitions` and `imports` are, where no file the walk
    /// reaches is at or below it.
    pub(crate) lines: Option<Lines>,
    pub(crate) definitions: Option<Definitions>,
    pub(crate) decisions: DecisionCounts,
    pub(crate) imports: Option<Imports>,
    /// Whether a rule that binds leaves a judged node at or below it
    /// undecided.
    pub(crate) undecided: bool,
    /// The names a rule that binds forbids at either end of which it is;
    /// `None` where none is.
    pub(crate) forbidden: Option<ForbiddenNames>,
    pub(crate) edges: Edges,
}

/// The names that break a rule that binds, each once however many rules
/// it breaks, that a child's files write or that name a node in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ForbiddenNames {
    /// Those its files write.
    pub(crate) names: usize,
    /// Those files outside it write of a node in it.
    pub(crate) named: usize,
    /// The first [`MAX_FORBIDDEN_DECISIONS`] decisions whose rules they
    /// break, by name.
    pub(crate) decisions: Vec<String>,
    /// The decisions `decisions` leaves out.
    pub(crate) omitted: usize,
}

/// The links of the files below a child: the edges to the other children
/// of its level, and those to nodes outside the level, named.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Edges {
    /// From the child to each other child, in the level's order of the
    /// child they go to.
    pub(crate) siblings: Vec<SiblingEdge>,
    /// To and from each node outside the level, by its address.
    pub(crate) outside: Vec<OutsideEdge>,
    /// The items of both lists a page left out, every one, when the child
    /// passes a page with them: the ordinary edges first, those that carry
    /// forbidden names only when the child passes a page even so.
    pub(crate) omitted: usize,
    /// Of `omitted`, the edges to siblings that carry forbidden names.
    pub(crate) omitted_forbidden: usize,
}

/// The links from the files below a child into the files below another
/// child of its level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SiblingEdge {
    /// The other child's address.
    pub(crate) to: String,
    /// No link where only forbidden names run this way.
    pub(crate) weights: Weights,
    /// The names from the files below the child that break a rule that
    /// binds, each once, judged on a node below the other child; `0`
    /// where none does.
    pub(crate) forbidden_names: usize,
}

/// The links between the files below a child and the files below a node
/// outside its level: the node the far end lies in at the level that shows
/// both ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutsideEdge {
    /// The node's address.
    pub(crate) node: String,
    /// From the child into the node.
    pub(crate) uses: Option<Weights>,
    /// From the node into the child.
    pub(crate) used_by: Option<Weights>,
}

/// The links between two nodes summed, each kind present where one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Weights {
    pub(crate) imports: Option<ImportCounts>,
    pub(crate) dependencies: Option<DependencyCounts>,
    /// The roots of targets that use their package's library, the other
    /// end.
    pub(crate) targets: Option<usize>,
}

/// The imports behind an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImportCounts {
    /// The dependency imports: every import but a re-export.
    pub(crate) count: usize,
    /// The re-exports, `use`s a visibility opens, which are no dependency.
    pub(crate) reexports: usize,
    /// Whether every one of them, dependency or re-export, is test code.
    pub(crate) test_only: bool,
}

/// The crate dependencies behind an edge, by table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DependencyCounts {
    pub(crate) normal: usize,
    pub(crate) dev: usize,
    pub(crate) build: usize,
}

impl Weights {
    /// `weights`, each kind present where a link of it is.
    fn of(weights: code::Weights) -> Self {
        let code::Weights {
            imports,
            reexports,
            test_only,
            normal,
            dev,
            build,
            libraries,
        } = weights;
        Self {
            imports: (imports + reexports > 0).then_some(ImportCounts {
                count: imports,
                reexports,
                test_only,
            }),
            dependencies: (normal + dev + build > 0).then_some(DependencyCounts {
                normal,
                dev,
                build,
            }),
            targets: (libraries > 0).then_some(libraries),
        }
    }
}

/// The lines of the files the walk reaches below a node.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Lines {
    /// Of the files whose bytes were read.
    pub(crate) counted: usize,
    /// The files none of whose bytes were read, whose lines are unknown.
    pub(crate) unread_files: usize,
}

/// The definitions of the files the walk reaches below a node.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Definitions {
    /// Test code included.
    pub(crate) all: usize,
    pub(crate) non_test: usize,
    /// The files with no index, whose definitions are unknown.
    pub(crate) unindexed_files: usize,
}

/// The imports of the files the walk reaches below a node.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Imports {
    /// Those that resolve to no file, re-exports included.
    pub(crate) unresolved: usize,
    /// The files whose imports the index does not read, whose unresolved
    /// imports are unknown.
    pub(crate) unread_files: usize,
}

/// The decisions anchored in a node: all of them, and of them those that
/// wait for the owner and those the owner's page marks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DecisionCounts {
    pub(crate) total: usize,
    pub(crate) proposed: usize,
    /// Of the proposed, those that ask the owner first.
    pub(crate) asks_first: usize,
    /// Of the proposed, the revisions of accepted decisions.
    pub(crate) revised: usize,
    /// Those with an anchor that does not resolve in the calling tree, or
    /// whose rule that binds has an entry that holds no file the walk
    /// takes, each once.
    pub(crate) decisions_not_resolving: usize,
    /// Those broken: ever accepted, a name breaks the rule that governs.
    pub(crate) broken: usize,
}

impl DecisionCounts {
    fn add(&mut self, decision: &Marks) {
        let proposed = decision.is_proposed();
        self.total += 1;
        self.broken += usize::from(decision.broken);
        self.proposed += usize::from(proposed);
        self.asks_first += usize::from(proposed && decision.asks_first);
        self.revised += usize::from(decision.revised);
        self.decisions_not_resolving += usize::from(decision.is_not_resolving());
    }
}

/// An address that names no node of the code tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoNode<'a> {
    pub(crate) address: &'a str,
}

/// What `read` makes of the level below the node at the address `node`
/// in the tree at `store`'s code root, the code root for `None`, with the
/// decisions of `state`.
pub(crate) fn level<'a, T>(
    store: &Store,
    state: &ProjectState,
    node: Option<&'a str>,
    read: impl FnOnce(Level<'_>) -> T,
) -> Result<T, NoNode<'a>> {
    with_code_tree(store, state, |tree| {
        Ok(level_in(tree, state, node)?.read(read))
    })
}

/// The node at the address `node` of `tree`, the code root for `None`.
pub(super) fn holder<'i, 'a>(
    tree: &CodeTree<'i>,
    node: Option<&'a str>,
) -> Result<Node<'i>, NoNode<'a>> {
    match node {
        None => Ok(CodeTree::root()),
        Some(address) => tree.node(address).ok_or(NoNode { address }),
    }
}

/// The facts of [`level`] in `tree`, from which its records are built.
pub(crate) fn level_in<'t, 'i, 's, 'a>(
    tree: &'t CodeTree<'i>,
    state: &'s ProjectState,
    node: Option<&'a str>,
) -> Result<LevelFacts<'t, 'i, 's>, NoNode<'a>> {
    let holder = holder(tree, node)?;
    let level = tree.level(holder);
    let ruled = Ruled::of(tree, state);
    let tallied = Tallied::of(&level, tree, state, &ruled);
    let laid = Laid::of(&level, tree, &ruled);
    let found = level.edges();
    let outside = found.outside.into_iter().map(|(key, named)| {
        let ways = (named.uses.map(Weights::of), named.used_by.map(Weights::of));
        (key, ways)
    });
    let rows = level.children.iter().zip(level.sums());
    let rows = rows
        .zip(found.unresolved_imports)
        .map(|((&node, sums), unresolved)| Row {
            node,
            sums: sums.map(|sums| child_sums(sums, unresolved)),
        });
    Ok(LevelFacts {
        tree,
        holder,
        rows: rows.collect(),
        decisions: tallied.holder,
        by_child: tallied.by_child,
        siblings: sibling_edges(found.siblings, &laid.edges),
        laid,
        outside: outside.collect(),
    })
}

/// The edges between two children of a level, by the places of the child
/// each leaves and of the child it reaches: the links `linked` sums, and
/// the forbidden names `forbidden` counts on each pair, with no link
/// summed where none runs.
fn sibling_edges(
    linked: BTreeMap<(usize, usize), code::Weights>,
    forbidden: &BTreeMap<(usize, usize), usize>,
) -> BTreeMap<(usize, usize), (Weights, usize)> {
    let linked = linked.into_iter();
    let mut edges: BTreeMap<(usize, usize), (Weights, usize)> = linked
        .map(|(pair, weights)| (pair, (Weights::of(weights), 0)))
        .collect();
    for (&pair, &count) in forbidden {
        let none = (Weights::of(code::Weights::NONE), 0);
        edges.entry(pair).or_insert(none).1 = count;
    }
    edges
}

/// What a level of a tree sums, tallies and lays on each of its children,
/// by the child's place, read once over the whole level; a child's record
/// is built from it when read ([`LevelFacts::child`]).
pub(crate) struct LevelFacts<'t, 'i, 's> {
    tree: &'t CodeTree<'i>,
    holder: Node<'i>,
    /// Its children, in the level's order.
    rows: Vec<Row<'i>>,
    /// The decisions anchored at or below the holder.
    decisions: DecisionCounts,
    by_child: BTreeMap<usize, DecisionCounts>,
    laid: Laid<'s>,
    /// The links each way between two children, and the forbidden names
    /// laid on them.
    siblings: BTreeMap<(usize, usize), (Weights, usize)>,
    /// The links each way, `uses` then `used_by`, between a child and a
    /// node outside the level.
    outside: BTreeMap<(usize, Node<'i>), (Option<Weights>, Option<Weights>)>,
}

/// A child of a level, with what the files the walk reaches at or below
/// it hold.
#[derive(Clone, Copy)]
struct Row<'i> {
    node: Node<'i>,
    /// Their lines, definitions and imports; `None` where no such file
    /// is.
    sums: Option<(Lines, Definitions, Imports)>,
}

/// What `sums`, of the files the walk reaches below a child, and `unresolved`, their
/// imports that resolve to no file, are as the child shows them.
const fn child_sums(sums: code::Sums, unresolved: usize) -> (Lines, Definitions, Imports) {
    let lines = Lines {
        counted: sums.lines,
        unread_files: sums.unread_files,
    };
    let definitions = Definitions {
        all: sums.definitions,
        non_test: sums.non_test,
        unindexed_files: sums.unindexed_files,
    };
    let imports = Imports {
        unresolved,
        unread_files: sums.unread_imports,
    };
    (lines, definitions, imports)
}

impl LevelFacts<'_, '_, '_> {
    /// What `read` makes of the level, each child's record built at each
    /// call of [`Level::child`].
    pub(crate) fn read<T>(&self, read: impl FnOnce(Level<'_>) -> T) -> T {
        let child = |at| self.child(at);
        read(Level {
            holder: roles(self.tree, self.holder),
            decisions: self.decisions,
            addresses: self.rows.iter().map(|row| row.node.address()).collect(),
            child: &child,
        })
    }

    /// The record of the child at `at`; `None` past the last.
    fn child(&self, at: usize) -> Option<Child> {
        let Row { node, sums } = *self.rows.get(at)?;
        Some(Child {
            address: node.address().to_owned(),
            roles: roles(self.tree, node),
            lines: sums.map(|(lines, ..)| lines),
            definitions: sums.map(|(_, definitions, _)| definitions),
            decisions: self.by_child.get(&at).copied().unwrap_or_default(),
            imports: sums.map(|(.., imports)| imports),
            undecided: self.laid.undecided.contains(&at),
            forbidden: self.laid.children.get(&at).map(ForbiddenNames::of),
            edges: self.edges(at),
        })
    }

    /// The edges of the child at `at`: to each other child in the order
    /// of their places, then to each node outside the level by its path.
    fn edges(&self, at: usize) -> Edges {
        let siblings = self.siblings.range((at, 0)..(at + 1, 0));
        let siblings = siblings.filter_map(|(&(_, to), &(weights, forbidden_names))| {
            Some(SiblingEdge {
                to: self.rows.get(to)?.node.address().to_owned(),
                weights,
                forbidden_names,
            })
        });
        let root = CodeTree::root();
        let outside = self
            .outside
            .range((Included((at, root)), Excluded((at + 1, root))));
        let outside = outside.map(|(&(_, node), &(uses, used_by))| OutsideEdge {
            node: node.address().to_owned(),
            uses,
            used_by,
        });
        Edges {
            siblings: siblings.collect(),
            outside: outside.collect(),
            omitted: 0,
            omitted_forbidden: 0,
        }
    }
}

/// A decision anchored at or below a level's holder: its name, the
/// decision, its marks and the places of the level's children it lies in.
pub(super) type Anchored<'s> = (&'s str, &'s Decision, Marks, BTreeSet<usize>);

/// The decisions of a level by the place of each child they are anchored
/// in, and those anchored at or below its holder.
pub(super) struct Tallied<'s> {
    by_child: BTreeMap<usize, DecisionCounts>,
    holder: DecisionCounts,
    /// The holder's, by name.
    pub(super) anchored: Vec<Anchored<'s>>,
}

impl<'s> Tallied<'s> {
    /// The decisions of `state` in `level` of `tree`, what the rules
    /// that bind find in `ruled`. At the code root every decision is
    /// anchored in the holder.
    pub(super) fn of(
        level: &code::Level<'_, '_>,
        tree: &CodeTree<'_>,
        state: &'s ProjectState,
        ruled: &Ruled<'_>,
    ) -> Self {
        let mut tallied = Self {
            by_child: BTreeMap::new(),
            holder: DecisionCounts::default(),
            anchored: Vec::new(),
        };
        let holder = level.holder.path();
        for (name, decision) in &state.decisions {
            let mut children = BTreeSet::new();
            let mut in_holder = holder.is_empty();
            for anchor in &decision.anchors {
                let path = anchor.file();
                match level.lies_in(path) {
                    Some(at) => {
                        children.insert(at);
                        in_holder = true;
                    }
                    None => in_holder |= path == holder,
                }
            }
            if !in_holder {
                continue;
            }
            let marks = Marks::of(tree.facts(), state, ruled, (name, decision));
            tallied.holder.add(&marks);
            for &at in &children {
                tallied.by_child.entry(at).or_default().add(&marks);
            }
            tallied.anchored.push((name, decision, marks, children));
        }
        tallied
    }
}

/// What the rules that bind find laid on a level. The names that break
/// one are counted by the pair of children that hold the file writing
/// each and the node it names, where those are two, and by each child at
/// either end. The children a judged node
/// left undecided lies in are named by place.
#[derive(Default)]
struct Laid<'s> {
    edges: BTreeMap<(usize, usize), usize>,
    children: BTreeMap<usize, Ends<'s>>,
    /// The places of the children a judged node left undecided lies in.
    undecided: BTreeSet<usize>,
}

/// The forbidden names a child's files write, those that name a node in
/// it from outside it, and the decisions both break.
#[derive(Default)]
struct Ends<'s> {
    names: usize,
    named: usize,
    decisions: BTreeSet<&'s str>,
}

impl<'s> Laid<'s> {
    /// What `ruled` finds laid on `level` of `tree`, which reads a named
    /// node's address.
    fn of(level: &code::Level<'_, '_>, tree: &CodeTree<'_>, ruled: &Ruled<'s>) -> Self {
        let mut laid = Self {
            undecided: ruled
                .undecided()
                .filter_map(|address| level.lies_in(tree.node(address)?.path()))
                .collect(),
            ..Self::default()
        };
        for (name, decisions) in ruled.forbidden() {
            let from = level.lies_in(&name.file);
            let named = tree.node(&name.named);
            let to = named.and_then(|node| level.lies_in(node.path()));
            let to = to.filter(|&to| Some(to) != from);
            if let Some(from) = from {
                let ends = laid.children.entry(from).or_default();
                ends.names += 1;
                ends.decisions.extend(decisions);
            }
            if let Some(to) = to {
                let ends = laid.children.entry(to).or_default();
                ends.named += 1;
                ends.decisions.extend(decisions);
            }
            if let (Some(from), Some(to)) = (from, to) {
                *laid.edges.entry((from, to)).or_default() += 1;
            }
        }
        laid
    }
}

impl ForbiddenNames {
    /// `ends`, its decisions past [`MAX_FORBIDDEN_DECISIONS`] counted.
    fn of(ends: &Ends<'_>) -> Self {
        let listed = ends.decisions.iter().take(MAX_FORBIDDEN_DECISIONS);
        Self {
            names: ends.names,
            named: ends.named,
            decisions: listed.map(|&name| name.to_owned()).collect(),
            omitted: ends.decisions.len().saturating_sub(MAX_FORBIDDEN_DECISIONS),
        }
    }
}

/// How the tests read a level whole.
#[cfg(test)]
impl LevelFacts<'_, '_, '_> {
    /// Every child's record, in the level's order.
    pub(crate) fn children(&self) -> Vec<Child> {
        (0..).map_while(|at| self.child(at)).collect()
    }

    /// What its holder is.
    pub(crate) fn holder(&self) -> Roles {
        roles(self.tree, self.holder)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tempfile::TempDir;

    use super::*;
    use crate::code::testing::facts;
    use crate::code::{DependencyKind, Weight, address_of};
    use crate::sources::{NodeKind, anchor_paths, decisions_in};
    use crate::store::corpus::Corpus;
    use crate::store::testing::{empty_state, sample_decision};
    use crate::store::{AcceptedText, Anchor, Status};

    /// A decision of `component` and `status` anchored at each of
    /// `anchors`, `file` or `file::symbol`.
    fn decision(component: &str, status: Status, anchors: &[&str]) -> Decision {
        let mut decision = sample_decision(component);
        decision.status = status;
        decision.anchors = anchors
            .iter()
            .map(|anchor| match anchor.split_once("::") {
                Some((file, symbol)) => Anchor::new(file.into(), Some(symbol.into())),
                None => Anchor::new((*anchor).into(), None),
            })
            .map(Result::unwrap)
            .collect();
        decision
    }

    /// A graph of `decisions`, named `0`, `1` and on in their order.
    fn state(decisions: impl IntoIterator<Item = Decision>) -> ProjectState {
        let mut state = empty_state();
        let named = decisions.into_iter().enumerate();
        state.decisions = named.map(|(at, d)| (at.to_string(), d)).collect();
        state
    }

    /// The decisions of the level below `node`, all and proposed: its
    /// holder's, then each child's by address.
    fn counted(tree: &CodeTree<'_>, state: &ProjectState, node: Option<&str>) -> Vec<String> {
        let level = level_in(tree, state, node).unwrap();
        let spell = |counts: DecisionCounts| format!("{} {}", counts.total, counts.proposed);
        let holder = format!("holder {}", spell(level.decisions));
        let children = level.children().into_iter();
        let children =
            children.map(|child| format!("{} {}", child.address, spell(child.decisions)));
        std::iter::once(holder).chain(children).collect()
    }

    #[test]
    fn a_decision_counts_once_in_each_node_and_in_the_holder_one_of_its_anchors_lies_in() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod a;\nmod b;\n"),
            ("src/a.rs", "pub fn f() {}\n"),
            ("src/b.rs", ""),
            ("tools/run.py", ""),
        ];
        let accepted = || Status::Accepted { via: None };
        let proposed = || Status::Proposed {
            accepted_text: None,
        };
        let decisions = state([
            decision(
                "project",
                accepted(),
                &["src/a.rs", "src/a.rs::f", "src/b.rs"],
            ),
            decision("project", proposed(), &["src/a.rs::gone"]),
            decision("project", proposed(), &["src"]),
            decision("project", accepted(), &["tools/gone.py", "README.md"]),
            decision("project", accepted(), &["src/a.rs", "tools/run.py"]),
        ]);
        let facts = facts(&files, &[("README.md", crate::code::Entry::Unindexed)]);
        let tree = CodeTree::of(&facts, anchor_paths(&decisions));

        assert_eq!(
            counted(&tree, &decisions, None),
            [
                "holder 5 2",
                "src 4 2",
                "tools 2 0",
                "Cargo.toml 0 0",
                "README.md 1 0"
            ],
            "an anchored file the walk passed over is a node like any other"
        );
        assert_eq!(
            counted(&tree, &decisions, Some("src")),
            [
                "holder 4 2",
                "src/a.rs 3 1",
                "src/b.rs 1 0",
                "src/lib.rs 0 0"
            ],
            "a symbol that names nothing still names its file; an anchor on `src` is on the holder"
        );
        assert_eq!(
            counted(&tree, &decisions, Some("tools")),
            ["holder 2 0", "tools/run.py 1 0", "tools/gone.py 1 0"],
            "a path where nothing is is a missing node"
        );
    }

    /// `0` is accepted and stale, `1` asks first, `2` is a revision outside
    /// `ask_first`, `3` is anchored on the holder alone.
    #[test]
    fn a_node_counts_of_its_decisions_those_that_ask_first_are_revised_or_do_not_resolve() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod a;\nmod b;\n"),
            ("src/a.rs", "pub fn f() {}\n"),
            ("src/b.rs", ""),
        ];
        let revision = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: "Accepted choice".into(),
                reason: "Accepted reason".into(),
                alternatives: Vec::new(),
                via: None,
                proof: None,
            }),
        };
        let proposed = || Status::Proposed {
            accepted_text: None,
        };
        let decisions = state([
            decision(
                "project",
                Status::Accepted { via: None },
                &["src/a.rs::gone"],
            ),
            decision("project", proposed(), &["src/a.rs::f"]),
            decision("store", revision, &["src/b.rs"]),
            decision("store", proposed(), &["src"]),
        ]);
        let facts = facts(&files, &[("src", crate::code::Entry::Directory)]);
        let tree = CodeTree::of(&facts, anchor_paths(&decisions));

        let level = level_in(&tree, &decisions, Some("src")).unwrap();

        let flags = |counts: DecisionCounts| {
            let DecisionCounts {
                total,
                proposed,
                asks_first,
                revised,
                decisions_not_resolving,
                ..
            } = counts;
            [
                total,
                proposed,
                asks_first,
                revised,
                decisions_not_resolving,
            ]
        };
        let children: Vec<[usize; 5]> = level
            .children()
            .iter()
            .map(|c| flags(c.decisions))
            .collect();
        assert_eq!(flags(level.decisions), [4, 3, 1, 1, 1]);
        assert_eq!(children, [[2, 1, 1, 0, 1], [1, 1, 0, 1, 0], [0; 5]]);
        let listed = decisions_in(&tree, &decisions, Some("src")).unwrap();
        let listed: Vec<(&str, &[String])> = listed
            .iter()
            .map(|node| (node.decision.decision.as_str(), node.children.as_slice()))
            .collect();
        let a = ["src/a.rs".to_owned()];
        let b = ["src/b.rs".to_owned()];
        assert_eq!(
            listed,
            [("0", &a[..]), ("1", &a[..]), ("2", &b[..]), ("3", &[][..])]
        );
        let file = decisions_in(&tree, &decisions, Some("src/a.rs"));
        assert_eq!(file, Err(crate::sources::Unlisted::File("src/a.rs")));
    }

    #[test]
    fn a_child_holds_what_it_is_beside_its_path() {
        let files = [
            (
                "Cargo.toml",
                "[workspace]\n[workspace.dependencies]\nx = { path = 'x' }\n",
            ),
            (
                "app/Cargo.toml",
                "[package]\nname = 'app'\n[dependencies]\nx = { workspace = true }\n\
                 gone = { path = '../gone' }\n[dev-dependencies]\nnope = { workspace = true }\n",
            ),
            ("app/src/lib.rs", "mod a;\nfn f() { mod local; }\n"),
            ("app/src/a.rs", "//! A.\nmod b;\n"),
            ("app/src/a/b.rs", ""),
            ("app/src/local.rs", ""),
            ("app/src/stray.rs", ""),
            ("x/Cargo.toml", "[package\n"),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let state = empty_state();
        let spelled = |node: Option<&str>| -> Vec<String> {
            let level = level_in(&tree, &state, node).unwrap();
            let roles = std::iter::once(("holder".to_owned(), level.holder()));
            let children = level
                .children()
                .into_iter()
                .map(|child| (child.address, child.roles));
            let spelled = roles.chain(children).map(|(address, roles)| {
                let mut own = vec![roles.kind.as_str().to_owned()];
                own.extend(roles.place.map(|place| place.as_str().to_owned()));
                own.extend(roles.doc.map(|doc| format!("doc {:?}", doc.text)));
                own.extend(roles.crate_root.map(|found| {
                    let tables = found.dependencies.map(|tables| {
                        [&tables.normal, &tables.dev, &tables.build].map(|table| {
                            let named = table.iter().map(|dependency| {
                                format!("{} {}", dependency.endpoint.as_str(), dependency.value)
                            });
                            named.collect::<Vec<_>>().join(", ")
                        })
                    });
                    format!(
                        "crate {:?} {} {tables:?}",
                        found.name,
                        found.standing.as_str()
                    )
                }));
                own.extend(
                    roles
                        .module
                        .map(|module| format!("module {:?}", module.path)),
                );
                own.extend(
                    roles
                        .target
                        .map(|target| format!("target {}", target.as_str())),
                );
                format!("{address}: {}", own.join(", "))
            });
            spelled.collect()
        };

        assert_eq!(
            spelled(None),
            [
                "holder: directory, crate None workspace Some([\"\", \"\", \"\"])",
                "app: directory, crate Some(\"app\") member Some([\"crate x, unwalked ../gone\", \
                 \"not_in_workspace nope\", \"\"])",
                "x: directory, crate None unread None",
                "Cargo.toml: file",
            ]
        );
        assert_eq!(
            spelled(Some("app/src")),
            [
                "holder: directory",
                "app/src/a: directory, doc \"A.\", module None",
                "app/src/a.rs: file, doc \"A.\", module None",
                "app/src/lib.rs: file, module None, target lib",
                "app/src/local.rs: file, unresolved_in_item",
                "app/src/stray.rs: file, unreached",
            ]
        );
    }

    /// The strict ancestors of `path`, the code root's `""` first.
    fn ancestors(path: &str) -> Vec<&str> {
        let ends = path.match_indices('/').map(|(at, _)| at);
        std::iter::once("")
            .chain(ends.map(|end| &path[..end]))
            .collect()
    }

    /// Whether `path` is `node`'s path or lies below it.
    fn at_or_below(path: &str, node: &str) -> bool {
        path == node
            || path
                .strip_prefix(node)
                .is_some_and(|rest| rest.starts_with('/'))
    }

    /// Every node of `tree` that holds a node, the code root's `""` first.
    fn holders<'i>(tree: &CodeTree<'i>) -> Vec<code::Node<'i>> {
        let nodes = tree.nodes().map(|(node, _)| node);
        let all = std::iter::once(CodeTree::root()).chain(nodes);
        all.filter(|node| !tree.children(*node).is_empty())
            .collect()
    }

    /// Every anchored path of `state` lies in exactly one child of each
    /// level above it, and each node counts the decisions with an anchor
    /// at or below it, each once. How many levels were read.
    fn assert_each_anchor_in_one_child(tree: &CodeTree<'_>, state: &ProjectState) -> usize {
        let holders = holders(tree);
        for path in anchor_paths(state) {
            for above in ancestors(path) {
                let node = tree.node(address_of(above)).unwrap();
                let lie: Vec<_> = tree
                    .children(node)
                    .into_iter()
                    .filter(|child| at_or_below(path, child.path()))
                    .collect();
                assert_eq!(lie.len(), 1, "{path} in {above:?}: {lie:?}");
            }
        }
        let anchored_at = |node: &str| {
            let decisions = state.decisions.values();
            let anchored = decisions.filter(|decision| {
                let mut paths = decision.anchors.iter().map(Anchor::file);
                paths.any(|path| at_or_below(path, node))
            });
            anchored.count()
        };
        for holder in &holders {
            let level = level_in(tree, state, Some(holder.address())).unwrap();
            if !holder.path().is_empty() {
                assert_eq!(
                    level.decisions.total,
                    anchored_at(holder.path()),
                    "{holder:?}"
                );
            }
            for child in &level.children() {
                assert_eq!(
                    child.decisions.total,
                    anchored_at(&child.address),
                    "{}",
                    child.address
                );
            }
        }
        holders.len()
    }

    /// The deepest directory both `a` and `b` lie below, by their segments.
    fn met(a: &str, b: &str) -> String {
        let (mut a, mut b): (Vec<&str>, Vec<&str>) =
            (a.split('/').collect(), b.split('/').collect());
        a.pop();
        b.pop();
        let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        a[..common].join("/")
    }

    /// The node of the level of `dir` that `path`, below it, lies in.
    fn child(dir: &str, path: &str) -> String {
        let depth = match dir {
            "" => 0,
            dir => dir.split('/').count(),
        };
        path.split('/')
            .take(depth + 1)
            .collect::<Vec<_>>()
            .join("/")
    }

    /// The counts of a link or of a sum of them: imports, re-exports,
    /// dependencies of each table, targets' libraries, and whether all
    /// imports are test code.
    type Counts = (usize, usize, usize, usize, usize, usize, bool);

    /// `counts` with `weight` added.
    fn added(counts: Counts, weight: Weight) -> Counts {
        let (i, r, n, d, b, l, t) = counts;
        match weight {
            Weight::Imports {
                imports,
                reexports,
                test,
            } => (i + imports, r + reexports, n, d, b, l, t && test),
            Weight::Dependency(DependencyKind::Normal) => (i, r, n + 1, d, b, l, t),
            Weight::Dependency(DependencyKind::Dev) => (i, r, n, d + 1, b, l, t),
            Weight::Dependency(DependencyKind::Build) => (i, r, n, d, b + 1, l, t),
            Weight::Library => (i, r, n, d, b, l + 1, t),
        }
    }

    const NONE: Counts = (0, 0, 0, 0, 0, 0, true);

    /// `weights` as [`Counts`].
    fn counts(weights: &code::Weights) -> Counts {
        let code::Weights {
            imports,
            reexports,
            test_only,
            normal,
            dev,
            build,
            libraries,
        } = *weights;
        (imports, reexports, normal, dev, build, libraries, test_only)
    }

    /// The edges of every level and what each names outside it, keyed by
    /// the level's holder, the child, the other node and the way, as each
    /// link alone gives them by the paths of its ends; and as the levels
    /// give them.
    fn links_by_level(tree: &CodeTree<'_>) -> [BTreeMap<[String; 4], Counts>; 2] {
        let mut expected: BTreeMap<[String; 4], Counts> = BTreeMap::new();
        let mut add = |key: [String; 4], weight| {
            let sum = expected.entry(key).or_insert(NONE);
            *sum = added(*sum, weight);
        };
        for link in tree.links() {
            let dir = met(link.from, link.to);
            let edge = [
                dir.clone(),
                child(&dir, link.from),
                child(&dir, link.to),
                "->".into(),
            ];
            add(edge, link.weight);
            for (end, far, way) in [
                (link.from, link.to, "uses"),
                (link.to, link.from, "used by"),
            ] {
                let below = ancestors(end).into_iter().filter(|above| *above != dir);
                let below =
                    below.filter(|above| dir.is_empty() || above.starts_with(&format!("{dir}/")));
                for level in below {
                    let named = [
                        level.to_owned(),
                        child(level, end),
                        child(&dir, far),
                        way.into(),
                    ];
                    add(named, link.weight);
                }
            }
        }
        let mut found: BTreeMap<[String; 4], Counts> = BTreeMap::new();
        for holder in holders(tree) {
            let level = tree.level(holder);
            let address = |at: usize| level.children[at].path().to_owned();
            let edges = level.edges();
            for ((from, to), weights) in &edges.siblings {
                let key = [
                    holder.path().to_owned(),
                    address(*from),
                    address(*to),
                    "->".into(),
                ];
                found.insert(key, counts(weights));
            }
            for ((at, node), named) in &edges.outside {
                for (way, weights) in [("uses", named.uses), ("used by", named.used_by)] {
                    if let Some(weights) = weights {
                        let key = [
                            holder.path().to_owned(),
                            address(*at),
                            node.path().to_owned(),
                            way.into(),
                        ];
                        found.insert(key, counts(&weights));
                    }
                }
            }
        }
        [expected, found]
    }

    /// Each node's sums are those of the files the walk reaches at or
    /// below it, as the levels list each file's, and none where no such
    /// file is.
    fn assert_sums_of_files_below(tree: &CodeTree<'_>) {
        let mut files = BTreeMap::new();
        let mut nodes = Vec::new();
        let state = empty_state();
        for holder in holders(tree) {
            let level = level_in(tree, &state, Some(holder.address())).unwrap();
            for child in level.children() {
                let sums = (child.lines, child.definitions, child.imports);
                match child.roles.kind {
                    NodeKind::File => files.insert(child.address, sums),
                    NodeKind::Directory | NodeKind::Missing => {
                        nodes.push((child.address, sums));
                        None
                    }
                };
            }
        }
        for (address, sums) in nodes {
            let below = files.iter().filter(|(file, _)| at_or_below(file, &address));
            let mut expected: Option<(Lines, Definitions, Imports)> = None;
            for (_, sums) in below {
                let (Some(lines), Some(definitions), Some(imports)) = sums else {
                    continue;
                };
                let (all_lines, all_definitions, all_imports) = expected.get_or_insert_default();
                all_lines.counted += lines.counted;
                all_lines.unread_files += lines.unread_files;
                all_definitions.all += definitions.all;
                all_definitions.non_test += definitions.non_test;
                all_definitions.unindexed_files += definitions.unindexed_files;
                all_imports.unresolved += imports.unresolved;
                all_imports.unread_files += imports.unread_files;
            }
            let expected = match expected {
                Some((lines, definitions, imports)) => {
                    (Some(lines), Some(definitions), Some(imports))
                }
                None => (None, None, None),
            };
            assert_eq!(sums, expected, "{address}");
        }
    }

    #[test]
    fn on_this_repository_every_anchored_path_lies_in_one_child_of_each_level_above_it() {
        let (state, facts) = crate::sources::testing::this_graph();
        let tree = CodeTree::of(facts, anchor_paths(state));

        let levels = assert_each_anchor_in_one_child(&tree, state);

        assert!(levels > 50, "{levels}");
    }

    #[test]
    fn on_this_repository_every_link_is_an_edge_of_its_ends_deepest_common_directory_alone() {
        let (state, facts) = crate::sources::testing::this_graph();
        let tree = CodeTree::of(facts, anchor_paths(state));

        let [expected, found] = links_by_level(&tree);

        assert_eq!(found, expected);
        let top = tree
            .node(".")
            .map(|root| tree.level(root).edges().siblings.len());
        assert!(top > Some(1), "{top:?}");
    }

    #[test]
    fn on_this_repository_a_node_sums_the_walked_files_below_it() {
        let (state, facts) = crate::sources::testing::this_graph();

        assert_sums_of_files_below(&CodeTree::of(facts, anchor_paths(state)));
    }

    /// Siblings whose names share their first byte, `\u{e8}` and
    /// `\u{e9}`, linked by an import, and a decision on each.
    #[test]
    fn on_names_that_share_a_first_byte_anchors_links_and_sums_lie_where_their_paths_say() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "#[path = \"\u{e9}.rs\"]\nmod e;\n#[path = \"\u{e8}/x.rs\"]\nmod x;\n",
            ),
            ("src/\u{e9}.rs", "pub fn f() {}\n"),
            ("src/\u{e8}/x.rs", "fn g() { crate::e::f(); }\n"),
        ];
        let decisions = state([
            decision(
                "project",
                Status::Accepted { via: None },
                &["src/\u{e9}.rs"],
            ),
            decision(
                "project",
                Status::Accepted { via: None },
                &["src/\u{e8}/x.rs"],
            ),
        ]);
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, anchor_paths(&decisions));

        assert!(assert_each_anchor_in_one_child(&tree, &decisions) > 1);
        let [expected, found] = links_by_level(&tree);
        assert_eq!(found, expected);
        assert!(found.keys().any(|key| key[0] == "src/\u{e8}"), "{found:?}");
        assert_sums_of_files_below(&tree);
    }

    #[test]
    fn on_a_corpus_project_anchors_links_and_sums_lie_where_their_paths_say() {
        let tmp = TempDir::new().unwrap();
        let store = Corpus::new(Corpus::SIZES[1]).write(tmp.path()).unwrap();
        let state = store.load_state().unwrap();

        crate::sources::with_code_tree(&store, &state, |tree| {
            assert!(assert_each_anchor_in_one_child(tree, &state) > 1);
            let [expected, found] = links_by_level(tree);
            assert_eq!(found, expected);
            assert!(!found.is_empty());
            assert_sums_of_files_below(tree);
        });
    }
}
