//! The `macro_rules!` macros of a tree's crates, by name, and what an
//! invocation of one names ([`Macros`]). A crate is a root its modules are
//! keyed by (`modules.rs`): a target's root file, or for an edge the
//! directory of its root.
//!
//! A macro invoked by its name alone is found by textual scope: where its
//! `macro_rules!` stands among the crate's `mod`s and their `#[macro_use]`.
//! That order is not read. The invocation names the one file of its crate
//! that defines a macro of the name, an edge too many where the scope
//! finds another, and one of them where several files do, which an edge
//! leaves unresolved. A name no file of the crate defines, a macro of
//! `std` or of another crate, names nothing; so does a name the invoking
//! file defines itself, which its index leaves out. A path into the
//! crate's root module names the file whose `#[macro_export]` macro of the
//! name puts it there, or one of them where several files do. A
//! definition in test code, or in a file the tree makes test code whole,
//! is none, as code outside test code cannot invoke it.

use std::collections::{BTreeMap, BTreeSet};

use super::crates::Files;
use super::held::Holder;
use super::modules::ModuleKey;
use crate::code::index::{DefinitionKind, Role, Segment, Visibility};

/// The macros the files of a tree's crates define outside test code.
#[derive(Debug)]
pub(super) struct Macros<'i> {
    /// The crates of each file that holds a module as its own: the roots
    /// of those modules.
    crates: BTreeMap<&'i str, BTreeSet<&'i str>>,
    /// The files that define a macro, by the root of their crate and its
    /// name, each with whether `#[macro_export]` exports one of them.
    defined: BTreeMap<(&'i str, &'i str), BTreeMap<&'i str, bool>>,
}

impl<'i> Macros<'i> {
    /// The macros of the files that hold a module of `holders` as their
    /// own, read from their indexes in `files`, `role` giving the role the
    /// tree gives a file: one pass over each such file's definitions.
    pub(super) fn of(
        holders: &BTreeMap<ModuleKey<'i>, Vec<Holder<'i>>>,
        files: &Files<'i>,
        role: impl Fn(&str) -> Role,
    ) -> Self {
        let mut crates: BTreeMap<&'i str, BTreeSet<&'i str>> = BTreeMap::new();
        for (&(root, _), holders) in holders {
            let own = holders.iter().filter(|(_, scope)| scope.is_none());
            for &(file, _) in own {
                crates.entry(file).or_default().insert(root);
            }
        }
        let mut defined: BTreeMap<_, BTreeMap<_, bool>> = BTreeMap::new();
        for (&file, roots) in &crates {
            let Some((_, index)) = files.get(file).filter(|_| role(file) == Role::Code) else {
                continue;
            };
            let macros = index.definitions.iter().filter(|definition| {
                definition.kind == DefinitionKind::Macro && definition.role == Role::Code
            });
            for definition in macros {
                let scope = index.scopes.get(definition.scope.at());
                let Some([Segment::Name(name)]) = scope.map(|scope| scope.name.as_slice()) else {
                    continue;
                };
                let exported = definition.visibility == Some(Visibility::Public);
                for &root in roots {
                    let files = defined.entry((root, name.as_str())).or_default();
                    *files.entry(file).or_default() |= exported;
                }
            }
        }
        Self { crates, defined }
    }

    /// The files whose macro `file` invokes by its name alone, `name`:
    /// those of its crates that define a macro of the name, sorted, each
    /// once; one of them where several do, and none where none does.
    pub(super) fn invoked(&self, file: &str, name: &'i str) -> Vec<&'i str> {
        let roots = self.crates.get(file).into_iter().flatten();
        let defined = roots.filter_map(|&root| self.defined.get(&(root, name)));
        let files: BTreeSet<&'i str> = defined.flat_map(BTreeMap::keys).copied().collect();
        files.into_iter().collect()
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

#[cfg(test)]
mod tests {
    use super::super::tree::CodeTree;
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
        let facts = facts(files, &[]);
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
}
