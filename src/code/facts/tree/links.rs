//! The links of a code tree, each from one walked file to another: what the
//! edges of every level are made of. A Rust file's imports that resolve
//! into another file (`imports/resolver.rs`); a crate's path and workspace
//! dependency on a walked crate, from its manifest to that crate's
//! (`crates/crate_graph.rs`); and the root of a cargo target that cargo
//! gives its package's library, to the library's root, as the package's
//! manifest and cargo's discovery make both (`crates/targets.rs`). Each end
//! is a file, so every link lies below one deepest directory both its ends
//! share, the one level that shows both (`level.rs`).

use std::collections::BTreeMap;

use super::code_tree::CodeTree;
use crate::code::facts::crates::{Crate, Endpoint, MANIFEST};
use crate::code::facts::path::join;
use crate::code::index::DependencyKind;

/// A link from one walked file to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Link<'i> {
    pub(crate) from: &'i str,
    pub(crate) to: &'i str,
    pub(crate) weight: Weight,
}

/// What a link is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Weight {
    /// Imports of `from` that resolve into `to`.
    Imports {
        /// Those that are dependencies: every import but a re-export.
        imports: usize,
        /// The re-exports, `use`s a visibility opens.
        reexports: usize,
        /// Whether every one of them is test code.
        test: bool,
    },
    /// A dependency of this kind of the crate whose manifest `from` is on
    /// the crate whose manifest `to` is.
    Dependency(DependencyKind),
    /// `from` is the root of a target cargo gives its package's library,
    /// whose root `to` is.
    Library,
}

/// The links of a tree by the file each starts at and by the file each
/// ends at, each in the order it was made.
#[derive(Debug, Default)]
pub(super) struct Links<'i> {
    pub(super) out: BTreeMap<&'i str, Vec<Link<'i>>>,
    pub(super) into: BTreeMap<&'i str, Vec<Link<'i>>>,
}

impl<'i> Links<'i> {
    /// The links of `tree`, whose links are not yet read.
    pub(super) fn of(tree: &CodeTree<'i>) -> Self {
        let mut links = Self::default();
        let imports = tree.imports.iter().flat_map(|(&from, edges)| {
            edges.iter().filter_map(move |edge| {
                let weight = Weight::Imports {
                    imports: edge.imports,
                    reexports: edge.reexports,
                    test: edge.test,
                };
                Some(Link {
                    from,
                    to: edge.to?,
                    weight,
                })
            })
        });
        let all = imports
            .chain(dependencies(tree))
            .chain(libraries(tree))
            .filter(|link| link.from != link.to);
        for link in all {
            links.out.entry(link.from).or_default().push(link);
            links.into.entry(link.to).or_default().push(link);
        }
        links
    }
}

/// How the tests read a tree's links.
#[cfg(test)]
impl<'i> CodeTree<'i> {
    /// Every link of the tree, by the file it starts at.
    pub(crate) fn links(&self) -> impl Iterator<Item = &Link<'i>> {
        self.links.out.values().flatten()
    }
}

/// A link from each walked crate's manifest to the manifest of each
/// walked crate its dependencies name, one a kind.
fn dependencies<'t, 'i>(tree: &'t CodeTree<'i>) -> impl Iterator<Item = Link<'i>> + 't {
    let manifest = |dir: &str| {
        let path = join(dir, MANIFEST);
        tree.places
            .get_key_value(path.as_str())
            .map(|(&path, _)| path)
    };
    tree.crates.iter().flat_map(move |(dir, found)| {
        let edges = match found {
            Crate::Read { edges, .. } => Some(edges),
            Crate::Unread => None,
        };
        let from = manifest(dir);
        edges.into_iter().flatten().filter_map(move |edge| {
            let to = match edge.to {
                Endpoint::Crate(to) => manifest(to)?,
                // A dependency on no walked crate links no file.
                Endpoint::Unwalked(_)
                | Endpoint::NoWorkspaceRoot(_)
                | Endpoint::NotInWorkspace(_) => return None,
            };
            Some(Link {
                from: from?,
                to,
                weight: Weight::Dependency(edge.kind),
            })
        })
    })
}

/// A link from each root of a target that cargo gives its package's
/// library to the library's root, where its package has one, once for a
/// file that is the root of several such targets.
fn libraries<'i>(tree: &CodeTree<'i>) -> Vec<Link<'i>> {
    let roots = tree.roots.iter().filter(|root| root.kind.uses_library());
    let mut links: Vec<Link<'i>> = roots
        .filter_map(|root| {
            Some(Link {
                from: root.file,
                to: tree.roots.library(root.package)?,
                weight: Weight::Library,
            })
        })
        .collect();
    // The roots are by file, so a file's links are next to each other.
    links.dedup();
    links
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::testing::facts;

    /// A package of every target kind, with a dependency of each table on
    /// a crate of the tree, one on a path the walk does not hold, and an
    /// import; a crate with a binary and no library; and a virtual
    /// workspace's root over the files of a library, a binary and a test.
    #[test]
    fn a_link_runs_from_a_file_to_a_file_for_imports_dependencies_and_a_target_s_library() {
        let files = [
            (
                "Cargo.toml",
                "[package]\nname = 'app'\n[dependencies]\ncore = { path = 'crates/core' }\n\
                 far = { path = '../far' }\n[dev-dependencies]\ncore = { path = 'crates/core' }\n\
                 [build-dependencies]\ncore = { path = 'crates/core' }\n",
            ),
            ("build.rs", ""),
            ("src/lib.rs", "mod a;\npub fn f() {}\n"),
            ("src/a.rs", "fn g() { crate::f(); }\n"),
            ("src/bin/tool.rs", ""),
            ("tests/flow.rs", ""),
            ("benches/speed.rs", ""),
            ("examples/demo.rs", ""),
            ("crates/core/Cargo.toml", "[package]\nname = 'core'\n"),
            ("crates/core/src/main.rs", ""),
            ("ws/Cargo.toml", "[workspace]\n"),
            ("ws/src/lib.rs", ""),
            ("ws/src/main.rs", ""),
            ("ws/tests/t.rs", ""),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        let links: Vec<String> = tree
            .links()
            .map(|link| format!("{} -> {} {:?}", link.from, link.to, link.weight))
            .collect();

        assert_eq!(
            links,
            [
                "Cargo.toml -> crates/core/Cargo.toml Dependency(Normal)",
                "Cargo.toml -> crates/core/Cargo.toml Dependency(Dev)",
                "Cargo.toml -> crates/core/Cargo.toml Dependency(Build)",
                "benches/speed.rs -> src/lib.rs Library",
                "examples/demo.rs -> src/lib.rs Library",
                "src/a.rs -> src/lib.rs Imports { imports: 1, reexports: 0, test: false }",
                "src/bin/tool.rs -> src/lib.rs Library",
                "tests/flow.rs -> src/lib.rs Library",
            ],
            "a build script, a binary of a crate with no library and the files of a virtual \
             workspace's root link no library"
        );
        let into: Vec<&str> = tree.links.into.keys().copied().collect();
        assert_eq!(into, ["crates/core/Cargo.toml", "src/lib.rs"]);
    }
}
