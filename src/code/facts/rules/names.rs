//! What the code of each walked file names, outside its test code, as a
//! rule over the edges of the code tree judges it (`rule.rs`), each file
//! read once a tree, at the first rule that judges it (`judge.rs`): each
//! path a Rust file writes, by its named node (`imports/reading.rs`); each
//! macro it invokes by name alone, by the file that defines it
//! (`imports/macros.rs`); each path it leads out of its crate with a name
//! that is a normal or build dependency of its package, by the crate's node
//! (`crates/packages.rs`); and each normal or build dependency a
//! `Cargo.toml` states, by the crate's node, once a kind and crate at the
//! first line that states it. A dependency of the registry or a git
//! repository names no node, and neither does a name no such dependency of
//! the package is: a crate of the registry, or a name in scope.
//! Dev-dependencies, as test code, are none.
//!
//! A name may name one of several files the reading cannot choose
//! between: a path that ends in a module several files hold as `cfg`
//! twins, or at a name several of them hold, and a macro several files of
//! the crate define or export. A name's node is unknown ([`Cause`]) where
//! the resolver cannot tell it, a `#[macro_use]` module the tree did not
//! read may define a macro invoked by name alone, or a crate's manifest
//! is unread or a dependency's crate is not one the walk holds. Such a
//! name, and one of several files, keeps its spelling for the judgment to
//! report. A file whose names are unknown whole stands apart: a source
//! file with no index, one of a language whose imports the index does not
//! read, a `Cargo.toml` with no index. A file of data or prose names
//! nothing.

use std::collections::BTreeMap;

use crate::code::facts::anchors::Entry;
use crate::code::facts::crates::{Endpoint, MANIFEST, Packages, Required, is_judged};
use crate::code::facts::imports::{Invoked, Named, NamedNode, Resolver};
use crate::code::facts::path::{file_name, parent};
use crate::code::facts::tree::CodeTree;
use crate::code::index::{DependencyKind, FileKind, Invocation, Role};

/// Why a node a rule reads is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cause {
    /// A path into the crate whose named node the resolver cannot tell,
    /// or one of several files a rule allows in part.
    UnknownName,
    /// A source file the index has no index of.
    RefusedFile,
    /// A source file of a language whose imports the index does not read.
    UnreadLanguage,
    /// A crate whose manifest has no index or whose edition is unknown,
    /// or a dependency whose crate is no walked one: a path the walk does
    /// not hold, no workspace root, or none of the root's entries.
    UnknownCrate,
}

impl Cause {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownName => "unknown_name",
            Self::RefusedFile => "refused_file",
            Self::UnreadLanguage => "unread_language",
            Self::UnknownCrate => "unknown_crate",
        }
    }
}

/// A name a file's code writes: the line that writes it, and what it
/// names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Name<'i> {
    pub(super) line: usize,
    pub(super) node: NameNode<'i>,
}

/// What a name names: a node, or one of several, with the name as its
/// file spells it where the node is not one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NameNode<'i> {
    /// The path of its node.
    Node(&'i str),
    /// One of these files, sorted, which the reading cannot choose
    /// between.
    OneOf {
        files: Vec<&'i str>,
        spelled: String,
    },
    /// No node it can tell, and why.
    Unknown { cause: Cause, spelled: String },
}

/// What the walked files of a tree name.
#[derive(Debug, Default)]
pub(super) struct Names<'i> {
    /// The names each file writes that names any.
    pub(super) written: BTreeMap<&'i str, Vec<Name<'i>>>,
    /// The files whose names are unknown whole, and why.
    pub(super) unknown: BTreeMap<&'i str, Cause>,
}

impl<'i> CodeTree<'i> {
    /// Add to `names` what `file` names, read by `resolver` against
    /// `packages`.
    pub(super) fn read_file(
        &self,
        file: &'i str,
        (resolver, packages): (&mut Resolver<'_, 'i>, &Packages<'i>),
        names: &mut Names<'i>,
    ) {
        let Some(&(kind, index)) = self.files.get(file) else {
            return;
        };
        let file_role = self.facts.file_role(file);
        if file_role == Role::Test {
            return;
        }
        if let Some(cause) = unknown_whole(file, kind, self.facts.entries.get(file)) {
            names.unknown.insert(file, cause);
            return;
        }
        let crate_dir = self.places.get(file).and_then(|place| place.crate_dir);
        let code = |role: Role| role.or(file_role) == Role::Code;
        let mut written = Vec::new();
        for import in index.rust.imports.iter().filter(|import| code(import.role)) {
            let node = resolver.named(file, import);
            let named = Named {
                line: import.line,
                node,
            };
            let spelled = || index.rust.spelled(import.last);
            written.extend(written_by(packages, crate_dir, named, spelled));
        }
        let invocations = index.rust.invocations.iter();
        for invocation in invocations.filter(|invocation| code(invocation.role)) {
            let invoked = resolver.names.macros.invoked(file, &invocation.name);
            written.extend(invoked_name(invocation, invoked));
        }
        if file_name(file) == MANIFEST {
            written.extend(manifest_names(self.required.get(parent(file))));
        }
        if !written.is_empty() {
            names.written.insert(file, written);
        }
    }
}

/// The name `invocation`, a macro invoked by its name alone, makes,
/// where it names a file of its crate or may: `invoked`.
fn invoked_name<'i>(invocation: &Invocation, invoked: Invoked<'i>) -> Option<Name<'i>> {
    let spelled = || format!("{}!", invocation.name);
    let node = match invoked {
        Invoked::Nothing => return None,
        Invoked::Defined(files) => match files.as_slice() {
            [defined] => NameNode::Node(defined),
            [] | [_, _, ..] => NameNode::OneOf {
                files,
                spelled: spelled(),
            },
        },
        Invoked::Unseen => NameNode::Unknown {
            cause: Cause::UnknownName,
            spelled: spelled(),
        },
    };
    Some(Name {
        line: invocation.line,
        node,
    })
}

/// Why the names of `file`, a walked file of `kind` at `entry`, are
/// unknown whole; `None` where its index tells them, or it names none.
fn unknown_whole(file: &str, kind: FileKind, entry: Option<&Entry>) -> Option<Cause> {
    if !kind.imports_are_read() {
        return Some(Cause::UnreadLanguage);
    }
    let unread = is_unread(entry);
    match kind {
        FileKind::Rust => unread.then_some(Cause::RefusedFile),
        FileKind::Toml => (unread && file_name(file) == MANIFEST).then_some(Cause::UnknownCrate),
        // A file of data or prose names nothing, read or not; one of a
        // language whose imports are unread is unknown whole above.
        FileKind::Json
        | FileKind::Make
        | FileKind::Markdown
        | FileKind::Python
        | FileKind::TypeScript
        | FileKind::TypeScriptDeclarations
        | FileKind::Tsx
        | FileKind::C
        | FileKind::Cpp => None,
    }
}

/// Whether `entry`, a walked file's, has no index.
const fn is_unread(entry: Option<&Entry>) -> bool {
    match entry {
        Some(Entry::File { index, .. }) => index.is_err(),
        Some(Entry::Directory | Entry::Unreached | Entry::Unindexed) | None => false,
    }
}

/// What a dependency's endpoint names, `spelled` as the name that leads
/// to it: a walked crate's directory, or an unknown crate.
fn node_of<'i>(to: Endpoint<'i>, spelled: impl FnOnce() -> String) -> NameNode<'i> {
    match to {
        Endpoint::Crate(dir) => NameNode::Node(dir),
        Endpoint::Unwalked(_) | Endpoint::NoWorkspaceRoot(_) | Endpoint::NotInWorkspace(_) => {
            NameNode::Unknown {
                cause: Cause::UnknownCrate,
                spelled: spelled(),
            }
        }
    }
}

/// The names `required`, the dependencies a manifest states, make: each
/// judged one that is an edge, once a kind and endpoint, at its first
/// line, spelled by the key it states there.
fn manifest_names<'i>(required: Option<&Vec<Required<'i>>>) -> impl Iterator<Item = Name<'i>> {
    let mut first: BTreeMap<(DependencyKind, Endpoint<'i>), (usize, &'i str)> = BTreeMap::new();
    for required in required.into_iter().flatten() {
        if let (true, Some(to)) = (is_judged(required.kind), required.to) {
            let stated = (required.line, required.name);
            let line = first.entry((required.kind, to)).or_insert(stated);
            *line = (*line).min(stated);
        }
    }
    first.into_iter().map(|((_, to), (line, key))| Name {
        line,
        node: node_of(to, || key.to_owned()),
    })
}

/// What `named`, a path a file of the crate at `dir` writes, names, the
/// crates by `packages`: its file or one of several, each node of
/// the judged dependency it leads out of the crate with, none for a name
/// no judged dependency of its package is or a file of no crate, or an
/// unknown node, the crate's too where its manifest is unread. `spelled`
/// gives the path as written, for what is not one node.
fn written_by<'i>(
    packages: &Packages<'i>,
    dir: Option<&str>,
    named: Named<'i>,
    spelled: impl Fn() -> String,
) -> Vec<Name<'i>> {
    let line = named.line;
    let name = |node| Name { line, node };
    let unknown = |cause| NameNode::Unknown {
        cause,
        spelled: spelled(),
    };
    match (named.node, dir) {
        (NamedNode::File(file), _) => vec![name(NameNode::Node(file))],
        (NamedNode::OneOf(files), _) => vec![name(NameNode::OneOf {
            files,
            spelled: spelled(),
        })],
        (NamedNode::Unknown, _) => vec![name(unknown(Cause::UnknownName))],
        (NamedNode::UnknownEdition, _) => vec![name(unknown(Cause::UnknownCrate))],
        (NamedNode::Outward(_), None) => Vec::new(),
        (NamedNode::Outward(crate_name), Some(dir)) => match packages.nodes(dir, crate_name) {
            Some(nodes) => nodes
                .iter()
                .map(|&to| name(node_of(to, &spelled)))
                .collect(),
            None => vec![name(unknown(Cause::UnknownCrate))],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::NameNode;
    use crate::code::facts::tree::CodeTree;
    use crate::code::testing::facts;

    /// A workspace of `kit` and `app`, `app` depending on `kit`, with
    /// `lib`, the text of `app`'s library root, and `other`, more files of
    /// `app`'s.
    fn workspace<'f>(lib: &'f str, other: &[(&'f str, &'f str)]) -> Vec<(&'f str, &'f str)> {
        with_manifest(APP, lib, other)
    }

    /// `app`'s manifest.
    const APP: &str = "[package]\nname = \"app\"\nedition = \"2021\"\n[dependencies]\nkit = { workspace = true }\n";

    /// [`workspace`], `manifest` the text of `app`'s manifest.
    fn with_manifest<'f>(
        manifest: &'f str,
        lib: &'f str,
        other: &[(&'f str, &'f str)],
    ) -> Vec<(&'f str, &'f str)> {
        let mut files = vec![
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\n\
                 [workspace.dependencies]\nkit = { path = \"crates/kit\" }\n",
            ),
            ("crates/kit/Cargo.toml", "[package]\nname = \"kit\"\n"),
            ("crates/kit/src/lib.rs", "pub fn x() {}\n"),
            ("crates/app/Cargo.toml", manifest),
            ("crates/app/src/lib.rs", lib),
        ];
        files.extend(other);
        files
    }

    /// What the files of `app` but its manifest name: each file and line,
    /// and the node or why it is unknown.
    fn app_names(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        let tree = CodeTree::of(&facts, []);
        let names = tree.names();
        let written = names.written.iter();
        let written = written.filter(|(file, _)| file.starts_with("crates/app/"));
        let written = written.filter(|(file, _)| !file.ends_with("Cargo.toml"));
        written
            .flat_map(|(file, names)| {
                let names = names.iter();
                names.map(move |name| format!("{file}:{} {}", name.line, spelled(&name.node)))
            })
            .collect()
    }

    /// What each path the non-test code of `files`, a crate with no
    /// dependency, writes into it names: its file and line, and the file
    /// of its named node, `?` when that is unknown.
    fn named_of(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        let tree = CodeTree::of(&facts, []);
        let names = tree.names();
        names
            .written
            .iter()
            .flat_map(|(file, names)| {
                names.iter().map(move |name| {
                    let to = match &name.node {
                        NameNode::Node(path) => (*path).to_owned(),
                        NameNode::OneOf { files, .. } => files.join(" or "),
                        NameNode::Unknown { .. } => "?".to_owned(),
                    };
                    format!("{file}:{} {to}", name.line)
                })
            })
            .collect()
    }

    /// The edges of each file of `files`, as the tree spells them.
    fn imports_of(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        CodeTree::of(&facts, []).spelled_imports()
    }

    /// What `node` names: its path's `Ok`, or the cause it is unknown by
    /// in an `Err`.
    fn spelled(node: &NameNode<'_>) -> String {
        match node {
            NameNode::Node(path) => format!("Ok({path:?})"),
            NameNode::OneOf { files, .. } => format!("OneOf({files:?})"),
            NameNode::Unknown { cause, .. } => format!("Err({cause:?})"),
        }
    }

    /// `app`'s manifest with a second dependency, `other`.
    const TWO: &str = "[package]\nname = \"app\"\nedition = \"2021\"\n\
                       [dependencies]\nkit = { workspace = true }\n\
                       other = { path = \"../other\" }\n";

    /// [`workspace`] with `other`, a second dependency of `app`'s.
    fn two_crates<'f>(lib: &'f str, more: &[(&'f str, &'f str)]) -> Vec<(&'f str, &'f str)> {
        let mut other = vec![
            ("crates/other/Cargo.toml", "[package]\nname = \"other\"\n"),
            ("crates/other/src/lib.rs", "pub fn x() {}\n"),
        ];
        other.extend(more);
        with_manifest(TWO, lib, &other)
    }

    /// `app`'s library declaring `api`, `store` and `b`, `api` holding
    /// `api` and `b` holding `b`.
    fn modules<'f>(api: &'f str, b: &'f str) -> Vec<(&'f str, &'f str)> {
        two_crates(
            "pub mod api;\npub mod store;\npub mod b;\n",
            &[
                ("crates/app/src/api.rs", api),
                ("crates/app/src/store.rs", "pub fn g() {}\n"),
                ("crates/app/src/b.rs", b),
            ],
        )
    }

    /// The names of `app`'s file at `file` of `files`.
    fn names_in(files: &[(&str, &str)], file: &str) -> Vec<String> {
        let names = app_names(files).into_iter();
        names.filter(|name| name.starts_with(file)).collect()
    }

    #[test]
    fn a_name_a_glob_target_of_a_module_or_a_block_binds_to_a_value_leads_no_path() {
        let users = [
            "use crate::api::*;\nfn f() {\n    kit::x();\n}\n",
            "fn f() {\n    use crate::api::*;\n    kit::x();\n}\n",
        ];

        for user in users {
            let files = modules("pub use crate::store::g as kit;\n", user);
            assert!(
                names_in(&files, "crates/app/src/b.rs")
                    .contains(&"crates/app/src/b.rs:3 Ok(\"crates/kit\")".to_owned()),
                "{user}"
            );
        }
    }

    #[test]
    fn a_use_out_of_the_crate_that_binds_another_dependency_s_name_makes_the_node_unknown() {
        let lib = "use kit::some_fn as other;\nfn f() {\n    other::x();\n}\n";

        assert!(
            app_names(&two_crates(lib, &[]))
                .contains(&"crates/app/src/lib.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_use_out_of_the_crate_that_binds_the_library_s_name_makes_the_node_unknown() {
        let main = "use kit::some_fn as app;\nfn main() {\n    app::x();\n}\n";
        let files = workspace("pub fn x() {}\n", &[("crates/app/src/main.rs", main)]);

        assert!(
            names_in(&files, "crates/app/src/main.rs")
                .contains(&"crates/app/src/main.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_glob_target_s_use_out_of_the_crate_that_binds_a_dependency_s_name_makes_the_node_unknown()
    {
        let files = modules(
            "pub use kit::some_fn as other;\n",
            "use crate::api::*;\nfn f() {\n    other::x();\n}\n",
        );

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Err(UnknownName)".to_owned())
        );
    }

    /// Each `main`, the root of a binary beside the library's in `src`,
    /// binds, defines or declares `kit`, a name the library leads a path
    /// with.
    #[test]
    fn a_name_only_the_binary_binds_defines_or_declares_is_not_seen_by_the_library() {
        let mains = [
            "mod cli;\nuse cli as kit;\nfn main() {}\n",
            "use kit;\nfn main() {}\n",
            "struct kit;\nfn main() {}\n",
            "mod kit;\nfn main() {}\n",
        ];

        for main in mains {
            let files = workspace(
                "pub fn f() {\n    kit::x();\n}\n",
                &[
                    ("crates/app/src/main.rs", main),
                    ("crates/app/src/cli.rs", "pub fn x() {}\n"),
                    ("crates/app/src/kit.rs", "pub fn x() {}\n"),
                ],
            );
            assert_eq!(
                names_in(&files, "crates/app/src/lib.rs"),
                ["crates/app/src/lib.rs:2 Ok(\"crates/kit\")"],
                "{main}"
            );
        }
    }

    #[test]
    fn two_binaries_that_each_define_a_type_of_one_name_name_each_its_own() {
        let bin = "struct Args;\nfn main() {\n    Args::x();\n}\n";
        let files = workspace(
            "\n",
            &[
                ("crates/app/src/bin/a.rs", bin),
                ("crates/app/src/bin/b.rs", bin),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/bin/a.rs"),
            ["crates/app/src/bin/a.rs:3 Ok(\"crates/app/src/bin/a.rs\")"]
        );
    }

    #[test]
    fn two_targets_of_one_kind_that_each_use_one_name_name_each_what_its_use_binds() {
        let user = "use kit::Thing;\nfn main() {\n    Thing::x();\n}\n";
        for dir in ["src/bin", "benches", "examples"] {
            let a = format!("crates/app/{dir}/a.rs");
            let b = format!("crates/app/{dir}/b.rs");
            let files = workspace("\n", &[(a.as_str(), user), (b.as_str(), user)]);

            assert_eq!(
                names_in(&files, &a),
                [
                    format!("{a}:1 Ok(\"crates/kit\")"),
                    format!("{a}:3 Ok(\"crates/kit\")")
                ],
                "{dir}"
            );
        }
    }

    #[test]
    fn a_path_into_a_file_two_targets_declare_names_that_file() {
        let bench = "#[path = \"../tests/support/mod.rs\"]\nmod support;\nuse support::Cell;\n\
                     fn main() {\n    Cell::new();\n}\n";
        let files = workspace(
            "\n",
            &[
                ("crates/app/benches/a.rs", bench),
                ("crates/app/tests/all.rs", "mod support;\n"),
                ("crates/app/tests/support/mod.rs", "pub struct Cell;\n"),
            ],
        );

        assert!(names_in(&files, "crates/app/benches/a.rs").contains(
            &"crates/app/benches/a.rs:5 Ok(\"crates/app/tests/support/mod.rs\")".to_owned()
        ));
    }

    #[test]
    fn a_path_through_another_file_s_binding_the_index_cannot_place_names_that_file() {
        let files = workspace(
            "mod id;\nmod user;\npub use id::Index;\n",
            &[
                ("crates/app/src/id.rs", "identifier!(Index);\n"),
                (
                    "crates/app/src/user.rs",
                    "use crate::Index;\nfn f() {\n    Index::new(1);\n}\n",
                ),
            ],
        );

        assert!(
            names_in(&files, "crates/app/src/user.rs")
                .contains(&"crates/app/src/user.rs:3 Ok(\"crates/app/src/lib.rs\")".to_owned())
        );
    }

    #[test]
    fn a_path_through_another_file_s_binding_out_of_the_crate_names_that_file() {
        let files = workspace(
            "mod replay;\nmod user;\n",
            &[
                ("crates/app/src/replay.rs", "pub use kit::Rec;\n"),
                (
                    "crates/app/src/user.rs",
                    "use crate::replay::Rec;\nfn f() {\n    Rec::A;\n}\n",
                ),
            ],
        );

        assert!(
            names_in(&files, "crates/app/src/user.rs")
                .contains(&"crates/app/src/user.rs:3 Ok(\"crates/app/src/replay.rs\")".to_owned())
        );
    }

    #[test]
    fn a_path_through_another_file_s_binding_of_a_name_a_crate_goes_by_is_unknown() {
        let files = modules(
            "pub use kit::some_fn as other;\n",
            "use crate::api::other;\nfn f() {\n    other::x();\n}\n",
        );

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_binary_s_path_through_the_library_s_name_reads_the_library_s_root_alone() {
        let main = "pub fn main() {}\nfn run() {\n    app::main();\n}\n";
        let files = workspace(
            "mod cli;\npub use cli::x as main;\n",
            &[
                ("crates/app/src/main.rs", main),
                ("crates/app/src/cli.rs", "pub fn x() {}\n"),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/main.rs"),
            ["crates/app/src/main.rs:3 Ok(\"crates/app/src/lib.rs\")"]
        );
    }

    #[test]
    fn a_file_two_targets_reach_names_nothing_the_reading_can_tell() {
        let files = workspace(
            "mod cli;\n",
            &[
                ("crates/app/src/main.rs", "mod cli;\nfn main() {}\n"),
                ("crates/app/src/cli.rs", "fn f() {\n    kit::x();\n}\n"),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/cli.rs"),
            ["crates/app/src/cli.rs:2 Err(UnknownName)"]
        );
    }

    #[test]
    fn a_use_of_a_std_path_that_binds_a_dependency_s_name_hides_that_dependency() {
        let lib = "use std::fmt as kit;\npub fn f(_: &dyn kit::Debug) {}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            ["crates/app/src/lib.rs:2 Err(UnknownName)"]
        );
    }

    #[test]
    fn a_use_of_a_std_path_is_read_before_a_glob_whose_target_may_bring_any_name() {
        let lib = "mod m;\nuse crate::m::*;\nuse std::fmt;\npub fn f(_: &dyn fmt::Display) {}\n";
        let files = workspace(lib, &[("crates/app/src/m.rs", "make!();\n")]);

        assert_eq!(
            app_names(&files),
            ["crates/app/src/lib.rs:2 Ok(\"crates/app/src/m.rs\")",]
        );
    }

    #[test]
    fn a_dependency_named_core_is_the_crate_a_path_core_leads_with_names() {
        let manifest = "[package]\nname = \"app\"\n[dependencies]\n\
                        core = { path = \"../kit\", package = \"kit\" }\n";
        let files = with_manifest(manifest, "pub fn f() {\n    core::x();\n}\n", &[]);

        assert_eq!(
            app_names(&files),
            ["crates/app/src/lib.rs:2 Ok(\"crates/kit\")"]
        );
    }

    #[test]
    fn extern_crate_self_binds_its_alias_to_the_crate_s_root() {
        let lib = "extern crate self as me;\nmod store;\nfn f() {\n    me::store::g();\n}\n";
        let files = workspace(lib, &[("crates/app/src/store.rs", "pub fn g() {}\n")]);

        assert!(
            app_names(&files)
                .contains(&"crates/app/src/lib.rs:4 Ok(\"crates/app/src/store.rs\")".to_owned())
        );
    }

    #[test]
    fn an_extern_crate_at_the_root_names_its_crate_in_every_module() {
        let b = "pub fn f() {\n    k::x();\n}\n";
        let files = workspace(
            "extern crate kit as k;\npub mod b;\n",
            &[("crates/app/src/b.rs", b)],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/b.rs"),
            ["crates/app/src/b.rs:2 Ok(\"crates/kit\")"]
        );
    }

    #[test]
    fn extern_crate_self_at_the_root_binds_the_crate_s_root_in_every_module() {
        let b = "pub fn f() {\n    me::store::g();\n}\n";
        let files = workspace(
            "extern crate self as me;\npub mod b;\npub mod store;\n",
            &[
                ("crates/app/src/b.rs", b),
                ("crates/app/src/store.rs", "pub fn g() {}\n"),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/b.rs"),
            ["crates/app/src/b.rs:2 Ok(\"crates/app/src/store.rs\")"]
        );
    }

    #[test]
    fn an_extern_crate_of_another_module_than_the_root_binds_nothing_in_this_one() {
        let files = workspace(
            "pub mod a;\npub mod b;\n",
            &[
                ("crates/app/src/a.rs", "extern crate kit as k;\n"),
                ("crates/app/src/b.rs", "pub fn f() {\n    k::x();\n}\n"),
            ],
        );

        assert_eq!(
            names_in(&files, "crates/app/src/b.rs"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn another_file_s_use_of_a_name_an_extern_crate_at_the_root_binds_is_unknown() {
        let files = two_crates(
            "extern crate other as Thing;\npub mod b;\npub mod facade;\n",
            &[
                (
                    "crates/app/src/facade.rs",
                    "pub use kit::some_fn as Thing;\n",
                ),
                (
                    "crates/app/src/b.rs",
                    "pub fn f() {\n    use crate::facade::Thing;\n    Thing::x();\n}\n",
                ),
            ],
        );

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_glob_target_another_target_reaches_too_brings_what_its_file_defines() {
        let files = workspace(
            "pub mod b;\npub mod util;\n",
            &[
                ("crates/app/src/util.rs", "pub struct kit;\n"),
                (
                    "crates/app/src/b.rs",
                    "use crate::util::*;\npub fn f() {\n    kit::x();\n}\n",
                ),
                (
                    "crates/app/tests/it.rs",
                    "#[path = \"../src/util.rs\"]\nmod util;\n",
                ),
            ],
        );

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Ok(\"crates/app/src/util.rs\")".to_owned())
        );
    }

    #[test]
    fn a_glob_target_s_glob_of_a_sysroot_crate_brings_no_name_a_rule_reads() {
        let b = "use super::*;\npub fn f() {\n    kit::x();\n}\n";
        let lib = "use std::collections::*;\npub mod b;\n";
        let files = workspace(lib, &[("crates/app/src/b.rs", b)]);

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Ok(\"crates/kit\")".to_owned())
        );
    }

    #[test]
    fn a_glob_target_s_glob_of_a_dependency_keyed_std_may_bring_any_name() {
        let manifest = "[package]\nname = \"app\"\n[dependencies]\n\
                        std = { path = \"../kit\", package = \"kit\" }\n";
        let b = "use super::*;\npub fn f() {\n    kit::x();\n}\n";
        let lib = "use std::collections::*;\npub mod b;\n";
        let files = with_manifest(manifest, lib, &[("crates/app/src/b.rs", b)]);

        assert!(
            names_in(&files, "crates/app/src/b.rs")
                .contains(&"crates/app/src/b.rs:3 Err(UnknownName)".to_owned())
        );
    }

    #[test]
    fn a_file_at_no_module_reads_a_path_led_by_two_colons_and_no_other_first_name() {
        let other = [(
            "crates/app/src/gen.rs",
            "fn f() {\n    ::kit::x();\n    kit::x();\n}\n",
        )];

        assert_eq!(
            app_names(&workspace("\n", &other)),
            [
                "crates/app/src/gen.rs:2 Ok(\"crates/kit\")",
                "crates/app/src/gen.rs:3 Err(UnknownName)",
            ]
        );
    }

    #[test]
    fn a_path_led_by_two_colons_is_read_in_the_crates_alone() {
        let lib = "mod util;\nmod store;\nuse crate::util as kit;\nfn f() {\n    ::kit::x();\n    \
                   ::store::x();\n}\n";
        let other = [
            ("crates/app/src/util.rs", "pub fn x() {}\n"),
            ("crates/app/src/store.rs", "pub fn x() {}\n"),
        ];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:3 Ok(\"crates/app/src/util.rs\")",
                "crates/app/src/lib.rs:5 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_type_or_a_module_of_a_block_or_the_module_names_its_own_file() {
        let libs = [
            "fn f() { struct kit; kit::x(); }\n",
            "fn f() { mod kit {} kit::x(); }\n",
            "pub enum kit { A }\nfn f() { kit::A; }\n",
        ];

        for lib in libs {
            let names = app_names(&workspace(lib, &[]));
            let own = "Ok(\"crates/app/src/lib.rs\")";
            assert!(
                names.iter().all(|name| name.ends_with(own)),
                "{lib}: {names:?}"
            );
        }
    }

    #[test]
    fn a_generic_parameter_names_its_own_file() {
        let lib = "fn f<kit: Default>() { kit::default(); }\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            ["crates/app/src/lib.rs:1 Ok(\"crates/app/src/lib.rs\")"]
        );
    }

    #[test]
    fn a_use_of_a_module_or_a_type_is_followed() {
        let lib = "mod util;\nuse crate::util as kit;\nuse crate::util::Kit as tool;\n\
                   fn f() {\n    kit::x();\n    tool::new();\n}\n";
        let other = [("crates/app/src/util.rs", "pub fn x() {}\npub struct Kit;\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/util.rs\")",
                "crates/app/src/lib.rs:3 Ok(\"crates/app/src/util.rs\")",
                "crates/app/src/lib.rs:5 Ok(\"crates/app/src/util.rs\")",
                "crates/app/src/lib.rs:6 Ok(\"crates/app/src/util.rs\")",
            ]
        );
    }

    #[test]
    fn a_use_of_a_function_binds_no_name_a_path_leads_with_and_the_reading_goes_on() {
        let lib = "mod inner { pub fn kit() {} }\nuse inner::kit;\nfn f() {\n    kit::x();\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/lib.rs\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_use_whose_target_the_index_cannot_tell_makes_the_node_unknown() {
        let lib = "use crate::made::kit;\nfn f() {\n    kit::x();\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:1 Ok(\"crates/app/src/lib.rs\")",
                "crates/app/src/lib.rs:3 Err(UnknownName)",
            ]
        );
    }

    #[test]
    fn a_use_of_a_path_out_of_the_crate_is_followed_to_that_crate() {
        let lib = "use kit::Thing;\nfn f() {\n    Thing::new();\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:1 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:3 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_glob_out_of_the_crate_is_read_past() {
        let lib = "use kit::prelude::*;\nfn f() {\n    kit::y();\n    { use kit::more::*; kit::z(); }\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:1 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:3 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_glob_whose_target_holds_the_name_is_followed() {
        let lib = "mod k;\nuse crate::k::*;\nfn f() {\n    kit::x();\n}\n";
        let other = [("crates/app/src/k.rs", "pub mod kit { pub fn x() {} }\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/k.rs\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/app/src/k.rs\")",
            ]
        );
    }

    #[test]
    fn a_glob_whose_target_may_bring_any_name_makes_the_node_unknown() {
        let lib = "mod m;\nuse crate::m::*;\nfn f() {\n    kit::x();\n}\n";
        let other = [("crates/app/src/m.rs", "pub struct M;\nmake!();\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/m.rs\")",
                "crates/app/src/lib.rs:4 Err(UnknownName)",
            ]
        );
    }

    #[test]
    fn a_name_no_glob_of_its_module_brings_is_read_on_in_the_crates() {
        let lib = "mod m;\nuse crate::m::*;\nfn f() {\n    kit::x();\n}\n";
        let other = [("crates/app/src/m.rs", "pub struct M;\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/app/src/m.rs\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_glob_of_a_block_shadows_a_binding_of_its_module() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "pub mod api;\npub mod store;\nmod user;\n"),
            ("src/api.rs", "pub mod store { pub fn g() {} }\n"),
            ("src/store.rs", "pub fn g() {}\n"),
            (
                "src/user.rs",
                "use crate::api::store;\nfn f() {\n    use crate::*;\n    store::g();\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/user.rs:1 src/api.rs",
                "src/user.rs:3 src/lib.rs",
                "src/user.rs:4 src/store.rs",
            ]
        );
    }

    #[test]
    fn a_function_a_const_a_static_or_a_macro_named_like_a_dependency_does_not_hide_it() {
        let libs = [
            "pub fn kit() {}\nfn f() { kit::x(); }\n",
            "pub const kit: u8 = 0;\nfn f() { kit::x(); }\n",
            "pub static kit: u8 = 0;\nfn f() { kit::x(); }\n",
            "macro_rules! kit { () => {} }\nfn f() { kit::x(); }\n",
            "fn g() {}\nfn f() { fn kit() {} kit::x(); }\n",
        ];

        for lib in libs {
            assert_eq!(
                app_names(&workspace(lib, &[])),
                ["crates/app/src/lib.rs:2 Ok(\"crates/kit\")"],
                "{lib}"
            );
        }
    }

    #[test]
    fn a_name_no_scope_binds_names_the_dependency_its_package_spells_so() {
        let lib = "fn f() {\n    kit::x();\n}\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            ["crates/app/src/lib.rs:2 Ok(\"crates/kit\")"]
        );
    }

    #[test]
    fn a_name_nothing_binds_and_no_dependency_spells_names_nothing() {
        let lib = "fn f() {\n    tool::x();\n    serde::y();\n}\n";

        assert_eq!(app_names(&workspace(lib, &[])), Vec::<String>::new());
    }

    #[test]
    fn a_target_leads_into_its_library_by_the_name_lib_name_writes() {
        let manifest = format!("{APP}[lib]\nname = \"core_of_app\"\n");
        let other = [
            ("crates/app/src/store.rs", "pub fn x() {}\n"),
            (
                "crates/app/src/main.rs",
                "fn main() { core_of_app::store::x(); }\n",
            ),
        ];

        assert_eq!(
            app_names(&with_manifest(&manifest, "pub mod store;\n", &other)),
            ["crates/app/src/main.rs:1 Ok(\"crates/app/src/store.rs\")"]
        );
    }

    #[test]
    fn a_target_leads_into_its_library_at_the_root_lib_path_names() {
        let manifest = format!("{APP}[lib]\npath = \"src/root.rs\"\n");
        let other = [
            ("crates/app/src/root.rs", "pub mod store;\n"),
            ("crates/app/src/store.rs", "pub fn x() {}\n"),
            ("crates/app/src/main.rs", "fn main() { app::store::x(); }\n"),
        ];

        assert_eq!(
            app_names(&with_manifest(&manifest, "pub mod store;\n", &other)),
            ["crates/app/src/main.rs:1 Ok(\"crates/app/src/store.rs\")"]
        );
    }

    #[test]
    fn a_use_that_binds_a_dependencys_name_to_itself_names_that_crate() {
        let libs = [
            "use kit::{self, Thing};\nfn f() { kit::x(); }\n",
            "use kit;\nfn f() { kit::x(); }\n",
            "pub use kit;\n",
            "use kit as kit;\n",
            "mod inner { pub use kit::{self}; }\nfn f() { inner::kit::x(); }\n",
        ];

        for lib in libs {
            let names = app_names(&workspace(lib, &[]));
            assert!(
                names.contains(&"crates/app/src/lib.rs:1 Ok(\"crates/kit\")".to_owned()),
                "{lib}: {names:?}"
            );
        }
    }

    #[test]
    fn a_dependencys_name_a_blocks_use_binds_into_the_crate_names_where_that_use_goes() {
        let lib = "mod other;\nfn f() {\n    use crate::other::kit;\n    kit::x();\n}\n";
        let other = [("crates/app/src/other.rs", "pub mod kit { pub fn x() {} }\n")];

        assert_eq!(
            app_names(&workspace(lib, &other)),
            [
                "crates/app/src/lib.rs:3 Ok(\"crates/app/src/other.rs\")",
                "crates/app/src/lib.rs:4 Ok(\"crates/app/src/other.rs\")",
            ]
        );
    }

    #[test]
    fn an_extern_crate_names_its_crate_at_its_line() {
        let lib = "fn f() {}\nextern crate kit as k;\nfn g() { k::x(); }\n";

        assert_eq!(
            app_names(&workspace(lib, &[])),
            [
                "crates/app/src/lib.rs:2 Ok(\"crates/kit\")",
                "crates/app/src/lib.rs:3 Ok(\"crates/kit\")",
            ]
        );
    }

    #[test]
    fn a_path_a_target_leads_with_its_packages_library_name_goes_into_that_library() {
        let other = [
            ("crates/app/src/store.rs", "pub fn x() {}\n"),
            ("crates/app/src/main.rs", "fn main() { app::store::x(); }\n"),
            ("crates/app/benches/speed.rs", "use app::store::x;\n"),
        ];

        assert_eq!(
            app_names(&workspace("pub mod store;\n", &other)),
            [
                "crates/app/benches/speed.rs:1 Ok(\"crates/app/src/store.rs\")",
                "crates/app/src/main.rs:1 Ok(\"crates/app/src/store.rs\")",
            ]
        );
    }

    #[test]
    fn a_path_names_the_file_of_the_module_its_steps_reach_before_a_re_export_is_followed() {
        let files = [
            ("Cargo.toml", "[package]\nedition = \"2021\"\n"),
            (
                "src/lib.rs",
                "mod model;\nmod store;\nmod user;\npub(crate) use store::Store;\n",
            ),
            ("src/model.rs", "pub struct Anchor;\n"),
            (
                "src/store/mod.rs",
                "mod format;\npub(crate) use format::Store;\npub use crate::model::*;\n",
            ),
            ("src/store/format.rs", "pub struct Store;\n"),
            (
                "src/user.rs",
                "use crate::Store;\nuse crate::store::Anchor;\n\
                 fn f() {\n    crate::store::format::Store;\n    crate::store::Missing::x();\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/lib.rs:4 src/store/mod.rs",
                "src/store/mod.rs:2 src/store/format.rs",
                "src/store/mod.rs:3 src/model.rs",
                "src/user.rs:1 src/lib.rs",
                "src/user.rs:2 src/store/mod.rs",
                "src/user.rs:4 src/store/format.rs",
                "src/user.rs:5 src/store/mod.rs",
            ]
        );
        assert_eq!(
            imports_of(&files),
            [
                "src/lib.rs -> src/store/format.rs 0 re-exports 1",
                "src/store/mod.rs -> src/model.rs 0 re-exports 1",
                "src/store/mod.rs -> src/store/format.rs 0 re-exports 1",
                "src/user.rs -> ? 2",
                "src/user.rs -> src/store/format.rs 2",
            ]
        );
    }

    #[test]
    fn a_binding_of_the_importing_file_is_followed_and_one_of_another_file_is_its_node() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod api;\nmod store;\nmod user;\nmod other;\n",
            ),
            ("src/api/mod.rs", "pub mod deep;\n"),
            ("src/api/deep.rs", "pub struct X;\n"),
            ("src/store/mod.rs", "pub mod format;\n"),
            ("src/store/format.rs", "pub struct X;\n"),
            (
                "src/user.rs",
                "use crate as c;\nuse crate::api;\npub use crate::store as s;\n\
                 fn f() {\n    c::store::format::X;\n    api::deep::X;\n    s::format::X;\n}\n",
            ),
            ("src/other.rs", "fn f() { crate::user::s::format::X; }\n"),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/other.rs:1 src/user.rs",
                "src/user.rs:1 src/lib.rs",
                "src/user.rs:2 src/api/mod.rs",
                "src/user.rs:3 src/store/mod.rs",
                "src/user.rs:5 src/store/format.rs",
                "src/user.rs:6 src/api/deep.rs",
                "src/user.rs:7 src/store/format.rs",
            ]
        );
    }

    #[test]
    fn a_last_segment_both_a_module_and_an_item_names_the_module_above_and_a_glob_the_child() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod index;\nmod dispatch;\nmod user;\npub(crate) use dispatch::index;\n",
            ),
            ("src/dispatch.rs", "pub fn index() {}\n"),
            ("src/index.rs", "pub struct Thing;\n"),
            (
                "src/user.rs",
                "use crate::index::*;\nfn f() {\n    crate::index();\n    crate::index::Thing;\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/lib.rs:4 src/dispatch.rs",
                "src/user.rs:1 src/index.rs",
                "src/user.rs:3 src/lib.rs",
                "src/user.rs:4 src/index.rs",
            ]
        );
    }

    /// A crate whose module `m` two files hold, `cfg` twins: `m.rs`
    /// holding `m`, `twin.rs` holding `twin`, and `user.rs` its path.
    fn twins<'f>(m: &'f str, twin: &'f str, user: &'f str) -> [(&'f str, &'f str); 6] {
        [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "#[cfg(unix)]\nmod m;\n#[cfg(not(unix))]\n#[path = \"twin.rs\"]\nmod m;\n\
                 mod user;\nmod cli;\n",
            ),
            ("src/m.rs", m),
            ("src/twin.rs", twin),
            ("src/cli.rs", "pub struct A;\n"),
            ("src/user.rs", user),
        ]
    }

    #[test]
    fn a_name_one_file_of_a_module_defines_and_another_binds_names_one_of_the_two() {
        let files = twins(
            "pub struct A;\n",
            "pub use crate::cli::A;\n",
            "fn f() {\n    crate::m::A;\n}\n",
        );

        assert!(named_of(&files).contains(&"src/user.rs:2 src/m.rs or src/twin.rs".to_owned()));
    }

    #[test]
    fn a_module_two_files_hold_names_the_one_that_defines_the_name() {
        let files = twins("pub struct A;\n", "\n", "fn f() {\n    crate::m::A;\n}\n");

        assert!(named_of(&files).contains(&"src/user.rs:2 src/m.rs".to_owned()));
    }

    #[test]
    fn a_name_only_the_other_file_of_a_module_binds_is_unknown_in_this_one() {
        let files = twins(
            "fn f() {\n    kit::x();\n}\n",
            "use crate::cli as kit;\n",
            "\n",
        );

        assert!(named_of(&files).contains(&"src/m.rs:2 ?".to_owned()));
    }

    #[test]
    fn a_type_only_the_other_file_of_a_module_defines_is_unknown_in_this_one() {
        let files = twins("fn f() {\n    kit::x();\n}\n", "pub struct kit;\n", "\n");

        assert!(named_of(&files).contains(&"src/m.rs:2 ?".to_owned()));
    }

    #[test]
    fn a_name_each_file_of_a_module_binds_is_read_in_the_path_s_own_file_alone() {
        let files = twins(
            "use crate::cli as kit;\nfn f() {\n    kit::x();\n}\n",
            "use crate::user as kit;\n",
            "\n",
        );

        assert!(named_of(&files).contains(&"src/m.rs:3 src/cli.rs".to_owned()));
    }

    #[test]
    fn a_name_neither_file_of_a_module_holds_names_one_of_the_two() {
        let files = twins("\n", "\n", "fn f() {\n    crate::m::C;\n}\n");

        assert!(named_of(&files).contains(&"src/user.rs:2 src/m.rs or src/twin.rs".to_owned()));
    }

    #[test]
    fn a_name_only_another_target_sharing_the_root_defines_is_not_seen() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod user;\n"),
            ("src/main.rs", "fn main() {}\npub struct B;\n"),
            ("src/user.rs", "fn f() {\n    crate::B;\n}\n"),
        ];

        assert_eq!(named_of(&files), ["src/user.rs:2 src/lib.rs"]);
    }

    #[test]
    fn a_path_only_a_macro_may_bind_anew_is_read_as_written() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod x;\nmod user;\nfn e() { m!(); { x::g(); } }\n",
            ),
            ("src/x.rs", "pub fn g() {}\n"),
            (
                "src/user.rs",
                "use crate::x as y;\nfn a() { m!(); y::g(); }\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/lib.rs:3 src/x.rs",
                "src/user.rs:1 src/x.rs",
                "src/user.rs:2 src/x.rs",
            ]
        );
    }

    #[test]
    fn a_child_modules_name_an_item_or_a_generic_parameter_binds_anew_names_its_own_file() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod x;\nfn f<x>() { x::g(); }\nfn h() { mod x {} x::g(); }\n",
            ),
            ("src/x.rs", "pub fn g() {}\n"),
        ];

        assert_eq!(
            named_of(&files),
            ["src/lib.rs:2 src/lib.rs", "src/lib.rs:3 src/lib.rs"]
        );
    }

    #[test]
    fn a_path_led_by_a_name_a_blocks_use_binds_names_where_that_use_goes_on() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod x;\nmod store;\nmod user;\n"),
            ("src/x.rs", "pub fn g() {}\n"),
            ("src/store.rs", "pub mod format;\n"),
            ("src/store/format.rs", "pub struct X;\n"),
            (
                "src/user.rs",
                "use crate::x as y;\n\
                 fn a() {\n    use crate as c;\n    c::store::format::X;\n}\n\
                 fn b() {\n    use crate::store;\n    store::format::X;\n}\n\
                 fn d() {\n    use crate::store as y;\n    { y::format::X; }\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/user.rs:1 src/x.rs",
                "src/user.rs:3 src/lib.rs",
                "src/user.rs:4 src/store/format.rs",
                "src/user.rs:7 src/store.rs",
                "src/user.rs:8 src/store/format.rs",
                "src/user.rs:11 src/store.rs",
                "src/user.rs:12 src/store/format.rs",
            ]
        );
    }

    #[test]
    fn a_path_led_by_a_name_a_glob_of_its_module_brings_names_where_the_globs_target_goes_on() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod store;\nmod tools;\nmod b;\nmod c;\n"),
            ("src/store.rs", "pub mod format;\n"),
            ("src/store/format.rs", "pub struct X;\n"),
            ("src/tools/mod.rs", "mod x;\nmod child;\n"),
            ("src/tools/child.rs", "pub mod deep;\n"),
            ("src/tools/child/deep.rs", "pub struct Z;\n"),
            (
                "src/tools/x.rs",
                "use super::*;\nfn f() { child::deep::Z; }\n",
            ),
            ("src/b.rs", "use crate::store::*;\nfn f() { format::X; }\n"),
            ("src/c.rs", "use crate::*;\nfn f() { store::format::X; }\n"),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/b.rs:1 src/store.rs",
                "src/b.rs:2 src/store/format.rs",
                "src/c.rs:1 src/lib.rs",
                "src/c.rs:2 src/store/format.rs",
                "src/tools/x.rs:1 src/tools/mod.rs",
                "src/tools/x.rs:2 src/tools/child/deep.rs",
            ]
        );
    }

    #[test]
    fn a_name_two_globs_bring_or_an_opaque_target_may_bring_is_unknown() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod a;\nmod b;\nmod made;\nmod two;\nmod one;\n",
            ),
            ("src/a.rs", "pub mod x;\n"),
            ("src/a/x.rs", "pub struct Y;\n"),
            ("src/b.rs", "pub mod x;\n"),
            ("src/b/x.rs", "pub struct Y;\n"),
            ("src/made.rs", "make!();\n"),
            (
                "src/two.rs",
                "use crate::a::*;\nuse crate::b::*;\nfn f() { x::Y; }\n",
            ),
            ("src/one.rs", "use crate::made::*;\nfn f() { x::Y; }\n"),
        ];
        assert_eq!(
            named_of(&files),
            [
                "src/one.rs:1 src/made.rs",
                "src/one.rs:2 ?",
                "src/two.rs:1 src/a.rs",
                "src/two.rs:2 src/b.rs",
                "src/two.rs:3 ?",
            ]
        );
    }

    #[test]
    fn a_child_module_the_module_above_holds_as_nothing_else_is_named_by_a_path_ending_at_it() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod store;\nmod p;\nmod b;\npub use p::*;\nsome_macro!();\n",
            ),
            ("src/store.rs", "pub struct X;\n"),
            ("src/p.rs", "pub struct P;\n"),
            (
                "src/b.rs",
                "pub use crate::store;\npub(crate) use crate::store as s2;\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/b.rs:1 src/store.rs",
                "src/b.rs:2 src/store.rs",
                "src/lib.rs:4 src/p.rs",
            ]
        );
    }

    #[test]
    fn a_module_declared_where_no_file_of_the_tree_holds_it_is_an_unknown_named_node() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "#[path = \"../../outside/gen.rs\"]\npub mod gen;\n\
                 pub mod missing;\npub mod twice;\nmod b;\n",
            ),
            ("src/twice.rs", "pub struct X;\n"),
            ("src/twice/mod.rs", "pub struct X;\n"),
            (
                "src/b.rs",
                "fn f() {\n    crate::gen::X;\n    crate::missing::X;\n    crate::twice::X;\n}\n",
            ),
        ];

        assert_eq!(
            named_of(&files),
            ["src/b.rs:2 ?", "src/b.rs:3 ?", "src/b.rs:4 ?"]
        );
    }

    #[test]
    fn a_named_node_is_unknown_only_where_the_resolver_cannot_tell_it() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            (
                "src/lib.rs",
                "mod made;\nmod glob;\nmod model;\nmod cycle;\nmod user;\n\
                 fn f() { super::above(); }\n",
            ),
            (
                "src/made.rs",
                "macro_rules! make { ($n:ident) => { pub struct $n; } }\nmake!(Made);\n",
            ),
            ("src/glob.rs", "pub use crate::model::*;\n"),
            ("src/model.rs", "pub struct Anchor;\n"),
            (
                "src/cycle.rs",
                "pub use self::b as c;\npub use self::c as b;\nfn f() { c::x(); }\n",
            ),
            (
                "src/user.rs",
                "fn f() {\n    crate::made::Made;\n    crate::glob::Anchor;\n    \
                 crate::cycle::c;\n}\n\
                 macro_rules! m { ($m:ident) => { crate::$m::g() }; }\n",
            ),
            ("src/stray.rs", "use crate::model::Anchor;\n"),
        ];

        assert_eq!(
            named_of(&files),
            [
                "src/cycle.rs:1 ?",
                "src/cycle.rs:2 ?",
                "src/cycle.rs:3 ?",
                "src/glob.rs:1 src/model.rs",
                "src/lib.rs:6 ?",
                "src/stray.rs:1 ?",
                "src/user.rs:2 src/made.rs",
                "src/user.rs:3 src/glob.rs",
                "src/user.rs:4 src/cycle.rs",
                "src/user.rs:6 ?",
            ]
        );
    }
}
