//! One level of the code tree as a reader takes it in: the nodes one node
//! holds, what the walked files below each hold summed, the edges between
//! them, and which of them an anchored path lies in.
//!
//! The edges are the links (`links.rs`) whose ends' deepest common
//! directory is the level's holder, summed by the two children the ends
//! lie in: a link lies at that one level and no other. A link with one end
//! below a child and the other outside the holder is no edge of the level.
//! It is named on that child, by the node its other end lies in at the
//! level that shows both ends.
//!
//! A level is read in time linear in the nodes below its holder and the
//! links of the walked files among them, each link's ends compared once,
//! in time linear in their paths: no level read is quadratic.

use std::collections::BTreeMap;

use super::code_tree::{CodeTree, Node, child_of, deepest_common_directory};
use super::links::{Link, Weight};
use crate::code::facts::anchors::Entry;
use crate::code::facts::path::is_below;
use crate::code::index::{DependencyKind, Role};

/// The nodes one node of a code tree holds, with the walked files below
/// them.
#[derive(Debug)]
pub(crate) struct Level<'t, 'i> {
    tree: &'t CodeTree<'i>,
    pub(crate) holder: Node<'i>,
    /// In the order [`CodeTree::children`] states.
    pub(crate) children: Vec<Node<'i>>,
    /// The place in `children` of each child, by its path.
    at: BTreeMap<&'i str, usize>,
}

/// What the walked files below a node hold, summed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Sums {
    /// The [`line_count`](crate::code::index::line_count)s of those whose
    /// bytes were read.
    pub(crate) lines: usize,
    /// Those none of whose bytes were read.
    pub(crate) unread_files: usize,
    /// The definitions the indexes of those with one hold, test code
    /// included.
    pub(crate) definitions: usize,
    /// Those of the definitions that are no test code, by their own mark
    /// or their file's.
    pub(crate) non_test: usize,
    /// Those with no index.
    pub(crate) unindexed_files: usize,
    /// Those of source code whose imports the index does not read
    /// ([`CodeTree::imports_are_read`]), or of a kind no resolver reads.
    pub(crate) unread_imports: usize,
}

/// The links of one or more kinds between two nodes, summed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Weights {
    /// The imports that are dependencies.
    pub(crate) imports: usize,
    /// The re-exports.
    pub(crate) reexports: usize,
    /// Whether every import and re-export behind it is test code; `true`
    /// where none is.
    pub(crate) test_only: bool,
    /// The crate dependencies of each kind, `[dependencies]`,
    /// `[dev-dependencies]` and `[build-dependencies]`.
    pub(crate) normal: usize,
    pub(crate) dev: usize,
    pub(crate) build: usize,
    /// The roots of targets that use their package's library.
    pub(crate) libraries: usize,
}

/// The links between a child of a level and the node outside the level
/// one names, each way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Outside {
    /// From the files below the child.
    pub(crate) uses: Option<Weights>,
    /// Into the files below the child.
    pub(crate) used_by: Option<Weights>,
}

/// The edges of one level ([`Level::edges`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LevelEdges<'i> {
    /// By the places in the level of the child each starts at and of the
    /// child it ends at.
    pub(crate) siblings: BTreeMap<(usize, usize), Weights>,
    /// By the place of the child, then by the node outside the level.
    pub(crate) outside: BTreeMap<(usize, Node<'i>), Outside>,
    /// The imports below each child that resolve to no file, re-exports
    /// included, by its place.
    pub(crate) unresolved_imports: Vec<usize>,
}

impl Weights {
    /// No link.
    pub(crate) const NONE: Self = Self {
        imports: 0,
        reexports: 0,
        test_only: true,
        normal: 0,
        dev: 0,
        build: 0,
        libraries: 0,
    };

    /// Add `weight`, one link's.
    fn add(&mut self, weight: Weight) {
        match weight {
            Weight::Imports {
                imports,
                reexports,
                test,
            } => {
                self.imports += imports;
                self.reexports += reexports;
                self.test_only &= test;
            }
            Weight::Dependency(DependencyKind::Normal) => self.normal += 1,
            Weight::Dependency(DependencyKind::Dev) => self.dev += 1,
            Weight::Dependency(DependencyKind::Build) => self.build += 1,
            Weight::Library => self.libraries += 1,
        }
    }
}

impl<'i> CodeTree<'i> {
    /// The level below `holder`.
    pub(crate) fn level(&self, holder: Node<'i>) -> Level<'_, 'i> {
        let children = self.children(holder);
        let at = children
            .iter()
            .enumerate()
            .map(|(at, child)| (child.path(), at))
            .collect();
        Level {
            tree: self,
            holder,
            children,
            at,
        }
    }

    /// Add what the walked file at `path` holds to `sums`.
    fn add_file(&self, path: &str, sums: &mut Sums) {
        sums.unread_imports += usize::from(!self.imports_are_read(path));
        let Some(Entry::File { lines, index, .. }) = self.facts.entries.get(path) else {
            sums.unread_files += 1;
            sums.unindexed_files += 1;
            return;
        };
        match lines {
            Some(lines) => sums.lines += lines,
            None => sums.unread_files += 1,
        }
        let Ok(index) = index else {
            sums.unindexed_files += 1;
            return;
        };
        let file_role = self.facts.file_role(path);
        let non_test = index
            .definitions
            .iter()
            .filter(|definition| definition.role.or(file_role) == Role::Code);
        sums.definitions += index.definitions.len();
        sums.non_test += non_test.count();
    }
}

impl<'i> Level<'_, 'i> {
    /// The place among the children of the child `path` lies in: is, or
    /// lies below. `None` for the holder's own path and a path outside it.
    pub(crate) fn lies_in(&self, path: &str) -> Option<usize> {
        if !is_below(self.holder.path(), path) {
            return None;
        }
        self.at.get(child_of(self.holder.path(), path)).copied()
    }

    /// Each walked file below the level, with the place of the child it
    /// lies in.
    fn files(&self) -> impl Iterator<Item = (&'i str, usize)> + '_ {
        let walked = self.tree.subtree(self.holder);
        let walked = walked.filter(|(path, _)| self.tree.is_walked(path));
        walked.filter_map(|(&path, _)| Some((path, self.lies_in(path)?)))
    }

    /// What the walked files at or below each child hold, in the level's
    /// order; `None` for a child no walked file is at or below, whose
    /// lines and definitions are unknown rather than none.
    pub(crate) fn sums(&self) -> Vec<Option<Sums>> {
        let mut sums = vec![None; self.children.len()];
        for (file, at) in self.files() {
            if let Some(sum) = sums.get_mut(at) {
                self.tree.add_file(file, sum.get_or_insert_default());
            }
        }
        sums
    }

    /// The edges of the level, the links named outside it, and the
    /// imports that do not resolve, as the module's doc states.
    pub(crate) fn edges(&self) -> LevelEdges<'i> {
        let mut edges = LevelEdges {
            siblings: BTreeMap::new(),
            outside: BTreeMap::new(),
            unresolved_imports: vec![0; self.children.len()],
        };
        let links = &self.tree.links;
        for (file, at) in self.files() {
            for link in links.out.get(file).into_iter().flatten() {
                match self.lies_in(link.to) {
                    Some(to) if to == at => {}
                    Some(to) => {
                        let weights = edges.siblings.entry((at, to)).or_insert(Weights::NONE);
                        weights.add(link.weight);
                    }
                    None => name_outside(&mut edges.outside, at, link, Way::Uses),
                }
            }
            for link in links.into.get(file).into_iter().flatten() {
                if self.lies_in(link.from).is_none() {
                    name_outside(&mut edges.outside, at, link, Way::UsedBy);
                }
            }
            let unresolved = self.tree.imports.get(file).into_iter().flatten();
            let unresolved = unresolved.filter(|edge| edge.to.is_none());
            if let Some(count) = edges.unresolved_imports.get_mut(at) {
                *count += unresolved
                    .map(|edge| edge.imports + edge.reexports)
                    .sum::<usize>();
            }
        }
        edges
    }
}

/// Which way a link named outside a level runs from the child it is named
/// on.
#[derive(Clone, Copy)]
enum Way {
    /// From a file below the child.
    Uses,
    /// Into a file below the child.
    UsedBy,
}

/// Add `link`, which runs `way` between a file below the child at `at` and
/// a file outside the level, to `outside`: under the node the far end lies
/// in at the level that shows both ends.
fn name_outside<'i>(
    outside: &mut BTreeMap<(usize, Node<'i>), Outside>,
    at: usize,
    link: &Link<'i>,
    way: Way,
) {
    let far = match way {
        Way::Uses => link.to,
        Way::UsedBy => link.from,
    };
    let met = deepest_common_directory(link.from, link.to);
    let named = outside
        .entry((at, Node::at(child_of(met, far))))
        .or_default();
    let weights = match way {
        Way::Uses => &mut named.uses,
        Way::UsedBy => &mut named.used_by,
    };
    weights.get_or_insert(Weights::NONE).add(link.weight);
}

/// How the tests read a level's imports.
#[cfg(test)]
impl<'i> CodeTree<'i> {
    /// The level of the directory `holder`: each edge between two of its
    /// modules that an import or a re-export of no test code is behind,
    /// each module by its name, a file's without `.rs`, a target's root
    /// being none; and how many imports under its nodes do not resolve.
    pub(crate) fn code_imports(
        &self,
        holder: &str,
    ) -> (std::collections::BTreeSet<(&'i str, &'i str)>, usize) {
        let level = self.level(self.node(holder).unwrap());
        let name = |at: usize| {
            let node = *level.children.get(at)?;
            self.module(node)?;
            if self.target_root(node).is_some() {
                return None;
            }
            let name = crate::code::facts::path::file_name(node.path());
            Some(name.strip_suffix(".rs").unwrap_or(name))
        };
        let found = level.edges();
        let code = found
            .siblings
            .iter()
            .filter(|(_, weights)| !weights.test_only && weights.imports + weights.reexports > 0);
        let edges = code.filter_map(|(&(from, to), _)| Some((name(from)?, name(to)?)));
        let unresolved = found.unresolved_imports.iter().sum();
        (edges.collect(), unresolved)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::code::testing::facts;
    use crate::code::{CodeFacts, FileFault, FileKind, ReadFault};

    /// A workspace of two crates, one using the other, the first with a
    /// test target and modules that import each other.
    const WORKSPACE: &[(&str, &str)] = &[
        ("Cargo.toml", "[workspace]\n"),
        (
            "crates/app/Cargo.toml",
            "[package]\nname = 'app'\n[dependencies]\ncore = { path = '../core' }\n",
        ),
        ("crates/app/src/lib.rs", "pub mod a;\npub mod b;\n"),
        (
            "crates/app/src/a/mod.rs",
            "mod x;\npub fn f() { crate::b::g(); }\n",
        ),
        ("crates/app/src/a/x.rs", "fn h() { crate::b::g(); }\n"),
        (
            "crates/app/src/b.rs",
            "pub fn g() {}\n#[test]\nfn t() { crate::a::f(); }\n",
        ),
        ("crates/app/tests/flow.rs", ""),
        ("crates/core/Cargo.toml", "[package]\nname = 'core'\n"),
        ("crates/core/src/lib.rs", ""),
    ];

    /// The edges of the level below `holder`, one a line: each sibling
    /// edge as `from -> to` with its weights, each node named outside as
    /// `from ~ node` with its two ways, then each child's unresolved
    /// imports.
    fn spelled(tree: &CodeTree<'_>, holder: &str) -> Vec<String> {
        let level = tree.level(tree.node(holder).unwrap());
        let address = |at: usize| level.children[at].address();
        let weights = |weights: &Weights| {
            let Weights {
                imports,
                reexports,
                test_only,
                normal,
                dev,
                build,
                libraries,
            } = weights;
            format!(
                "{imports}+{reexports}{} n{normal} d{dev} b{build} l{libraries}",
                if *test_only { "t" } else { "" }
            )
        };
        let edges = level.edges();
        let siblings = edges.siblings.iter().map(|((from, to), found)| {
            format!("{} -> {} {}", address(*from), address(*to), weights(found))
        });
        let outside = edges.outside.iter().map(|((at, node), named)| {
            let way =
                |found: &Option<Weights>| found.as_ref().map_or_else(|| "-".to_owned(), weights);
            format!(
                "{} ~ {} uses {} used by {}",
                address(*at),
                node.address(),
                way(&named.uses),
                way(&named.used_by)
            )
        });
        let unresolved = edges.unresolved_imports.iter().enumerate();
        let unresolved = unresolved
            .filter(|(_, count)| **count > 0)
            .map(|(at, count)| format!("{}: {count} unresolved", address(at)));
        siblings.chain(outside).chain(unresolved).collect()
    }

    #[test]
    fn a_link_is_an_edge_of_the_level_of_its_ends_deepest_common_directory_alone() {
        let facts = facts(WORKSPACE, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(
            spelled(&tree, "crates"),
            ["crates/app -> crates/core 0+0t n1 d0 b0 l0"],
            "a crate's dependency is drawn between the directories that hold the two"
        );
        assert_eq!(
            spelled(&tree, "crates/app"),
            [
                "crates/app/tests -> crates/app/src 0+0t n0 d0 b0 l1",
                "crates/app/Cargo.toml ~ crates/core uses 0+0t n1 d0 b0 l0 used by -",
            ]
        );
        assert_eq!(
            spelled(&tree, "crates/app/src"),
            [
                "crates/app/src/a -> crates/app/src/b.rs 2+0 n0 d0 b0 l0",
                "crates/app/src/b.rs -> crates/app/src/a 1+0t n0 d0 b0 l0",
                "crates/app/src/lib.rs ~ crates/app/tests uses - used by 0+0t n0 d0 b0 l1",
            ]
        );
        assert_eq!(
            spelled(&tree, "crates/app/src/a"),
            [
                "crates/app/src/a/mod.rs ~ crates/app/src/b.rs \
                 uses 1+0 n0 d0 b0 l0 used by 1+0t n0 d0 b0 l0",
                "crates/app/src/a/x.rs ~ crates/app/src/b.rs uses 1+0 n0 d0 b0 l0 used by -",
            ],
            "an end outside the level is named by the node it lies in where both ends show"
        );
        assert_eq!(spelled(&tree, "."), Vec::<String>::new());
    }

    #[test]
    fn an_import_that_resolves_to_no_file_is_counted_under_its_child() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod a;\n"),
            (
                "src/a.rs",
                "pub use crate::gone::Y;\nfn f() { crate::none::here(); }\n",
            ),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(spelled(&tree, "src"), ["src/a.rs: 2 unresolved"]);
        assert_eq!(spelled(&tree, "."), ["src: 2 unresolved"]);
    }

    #[test]
    fn a_path_lies_in_the_child_it_is_or_lies_below_and_in_none_at_its_own_level() {
        let facts = facts(WORKSPACE, &[]);
        let tree = CodeTree::of(&facts, ["crates/app/gone/deep.rs"]);
        let lies = |holder: &str, path: &str| {
            let level = tree.level(tree.node(holder).unwrap());
            level.lies_in(path).map(|at| level.children[at].address())
        };

        assert_eq!(lies(".", "crates/app/src/b.rs"), Some("crates"));
        assert_eq!(
            lies("crates/app", "crates/app/gone/deep.rs"),
            Some("crates/app/gone")
        );
        assert_eq!(
            lies("crates/app", "crates/app/Cargo.toml"),
            Some("crates/app/Cargo.toml")
        );
        assert_eq!(lies("crates/app", "crates/app"), None);
        assert_eq!(lies("crates/app", "crates/core/src/lib.rs"), None);
        assert_eq!(lies("crates/app", "crates/application"), None);
    }

    #[test]
    fn a_node_sums_what_each_walked_file_below_it_holds() {
        let deep = format!("{}{}", "mod m {".repeat(70), "}".repeat(70));
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod a;\nmod deep;\nmod big;\n#[cfg(test)]\nmod tests;\n",
            ),
            ("src/a.rs", "pub fn f() {}\n\n#[test]\nfn t() {}\n"),
            ("src/deep.rs", deep.as_str()),
            ("src/tests.rs", "fn helper() {}\n"),
        ];
        let mut entries = facts(&files, &[]).entries;
        let big = Entry::File {
            kind: FileKind::Rust,
            lines: None,
            index: Err(FileFault::Read(ReadFault::TooLarge { bytes: 9, max: 8 })),
        };
        entries.insert("src/big.rs".to_owned(), big);
        let walked: BTreeSet<String> = entries.keys().cloned().collect();
        let facts = CodeFacts::new(entries, walked);
        let tree = CodeTree::of(&facts, ["README.md"]);

        let level = tree.level(tree.node("src").unwrap());

        assert_eq!(
            level.sums(),
            [
                Some(sum([4, 0], [2, 1, 0], 0)),
                Some(sum([0, 1], [0, 0, 1], 1)),
                Some(sum([1, 0], [0, 0, 1], 1)),
                Some(sum([5, 0], [4, 3, 0], 0)),
                Some(sum([1, 0], [1, 0, 0], 0)),
            ]
        );
        assert_eq!(
            tree.level(CodeTree::root()).sums(),
            [
                Some(sum([11, 1], [7, 4, 2], 2)),
                Some(sum([1, 0], [1, 1, 0], 0)),
                None
            ],
            "a node sums every walked file below it, and one with none sums nothing"
        );
    }

    /// The sums of lines `[counted, unread_files]`, definitions `[all,
    /// non_test, unindexed_files]` and `unread_imports`.
    fn sum(
        [lines, unread_files]: [usize; 2],
        definitions: [usize; 3],
        unread_imports: usize,
    ) -> Sums {
        let [definitions, non_test, unindexed_files] = definitions;
        Sums {
            lines,
            unread_files,
            definitions,
            non_test,
            unindexed_files,
            unread_imports,
        }
    }

    /// A kernel of a kind no resolver reads and a README no anchor names
    /// are walked files no read took: their lines and definitions are
    /// unknown, and so are the kernel's imports, while prose imports
    /// nothing. The imports of the header and of the script, languages
    /// whose imports the index does not read, are unknown too.
    #[test]
    fn a_walked_file_no_read_took_is_summed_as_unread_and_so_are_unread_imports() {
        let files = [
            ("kernels/add.h", "int add(int a, int b);\n"),
            ("tools/run.py", "import os\n"),
        ];
        let unread = [
            ("kernels/add.cu", Entry::Unindexed),
            ("kernels/README.md", Entry::Unindexed),
        ];
        let entries = facts(&files, &unread).entries;
        let walked: BTreeSet<String> = entries.keys().cloned().collect();
        let facts = CodeFacts::new(entries, walked);
        let tree = CodeTree::of(&facts, []);

        let sums = tree.level(CodeTree::root()).sums();

        assert_eq!(
            sums,
            [
                Some(sum([1, 2], [1, 1, 2], 2)),
                Some(sum([1, 0], [0, 0, 0], 1))
            ]
        );
    }
}
