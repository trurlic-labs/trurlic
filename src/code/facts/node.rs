//! What a node of the code tree is beside its path, each a role read from
//! the facts: the root of a crate, a directory holding a walked
//! `Cargo.toml`; a Rust module; the root of a cargo target. None shapes
//! the tree.
//!
//! A Rust file at a module path ([`Module::Rust`]) is that module. A
//! target's root is its root module whole, so it claims no directory: a
//! directory holding the roots of several targets is no module. A
//! directory is the module whose children it holds when a module file that
//! is no target's root names it, `x/mod.rs` or a plain `x.rs` beside
//! `x/`, as the `mod` walk reads a declaration (`walk.rs`). A file a
//! `#[path]` is the only way into claims no directory, a `mod.rs` among
//! them, its module path a mark on the file alone, as a path may name a
//! file anywhere. No two files claim one directory, as a plain
//! `x.rs` beside `x/mod.rs` is at no module and rustc refuses the two. A
//! module's path is stated only where the node's own path, from its root
//! module's directory, does not spell it: a file a `#[path]` brings from
//! elsewhere, or one in a directory of another name.
//! A file is a target's root only in a directory holding a read package.

use std::collections::{BTreeMap, BTreeSet};

use super::crate_graph::Crate;
use super::entry::Entry;
use super::places::{Module, ModulePath, Place};
use super::tree::{CodeTree, Node, Shape};
use super::walk::{TargetRoot, children_directory, target_root};
use crate::code::index::{Doc, FileKind};

/// A node that is a Rust module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModuleRole<'i> {
    /// Its module path; `None` where the node's path spells it.
    pub(crate) path: Option<ModulePath>,
    /// Its own file: the file itself, or the module file whose children
    /// the directory holds.
    own_file: &'i str,
}

/// The module file each directory node of `nodes`, or the code root, is
/// the children directory of, from the module files of `places` that are
/// neither a target's root nor of `path_only`, those a `#[path]` is the
/// only way into.
pub(super) fn directory_modules<'i>(
    nodes: &BTreeMap<&'i str, Shape>,
    places: &BTreeMap<&'i str, Place<'i>>,
    path_only: &BTreeSet<&str>,
) -> BTreeMap<&'i str, &'i str> {
    let mut modules = BTreeMap::new();
    for (&file, place) in places {
        let Module::Rust { path, .. } = place.module else {
            continue;
        };
        // A target's root, at the root module, claims no directory.
        if path == ModulePath::ROOT {
            continue;
        }
        // A file a `#[path]` alone reaches stands where it lies, its module
        // path its mark: it is no directory's module.
        if path_only.contains(file) {
            continue;
        }
        let Some(dir) = children_directory(file, false) else {
            continue;
        };
        let dir: &'i str = match nodes.get_key_value(dir.as_str()) {
            Some((&dir, Shape::Directory)) => dir,
            Some((_, Shape::File | Shape::Missing)) => continue,
            None if dir.is_empty() => "",
            None => continue,
        };
        modules.insert(dir, file);
    }
    modules
}

impl Crate<'_> {
    /// Whether its manifest is read and states a `[package]`, so cargo
    /// builds targets of it.
    const fn is_package(&self) -> bool {
        match self {
            Crate::Read { standing, .. } => standing.is_package(),
            Crate::Unread => false,
        }
    }
}

impl<'i> CodeTree<'i> {
    /// The crate whose manifest is in `node`'s directory.
    pub(crate) fn crate_root(&self, node: Node<'_>) -> Option<&Crate<'i>> {
        match self.shape(node) {
            Shape::Directory => self.crates.get(node.path()),
            Shape::File | Shape::Missing => None,
        }
    }

    /// The module `node` is, as the module's doc reads it.
    pub(crate) fn module(&self, node: Node<'_>) -> Option<ModuleRole<'i>> {
        let own_file = match self.shape(node) {
            Shape::File => node.path(),
            Shape::Directory => *self.modules.get(node.path())?,
            Shape::Missing => return None,
        };
        let (&own_file, place) = self.places.get_key_value(own_file)?;
        let Module::Rust { root, path } = place.module else {
            return None;
        };
        let spelled = path == ModulePath::ROOT || self.spells(node, root, path);
        Some(ModuleRole {
            path: (!spelled).then_some(path),
            own_file,
        })
    }

    /// Whether `node`'s path from `root` spells the module path `path`, of
    /// one segment at least: its segments, a file's last without `.rs` and
    /// with no `mod` of a `mod.rs`.
    fn spells(&self, node: Node<'_>, root: &str, path: ModulePath) -> bool {
        let from_root = match root.is_empty() {
            true => Some(node.path()),
            false => node
                .path()
                .strip_prefix(root)
                .and_then(|rest| rest.strip_prefix('/')),
        };
        let Some(from_root) = from_root else {
            return false;
        };
        let mut segments: Vec<&str> = from_root.split('/').collect();
        if self.shape(node) == Shape::File {
            let stem = segments.pop().and_then(|name| name.strip_suffix(".rs"));
            segments.extend(stem.filter(|stem| *stem != "mod"));
        }
        segments == self.paths.segments(path)
    }

    /// Where the walked file `node` stands in the `mod` walk; `None` for
    /// any other node.
    pub(crate) fn place_of(&self, node: Node<'_>) -> Option<Module<'i>> {
        self.places.get(node.path()).map(|place| place.module)
    }

    /// The cargo target whose root `node` is, by cargo's own places for
    /// a target's root in the directory of a read package.
    pub(crate) fn target_root(&self, node: Node<'_>) -> Option<TargetRoot> {
        let place = self.places.get(node.path())?;
        let Some(Entry::File {
            kind: FileKind::Rust,
            ..
        }) = self.facts.entries.get(node.path())
        else {
            return None;
        };
        let dir = place.crate_dir?;
        if !self.crates.get(dir).is_some_and(Crate::is_package) {
            return None;
        }
        let relative = match dir {
            "" => node.path(),
            dir => node.path().strip_prefix(dir)?.strip_prefix('/')?,
        };
        target_root(relative)
    }

    /// The first doc paragraph the index holds of `node`: a file's own,
    /// a directory module's own file's; none of any other node.
    pub(crate) fn doc(&self, node: Node<'_>) -> Option<&'i Doc> {
        let own = match self.shape(node) {
            Shape::File => node.path(),
            Shape::Directory => self.module(node)?.own_file,
            Shape::Missing => return None,
        };
        match self.facts.entries.get(own)? {
            Entry::File {
                index: Ok(index), ..
            } => index.doc.as_ref(),
            Entry::File { index: Err(_), .. } | Entry::Directory | Entry::Unindexed => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::testing::facts;

    /// Each node of `tree` with a role, one a line: its address, then
    /// `crate` with its name and standing, `module` with its path where it
    /// is stated, and the target it is the root of.
    fn roles(tree: &CodeTree<'_>) -> Vec<String> {
        let nodes = std::iter::once(CodeTree::root()).chain(tree.nodes().map(|(node, _)| node));
        let spelled = nodes.filter_map(|node| {
            let mut roles = Vec::new();
            if let Some(found) = tree.crate_root(node) {
                roles.push(match found {
                    Crate::Read { name, standing, .. } => format!("crate {name:?} {standing:?}"),
                    Crate::Unread => "crate unread".to_owned(),
                });
            }
            if let Some(module) = tree.module(node) {
                let path = module.path.map(|path| tree.module_path(path).join("::"));
                roles.push(
                    path.map_or_else(|| "module".to_owned(), |path| format!("module {path}")),
                );
            }
            if let Some(target) = tree.target_root(node) {
                roles.push(format!("target {target:?}"));
            }
            (!roles.is_empty()).then(|| format!("{}: {}", node.address(), roles.join(", ")))
        });
        spelled.collect()
    }

    #[test]
    fn a_node_is_a_crate_root_a_module_and_a_target_root_as_its_facts_say() {
        let files = [
            ("Cargo.toml", "[package]\nname = 'app'\n"),
            ("build.rs", ""),
            (
                "src/lib.rs",
                "mod a;\nmod b;\n#[path = \"../far/moved.rs\"]\nmod moved;\n\
                 mod inline { mod deep; }\n",
            ),
            ("src/main.rs", ""),
            ("src/a.rs", "mod c;\n"),
            ("src/a/c.rs", ""),
            ("src/b/mod.rs", ""),
            ("src/inline/deep.rs", ""),
            ("far/moved.rs", ""),
            ("tests/flow.rs", ""),
            ("tools/run.py", ""),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(
            roles(&tree),
            [
                ".: crate Some(\"app\") Member",
                "build.rs: module, target Build",
                "far/moved.rs: module moved",
                "src/a: module",
                "src/a.rs: module",
                "src/a/c.rs: module",
                "src/b: module",
                "src/b/mod.rs: module",
                "src/inline/deep.rs: module",
                "src/lib.rs: module, target Lib",
                "src/main.rs: module, target Bin",
                "tests/flow.rs: module, target Test",
            ]
        );
    }

    /// A virtual workspace's root, and a manifest with neither table, over
    /// the files cargo would find a target's root at in a package.
    #[test]
    fn a_file_is_a_target_s_root_only_in_the_directory_of_a_read_package() {
        let files = [
            ("Cargo.toml", "[workspace]\n"),
            ("src/lib.rs", "mod a;\n"),
            ("src/a.rs", ""),
            ("src/main.rs", ""),
            ("tests/x.rs", ""),
            ("plain/Cargo.toml", "[profile.release]\n"),
            ("plain/src/lib.rs", ""),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(
            roles(&tree),
            [
                ".: crate None Workspace",
                "plain: crate None NotAManifest",
                "plain/src/lib.rs: module",
                "src/a.rs: module",
                "src/lib.rs: module",
                "src/main.rs: module",
                "tests/x.rs: module",
            ]
        );
    }

    /// A `#[path]` file in `src`, one above it, a `mod.rs` beside its
    /// declarer and one in a directory of its own, and a plain `x.rs`
    /// beside `x/mod.rs`, which rustc refuses.
    #[test]
    fn a_file_a_path_names_stands_where_it_lies_and_claims_no_directory() {
        let files = [
            ("Cargo.toml", "[package]\nname = 'app'\n"),
            (
                "src/lib.rs",
                "#[path = \"a.rs\"]\nmod b;\n#[path = \"../shared.rs\"]\nmod shared;\n\
                 #[path = \"n/mod.rs\"]\nmod nn;\nmod x;\n#[path = \"mod.rs\"]\nmod m;\nmod c;\n",
            ),
            ("src/a.rs", "//! A.\n"),
            ("src/mod.rs", "//! M.\n"),
            ("src/c.rs", ""),
            ("shared.rs", "//! Shared.\n"),
            ("src/n/mod.rs", "//! N.\n"),
            ("src/x.rs", ""),
            ("src/x/mod.rs", ""),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(
            roles(&tree),
            [
                ".: crate Some(\"app\") Member",
                "shared.rs: module shared",
                "src/a.rs: module b",
                "src/c.rs: module",
                "src/lib.rs: module, target Lib",
                "src/mod.rs: module m",
                "src/n/mod.rs: module nn",
            ]
        );
        let doc = |address: &str| tree.doc(tree.node(address).unwrap()).map(Doc::text);
        assert_eq!([".", "src", "src/n"].map(doc), [None, None, None]);
    }

    /// `n/mod.rs` reached by the library's plain `mod n;` and by the
    /// binary's `#[path]`.
    #[test]
    fn a_file_a_plain_declaration_reaches_claims_its_directory_though_a_path_names_it_too() {
        let files = [
            ("Cargo.toml", "[package]\nname = 'app'\n"),
            ("src/lib.rs", "mod n;\n"),
            ("src/main.rs", "#[path = \"n/mod.rs\"]\nmod n;\n"),
            ("src/n/mod.rs", "//! N.\n"),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(
            roles(&tree),
            [
                ".: crate Some(\"app\") Member",
                "src/lib.rs: module, target Lib",
                "src/main.rs: module, target Bin",
                "src/n: module",
                "src/n/mod.rs: module",
            ]
        );
        let doc = tree.doc(tree.node("src/n").unwrap()).map(Doc::text);
        assert_eq!(doc, Some("N."));
    }

    #[test]
    fn a_directory_module_s_doc_is_its_own_file_s_when_it_has_one_alone() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "//! The library.\nmod one;\nmod two;\n"),
            ("src/main.rs", "//! The binary.\n"),
            ("src/one/mod.rs", "//! One module.\n"),
            ("src/two.rs", "//! Two.\nmod three;\n"),
            ("src/two/three.rs", ""),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let doc = |address: &str| tree.doc(tree.node(address).unwrap()).map(Doc::text);

        let docs = ["src", "src/one", "src/two", "src/lib.rs", "Cargo.toml"].map(doc);

        assert_eq!(
            docs,
            [
                None,
                Some("One module."),
                Some("Two."),
                Some("The library."),
                None
            ],
            "a directory of targets' roots is no module"
        );
    }
}
