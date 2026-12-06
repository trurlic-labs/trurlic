//! A rule over the edges of the code tree, judged ([`CodeTree::judge`]):
//! the code of each node it judges names outside itself only nodes at or
//! under an entry of its list, or, where it is ordered, a node it judges
//! before.
//!
//! A node holds the nodes at or under its path, and a directory the
//! module file that claims it besides (`src/x.rs` for `src/x/`), as the
//! module role reads it (`tree/node.rs`); an entry of either list is read so.
//! Each judged node is judged alone, by its own list, whatever other
//! judged node it lies under or holds. What its files name is the tree's
//! (`names.rs`), each name once at its line. A name its node holds is no
//! offence; one no allowed node holds is, at its file and line. A name of
//! one of several files (`cfg` twins, a macro several files define) is an
//! offence at each where none is held, and no offence where each is. One
//! whose node is unknown, or whose files are held in part, leaves the rule
//! undecided, at its judged node, file
//! and line with its spelling and cause, as does a file whose names are
//! unknown whole, at the file alone. An unresolved entry, one that holds
//! no file the walk took, such as an anchored path or a directory of
//! images alone, is judged nowhere and allows nothing, so a tree with
//! anchored paths judges as the walk's alone does.

use std::collections::BTreeSet;

use super::names::{Cause, Name, NameNode, Names};
use crate::code::facts::path::{ancestors, is_below};
use crate::code::facts::tree::{CodeTree, Node, Shape, address_of};

/// The entries of a rule over the edges of the code tree, each the address
/// of a node of the tree ([`Node::address`]), and whether its judged nodes
/// are ordered.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RuleEntries<'r, 'e> {
    /// The nodes it judges, in its order where it is ordered.
    pub(crate) nodes: &'r [&'e str],
    /// The nodes outside itself a judged node may name.
    pub(crate) names_only: &'r [&'e str],
    /// Whether each judged node may name the judged nodes before it too.
    pub(crate) ordered: bool,
}

/// What a rule over the edges finds in a code tree. It holds when it
/// finds nothing broken, nothing undecided and no unresolved entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Judgment<'e, 'i> {
    /// Each name that breaks the rule, sorted, each once a node, file,
    /// line and node named.
    pub(crate) broken: Vec<Offence<'i>>,
    /// Each name under the judged nodes the rule cannot judge, and each
    /// file whose names are unknown whole, sorted, each once.
    pub(crate) undecided: Vec<Undecided<'i>>,
    /// The entries that hold no file the walk took, sorted, each once.
    pub(crate) unresolved_entries: Vec<&'e str>,
}

/// A name a judged node's code writes of a node the rule does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Offence<'i> {
    /// The address of the judged node.
    pub(crate) node: &'i str,
    /// The path of the file that writes it.
    pub(crate) file: &'i str,
    pub(crate) line: usize,
    /// The address of the node it names.
    pub(crate) named: &'i str,
}

/// A name a judged node's code writes that the rule cannot judge, or a
/// file of it whose names are unknown whole.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Undecided<'i> {
    /// The address of the judged node.
    pub(crate) node: &'i str,
    /// The path of the file that writes it.
    pub(crate) file: &'i str,
    /// The name and its line; `None` for a file whose names are unknown
    /// whole.
    pub(crate) written: Option<Written>,
    pub(crate) cause: Cause,
}

/// A name as its file spells it, and the line that writes it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Written {
    pub(crate) line: usize,
    pub(crate) name: String,
}

/// The nodes a judged node may name: those at or under an allowed node's
/// path, and each module file that claims an allowed directory.
#[derive(Default)]
struct Allowed<'i> {
    paths: BTreeSet<&'i str>,
    claimed: BTreeSet<&'i str>,
}

impl<'i> Allowed<'i> {
    fn add(&mut self, tree: &CodeTree<'i>, node: Node<'i>) {
        self.paths.insert(node.path());
        self.claimed.extend(tree.modules.get(node.path()).copied());
    }

    /// Whether the node at `path` is allowed: a search a segment of its
    /// path, so the cost of a name is its depth.
    fn holds(&self, path: &str) -> bool {
        self.claimed.contains(path)
            || std::iter::once(path)
                .chain(ancestors(path))
                .any(|above| self.paths.contains(above))
    }
}

impl<'i> CodeTree<'i> {
    /// What `rule` finds in the tree, whose files name `names`. Its cost
    /// is that of the nodes under the judged ones and of their names.
    pub(super) fn judge<'e>(
        &self,
        rule: &RuleEntries<'_, 'e>,
        names: &Names<'i>,
    ) -> Judgment<'e, 'i> {
        let mut judgment = Judgment::default();
        let mut found = |entry: &'e str| match self.node(entry) {
            Some(node) if self.walked_at_or_under(node) => Some(node),
            Some(_) | None => {
                judgment.unresolved_entries.push(entry);
                None
            }
        };
        let mut allowed = Allowed::default();
        for node in rule.names_only.iter().filter_map(|entry| found(entry)) {
            allowed.add(self, node);
        }
        let judged: Vec<Node<'i>> = rule.nodes.iter().filter_map(|entry| found(entry)).collect();
        for node in judged {
            self.judge_node(node, &allowed, names, &mut judgment);
            if rule.ordered {
                allowed.add(self, node);
            }
        }
        judgment.broken.sort_unstable();
        judgment.broken.dedup();
        judgment.undecided.sort_unstable();
        judgment.undecided.dedup();
        judgment.unresolved_entries.sort_unstable();
        judgment.unresolved_entries.dedup();
        judgment
    }

    /// Add to `judgment` what the files `node` holds name that neither it
    /// nor `allowed` holds, and what they name unknown.
    fn judge_node(
        &self,
        node: Node<'i>,
        allowed: &Allowed<'i>,
        names: &Names<'i>,
        judgment: &mut Judgment<'_, 'i>,
    ) {
        for file in self.held_files(node) {
            if let Some(&cause) = names.unknown.get(file) {
                judgment.undecided.push(Undecided {
                    node: node.address(),
                    file,
                    written: None,
                    cause,
                });
            }
            for name in names.written.get(file).into_iter().flatten() {
                self.judge_name((node, file), allowed, name, judgment);
            }
        }
    }

    /// Add to `judgment` what `name`, which `file` under `node` writes,
    /// finds: an offence at each node it may name where neither `node`
    /// nor `allowed` holds one of them; else an undecided name where its
    /// node is unknown, or where they hold some of the files it may name
    /// alone.
    fn judge_name(
        &self,
        (node, file): (Node<'i>, &'i str),
        allowed: &Allowed<'i>,
        name: &Name<'i>,
        judgment: &mut Judgment<'_, 'i>,
    ) {
        let forbidden = |path: &str| !self.holds(node, path) && !allowed.holds(path);
        let offence = |path: &&'i str| Offence {
            node: node.address(),
            file,
            line: name.line,
            named: address_of(path),
        };
        let undecided = |cause, spelled: &str| Undecided {
            node: node.address(),
            file,
            written: Some(Written {
                line: name.line,
                name: spelled.to_owned(),
            }),
            cause,
        };
        match &name.node {
            NameNode::Node(path) if forbidden(path) => judgment.broken.push(offence(path)),
            NameNode::Node(_) => {}
            NameNode::OneOf { files, spelled } => {
                match files.iter().filter(|path| forbidden(path)).count() {
                    0 => {}
                    all if all == files.len() => judgment.broken.extend(files.iter().map(offence)),
                    _ => judgment
                        .undecided
                        .push(undecided(Cause::UnknownName, spelled)),
                }
            }
            NameNode::Unknown { cause, spelled } => {
                judgment.undecided.push(undecided(*cause, spelled));
            }
        }
    }

    /// The files `node` holds: itself, or those under it and the module
    /// file that claims it.
    pub(super) fn held_files(&self, node: Node<'i>) -> impl Iterator<Item = &'i str> + '_ {
        let own = (self.shape(node) == Shape::File).then_some(node.path());
        let claim = self.modules.get(node.path()).copied();
        let claim = claim.filter(|file| !is_below(node.path(), file));
        let under = self
            .subtree(node)
            .filter_map(|(&path, &shape)| match shape {
                Shape::File => Some(path),
                Shape::Directory | Shape::Missing => None,
            });
        own.into_iter().chain(claim).chain(under)
    }

    /// Whether the walk took a file at or under `node`: one probe of the
    /// nodes under it, stopped at the first walked file.
    fn walked_at_or_under(&self, node: Node<'_>) -> bool {
        self.files.contains_key(node.path())
            || self
                .subtree(node)
                .any(|(path, _)| self.files.contains_key(path))
    }

    /// Whether `node` holds the node at `path`.
    fn holds(&self, node: Node<'_>, path: &str) -> bool {
        path == node.path()
            || is_below(node.path(), path)
            || self.modules.get(node.path()) == Some(&path)
    }
}

#[cfg(test)]
mod tests {
    use super::super::judge::Judge;
    use super::{CodeTree, Judgment, RuleEntries};
    use crate::code::facts::anchors::{Entry, FileFault};
    use crate::code::index::{FileKind, IndexFault};
    use crate::code::testing::{facts, fixture};

    /// The judgment of the rule over `nodes` and `names_only`, ordered or
    /// not, in the tree of `files`, spelled: each offence as its file, line
    /// and node named, each cause with its count, each unresolved entry.
    fn judged(files: &[(String, String)], rule: (&[&str], &[&str], bool)) -> Vec<String> {
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let (nodes, names_only, ordered) = rule;
        let judgment = Judge::of(&tree).judge(&RuleEntries {
            nodes,
            names_only,
            ordered,
        });
        spelled(&judgment)
    }

    fn spelled(judgment: &Judgment<'_, '_>) -> Vec<String> {
        let broken = judgment.broken.iter().map(|offence| {
            let at = format!("{}:{}", offence.file, offence.line);
            format!("{} {at} -> {}", offence.node, offence.named)
        });
        let undecided = judgment.undecided.iter().map(|undecided| {
            let at = match &undecided.written {
                Some(written) => format!("{}:{} {}", undecided.file, written.line, written.name),
                None => undecided.file.to_owned(),
            };
            format!("undecided {} {at} {:?}", undecided.node, undecided.cause)
        });
        let unresolved = judgment
            .unresolved_entries
            .iter()
            .map(|entry| format!("unresolved {entry}"));
        broken.chain(undecided).chain(unresolved).collect()
    }

    /// The fixture workspace of three crates, `base`, `kit` and `app`,
    /// `tests/fixtures/rules/`.
    fn workspace() -> Vec<(String, String)> {
        fixture("rules")
    }

    const BASE: &str = "crates/base/src";

    /// The address of `path` under `crates/base/src`.
    fn base(path: &str) -> String {
        format!("{BASE}/{path}")
    }

    /// The judgment of a rule over the modules of `base`, its entries
    /// paths under `crates/base/src`.
    fn judged_in_base(
        files: &[(String, String)],
        nodes: &[&str],
        names_only: &[&str],
        ordered: bool,
    ) -> Vec<String> {
        let nodes: Vec<String> = nodes.iter().map(|path| base(path)).collect();
        let names_only: Vec<String> = names_only.iter().map(|path| base(path)).collect();
        let nodes: Vec<&str> = nodes.iter().map(String::as_str).collect();
        let names_only: Vec<&str> = names_only.iter().map(String::as_str).collect();
        judged(files, (&nodes, &names_only, ordered))
    }

    #[test]
    fn a_node_that_names_only_listed_nodes_holds_whatever_its_tests_and_prose_name() {
        let judged = judged_in_base(&workspace(), &["store"], &["model.rs"], false);

        assert_eq!(judged, Vec::<String>::new());
    }

    #[test]
    fn a_rust_leaf_that_names_nothing_holds() {
        let files = workspace();
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let rule = RuleEntries {
            nodes: &["crates/base/src/leaf.rs"],
            names_only: &[],
            ordered: false,
        };

        assert_eq!(Judge::of(&tree).judge(&rule), Judgment::default());
    }

    #[test]
    fn an_import_or_a_re_export_of_an_unlisted_node_breaks_it_at_its_file_and_line() {
        let judged = judged_in_base(&workspace(), &["api.rs"], &["model.rs"], false);

        assert_eq!(
            judged,
            [
                "crates/base/src/api.rs crates/base/src/api.rs:1 -> crates/base/src/store/mod.rs",
                "crates/base/src/api.rs crates/base/src/api.rs:2 -> crates/base/src/store/mod.rs",
            ]
        );
    }

    #[test]
    fn a_new_module_a_judged_node_names_breaks_it_until_it_is_listed() {
        let mut files = workspace();
        for (path, text) in &mut files {
            match path.as_str() {
                "crates/base/src/lib.rs" => text.push_str("mod cache;\n"),
                "crates/base/src/store/format.rs" => text.push_str("use crate::cache::Cache;\n"),
                _ => {}
            }
        }
        files.push((base("cache.rs"), "pub struct Cache;\n".to_owned()));

        assert_eq!(
            judged_in_base(&files, &["store"], &["model.rs"], false),
            ["crates/base/src/store crates/base/src/store/format.rs:2 -> crates/base/src/cache.rs"]
        );
        let listed = judged_in_base(&files, &["store"], &["cache.rs", "model.rs"], false);
        assert_eq!(listed, Vec::<String>::new());
    }

    #[test]
    fn a_name_is_judged_on_the_node_it_is_written_by_not_where_a_re_export_leads() {
        // `user.rs` names `Format` through the root's re-export, the
        // facade's alias of `store`, the crate's alias and `index`, both
        // a module and a re-exported function; only the crate's alias
        // reaches `store` itself.
        let names_only = ["facade.rs", "globbed.rs", "lib.rs"];

        assert_eq!(
            judged_in_base(&workspace(), &["user.rs"], &names_only, false),
            ["crates/base/src/user.rs crates/base/src/user.rs:5 -> crates/base/src/store/mod.rs"]
        );
    }

    #[test]
    fn two_judged_nodes_allow_each_other_nothing() {
        assert_eq!(
            judged_in_base(&workspace(), &["high.rs", "low.rs"], &[], false),
            [
                "crates/base/src/high.rs crates/base/src/high.rs:2 -> crates/base/src/low.rs",
                "crates/base/src/low.rs crates/base/src/low.rs:2 -> crates/base/src/high.rs",
            ]
        );
    }

    #[test]
    fn an_ordered_judged_node_allows_only_the_nodes_before_it() {
        assert_eq!(
            judged_in_base(&workspace(), &["low.rs", "high.rs"], &[], true),
            ["crates/base/src/low.rs crates/base/src/low.rs:2 -> crates/base/src/high.rs"]
        );
    }

    #[test]
    fn a_name_the_resolver_cannot_tell_leaves_a_rule_undecided() {
        assert_eq!(
            judged_in_base(&workspace(), &["meta.rs"], &[], false),
            [
                "undecided crates/base/src/meta.rs crates/base/src/meta.rs:3 crate::$m::run \
                 UnknownName"
            ]
        );
    }

    #[test]
    fn a_re_export_of_a_glob_is_judged_on_the_module_its_path_names() {
        assert_eq!(
            judged_in_base(&workspace(), &["globbed.rs"], &["model.rs"], false),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_tree_of_a_language_whose_imports_are_unread_is_undecided() {
        assert_eq!(
            judged(&workspace(), (&["scripts"], &[], false)),
            ["undecided scripts scripts/tool.py UnreadLanguage"]
        );
    }

    #[test]
    fn crates_are_judged_on_their_manifests_and_code_at_the_line_that_names_each() {
        let crates = ["crates/app", "crates/base", "crates/kit"];

        assert_eq!(
            judged(&workspace(), (&crates, &[], false)),
            [
                "crates/app crates/app/Cargo.toml:5 -> crates/base",
                "crates/app crates/app/Cargo.toml:6 -> crates/kit",
                "crates/app crates/app/src/cli.rs:3 -> crates/kit",
                "crates/app crates/app/src/cli.rs:4 -> crates/base",
                "crates/app crates/app/src/cli.rs:5 -> crates/kit",
                "crates/kit crates/kit/Cargo.toml:5 -> crates/base",
                "undecided crates/base crates/base/src/meta.rs:3 crate::$m::run UnknownName",
            ]
        );
    }

    #[test]
    fn crates_ordered_as_their_dependencies_run_hold_but_for_what_is_undecided() {
        let layered = ["crates/base", "crates/kit", "crates/app"];

        assert_eq!(
            judged(&workspace(), (&layered, &[], true)),
            ["undecided crates/base crates/base/src/meta.rs:3 crate::$m::run UnknownName"]
        );
    }

    #[test]
    fn a_module_that_names_another_workspace_crate_breaks_at_each_line_that_spells_it() {
        let judged = judged(&workspace(), (&["crates/app/src/cli.rs"], &[], false));

        assert_eq!(
            judged,
            [
                "crates/app/src/cli.rs crates/app/src/cli.rs:3 -> crates/kit",
                "crates/app/src/cli.rs crates/app/src/cli.rs:4 -> crates/base",
                "crates/app/src/cli.rs crates/app/src/cli.rs:5 -> crates/kit",
            ]
        );
    }

    #[test]
    fn an_entry_that_holds_no_file_the_walk_takes_is_unresolved_and_judged_nowhere() {
        let judged = judged_in_base(&workspace(), &["leaf.rs", "nowhere"], &["gone.rs"], false);

        assert_eq!(
            judged,
            [
                "unresolved crates/base/src/gone.rs",
                "unresolved crates/base/src/nowhere",
            ]
        );
    }

    /// A node of an anchored path alone, or of files the walk reached and
    /// did not take alone, holds no file the walk took.
    #[test]
    fn a_node_of_anchored_paths_or_untaken_files_alone_is_one_no_rule_judges_or_allows() {
        let files = [
            ("Cargo.toml", "[package]\nname = \"a\"\n"),
            ("src/lib.rs", "mod x;\n"),
            ("src/x.rs", "pub fn f() {}\n"),
        ];
        let unwalked = [("docs", Entry::Directory), ("docs/a.md", Entry::Unindexed)];
        let walked = facts(&files, &unwalked);
        let reached = facts(&files, &unwalked).reaching(["kernels/a.cu".to_owned()].into());
        let tree = CodeTree::of(&reached, ["docs/a.md", "src/gone"]);
        let rule = RuleEntries {
            nodes: &["docs", "kernels", "src/x.rs"],
            names_only: &["src/gone"],
            ordered: false,
        };

        let judgment = Judge::of(&tree).judge(&rule);

        assert_eq!(judgment.unresolved_entries, ["docs", "kernels", "src/gone"]);
        assert_eq!(judgment, Judge::of(&CodeTree::of(&walked, [])).judge(&rule));
    }

    #[test]
    fn a_file_whose_names_are_unknown_whole_is_undecided_under_its_judged_node_at_no_line() {
        let files = [
            ("Cargo.toml", "[package]\nname = \"a\"\n"),
            ("src/lib.rs", "mod x;\n"),
            ("src/x.rs", "pub fn f() {}\n"),
            ("scripts/tool.py", "import os\n"),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let rule = RuleEntries {
            nodes: &["scripts", "src/x.rs"],
            names_only: &[],
            ordered: false,
        };

        let judgment = Judge::of(&tree).judge(&rule);

        assert_eq!(
            spelled(&judgment),
            ["undecided scripts scripts/tool.py UnreadLanguage"]
        );
    }

    #[test]
    fn a_refused_source_file_or_an_unread_manifest_leaves_a_rule_undecided() {
        let files = [
            ("Cargo.toml", "[package]\nname = \"a\"\n"),
            ("src/lib.rs", "mod x;\nfn f() { b::g(); }\n"),
            ("src/x.rs", "fn f() {}\n"),
        ];
        let refused = |kind| Entry::File {
            kind,
            lines: None,
            index: Err(FileFault::Index(IndexFault::TooLarge { bytes: 1, max: 0 })),
        };
        let refused = [
            ("Cargo.toml", refused(FileKind::Toml)),
            ("src/x.rs", refused(FileKind::Rust)),
        ];
        let facts = facts(&files, &refused);
        let tree = CodeTree::of(&facts, []);
        let judge = |node: &str| {
            let rule = RuleEntries {
                nodes: &[node],
                names_only: &[],
                ordered: false,
            };
            spelled(&Judge::of(&tree).judge(&rule))
        };

        assert_eq!(
            judge("src/x.rs"),
            ["undecided src/x.rs src/x.rs RefusedFile"]
        );
        assert_eq!(
            judge("Cargo.toml"),
            ["undecided Cargo.toml Cargo.toml UnknownCrate"]
        );
        // Which crates `b` may be is the unread manifest's to say.
        assert_eq!(
            judge("src/lib.rs"),
            ["undecided src/lib.rs src/lib.rs:2 b::g UnknownCrate"]
        );
    }

    /// A crate whose directory `src/x` the module file `src/x.rs` claims.
    fn claimed_directory() -> Vec<(String, String)> {
        let files = [
            ("Cargo.toml", "[package]\nname = \"a\"\n"),
            ("src/lib.rs", "mod user;\nmod x;\nmod z;\n"),
            ("src/x.rs", "mod y;\npub fn f() {\n    crate::z::g();\n}\n"),
            ("src/x/y.rs", "pub fn h() {}\n"),
            ("src/z.rs", "pub fn g() {}\n"),
            (
                "src/user.rs",
                "fn f() {\n    crate::x::f();\n    crate::x::y::h();\n}\n",
            ),
        ];
        files
            .map(|(path, text)| (path.to_owned(), text.to_owned()))
            .to_vec()
    }

    #[test]
    fn a_judged_directory_holds_the_module_file_that_claims_it() {
        assert_eq!(
            judged(&claimed_directory(), (&["src/x"], &[], false)),
            ["src/x src/x.rs:3 -> src/z.rs"]
        );
    }

    /// A crate whose module `sys` two files hold, `cfg` twins, each
    /// defining `f`, and whose `user.rs` names it.
    fn cfg_twins() -> Vec<(String, String)> {
        let files = [
            ("Cargo.toml", "[package]\nname = \"a\"\n"),
            (
                "src/lib.rs",
                "#[cfg(unix)]\n#[path = \"unix.rs\"]\nmod sys;\n#[cfg(not(unix))]\n\
                 #[path = \"other.rs\"]\nmod sys;\nmod user;\n",
            ),
            ("src/unix.rs", "pub fn f() {}\n"),
            ("src/other.rs", "pub fn f() {}\n"),
            ("src/user.rs", "fn g() {\n    crate::sys::f();\n}\n"),
        ];
        files
            .map(|(path, text)| (path.to_owned(), text.to_owned()))
            .to_vec()
    }

    #[test]
    fn a_name_whose_every_cfg_twin_the_rule_forbids_breaks_it_at_its_line() {
        assert_eq!(
            judged(&cfg_twins(), (&["src/user.rs"], &[], false)),
            [
                "src/user.rs src/user.rs:2 -> src/other.rs",
                "src/user.rs src/user.rs:2 -> src/unix.rs",
            ]
        );
    }

    #[test]
    fn a_name_whose_cfg_twins_the_rule_allows_in_part_is_undecided_at_its_line() {
        assert_eq!(
            judged(&cfg_twins(), (&["src/user.rs"], &["src/unix.rs"], false)),
            ["undecided src/user.rs src/user.rs:2 crate::sys::f UnknownName"]
        );
    }

    /// A crate whose `a.rs` invokes `mm!`, which `b.rs` and `c.rs` both
    /// define.
    fn macro_definers() -> Vec<(String, String)> {
        let defines = "macro_rules! mm {\n    () => {};\n}\n";
        let files = [
            ("Cargo.toml", "[package]\nname = \"a\"\n"),
            ("src/lib.rs", "mod b;\nmod c;\nmod a;\n"),
            ("src/a.rs", "pub fn f() {\n    mm!();\n}\n"),
            ("src/b.rs", defines),
            ("src/c.rs", defines),
        ];
        files
            .map(|(path, text)| (path.to_owned(), text.to_owned()))
            .to_vec()
    }

    #[test]
    fn a_macro_whose_every_definer_the_rule_forbids_breaks_it_at_its_line() {
        assert_eq!(
            judged(&macro_definers(), (&["src/a.rs"], &[], false)),
            [
                "src/a.rs src/a.rs:2 -> src/b.rs",
                "src/a.rs src/a.rs:2 -> src/c.rs",
            ]
        );
    }

    #[test]
    fn a_macro_whose_definers_the_rule_allows_in_part_is_undecided_at_its_line() {
        assert_eq!(
            judged(&macro_definers(), (&["src/a.rs"], &["src/b.rs"], false)),
            ["undecided src/a.rs src/a.rs:2 mm! UnknownName"]
        );
    }

    #[test]
    fn a_name_whose_every_cfg_twin_the_rule_allows_holds() {
        let names_only = ["src/other.rs", "src/unix.rs"];

        assert_eq!(
            judged(&cfg_twins(), (&["src/user.rs"], &names_only, false)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_dependency_on_a_crate_the_walk_does_not_hold_is_undecided_at_its_key() {
        let files = [
            (
                "Cargo.toml",
                "[package]\nname = \"a\"\n[dependencies]\nfar = { path = \"../far\" }\n",
            ),
            ("src/lib.rs", "pub fn f() {}\n"),
        ]
        .map(|(path, text)| (path.to_owned(), text.to_owned()));

        assert_eq!(
            judged(&files, (&["Cargo.toml"], &[], false)),
            ["undecided Cargo.toml Cargo.toml:4 far UnknownCrate"]
        );
    }

    #[test]
    fn a_listed_directory_holds_the_module_file_that_claims_it() {
        assert_eq!(
            judged(&claimed_directory(), (&["src/user.rs"], &["src/x"], false)),
            Vec::<String>::new()
        );
    }
}
