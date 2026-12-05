//! What a crate's edition reads apart in its paths ([`FirstRead`]): the
//! first steps edition 2015 reads from the crate's root module, and those
//! a crate whose edition is unknown leaves unknown.
//!
//! In edition 2015 a `use` path is read from the crate's root module,
//! where an `extern crate` is an item: a name the root holds is that item,
//! a name it does not is read in the crates, as a dependency or a crate
//! the code goes by. So is a path led by `::`, in a `use` or in code; a
//! path in code led by a name is read as from edition 2018, from the
//! scopes it stands in. `use crate::`, `self::` and `super::` read as in
//! every edition. A crate whose edition is unknown, one that takes its
//! workspace root's where no read root states one, leaves each such first
//! step unknown, never read as either edition.

use std::collections::BTreeMap;

use super::crates::Files;
use super::imports::{Advance, At, Held, Meaning, Naming, Reader, Resolver, StepKey};
use super::modules::ModuleKey;
use super::places::{ModulePath, Place};
use crate::code::index::{Before, Edition, Import, ImportKind, Lead, ReadFrom};
use crate::code::parse::{Led, lead};

/// How a first step's edition reads it, where it reads it apart from
/// edition 2018.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FirstRead {
    /// From the crate's root module: edition 2015.
    Root,
    /// Not at all: the edition is unknown.
    Unknown,
}

/// The first steps of `files`, the walked files at `places`, that the
/// edition of their crate in `editions` reads apart: each of a `use` or
/// led by `::`, but one led by `crate`, `self` or `super`, of a crate
/// whose edition is 2015 or unknown. One pass over those crates' imports.
pub(super) fn first_reads<'i>(
    files: &Files<'i>,
    places: &BTreeMap<&'i str, Place<'i>>,
    editions: &BTreeMap<&str, Edition>,
) -> BTreeMap<StepKey<'i>, FirstRead> {
    let mut reads = BTreeMap::new();
    for (&file, (_, index)) in files {
        let Some(dir) = places.get(file).and_then(|place| place.crate_dir) else {
            continue;
        };
        let read = match editions.get(dir) {
            Some(Edition::Rust2018) => continue,
            Some(Edition::Rust2015) => FirstRead::Root,
            None => FirstRead::Unknown,
        };
        let uses = index
            .rust
            .imports
            .iter()
            .filter(|import| match import.kind {
                ImportKind::Use(_) | ImportKind::Reexport(_) => true,
                ImportKind::Code | ImportKind::ExternCrate(_) => false,
            });
        let uses = uses.map(|import| index.rust.first_of(import.last));
        let from_crates = index.rust.first_steps().iter();
        let from_crates = from_crates.filter(|first| first.from == ReadFrom::Crates);
        let firsts = uses.chain(from_crates.map(|first| first.step));
        for first in firsts {
            let Some(step) = index.rust.steps.get(first) else {
                continue;
            };
            match lead(&step.segment, (), (), |()| None) {
                Led::Name => {
                    reads.insert((file, first), read);
                }
                // `crate`, `self` or `super`, which every edition reads alike.
                Led::Module(()) | Led::AboveRoot => {}
            }
        }
    }
    reads
}

impl<'i> Resolver<'_, 'i> {
    /// How `import`, an import of `file`, leads as an edge reads it: as
    /// its index states, but where its crate's edition reads its first
    /// step apart. There it leads into the crate where the crate's root
    /// module holds its first name or a `#[macro_export]` macro puts it
    /// there, and out of it where neither, in edition 2015; it is
    /// unresolvable where the edition is unknown or the step stands in no
    /// one module.
    pub(super) fn lead_of(&self, file: &'i str, import: &Import) -> Lead {
        let Some((_, index)) = self.files.get(file) else {
            return import.lead;
        };
        let first = index.rust.first_of(import.last);
        let Some(read) = self.first_reads.get(&(file, first)) else {
            return import.lead;
        };
        let Some(step) = index.rust.steps.get(first) else {
            return Lead::Unresolvable;
        };
        let module = match step.before {
            Before::Start(scope) => self.modules.of.get(&(file, scope)),
            // A first step is a path's start: no other step comes before it.
            Before::Step(_) => None,
        };
        let (FirstRead::Root, Some(&(root, _))) = (read, module) else {
            return Lead::Unresolvable;
        };
        let segment = step.segment.as_str();
        let held = self.meaning((root, ModulePath::ROOT), segment);
        let exported = self.names.macros.exported(root, segment);
        match held {
            Meaning::Name(Held::Neither) => match exported.is_empty() {
                true => Lead::Name,
                false => Lead::Crate,
            },
            Meaning::Name(Held::Defined(_) | Held::Bound(_) | Held::BoundSeveral(_))
            | Meaning::Led(_)
            | Meaning::AboveRoot
            | Meaning::Hollow
            | Meaning::Metavariable
            | Meaning::Child(_)
            | Meaning::ModuleOrItem(_) => Lead::Crate,
        }
    }

    /// What `segment`, the first segment at the step `key`, in `module`,
    /// reaches where its crate's edition reads it as `read` says: unknown,
    /// or from the root module of `module`'s crate, as any next segment
    /// for an edge, and for a reading of names what the root holds of it,
    /// else what its globs bring, else the crates. Unknown where the step
    /// stands in no one module.
    pub(super) fn by_edition(
        &self,
        read: FirstRead,
        key: StepKey<'i>,
        module: Option<ModuleKey<'i>>,
        segment: &'i str,
    ) -> Advance<'i> {
        let (FirstRead::Root, Some((root, _))) = (read, module) else {
            return Advance::Known(At::NOWHERE);
        };
        let root = (root, ModulePath::ROOT);
        match self.reader {
            Reader::Edges => self.next(key.0, root, Naming::Open, segment),
            Reader::Names(_) => self.in_module(key, root, segment),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tree::CodeTree;
    use crate::code::testing::facts;

    /// A crate root that declares `a`, `b` and `c`.
    const LIB: &str = "pub mod a;\npub mod b;\npub mod c;\n";

    /// [`LIB`] declaring `kit` too.
    const LIB_AND_KIT: &str = "pub mod a;\npub mod b;\npub mod c;\npub mod kit;\n";

    /// A package at `dir` of `manifest`, which depends on `kit` at `kit/`,
    /// whose root is `lib`: `a.rs` is `a`, `c/d.rs` is `a` too, and `b.rs`,
    /// `kit.rs` and `c/mod.rs`, which declares `d`, define `f`.
    fn package<'f>(
        dir: &str,
        manifest: &'f str,
        lib: &'f str,
        a: &'f str,
    ) -> Vec<(String, &'f str)> {
        let files = [
            ("Cargo.toml", manifest),
            ("src/lib.rs", lib),
            ("src/a.rs", a),
            ("src/b.rs", "pub fn f() {}\n"),
            ("src/c/mod.rs", "pub mod d;\npub fn f() {}\n"),
            ("src/c/d.rs", a),
            ("src/kit.rs", "pub fn f() {}\n"),
        ];
        let mut files: Vec<(String, &str)> = files
            .into_iter()
            .map(|(path, text)| (format!("{dir}{path}"), text))
            .collect();
        files.push((
            "kit/Cargo.toml".to_owned(),
            "[package]\nname = \"kit\"\nedition = \"2018\"\n",
        ));
        files.push(("kit/src/lib.rs".to_owned(), "pub fn f() {}\n"));
        files
    }

    const EDITION_2015: &str =
        "[package]\nname = \"app\"\n[dependencies]\nkit = { path = \"kit\" }\n";

    const EDITION_2018: &str = "[package]\nname = \"app\"\nedition = \"2018\"\n\
                                [dependencies]\nkit = { path = \"kit\" }\n";

    /// What the non-test code of each `a.rs` and `c/d.rs` names, and the
    /// edges of each: its file and line and the node named or why it is
    /// unknown, then the edges as the tree spells them.
    fn read(files: &[(String, &str)]) -> (Vec<String>, Vec<String>) {
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), *text))
            .collect();
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let read = |line: &String| line.contains("src/a.rs") || line.contains("src/c/d.rs");
        let names = tree.names();
        let written = names.written.iter().flat_map(|(file, names)| {
            let names = names.iter();
            names.map(move |name| format!("{file}:{} {:?}", name.line, name.node))
        });
        let edges = tree.spelled_imports().into_iter().filter(|edge| read(edge));
        (written.filter(|name| read(name)).collect(), edges.collect())
    }

    #[test]
    fn a_use_path_of_a_2015_crate_starts_at_the_crate_root() {
        let (names, edges) = read(&package("", EDITION_2015, LIB, "use b::f;\n"));

        assert_eq!(
            names,
            [
                "src/a.rs:1 Node(\"src/b.rs\")",
                "src/c/d.rs:1 Node(\"src/b.rs\")"
            ]
        );
        assert_eq!(
            edges,
            ["src/a.rs -> src/b.rs 1", "src/c/d.rs -> src/b.rs 1"]
        );
    }

    #[test]
    fn a_use_path_of_a_2018_crate_starts_where_it_stands() {
        let (names, edges) = read(&package("", EDITION_2018, LIB, "use b::f;\n"));

        assert_eq!(names, [""; 0]);
        assert_eq!(edges, [""; 0]);
    }

    /// `kit` is a module of the root and a dependency at once, then the
    /// dependency alone; `nope` is neither.
    #[test]
    fn a_2015_use_path_names_a_root_item_before_a_dependency_and_a_dependency_else() {
        let a = "use kit::f;\nuse nope::g;\n";
        let (module, module_edges) = read(&package("", EDITION_2015, LIB_AND_KIT, a));
        let (dependency, dependency_edges) = read(&package("", EDITION_2015, LIB, a));

        assert_eq!(
            module,
            [
                "src/a.rs:1 Node(\"src/kit.rs\")",
                "src/c/d.rs:1 Node(\"src/kit.rs\")"
            ]
        );
        assert_eq!(
            module_edges,
            ["src/a.rs -> src/kit.rs 1", "src/c/d.rs -> src/kit.rs 1"]
        );
        assert_eq!(
            dependency,
            ["src/a.rs:1 Node(\"kit\")", "src/c/d.rs:1 Node(\"kit\")"]
        );
        assert_eq!(dependency_edges, [""; 0]);
    }

    /// A path in code led by a name starts where it stands in every
    /// edition, and one led by `::` at the crate root in edition 2015 and
    /// in the crates from 2018.
    #[test]
    fn a_path_in_code_starts_where_it_stands_and_one_led_by_colons_at_the_root_in_2015() {
        let a = "pub fn g() {\n    b::f();\n    ::b::f();\n}\nuse ::b::f;\n";
        let (names_2015, _) = read(&package("", EDITION_2015, LIB, a));
        let (names_2018, _) = read(&package("", EDITION_2018, LIB, a));

        assert_eq!(
            names_2015,
            [
                "src/a.rs:3 Node(\"src/b.rs\")",
                "src/a.rs:5 Node(\"src/b.rs\")",
                "src/c/d.rs:3 Node(\"src/b.rs\")",
                "src/c/d.rs:5 Node(\"src/b.rs\")",
            ]
        );
        assert_eq!(names_2018, [""; 0]);
    }

    #[test]
    fn a_use_path_led_by_crate_self_or_super_reads_alike_in_2015() {
        let a = "use crate::b::f;\nuse self::super::c::f as g;\n";
        let (names, _) = read(&package("", EDITION_2015, LIB, a));

        assert_eq!(
            names,
            [
                "src/a.rs:1 Node(\"src/b.rs\")",
                "src/a.rs:2 Node(\"src/c/mod.rs\")",
                "src/c/d.rs:1 Node(\"src/b.rs\")",
                "src/c/d.rs:2 Node(\"src/c/mod.rs\")",
            ]
        );
    }

    /// A member that takes its workspace's edition: 2015 as the root
    /// states it, then unknown where the root states none.
    #[test]
    fn a_crate_that_takes_its_workspace_s_edition_reads_it_and_is_unknown_without_one() {
        let manifest = "[package]\nname = \"app\"\nedition.workspace = true\n\
                        [dependencies]\nkit = { path = \"../kit\" }\n";
        let with_root = |root: &'static str| {
            let mut files = package("app/", manifest, LIB, "use b::f;\n");
            files.push(("Cargo.toml".to_owned(), root));
            read(&files).0
        };

        assert_eq!(
            with_root("[workspace]\n[workspace.package]\nedition = \"2015\"\n"),
            [
                "app/src/a.rs:1 Node(\"app/src/b.rs\")",
                "app/src/c/d.rs:1 Node(\"app/src/b.rs\")"
            ]
        );
        assert_eq!(
            with_root("[workspace]\n"),
            [
                "app/src/a.rs:1 Unknown { cause: UnknownName, spelled: \"b::f\" }",
                "app/src/c/d.rs:1 Unknown { cause: UnknownName, spelled: \"b::f\" }"
            ]
        );
    }

    /// `crate::facade::f` through `pub use b::f;` in 2015 and
    /// `pub use crate::b::f;` in 2018, `b` a root module: a rule judges
    /// both on the facade's file, which binds the name; an edge follows
    /// the 2018 one to `b.rs` and ends the 2015 one at the facade, as an
    /// edge reads what a `use` led by a name binds as an item of its file.
    #[test]
    fn a_re_export_led_by_a_root_module_s_name_ends_an_edge_at_its_facade_in_2015() {
        let lib = "pub mod a;\npub mod b;\npub mod c;\npub mod facade;\n";
        let a = "pub fn g() {\n    crate::facade::f();\n}\n";
        let read_with = |manifest, facade| {
            let mut files = package("", manifest, lib, a);
            files.push(("src/facade.rs".to_owned(), facade));
            read(&files)
        };
        let (names_2015, edges_2015) = read_with(EDITION_2015, "pub use b::f;\n");
        let (names_2018, edges_2018) = read_with(EDITION_2018, "pub use crate::b::f;\n");

        assert_eq!(names_2015, names_2018);
        assert_eq!(
            names_2015,
            [
                "src/a.rs:2 Node(\"src/facade.rs\")",
                "src/c/d.rs:2 Node(\"src/facade.rs\")"
            ]
        );
        assert_eq!(
            edges_2015,
            [
                "src/a.rs -> src/facade.rs 1",
                "src/c/d.rs -> src/facade.rs 1"
            ]
        );
        assert_eq!(
            edges_2018,
            ["src/a.rs -> src/b.rs 1", "src/c/d.rs -> src/b.rs 1"]
        );
    }

    #[test]
    fn an_edition_the_tool_does_not_know_reads_as_the_newest() {
        let manifest = "[package]\nname = \"app\"\nedition = \"2030\"\n";

        assert_eq!(read(&package("", manifest, LIB, "use b::f;\n")).0, [""; 0]);
    }
}
