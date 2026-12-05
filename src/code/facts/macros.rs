//! The `macro_rules!` macros of a tree's crates, by name, and what an
//! invocation of one names ([`Macros`]). A crate is a root its modules are
//! keyed by (`modules.rs`): a target's root file, or for an edge the
//! directory of its root.
//!
//! A macro invoked by its name alone is found by textual scope: where its
//! `macro_rules!` stands among the crate's `mod`s and their `#[macro_use]`.
//! Within one file that order is read exactly, and a macro of the file
//! that reaches the invocation leaves it out of the index
//! (`parse/rust/invocations.rs`); across files it is not. The invocation
//! names the one other file of its crates that defines a macro of the
//! name, an edge too many where the scope finds another, and one of them
//! where several files do, which an edge leaves unresolved. A name no file
//! of the crate defines, a macro of `std` or of another crate, names
//! nothing. Where the crate declares a `#[macro_use]` module whose file
//! the walk did not take or the index refused, any macro may come from
//! it, and every such invocation is unknown.
//!
//! A path's last segment before its `!` is read in the macro namespace
//! (`index::Import::invoked`), its other segments as any path's: in a
//! crate's root module, the file whose `#[macro_export]` macro of the name
//! puts it there, or one of them where several files do; else a `use` of
//! the name, read as any path's (`pub(crate) use name;` beside its
//! `macro_rules!`). A module, a type or a function of the name is none. A
//! definition in test code, or in a file the tree makes test code whole,
//! is none, as code outside test code cannot invoke it.

use std::collections::{BTreeMap, BTreeSet};

use super::code_facts::CodeFacts;
use super::crates::Files;
use super::entry::Entry;
use super::imports::{At, Candidates, Naming, Position, Resolver};
use super::modules::{ModuleKey, Modules};
use super::places::{ModulePath, ModulePaths};
use crate::code::index::{
    Before, DefinitionKind, FileIndex, Import, Invocation, Role, ScopeId, Segment, Visibility,
};

/// The macros the files of a tree's crates define outside test code.
#[derive(Debug)]
pub(super) struct Macros<'i> {
    /// The crates of each file that holds a module as its own: the roots
    /// of those modules.
    crates: BTreeMap<&'i str, BTreeSet<&'i str>>,
    /// The files that define a macro, by the root of their crate and its
    /// name, each with whether `#[macro_export]` exports one of them.
    defined: BTreeMap<(&'i str, &'i str), BTreeMap<&'i str, bool>>,
    /// The crates, by root, that declare a module `#[macro_use]` marks
    /// outside test code whose file the walk or the index did not read.
    unseen: BTreeSet<&'i str>,
}

/// What a macro invoked by its name alone names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Invoked<'i> {
    /// No file of its crates defines a macro of the name: one of `std` or
    /// of another crate.
    Nothing,
    /// The files of its crates that define one, sorted, one at least.
    Defined(Vec<&'i str>),
    /// A module file of its crates that `#[macro_use]` marks may define
    /// one, which the walk or the index did not read.
    Unseen,
}

impl<'i> Macros<'i> {
    /// The macros of the files that hold a module of `modules` as their
    /// own, at `paths`, read from their indexes in `files`, `facts` giving
    /// the role the tree gives a file and whether its index was read: one
    /// pass over each such file's definitions and module files.
    pub(super) fn of(
        modules: &Modules<'i>,
        paths: &ModulePaths<'i>,
        files: &Files<'i>,
        facts: &CodeFacts,
    ) -> Self {
        let mut macros = Self {
            crates: BTreeMap::new(),
            defined: BTreeMap::new(),
            unseen: BTreeSet::new(),
        };
        for (&(root, path), holders) in &modules.holders {
            for &(file, scope) in holders {
                if scope.is_none() {
                    macros.crates.entry(file).or_default().insert(root);
                }
                let Some((_, index)) = files.get(file) else {
                    continue;
                };
                if facts.file_role(file) == Role::Test {
                    continue;
                }
                if scope.is_none() {
                    macros.add_definitions(root, file, index);
                }
                let mut declared = macro_use_modules(index, scope);
                if declared.any(|name| !is_read_module(modules, paths, (root, path), name, facts)) {
                    macros.unseen.insert(root);
                }
            }
        }
        macros
    }

    /// Add the macros outside test code `index`, of `file`, defines, to
    /// the crate at `root`.
    fn add_definitions(&mut self, root: &'i str, file: &'i str, index: &'i FileIndex) {
        let macros = index.definitions.iter().filter(|definition| {
            definition.kind == DefinitionKind::Macro && definition.role == Role::Code
        });
        for definition in macros {
            let scope = index.scopes.get(definition.scope.at());
            let Some([Segment::Name(name)]) = scope.map(|scope| scope.name.as_slice()) else {
                continue;
            };
            let exported = definition.visibility == Some(Visibility::Public);
            let files = self.defined.entry((root, name.as_str())).or_default();
            *files.entry(file).or_default() |= exported;
        }
    }

    /// What `file` names by invoking a macro by its name alone, `name`,
    /// which no macro of its own shadows: unseen where a crate of its
    /// holds an unread `#[macro_use]` module, else the other files of its
    /// crates that define a macro of the name.
    pub(super) fn invoked(&self, file: &str, name: &'i str) -> Invoked<'i> {
        let roots = self.crates.get(file).into_iter().flatten();
        if roots.clone().any(|root| self.unseen.contains(root)) {
            return Invoked::Unseen;
        }
        let defined = roots.filter_map(|&root| self.defined.get(&(root, name)));
        let files = defined.flat_map(BTreeMap::keys).copied();
        // A macro of its own file the invocation sees, the index read
        // exactly; one it does not see is in scope of none of its text.
        let files: BTreeSet<&'i str> = files.filter(|defined| *defined != file).collect();
        match files.is_empty() {
            true => Invoked::Nothing,
            false => Invoked::Defined(files.into_iter().collect()),
        }
    }

    /// The files whose macro `name` names in the root module of the crate
    /// of `root`, where `#[macro_export]` puts it: those that export a
    /// macro of the name, sorted; one of them where several do, and none
    /// where none does.
    pub(super) fn exported(&self, root: &'i str, name: &'i str) -> Vec<&'i str> {
        let defined = self.defined.get(&(root, name)).into_iter().flatten();
        let exported = defined.filter(|(_, exported)| **exported);
        exported.map(|(file, _)| *file).collect()
    }
}

/// The name of each module `index` declares `#[macro_use]` outside test
/// code, in a file of its own, standing in the module of `scope`, `None`
/// for the file's own.
fn macro_use_modules(index: &FileIndex, scope: Option<ScopeId>) -> impl Iterator<Item = &str> {
    let declared = index.rust.module_files.iter();
    let declared = declared.filter(|module| module.macro_use && module.role == Role::Code);
    declared.filter_map(move |module| {
        let declared = index.scopes.get(module.scope.at())?;
        match declared.name.as_slice() {
            [Segment::Name(name)] if declared.parent == scope => Some(name.as_str()),
            _ => None,
        }
    })
}

/// Whether a file the index read holds the child `name` of `module`, one
/// a build of the code holds: of `cfg` twins, a test's alone is none.
fn is_read_module(
    modules: &Modules<'_>,
    paths: &ModulePaths<'_>,
    (root, path): ModuleKey<'_>,
    name: &str,
    facts: &CodeFacts,
) -> bool {
    let child = paths.find(path, name);
    let holders = child.and_then(|child| modules.holders.get(&(root, child)));
    let built = |file: &str| is_read(facts, file) && facts.file_role(file) == Role::Code;
    holders.is_some_and(|holders| holders.iter().any(|(file, _)| built(file)))
}

/// Whether the index read the walked file at `file`.
fn is_read(facts: &CodeFacts, file: &str) -> bool {
    match facts.entries.get(file) {
        Some(Entry::File { index, .. }) => index.is_ok(),
        Some(Entry::Directory | Entry::Unindexed | Entry::Unreached) | None => false,
    }
}

impl<'i> Resolver<'_, 'i> {
    /// The file of the edge `invocation`, a macro `file` invokes by name
    /// alone, is one of: the one file of its crates that defines the
    /// macro, `Some(None)` where several may (`Macros::invoked`); `None`
    /// where none does, which no edge holds.
    pub(super) fn invoked_target(
        &self,
        file: &str,
        invocation: &'i Invocation,
    ) -> Option<Option<&'i str>> {
        match self.names.macros.invoked(file, &invocation.name) {
            Invoked::Nothing => None,
            Invoked::Defined(files) => match files.as_slice() {
                [to] => Some(Some(*to)),
                // None, which `invoked` never gives, or several.
                [] | [_, _, ..] => Some(None),
            },
            Invoked::Unseen => Some(None),
        }
    }

    /// What `import`, an import of `file`, reaches: where a macro is
    /// invoked by it, its last segment is read in the macro namespace
    /// ([`Resolver::macro_step`]), every other step as any path's.
    pub(super) fn reach_import(&mut self, file: &'i str, import: &Import) -> At<'i> {
        let steps = self.files.get(file).map(|(_, index)| &index.rust.steps);
        let before = match steps.and_then(|steps| steps.get(import.last)) {
            Some(last) if import.invoked => match last.before {
                Before::Step(before) => Some((before, last.segment.as_str())),
                Before::Start(_) => None,
            },
            Some(_) | None => None,
        };
        let Some((before, segment)) = before else {
            return self.reach((file, import.last));
        };
        let at = self.reach((file, before));
        let (Position::Module(module) | Position::ModuleOrItem { child: module, .. }) = at.position
        else {
            return at;
        };
        let Some((position, own)) = self.macro_step(module, segment) else {
            return self.reach((file, import.last));
        };
        let naming = match at.naming {
            Naming::Open => own,
            naming
            @ (Naming::File(_) | Naming::Outward(_) | Naming::OneOf(_) | Naming::Unknown) => naming,
        };
        At { position, naming }
    }

    /// Where `segment`, a macro's name, goes in `module`, and what it
    /// names: where a `#[macro_export]` macro of the name puts it
    /// ([`Resolver::exported_step`]). `None` where a `use` of a file of
    /// `module` binds the name, which the path reads as any path's. Else
    /// what a path that ends in `module` names: a module, a type or a
    /// function of the name is no macro.
    fn macro_step(
        &self,
        module: ModuleKey<'i>,
        segment: &'i str,
    ) -> Option<(Position<'i>, Naming<'i>)> {
        if let Some(exported) = self.exported_step(module, segment) {
            return Some(exported);
        }
        let used = &self.names.used;
        let mut holders = self.holders_of(module).iter();
        match holders.any(|&(file, scope)| used.contains(&(file, scope, segment))) {
            true => None,
            false => Some((Position::Unresolved, self.naming_of(module))),
        }
    }

    /// Where `segment` goes in `module` where `module` is a crate's root
    /// and `#[macro_export]` puts a macro of the name there, and what it
    /// names: the file that defines the macro, or one of them
    /// (`Macros::exported`).
    pub(super) fn exported_step(
        &self,
        module: ModuleKey<'i>,
        segment: &'i str,
    ) -> Option<(Position<'i>, Naming<'i>)> {
        let (root, path) = module;
        if path != ModulePath::ROOT {
            return None;
        }
        match self.names.macros.exported(root, segment).as_slice() {
            [] => None,
            [file] => Some((Position::Item { file, types: false }, Naming::File(file))),
            [_, _, ..] => {
                let candidates = Candidates::Exported {
                    root,
                    name: segment,
                };
                Some((Position::Unresolved, Naming::OneOf(candidates)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::entry::Entry;
    use super::super::tree::CodeTree;
    use crate::code::FileFault;
    use crate::code::index::{FileKind, IndexFault};
    use crate::code::testing::facts;

    /// A crate whose root declares `b` with `#[macro_use]`, then `a`, `c`
    /// and, as test code, `t`, the texts of `src/a.rs`, `src/b.rs`,
    /// `src/c.rs` and `src/t.rs` in that order.
    fn crate_of([a, b, c, t]: [&str; 4]) -> Vec<(&str, &str)> {
        vec![
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            (
                "src/lib.rs",
                "#[macro_use]\nmod b;\nmod a;\nmod c;\n#[cfg(test)]\nmod t;\n",
            ),
            ("src/a.rs", a),
            ("src/b.rs", b),
            ("src/c.rs", c),
            ("src/t.rs", t),
        ]
    }

    /// What the non-test code of each Rust file of `files` names: its
    /// file and line, and the node named, the files it may name or why it
    /// is unknown.
    fn names(files: &[(&str, &str)]) -> Vec<String> {
        names_with(files, &[])
    }

    /// What `names` gives, the entries of `other` taking the place of
    /// the files' own.
    fn names_with(files: &[(&str, &str)], other: &[(&str, Entry)]) -> Vec<String> {
        let facts = facts(files, other);
        let tree = CodeTree::of(&facts, []);
        let names = tree.names();
        let written = names.written.iter().flat_map(|(file, names)| {
            let names = names.iter();
            names.map(move |name| format!("{file}:{} {:?}", name.line, name.node))
        });
        written.filter(|name| name.starts_with("src/")).collect()
    }

    /// The edges of each file of `files`, as the tree spells them.
    fn edges(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        CodeTree::of(&facts, []).spelled_imports()
    }

    const DEFINES: &str = "macro_rules! mm {\n    () => {};\n}\n";

    const EXPORTS: &str = "#[macro_export]\nmacro_rules! mm {\n    () => {};\n}\n";

    const INVOKES: &str = "pub fn f() {\n    mm!();\n}\n";

    const INVOKES_BY_PATH: &str = "pub fn f() {\n    crate::mm!();\n}\n";

    const NONE: &str = "\n";

    #[test]
    fn a_bare_invocation_of_a_macro_one_file_of_the_crate_defines_names_that_file() {
        let files = crate_of([INVOKES, DEFINES, NONE, NONE]);

        assert_eq!(names(&files), ["src/a.rs:2 Node(\"src/b.rs\")"]);
        assert_eq!(edges(&files), ["src/a.rs -> src/b.rs 1"]);
    }

    #[test]
    fn a_path_into_the_crate_root_to_an_exported_macro_names_the_file_that_defines_it() {
        let nested = "macro_rules! nn {\n    () => {\n        $crate::mm!()\n    };\n}\n";
        let files = crate_of([INVOKES_BY_PATH, EXPORTS, nested, NONE]);

        assert_eq!(
            names(&files),
            [
                "src/a.rs:2 Node(\"src/b.rs\")",
                "src/c.rs:3 Node(\"src/b.rs\")"
            ]
        );
        assert_eq!(
            edges(&files),
            ["src/a.rs -> src/b.rs 1", "src/c.rs -> src/b.rs 1"]
        );
    }

    #[test]
    fn a_macro_several_files_of_the_crate_define_names_one_of_them_by_name_or_by_path() {
        for (defines, invokes, spelled) in [
            (DEFINES, INVOKES, "mm!"),
            (EXPORTS, INVOKES_BY_PATH, "crate::mm"),
        ] {
            let files = crate_of([invokes, defines, defines, NONE]);

            let one_of = format!(
                "src/a.rs:2 OneOf {{ files: [\"src/b.rs\", \"src/c.rs\"], spelled: \"{spelled}\" }}"
            );
            assert_eq!(names(&files), [one_of], "{invokes}");
            assert_eq!(edges(&files), ["src/a.rs -> ? 1"], "{invokes}");
        }
    }

    #[test]
    fn a_macro_no_file_of_the_crate_defines_names_nothing() {
        let invokes = "pub fn f() {\n    println!();\n    vec![0];\n}\n";
        let files = crate_of([invokes, DEFINES, NONE, NONE]);

        assert_eq!(names(&files), [""; 0]);
        assert_eq!(edges(&files), [""; 0]);
    }

    #[test]
    fn a_macro_test_code_defines_is_none_an_invocation_names() {
        let in_tests =
            "#[cfg(test)]\nmod tests {\n    macro_rules! mm {\n        () => {};\n    }\n}\n";
        let files = crate_of([INVOKES, DEFINES, in_tests, DEFINES]);

        assert_eq!(names(&files), ["src/a.rs:2 Node(\"src/b.rs\")"]);
    }

    #[test]
    fn a_macros_path_names_the_macro_of_its_name_and_never_a_module_or_function() {
        let root = "pub mod mm;\nmod b;\nmod a;\npub fn nn() {}\n";
        let exports = "#[macro_export]\nmacro_rules! mm {\n    () => {};\n}\n\
             #[macro_export]\nmacro_rules! nn {\n    () => {};\n}\n";
        let invokes = "pub fn f() {\n    crate::mm!();\n    crate::nn!();\n}\n";
        let files = [
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", root),
            ("src/a.rs", invokes),
            ("src/b.rs", exports),
            ("src/mm.rs", "pub fn x() {}\n"),
        ];

        assert_eq!(
            names(&files),
            [
                "src/a.rs:2 Node(\"src/b.rs\")",
                "src/a.rs:3 Node(\"src/b.rs\")"
            ]
        );
        assert_eq!(edges(&files), ["src/a.rs -> src/b.rs 2"]);
    }

    #[test]
    fn a_macros_path_through_a_use_that_binds_it_names_the_file_of_that_use() {
        let root = "#[macro_use]\nmod b;\nmod a;\nmod c;\npub(crate) use mm;\n";
        let binds = "macro_rules! nn {\n    () => {};\n}\npub(crate) use nn;\n";
        let invokes = "pub fn f() {\n    crate::mm!();\n    crate::c::nn!();\n}\n";
        let files = [
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", root),
            ("src/a.rs", invokes),
            ("src/b.rs", DEFINES),
            ("src/c.rs", binds),
        ];

        assert_eq!(
            names(&files),
            [
                "src/a.rs:2 Node(\"src/lib.rs\")",
                "src/a.rs:3 Node(\"src/c.rs\")"
            ]
        );
    }

    #[test]
    fn a_macro_use_module_the_walk_or_the_index_did_not_read_leaves_every_bare_invocation_unknown()
    {
        let root = "#[macro_use]\nmod gen;\n#[macro_use]\nmod b;\nmod a;\n";
        let invokes = "pub fn f() {\n    mm!();\n    vec![0];\n}\n";
        let unknown = |name: &str, line: usize| {
            format!("src/a.rs:{line} Unknown {{ cause: UnknownName, spelled: \"{name}!\" }}")
        };
        let files = [
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", root),
            ("src/a.rs", invokes),
            ("src/b.rs", DEFINES),
            ("src/gen.rs", DEFINES),
        ];
        let refused = Entry::File {
            kind: FileKind::Rust,
            lines: None,
            index: Err(FileFault::Index(IndexFault::TooLarge { bytes: 1, max: 0 })),
        };
        let unwalked = &files[..4];

        assert_eq!(names(unwalked), [unknown("mm", 2), unknown("vec", 3)]);
        assert_eq!(
            names_with(&files, &[("src/gen.rs", refused)]),
            [unknown("mm", 2), unknown("vec", 3)]
        );
        assert_eq!(
            names(&files),
            ["src/a.rs:2 OneOf { files: [\"src/b.rs\", \"src/gen.rs\"], spelled: \"mm!\" }"]
        );
    }

    /// `gen`'s file is `mock.rs` under `test` alone, and its own, which
    /// every other build holds, is unread: the twin a test builds stands
    /// in for it nowhere.
    #[test]
    fn a_macro_use_module_whose_file_but_a_test_s_twin_is_unread_leaves_a_bare_invocation_unknown()
    {
        let root = "#[macro_use]\n#[cfg_attr(test, path = \"mock.rs\")]\nmod gen;\nmod a;\n";
        let files = [
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", root),
            ("src/a.rs", "pub fn f() {\n    mm!();\n}\n"),
            ("src/gen.rs", DEFINES),
            ("src/mock.rs", DEFINES),
        ];
        let refused = Entry::File {
            kind: FileKind::Rust,
            lines: None,
            index: Err(FileFault::Index(IndexFault::TooLarge { bytes: 1, max: 0 })),
        };
        let other = [("src/gen.rs", refused)];
        let facts = facts(&files, &other);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(
            names_with(&files, &other),
            ["src/a.rs:2 Unknown { cause: UnknownName, spelled: \"mm!\" }"]
        );
        assert!(
            tree.spelled_imports()
                .contains(&"src/a.rs -> ? 1".to_owned())
        );
    }

    #[test]
    fn a_bare_invocation_its_files_own_macro_does_not_reach_names_a_file_of_the_crate() {
        let hidden = "mod inner {\n    macro_rules! mm {\n        () => {};\n    }\n}\n\
             pub fn f() {\n    mm!();\n}\n";
        let files = crate_of([hidden, DEFINES, NONE, NONE]);

        assert_eq!(names(&files), ["src/a.rs:7 Node(\"src/b.rs\")"]);
    }

    #[test]
    fn a_bare_invocation_in_a_file_the_tree_makes_test_code_is_a_test_edge() {
        let files = crate_of([NONE, DEFINES, NONE, INVOKES]);

        assert_eq!(names(&files), [""; 0]);
        assert_eq!(edges(&files), ["src/t.rs -> src/b.rs 1 test"]);
    }
}
