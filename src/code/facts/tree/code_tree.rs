//! The code tree: the directory tree of the code root, read from the code
//! index and the anchored paths alone. Its nodes are the files the walk
//! reached, taken or not, the paths an anchor names and every directory
//! above one of them, each by its path from the code root; the code root
//! holds them all. A
//! node is a directory, a file or missing ([`Shape`]); what it is beside
//! that, the root of a crate, a Rust module or the root of a cargo target,
//! is a role of it (`node.rs`). A file's crate and module come from the
//! `mod` walk (`modules/places.rs`) and shape no node.
//!
//! A node's address is its path, `.` for the code root: the grammar of an
//! anchor's path, which holds no empty, `.` or `..` segment and no `/` at
//! either end, so the one spelling of a node is the key it is read back by
//! and no other text names it.

use std::collections::btree_map;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included};

use super::links::Links;
use super::node::directory_modules;
use crate::code::facts::anchors::{CodeFacts, Entry};
use crate::code::facts::crates::{Crate, Crates, Files, Required, Roots, crates};
use crate::code::facts::imports::{
    FileEdge, FirstRead, HeldNames, Modules, Reader, Reads, Resolver, StepKey, file_edges,
    first_reads,
};
use crate::code::facts::modules::{ModulePath, ModulePaths, Place, places};
use crate::code::facts::path::ancestors;
use crate::code::index::FileIndex;
use crate::store::CODE_ROOT;

/// What stands for the index of a walked file that has none: it holds no
/// declaration to follow and no manifest to read.
static NO_INDEX: FileIndex = FileIndex::EMPTY;

/// The nodes of a tree, the places of its walked files, the module paths
/// they hold, the crates of their manifests, the links between them and
/// what each names.
#[derive(Debug)]
pub(crate) struct CodeTree<'i> {
    /// The facts the tree is read from, which a level sums.
    pub(in crate::code::facts) facts: &'i CodeFacts,
    /// Every node but the code root, by its path.
    nodes: BTreeMap<&'i str, Shape>,
    pub(in crate::code::facts) places: BTreeMap<&'i str, Place<'i>>,
    pub(in crate::code::facts) paths: ModulePaths<'i>,
    pub(in crate::code::facts) crates: BTreeMap<&'i str, Crate<'i>>,
    /// The edges of each Rust file that imports anything, by its path.
    pub(super) imports: BTreeMap<&'i str, Vec<FileEdge<'i>>>,
    /// What the holders of its modules define and bind, as its edges read
    /// them; `None` in a tree that reads no edge.
    pub(super) edge_names: Option<HeldNames<'i>>,
    pub(super) links: Links<'i>,
    /// The module file whose children each directory, the code root's
    /// `""` included, holds, by the directory's path (`node.rs`).
    pub(in crate::code::facts) modules: BTreeMap<&'i str, &'i str>,
    /// The walked files, each with its index, the empty one where it has
    /// none.
    pub(in crate::code::facts) files: Files<'i>,
    /// The modules of its Rust files and what they hold, by their roots'
    /// directories, which its edges are read from.
    pub(super) resolved: Modules<'i>,
    /// The dependencies each read crate's manifest states.
    pub(in crate::code::facts) required: BTreeMap<&'i str, Vec<Required<'i>>>,
    /// The roots of the targets of its packages.
    pub(in crate::code::facts) roots: Roots<'i>,
    /// The first steps the edition of their crate reads apart
    /// (`imports/editions.rs`).
    pub(in crate::code::facts) first_reads: BTreeMap<StepKey<'i>, FirstRead>,
}

/// A node of the code tree: its path, `""` for the code root. Only the
/// tree hands one out, so a node is always one of its tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Node<'i> {
    path: &'i str,
}

/// What is at a node's path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Shape {
    Directory,
    File,
    /// Nothing: an anchored path that names nothing on disk, or a
    /// directory above one that holds nothing on disk either.
    Missing,
}

impl<'i> Node<'i> {
    /// The node at `path`, which the caller holds to be a node of its tree.
    pub(super) const fn at(path: &'i str) -> Self {
        Self { path }
    }

    /// Its path from the code root, `""` for the code root.
    pub(crate) const fn path(self) -> &'i str {
        self.path
    }

    /// Its address: its path, `.` for the code root.
    pub(crate) const fn address(self) -> &'i str {
        address_of(self.path)
    }
}

/// The address of the node at `path`, `""` for the code root: the path,
/// `.` for the code root.
pub(crate) const fn address_of(path: &str) -> &str {
    match path.is_empty() {
        true => CODE_ROOT,
        false => path,
    }
}

impl<'i> CodeTree<'i> {
    /// The tree of `facts`' walked files and of `anchored`, the paths the
    /// anchors name. A walked file with no index is a file of the tree with
    /// no declaration to follow, and a manifest with none a crate whose
    /// manifest is unread.
    pub(crate) fn of(facts: &'i CodeFacts, anchored: impl IntoIterator<Item = &'i str>) -> Self {
        let mut tree = Self::unlinked(facts, anchored);
        let found = (&tree.files, &tree.paths);
        let held = tree
            .resolved
            .names(found, (Reads::Edges, &tree.first_reads), facts);
        let found = (&tree.files, &tree.places);
        let modules = (&tree.resolved, &held);
        let reads = &tree.first_reads;
        let mut resolver = Resolver::of(found, &tree.paths, modules, Reader::Edges, reads);
        let edges = file_edges(&mut resolver, |path| facts.file_role(path));
        tree.imports = edges;
        tree.edge_names = Some(held);
        tree.links = Links::of(&tree);
        tree
    }

    /// The tree of `facts`' walked files with no edge read: all a rule's
    /// judgment reads ([`crate::code::facts::rules::Judge`]), a level's
    /// edges and links none.
    pub(crate) fn of_rules(facts: &'i CodeFacts) -> Self {
        Self::unlinked(facts, [])
    }

    /// The tree of `facts`' walked files and of `anchored`, with no edge
    /// read and no link.
    fn unlinked(facts: &'i CodeFacts, anchored: impl IntoIterator<Item = &'i str>) -> Self {
        let (files, unread) = walked_files(facts);
        let layout = Crates::of(files.keys().copied(), []);
        let graph = crates(&files, &layout, &unread);
        let roots = Roots::of(&files, &layout, &unread, &graph.editions);
        let mut paths = ModulePaths::default();
        let (places, path_only) = places(&files, &layout, &roots, &mut paths);
        let first_reads = first_reads(&files, &places, &graph.editions);
        let resolved = Modules::of(&files, &places, &mut paths);
        let nodes = nodes(facts, anchored);
        let modules = directory_modules(&nodes, &places, &path_only);
        Self {
            facts,
            nodes,
            places,
            paths,
            crates: graph.crates,
            imports: BTreeMap::new(),
            edge_names: None,
            links: Links::default(),
            modules,
            files,
            resolved,
            required: graph.required,
            first_reads,
            roots,
        }
    }

    /// The facts the tree is read from.
    pub(crate) const fn facts(&self) -> &'i CodeFacts {
        self.facts
    }

    /// The code root, which holds every other node.
    pub(crate) const fn root() -> Node<'static> {
        Node { path: "" }
    }

    /// The node at `address`; `None` when it names none, spelled any
    /// other way than [`Node::address`] spells it included.
    pub(crate) fn node(&self, address: &str) -> Option<Node<'i>> {
        if address == CODE_ROOT {
            return Some(Self::root());
        }
        let (&path, _) = self.nodes.get_key_value(address)?;
        Some(Node { path })
    }

    /// Whether the walk reached the file at `path`, taken or not.
    pub(crate) fn is_reached(&self, path: &str) -> bool {
        self.facts.walked.contains(path) || self.facts.untaken.contains(path)
    }

    /// What is at `node`'s path.
    pub(crate) fn shape(&self, node: Node<'_>) -> Shape {
        // The code root, the one node the map does not hold, is a directory.
        self.nodes
            .get(node.path)
            .copied()
            .unwrap_or(Shape::Directory)
    }

    /// Every node but the code root, in path order.
    pub(crate) fn nodes(&self) -> impl Iterator<Item = (Node<'i>, Shape)> + '_ {
        self.nodes
            .iter()
            .map(|(&path, &shape)| (Node { path }, shape))
    }

    /// The nodes `holder` holds, its children: directories, then files,
    /// then missing nodes, each by name, as an editor lists them. Read
    /// from the nodes below `holder` alone.
    pub(crate) fn children(&self, holder: Node<'i>) -> Vec<Node<'i>> {
        let mut children: Vec<(Shape, &'i str)> = self
            .subtree(holder)
            .filter(|(path, _)| child_of(holder.path, path) == **path)
            .map(|(&path, &shape)| (shape, path))
            .collect();
        children.sort_unstable();
        children
            .into_iter()
            .map(|(_, path)| Node { path })
            .collect()
    }

    /// Every node below `holder`, in path order: a range of the nodes, so
    /// its cost is that of the nodes below.
    pub(in crate::code::facts) fn subtree(
        &self,
        holder: Node<'_>,
    ) -> btree_map::Range<'_, &'i str, Shape> {
        if holder.path.is_empty() {
            return self.nodes.range::<str, _>(..);
        }
        let first = format!("{}/", holder.path);
        // `0` follows `/`, so every path below sorts before it.
        let after = format!("{}0", holder.path);
        let bounds = (Included(first.as_str()), Excluded(after.as_str()));
        self.nodes.range::<str, _>(bounds)
    }

    /// The segments of `path`, a module path of this tree, outermost
    /// first.
    pub(crate) fn module_path(&self, path: ModulePath) -> Vec<&'i str> {
        self.paths.segments(path)
    }
}

/// The node `path`, a path below the directory `dir`, lies in among
/// `dir`'s children: `path` up to the segment after `dir`'s.
pub(super) fn child_of<'p>(dir: &str, path: &'p str) -> &'p str {
    let start = match dir.is_empty() {
        true => 0,
        false => dir.len() + 1,
    };
    let rest = path.get(start..).unwrap_or_default();
    match rest.find('/') {
        Some(end) => path.get(..start + end).unwrap_or(path),
        None => path,
    }
}

/// The deepest directory both `a` and `b` lie below, `""` for the code
/// root, two paths of which neither lies below the other.
pub(super) fn deepest_common_directory<'p>(a: &'p str, b: &str) -> &'p str {
    let common = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    // Bytes, as two characters of one first byte share a prefix inside a
    // character; a `/` ends a character, so `a` is cut at one.
    let shared = a.as_bytes().get(..common).unwrap_or_default();
    let end = shared.iter().rposition(|byte| *byte == b'/');
    end.and_then(|end| a.get(..end)).unwrap_or("")
}

/// The nodes of the files `facts`' walk reached and of `anchored`, with
/// every directory above one: a directory above a node that exists exists
/// too, and one the facts hold nothing at and that only missing nodes lie
/// below is missing. A walked file gone before its read is no node.
fn nodes<'i>(
    facts: &'i CodeFacts,
    anchored: impl IntoIterator<Item = &'i str>,
) -> BTreeMap<&'i str, Shape> {
    let mut nodes = BTreeMap::new();
    let walked = facts
        .entries
        .keys()
        .filter(|path| facts.walked.contains(*path));
    for path in walked.chain(&facts.untaken) {
        insert(&mut nodes, facts, path, Shape::File);
    }
    for path in anchored {
        insert(&mut nodes, facts, path, shape(facts.entries.get(path)));
    }
    nodes
}

/// Add the node `path` of `shape` to `nodes`, and each directory above
/// it that is not yet there, each nearest first.
fn insert<'i>(
    nodes: &mut BTreeMap<&'i str, Shape>,
    facts: &CodeFacts,
    path: &'i str,
    shape: Shape,
) {
    match nodes.entry(path) {
        btree_map::Entry::Occupied(_) => return,
        btree_map::Entry::Vacant(vacant) => vacant.insert(shape),
    };
    let mut exists = shape != Shape::Missing;
    for above in ancestors(path).filter(|above| !above.is_empty()) {
        match nodes.entry(above) {
            btree_map::Entry::Vacant(vacant) => {
                let found = match facts.entries.get(above) {
                    Some(entry) => shape_of(entry),
                    None if exists => Shape::Directory,
                    None => Shape::Missing,
                };
                exists |= found != Shape::Missing;
                vacant.insert(found);
            }
            // A directory once thought missing that a node found below it
            // shows to exist; every directory above a node is a node, so
            // the walk up ends at the first that needs no change.
            btree_map::Entry::Occupied(mut occupied) => {
                if !exists || *occupied.get() != Shape::Missing {
                    return;
                }
                occupied.insert(Shape::Directory);
            }
        }
    }
}

/// The shape of what the facts hold at a path: missing for nothing.
fn shape(entry: Option<&Entry>) -> Shape {
    entry.map_or(Shape::Missing, shape_of)
}

/// The shape of `entry`.
const fn shape_of(entry: &Entry) -> Shape {
    match entry {
        Entry::Directory => Shape::Directory,
        // No clone holds it: no node is there.
        Entry::Unreached => Shape::Missing,
        Entry::Unindexed | Entry::File { .. } => Shape::File,
    }
}

/// The walked files of `facts`, each with its kind and index, one with no
/// index with an index of nothing; and those with no index.
fn walked_files(facts: &CodeFacts) -> (Files<'_>, BTreeSet<&str>) {
    let mut files = Files::new();
    let mut unread = BTreeSet::new();
    let walked = facts
        .entries
        .iter()
        .filter(|(path, _)| facts.walked.contains(*path));
    for (path, entry) in walked {
        let path = path.as_str();
        match entry {
            Entry::File {
                kind,
                index: Ok(index),
                ..
            } => {
                files.insert(path, (*kind, index));
            }
            Entry::File {
                kind,
                index: Err(_),
                ..
            } => {
                files.insert(path, (*kind, &NO_INDEX));
                unread.insert(path);
            }
            // The walk takes files of a kind with a resolver alone.
            Entry::Directory | Entry::Unreached | Entry::Unindexed => {}
        }
    }
    (files, unread)
}

/// How the tests spell a place and a crate, one line each.
#[cfg(test)]
impl<'i> CodeTree<'i> {
    /// The place of the walked file at `path`; `None` for any other path.
    pub(crate) fn place(&self, path: &str) -> Option<&Place<'i>> {
        self.places.get(path)
    }

    /// The place of the file at `path`: its crate's directory, `.` at the
    /// code root and `-` outside every crate, then its module, a Rust
    /// one's root directory and path, or how the file is in its directory.
    pub(crate) fn spelled_place(&self, path: &str) -> String {
        use crate::code::facts::modules::Module;
        let place = self.places.get(path).unwrap();
        let dir = |dir: &str| if dir.is_empty() { "." } else { dir }.to_owned();
        let crate_dir = place.crate_dir.map_or_else(|| "-".to_owned(), dir);
        let module = match place.module {
            Module::Rust { root, path } => {
                format!("{} > {}", dir(root), self.module_path(path).join("::"))
            }
            Module::Directory => "directory".to_owned(),
            Module::Unreached => "unreached".to_owned(),
            Module::Unresolved(why) => format!("{why:?}"),
        };
        format!("{crate_dir} {module}")
    }

    /// The crate whose manifest is in `dir`: the directory, then its name,
    /// standing and edges, or `unread`.
    pub(crate) fn spelled_crate(&self, dir: &str) -> String {
        match self.crates.get(dir).unwrap() {
            Crate::Read {
                name,
                edges,
                standing,
            } => {
                let edges: Vec<String> = edges
                    .iter()
                    .map(|edge| format!("{:?} {:?}", edge.kind, edge.to))
                    .collect();
                format!("{dir} {name:?} {standing:?}: {}", edges.join(", "))
            }
            Crate::Unread => format!("{dir} unread"),
        }
    }

    /// Each walked file's edges, one a line: the importing file, the file
    /// imported or `?` where its imports do not resolve, how many, and
    /// `test` where every one of them is test code.
    pub(crate) fn spelled_imports(&self) -> Vec<String> {
        let edges = self.imports.iter().flat_map(|(from, edges)| {
            edges.iter().map(move |edge| {
                let test = if edge.test { " test" } else { "" };
                let to = edge.to.unwrap_or("?");
                let reexports = match edge.reexports {
                    0 => String::new(),
                    count => format!(" re-exports {count}"),
                };
                format!("{from} -> {to} {}{reexports}{test}", edge.imports)
            })
        });
        edges.collect()
    }

    /// Each node below `holder`, one a line, indented two spaces a level,
    /// each level in the order of [`CodeTree::children`]: its address and
    /// shape.
    pub(crate) fn spelled_subtree(&self, holder: Node<'i>) -> Vec<String> {
        let mut lines = Vec::new();
        let mut pending: Vec<(Node<'i>, usize)> = self
            .children(holder)
            .into_iter()
            .rev()
            .map(|node| (node, 0))
            .collect();
        while let Some((node, depth)) = pending.pop() {
            let shape = format!("{:?}", self.shape(node)).to_lowercase();
            lines.push(format!("{}{} {shape}", "  ".repeat(depth), node.address()));
            let below = self.children(node).into_iter().rev();
            pending.extend(below.map(|child| (child, depth + 1)));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::index::{FileKind, IndexFault};
    use crate::code::testing::facts;

    /// A crate at `app/` with a target of each kind, and files outside
    /// every crate.
    const APP: &[(&str, &str)] = &[
        ("app/Cargo.toml", "[package]\nname = 'app'\n"),
        ("app/build.rs", ""),
        (
            "app/src/lib.rs",
            "mod one;\npub mod dir;\nmod inline { mod deep; }\nmod shared;\nfn f() { mod local; }\n",
        ),
        ("app/src/main.rs", "mod shared;\nmod cli;\n"),
        ("app/src/one.rs", ""),
        ("app/src/dir/mod.rs", "mod leaf;\n"),
        ("app/src/dir/leaf.rs", ""),
        ("app/src/inline/deep.rs", ""),
        ("app/src/local.rs", ""),
        ("app/src/shared.rs", ""),
        ("app/src/cli.rs", ""),
        ("app/src/stray.rs", ""),
        ("app/src/bin/tool.rs", "mod helper;\n"),
        ("app/src/bin/helper.rs", ""),
        ("app/src/bin/big/main.rs", "mod part;\n"),
        ("app/src/bin/big/part.rs", ""),
        ("app/tests/flow.rs", "mod common;\n"),
        ("app/tests/other.rs", "mod common;\n"),
        ("app/tests/common/mod.rs", ""),
        ("app/benches/speed.rs", ""),
        ("app/examples/demo.rs", ""),
        ("app/tools/run.py", ""),
        ("scripts/run.py", ""),
        ("scripts/gen.rs", ""),
    ];

    /// The place of each walked file of `files`.
    fn places_of(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        let tree = CodeTree::of(&facts, []);
        files
            .iter()
            .map(|(path, _)| format!("{path}: {}", tree.spelled_place(path)))
            .collect()
    }

    #[test]
    fn a_rust_file_is_at_its_module_path_from_its_targets_root_directory() {
        assert_eq!(
            places_of(APP),
            [
                "app/Cargo.toml: app directory",
                "app/build.rs: app app > ",
                "app/src/lib.rs: app app/src > ",
                "app/src/main.rs: app app/src > ",
                "app/src/one.rs: app app/src > one",
                "app/src/dir/mod.rs: app app/src > dir",
                "app/src/dir/leaf.rs: app app/src > dir::leaf",
                "app/src/inline/deep.rs: app app/src > inline::deep",
                "app/src/local.rs: app InItem",
                "app/src/shared.rs: app app/src > shared",
                "app/src/cli.rs: app app/src > cli",
                "app/src/stray.rs: app unreached",
                "app/src/bin/tool.rs: app app/src/bin > ",
                "app/src/bin/helper.rs: app Several",
                "app/src/bin/big/main.rs: app app/src/bin/big > ",
                "app/src/bin/big/part.rs: app app/src/bin/big > part",
                "app/tests/flow.rs: app app/tests > ",
                "app/tests/other.rs: app app/tests > ",
                "app/tests/common/mod.rs: app app/tests > common",
                "app/benches/speed.rs: app app/benches > ",
                "app/examples/demo.rs: app app/examples > ",
                "app/tools/run.py: app directory",
                "scripts/run.py: - directory",
                "scripts/gen.rs: - unreached",
            ]
        );
    }

    /// A package that states a target of each kind at a path of its own
    /// and turns off the discovery of each kind, with a file at each place
    /// discovery would take.
    #[test]
    fn a_target_is_rooted_at_the_path_its_manifest_states_and_nowhere_discovery_is_off() {
        let manifest = "[package]\nname = 'app'\nbuild = 'tools/gen.rs'\nautolib = false\n\
                        autobins = false\nautotests = false\nautobenches = false\n\
                        autoexamples = false\n[lib]\npath = 'core/lib.rs'\n\
                        [[bin]]\nname = 'run'\npath = 'cli/run.rs'\n\
                        [[test]]\nname = 'suite'\npath = 'tests/suite.rs'\n\
                        [[bench]]\nname = 'speed'\npath = 'perf/speed.rs'\n\
                        [[example]]\nname = 'demo'\npath = './docs/../docs/demo.rs'\n";
        let files = [
            ("Cargo.toml", manifest),
            ("tools/gen.rs", ""),
            ("core/lib.rs", "mod part;\n"),
            ("core/part.rs", ""),
            ("cli/run.rs", ""),
            ("tests/suite.rs", "mod common;\nmod flow;\n"),
            ("tests/common.rs", ""),
            ("tests/flow.rs", ""),
            ("perf/speed.rs", ""),
            ("docs/demo.rs", ""),
            ("build.rs", ""),
            ("src/lib.rs", ""),
            ("src/main.rs", ""),
            ("src/bin/tool.rs", ""),
            ("benches/b.rs", ""),
            ("examples/e/main.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[1..],
            [
                "tools/gen.rs: . tools > ",
                "core/lib.rs: . core > ",
                "core/part.rs: . core > part",
                "cli/run.rs: . cli > ",
                "tests/suite.rs: . tests > ",
                "tests/common.rs: . tests > common",
                "tests/flow.rs: . tests > flow",
                "perf/speed.rs: . perf > ",
                "docs/demo.rs: . docs > ",
                "build.rs: . unreached",
                "src/lib.rs: . unreached",
                "src/main.rs: . unreached",
                "src/bin/tool.rs: . unreached",
                "benches/b.rs: . unreached",
                "examples/e/main.rs: . unreached",
            ]
        );
    }

    /// Discovery stays on beside the targets a manifest states: a stated
    /// target with no path is the file its name gives, and a file whose
    /// name a stated target takes elsewhere is none.
    #[test]
    fn a_target_the_manifest_states_leaves_discovery_on_but_takes_its_name() {
        let manifest = "[package]\nname = 'app'\nedition = '2021'\n[[bin]]\nname = 'tool'\n\
                        [[test]]\nname = 'flow'\npath = 'checks/flow.rs'\n\
                        [[bench]]\nname = 'speed'\npath = 'benches/fast.rs'\n";
        let files = [
            ("Cargo.toml", manifest),
            ("src/main.rs", ""),
            ("src/bin/tool/main.rs", "mod part;\n"),
            ("src/bin/tool/part.rs", ""),
            ("src/bin/other.rs", ""),
            ("tests/flow.rs", ""),
            ("tests/more/main.rs", ""),
            ("checks/flow.rs", ""),
            ("benches/fast.rs", ""),
            ("benches/speed.rs", ""),
            ("examples/demo/main.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[1..],
            [
                "src/main.rs: . src > ",
                "src/bin/tool/main.rs: . src/bin/tool > ",
                "src/bin/tool/part.rs: . src/bin/tool > part",
                "src/bin/other.rs: . src/bin > ",
                "tests/flow.rs: . unreached",
                "tests/more/main.rs: . tests/more > ",
                "checks/flow.rs: . checks > ",
                "benches/fast.rs: . benches > ",
                "benches/speed.rs: . unreached",
                "examples/demo/main.rs: . examples/demo > ",
            ]
        );
    }

    /// Edition 2015, no `edition` key, turns a kind's discovery off beside
    /// a target of the kind its manifest states, but where its `auto*`
    /// key turns it on.
    #[test]
    fn a_2015_package_discovers_no_target_of_a_kind_it_states_one_of_unless_told_to() {
        let stated = "[package]\nname = 'app'\nautobenches = true\n\
                      [[bin]]\nname = 'run'\npath = 'cli/run.rs'\n\
                      [[bench]]\nname = 'speed'\npath = 'perf/speed.rs'\n";
        let files = [
            ("Cargo.toml", stated),
            ("cli/run.rs", ""),
            ("perf/speed.rs", ""),
            ("src/main.rs", ""),
            ("src/bin/tool.rs", ""),
            ("benches/b.rs", ""),
            ("tests/t.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[1..],
            [
                "cli/run.rs: . cli > ",
                "perf/speed.rs: . perf > ",
                "src/main.rs: . unreached",
                "src/bin/tool.rs: . unreached",
                "benches/b.rs: . benches > ",
                "tests/t.rs: . tests > ",
            ]
        );
    }

    /// A `cfg_attr` that names a path makes the declaration's files `cfg`
    /// twins, as two declarations under two `cfg`s do: each file it may
    /// name is at the one module, and holds its modules beside it.
    #[test]
    fn a_file_a_cfg_attr_path_names_is_a_twin_of_the_module_s_own_file() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "#[cfg_attr(unix, path = \"sys/unix.rs\")]\n\
                 #[cfg_attr(windows, cfg_attr(test, path = \"sys/windows.rs\"))]\nmod sys;\n",
            ),
            ("src/sys.rs", ""),
            ("src/sys/unix.rs", "mod fd;\n"),
            ("src/sys/fd.rs", ""),
            ("src/sys/windows.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[2..],
            [
                "src/sys.rs: . src > sys",
                "src/sys/unix.rs: . src > sys",
                "src/sys/fd.rs: . src > sys::fd",
                "src/sys/windows.rs: . src > sys",
            ]
        );
    }

    /// A `#[path]`'s string is read in every form of a string literal:
    /// raw, raw with hashes, and with escapes.
    #[test]
    fn a_path_attribute_s_string_is_read_in_every_form_of_a_literal() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "#[path = r\"x/a.rs\"]\nmod a;\n\
                 #[cfg_attr(unix, path = r#\"x/b.rs\"#)]\nmod b;\n\
                 #[cfg_attr(unix, path = \"x/\\x63.rs\")]\nmod c;\n",
            ),
            ("src/x/a.rs", ""),
            ("src/x/b.rs", ""),
            ("src/x/c.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[2..],
            [
                "src/x/a.rs: . src > a",
                "src/x/b.rs: . src > b",
                "src/x/c.rs: . src > c",
            ]
        );
    }

    #[test]
    fn a_file_reached_at_two_modules_is_at_several_and_so_is_what_both_ways_declare() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod a;\n#[path = \"a.rs\"]\nmod b;\n"),
            ("src/a.rs", "#[path = \"c.rs\"]\nmod c;\nmod d;\n"),
            ("src/c.rs", ""),
            ("src/a/d.rs", ""),
        ];

        assert_eq!(
            places_of(&files),
            [
                "Cargo.toml: . directory",
                "src/lib.rs: . src > ",
                "src/a.rs: . Several",
                "src/c.rs: . Several",
                "src/a/d.rs: . src > a::d",
            ],
            "a `#[path]` reads `d` from `src/`, where none is, and a `mod a` from `src/a/`"
        );
    }

    /// The three ways rustc places the modules a `#[path]` file declares,
    /// each checked against rustc: a file a `#[path]` names holds them
    /// beside it, as a `mod.rs` does, wherever the `#[path]` stands.
    #[test]
    fn a_file_a_path_names_declares_its_modules_beside_it() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "#[path = \"a.rs\"]\nmod b;\n\
                 mod inner {\n    #[path = \"x/y.rs\"]\n    mod m;\n}\nmod d;\n",
            ),
            ("src/a.rs", "mod c;\n"),
            ("src/c.rs", ""),
            ("src/inner/x/y.rs", "mod z;\n"),
            ("src/inner/x/z.rs", ""),
            (
                "src/d.rs",
                "mod inner {\n    #[path = \"q.rs\"]\n    mod m;\n}\n",
            ),
            ("src/d/inner/q.rs", "mod r;\n"),
            ("src/d/inner/r.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[2..],
            [
                "src/a.rs: . src > b",
                "src/c.rs: . src > b::c",
                "src/inner/x/y.rs: . src > inner::m",
                "src/inner/x/z.rs: . src > inner::m::z",
                "src/d.rs: . src > d",
                "src/d/inner/q.rs: . src > d::inner::m",
                "src/d/inner/r.rs: . src > d::inner::m::r",
            ]
        );
    }

    #[test]
    fn a_file_a_mod_in_a_function_declares_is_in_no_module_of_a_path() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod local;\nfn f() {\n    #[path = \"other.rs\"]\n    mod local;\n}\n",
            ),
            ("src/local.rs", ""),
            ("src/other.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[2..],
            ["src/local.rs: . src > local", "src/other.rs: . InItem"]
        );
    }

    #[test]
    fn a_module_with_both_its_files_is_at_no_module_in_either() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod foo;\n"),
            ("src/foo.rs", "mod bar;\n"),
            ("src/foo/mod.rs", ""),
            ("src/foo/bar.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[2..],
            [
                "src/foo.rs: . TwoFiles",
                "src/foo/mod.rs: . TwoFiles",
                "src/foo/bar.rs: . TwoFiles",
            ]
        );
    }

    #[test]
    fn a_file_reached_at_several_modules_is_followed_once_more_however_many_paths_reach_it() {
        // Each file declares the next twice: 2^n paths reach the last.
        let levels = 5_000;
        let texts: Vec<String> = (0..=levels)
            .map(|n| {
                let next = format!("m{}.rs", n + 1);
                format!("#[path = \"{next}\"]\nmod x;\n#[path = \"{next}\"]\nmod y;\n")
            })
            .collect();
        let names: Vec<String> = (0..=levels).map(|n| format!("src/m{n}.rs")).collect();
        let mut files = vec![
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "#[path = \"m0.rs\"]\nmod x;\n"),
        ];
        files.extend(
            names
                .iter()
                .map(String::as_str)
                .zip(texts.iter().map(String::as_str)),
        );
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(tree.spelled_place("src/m0.rs"), ". src > x");
        for name in &names[1..] {
            assert_eq!(tree.spelled_place(name), ". Several", "{name}");
        }
    }

    #[test]
    fn a_chain_of_modules_one_in_each_file_is_placed_in_time_linear_in_its_length() {
        // Flat files, each declaring the next: a path one segment deeper
        // in each, which a copy of the path per file made quadratic.
        let count = 16_000;
        let chain = crate::code::testing::module_chain(count);
        let files: Vec<(&str, &str)> = chain
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let last = tree.place(&format!("src/m{}.rs", count - 1)).unwrap();
        let crate::code::facts::modules::Module::Rust { path, .. } = last.module else {
            panic!("{last:?}");
        };

        assert_eq!(tree.module_path(path).len(), count);
        assert_eq!(tree.children(tree.node("src").unwrap()).len(), count + 1);
    }

    #[test]
    fn a_walked_file_with_no_index_is_at_its_place() {
        let deep = format!("{}{}", "mod m {".repeat(70), "}".repeat(70));
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod deep;\n"),
            ("src/deep.rs", deep.as_str()),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(
            crate::code::testing::index(FileKind::Rust, deep.as_bytes()),
            Err(IndexFault::TooDeep)
        );
        assert_eq!(tree.spelled_place("src/deep.rs"), ". src > deep");
    }

    #[test]
    fn a_file_an_anchor_brought_is_a_node_in_no_place() {
        let brought = crate::code::Entry::File {
            kind: FileKind::Rust,
            lines: Some(0),
            index: crate::code::testing::index(FileKind::Rust, b"")
                .map_err(crate::code::FileFault::Index),
        };
        let facts = facts(
            &[("Cargo.toml", "[package]\n")],
            &[("target/gen.rs", brought)],
        );
        let tree = CodeTree::of(&facts, ["target/gen.rs"]);

        assert_eq!(tree.place("target/gen.rs"), None);
        assert_eq!(
            tree.spelled_subtree(CodeTree::root()),
            [
                "target directory",
                "  target/gen.rs file",
                "Cargo.toml file"
            ]
        );
    }

    #[test]
    fn an_unread_manifest_keeps_its_crate_for_the_files_below_it() {
        let files = [
            ("Cargo.toml", "[workspace]\n"),
            ("inner/Cargo.toml", "[package\n"),
            ("inner/src/lib.rs", "mod a;\n"),
            ("inner/src/a.rs", ""),
        ];

        assert_eq!(
            places_of(&files)[2..],
            [
                "inner/src/lib.rs: inner inner/src > ",
                "inner/src/a.rs: inner inner/src > a",
            ]
        );
    }

    /// Files the walk reaches under `src/`, the one it takes as the one it
    /// does not, and anchored paths the walk passed over, absent, under an
    /// existing directory it did not walk, and below a file.
    #[test]
    fn a_node_is_a_reached_file_an_anchored_path_or_a_directory_above_one() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod a;\n"),
            ("src/a.rs", ""),
        ];
        let entries = [
            (".github", crate::code::Entry::Directory),
            (".github/ci.yml", crate::code::Entry::Unindexed),
            ("docs", crate::code::Entry::Directory),
            ("README.md", crate::code::Entry::Unindexed),
        ];
        let untaken = BTreeSet::from(["src/kernel.cu".to_owned()]);
        let facts = facts(&files, &entries).reaching(untaken);
        let anchored = [
            ".github/ci.yml",
            "README.md",
            "docs/gone.md",
            "old/deep/gone.rs",
            "src/lib.rs/inside",
            "src/a.rs",
        ];
        let tree = CodeTree::of(&facts, anchored);

        assert_eq!(
            tree.spelled_subtree(CodeTree::root()),
            [
                ".github directory",
                "  .github/ci.yml file",
                "docs directory",
                "  docs/gone.md missing",
                "src directory",
                "  src/a.rs file",
                "  src/kernel.cu file",
                "  src/lib.rs file",
                "    src/lib.rs/inside missing",
                "Cargo.toml file",
                "README.md file",
                "old missing",
                "  old/deep missing",
                "    old/deep/gone.rs missing",
            ]
        );
    }

    #[test]
    fn a_directory_thought_missing_exists_once_a_node_below_it_does() {
        let facts = facts(&[], &[("a/b/c.md", crate::code::Entry::Unindexed)]);
        let tree = CodeTree::of(&facts, ["a/gone.rs", "a/b/c.md"]);

        assert_eq!(
            tree.spelled_subtree(CodeTree::root()),
            [
                "a directory",
                "  a/b directory",
                "    a/b/c.md file",
                "  a/gone.rs missing"
            ]
        );
    }

    /// The spellings of a node that are no address of it, each by how it
    /// differs from `address`, and the old kinds of address.
    fn other_spellings(address: &str) -> Vec<String> {
        let (dir, name) = address.rsplit_once('/').unwrap_or(("", address));
        let joined = |middle: &str| match dir {
            "" => format!("{middle}{name}"),
            dir => format!("{dir}/{middle}{name}"),
        };
        vec![
            String::new(),
            format!("./{address}"),
            format!("{address}/"),
            format!("/{address}"),
            joined("/"),
            format!("{address}/../{name}"),
            joined(&format!("../{}/", dir.rsplit('/').next().unwrap_or(""))),
            joined("./"),
            format!("{address}/."),
            format!("crate:{address}"),
            format!("file:{address}"),
            format!("directory:{address}"),
            format!("module:{name}@{dir}"),
            "crate:.".to_owned(),
            "outside_crates".to_owned(),
        ]
    }

    #[test]
    fn every_node_reads_back_from_its_address_and_no_other_spelling_names_one() {
        let facts = facts(APP, &[]);
        let tree = CodeTree::of(&facts, ["app/src/gone.rs", "README.md"]);
        let nodes: Vec<Node<'_>> = std::iter::once(CodeTree::root())
            .chain(tree.nodes().map(|(node, _)| node))
            .collect();

        for node in nodes {
            assert_eq!(tree.node(node.address()), Some(node), "{node:?}");
            for spelled in other_spellings(node.address()) {
                assert_eq!(tree.node(&spelled), None, "{spelled}");
            }
        }
    }

    #[test]
    fn the_code_root_is_the_dot_and_holds_every_other_node() {
        let facts = facts(APP, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(tree.node("."), Some(CodeTree::root()));
        assert_eq!(CodeTree::root().address(), ".");
        assert_eq!(tree.node(""), None);
        let top: Vec<&str> = tree
            .children(CodeTree::root())
            .iter()
            .map(|node| node.address())
            .collect();
        assert_eq!(top, ["app", "scripts"]);
    }

    #[test]
    fn a_level_lists_directories_then_files_then_missing_nodes_each_by_name() {
        let files = [
            ("b/x.rs", ""),
            ("a-b/x.rs", ""),
            ("a/x.rs", ""),
            ("b.rs", ""),
            ("a.rs", ""),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, ["0-gone", "a.md"]);

        let top: Vec<&str> = tree
            .children(CodeTree::root())
            .iter()
            .map(|node| node.address())
            .collect();

        assert_eq!(top, ["a", "a-b", "b", "a.rs", "b.rs", "0-gone", "a.md"]);
    }

    #[test]
    fn two_paths_meet_at_their_deepest_common_directory() {
        let cases = [
            ("x/a.rs", "x/b.rs", "x"),
            ("x/y/a.rs", "x/b.rs", "x"),
            ("xa/f", "xb/f", ""),
            ("x/ab", "x/ac", "x"),
            ("a.rs", "b/c.rs", ""),
            ("a/b/c/d.rs", "a/b/c/e/f.rs", "a/b/c"),
            ("src/\u{e8}/x.rs", "src/\u{e9}.rs", "src"),
        ];

        for (a, b, met) in cases {
            assert_eq!(deepest_common_directory(a, b), met, "{a} {b}");
            assert_eq!(deepest_common_directory(b, a), met, "{b} {a}");
        }
    }
}
