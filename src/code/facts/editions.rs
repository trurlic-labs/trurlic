//! What a crate's edition reads apart in its paths ([`FirstRead`]): the
//! first steps edition 2015 reads from the crate's root module, and those
//! a crate whose edition is unknown leaves unknown; and how each such
//! step leads ([`leads`]), into the crate or out of it, which every
//! reading of the step takes: what a holder binds, an edge and a name.
//!
//! In edition 2015 a `use` path is read from the crate's root module,
//! wherever it stands, a module in a function included: a name the root
//! holds as an item or a module leads into the crate, one an `extern
//! crate` binds out of it to that crate, one a `use` binds as that `use`'s
//! first name leads ([`RootNames`]); a name it holds none of is read in
//! the crates, as a dependency or a crate the code goes by, but where a
//! glob of the root may bring it from the crate, where it leads nowhere an
//! edge can tell. So is a path led by `::`, in a `use` or in code; a path
//! in code led by a name is read as from edition 2018, from the scopes it
//! stands in. `use crate::`, `self::` and `super::` read as in every
//! edition. A crate whose edition is unknown, one whose manifest is
//! unread, states an edition that is no string, or takes its workspace
//! root's where no read root states one, leaves each such first step
//! unknown, never read as either edition: a name of an unknown crate.

use std::collections::{BTreeMap, BTreeSet};

use super::crates::Files;
use super::imports::{Advance, At, Held, Meaning, Naming, Reader, Resolver, StepKey};
use super::macros::Macros;
use super::modules::{ModuleKey, Modules};
use super::places::{ModulePath, Place};
use crate::code::index::{
    Before, Binds, DefinitionKind, Edition, FileIndex, Import, ImportKind, Lead, ReadFrom, Segment,
};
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

/// How each first step of `first_reads` leads, as an edge reads it: in
/// edition 2015 as its name leads in the root module of its file's crate,
/// one of `modules` ([`RootNames`]); unresolvable where the edition is
/// unknown or the file is in no module. What each root holds is gathered
/// once, and each name of it led once.
pub(super) fn leads<'i>(
    first_reads: &BTreeMap<StepKey<'i>, FirstRead>,
    (files, modules): (&Files<'i>, &Modules<'i>),
    macros: &Macros<'i>,
) -> BTreeMap<StepKey<'i>, Lead> {
    let mut roots: BTreeMap<ModuleKey<'i>, (RootNames<'i>, Followed<'i>)> = BTreeMap::new();
    let mut leads = BTreeMap::new();
    for (&(file, at), read) in first_reads {
        let root = modules.of.get(&(file, None)).map(|&(root, _)| root);
        let step = files
            .get(file)
            .and_then(|(_, index)| index.rust.steps.get(at));
        let lead = match (read, root, step) {
            (FirstRead::Root, Some(root), Some(step)) => {
                let (names, led) = roots.entry((root, ModulePath::ROOT)).or_insert_with(|| {
                    let names = RootNames::of(root, first_reads, (files, modules), macros);
                    (names, BTreeMap::new())
                });
                names.lead(&step.segment, names.unheld, (led, macros))
            }
            (FirstRead::Root | FirstRead::Unknown, _, _) => Lead::Unresolvable,
        };
        leads.insert((file, at), lead);
    }
    leads
}

/// How each name of a root module already followed leads.
type Followed<'i> = BTreeMap<&'i str, Lead>;

/// What a crate's root module holds of a name, as edition 2015 reads a
/// first name in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holding<'i> {
    /// An item or a module it defines: into the crate.
    Item,
    /// What leads as stated: an `extern crate`, out of the crate but for
    /// `extern crate self`, or a `use` led by `crate`, `self` or `super`.
    Stated(Lead),
    /// A `use` whose first name, this, is read in the root too.
    Use(&'i str),
}

/// What a crate's root module holds of each name, as edition 2015 reads
/// a `use`'s first name, or one after `::`, there: an item or a module
/// it defines leads into the crate, and so does a `#[macro_export]` macro
/// of the name; an `extern crate` as it states, out of the crate; a `use`
/// as its own first name leads, followed through the root's `use`s, each
/// name once, a cycle unresolvable. Several bindings that are no item
/// leave the name unresolvable. A name it holds none of leads out of the
/// crate, or nowhere it can tell where a glob of the root may bring it
/// from the crate, as may a macro invoked as an item.
struct RootNames<'i> {
    /// The root module's root, which the crate's macros are keyed by.
    root: &'i str,
    held: BTreeMap<&'i str, Vec<Holding<'i>>>,
    /// How a name it holds none of leads.
    unheld: Lead,
}

impl<'i> RootNames<'i> {
    /// What the root module of `root`, one of `modules`, holds, read
    /// from its holders in `files`, `first_reads` the steps read in it.
    fn of(
        root: &'i str,
        first_reads: &BTreeMap<StepKey<'i>, FirstRead>,
        (files, modules): (&Files<'i>, &Modules<'i>),
        macros: &Macros<'i>,
    ) -> Self {
        let mut names = Self {
            root,
            held: BTreeMap::new(),
            unheld: Lead::Name,
        };
        let mut globs = Vec::new();
        let mut opaque = false;
        let holders = modules.holders.get(&(root, ModulePath::ROOT));
        for &(file, _) in holders
            .into_iter()
            .flatten()
            .filter(|(_, scope)| scope.is_none())
        {
            if let Some(&(_, index)) = files.get(file) {
                opaque |= index.rust.macro_modules().contains(&None);
                names.add((file, index), first_reads, &mut globs);
            }
        }
        // A glob's name led as though no glob may bring it: where one
        // into the crate brings it, the root is opaque all the same.
        let mut led = BTreeMap::new();
        for glob in globs {
            opaque |= match glob {
                Holding::Item => true,
                Holding::Stated(lead) => lead != Lead::Name,
                Holding::Use(name) => {
                    names.lead(name, Lead::Name, (&mut led, macros)) != Lead::Name
                }
            };
        }
        if opaque {
            names.unheld = Lead::Unresolvable;
        }
        names
    }

    /// Add what `index`, the file at `file`, holds in its own module, the
    /// root, `first_reads` the steps read in it: each name it defines or
    /// binds, and to `globs` each of its globs.
    fn add(
        &mut self,
        (file, index): (&'i str, &'i FileIndex),
        first_reads: &BTreeMap<StepKey<'i>, FirstRead>,
        globs: &mut Vec<Holding<'i>>,
    ) {
        for definition in &index.definitions {
            let scope = index.scopes.get(definition.scope.at());
            let Some((None, [Segment::Name(name)])) =
                scope.map(|scope| (scope.parent, scope.name.as_slice()))
            else {
                continue;
            };
            if definition.kind != DefinitionKind::Reexport {
                self.held.entry(name).or_default().push(Holding::Item);
            }
        }
        for import in &index.rust.imports {
            self.add_use((file, index), import, (first_reads, globs));
        }
    }

    /// Add what `import`, of `index`, the file at `file`, binds where it
    /// is a `use` leaf or an `extern crate` of the file's own module, or
    /// to `globs` the glob it is, `first_reads` the steps read in it.
    fn add_use(
        &mut self,
        (file, index): (&'i str, &'i FileIndex),
        import: &'i Import,
        (first_reads, globs): (&BTreeMap<StepKey<'i>, FirstRead>, &mut Vec<Holding<'i>>),
    ) {
        let (ImportKind::Use(binds) | ImportKind::Reexport(binds) | ImportKind::ExternCrate(binds)) =
            &import.kind
        else {
            return;
        };
        let first = index.rust.first_of(import.last);
        let Some(step) = index
            .rust
            .steps
            .get(first)
            .filter(|step| step.before == Before::Start(None))
        else {
            return;
        };
        let holding = match (&import.kind, first_reads.contains_key(&(file, first))) {
            (ImportKind::Use(_) | ImportKind::Reexport(_), true) => Holding::Use(&step.segment),
            (ImportKind::Use(_) | ImportKind::Reexport(_), false)
            | (ImportKind::ExternCrate(_) | ImportKind::Code, _) => Holding::Stated(import.lead),
        };
        let name = match binds {
            Binds::Last => index
                .rust
                .steps
                .get(import.last)
                .map(|last| last.segment.as_str()),
            Binds::Alias(name) => Some(name.as_str()),
            Binds::Glob => {
                globs.push(holding);
                None
            }
            Binds::Nothing => None,
        };
        if let Some(name) = name {
            self.held.entry(name).or_default().push(holding);
        }
    }

    /// How `name` leads, `unheld` where the root holds none of it, each
    /// name followed recorded in `led`, which it reads first, and
    /// `macros` those of the root's crate.
    fn lead(
        &self,
        name: &'i str,
        unheld: Lead,
        (led, macros): (&mut Followed<'i>, &Macros<'i>),
    ) -> Lead {
        let mut followed = BTreeSet::new();
        let mut at = name;
        let lead = loop {
            if let Some(&lead) = led.get(at) {
                break lead;
            }
            if !followed.insert(at) {
                break Lead::Unresolvable;
            }
            if !macros.exported(self.root, at).is_empty() {
                break Lead::Crate;
            }
            match self.held.get(at).map_or(&[][..], Vec::as_slice) {
                [] => break unheld,
                held if held.contains(&Holding::Item) => break Lead::Crate,
                [Holding::Use(next)] => at = next,
                [Holding::Stated(lead)] => break *lead,
                // Several bindings of one name, `cfg` twins: none is the one.
                _ => break Lead::Unresolvable,
            }
        };
        led.extend(followed.into_iter().map(|name| (name, lead)));
        lead
    }
}

impl<'i> Resolver<'_, 'i> {
    /// How `import`, an import of `file`, leads as an edge reads it: as
    /// its index states, but where its crate's edition reads its first
    /// step apart ([`super::held::HeldNames::lead`]).
    pub(super) fn lead_of(&self, file: &'i str, import: &Import) -> Lead {
        match self.files.get(file) {
            Some((_, index)) => self
                .names
                .lead((file, index.rust.first_of(import.last)), import.lead),
            None => import.lead,
        }
    }

    /// Whether the edition of the crate of `file` reads the first step of
    /// `import`, an import of it, and is unknown.
    pub(super) fn edition_unknown(&self, file: &'i str, import: &Import) -> bool {
        let first = self
            .files
            .get(file)
            .map(|(_, index)| index.rust.first_of(import.last));
        let read = first.and_then(|first| self.first_reads.get(&(file, first)));
        read == Some(&FirstRead::Unknown)
    }

    /// What `segment`, the first segment at the step `key`, reaches where
    /// its crate's edition reads it as `read` says: unknown; or from the
    /// root module of its file's crate, where its name leads into the
    /// crate or may, as any next segment for an edge, and for a reading
    /// of names what the root holds of it, else what its globs bring,
    /// else the crates; in the crates where it leads out of the crate.
    pub(super) fn by_edition(
        &self,
        read: FirstRead,
        key: StepKey<'i>,
        segment: &'i str,
    ) -> Advance<'i> {
        let root = self.modules.of.get(&(key.0, None));
        let (FirstRead::Root, Some(&(root, _))) = (read, root) else {
            return Advance::Known(At::NOWHERE);
        };
        let root = (root, ModulePath::ROOT);
        match (self.names.lead(key, Lead::Crate), self.reader) {
            (Lead::Name, _) => self.crates(key, Some(root), segment),
            (Lead::Crate | Lead::Unresolvable, Reader::Edges) => {
                self.next(key.0, root, Naming::Open, segment)
            }
            (Lead::Crate | Lead::Unresolvable, Reader::Names(_)) => {
                // A name the root holds as nothing but a `#[macro_export]`
                // macro's, as an edge reads it there.
                let exported = match self.meaning(root, segment) {
                    Meaning::Name(Held::Neither) => self.exported_step(root, segment),
                    _ => None,
                };
                match exported {
                    Some((position, naming)) => Advance::Known(At { position, naming }),
                    None => self.in_module(key, root, segment),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::entry::{Entry, FileFault};
    use super::super::tree::CodeTree;
    use crate::code::index::{FileKind, IndexFault};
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
    /// states it, then unknown where the root states none, as the crate
    /// is that the path leads in.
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
                "app/src/a.rs:1 Unknown { cause: UnknownCrate, spelled: \"b::f\" }",
                "app/src/c/d.rs:1 Unknown { cause: UnknownCrate, spelled: \"b::f\" }"
            ]
        );
    }

    /// A crate whose manifest has no index has no edition it can tell.
    #[test]
    fn a_use_path_of_a_crate_whose_manifest_is_unread_is_of_an_unknown_crate() {
        let files = [
            ("Cargo.toml", ""),
            ("src/lib.rs", LIB),
            ("src/a.rs", "use b::f;\n"),
            ("src/b.rs", ""),
        ];
        let refused = Entry::File {
            kind: FileKind::Toml,
            lines: None,
            index: Err(FileFault::Index(IndexFault::TooLarge { bytes: 1, max: 0 })),
        };
        // The walk takes the manifest, which has no index.
        let facts = facts(&files, &[("Cargo.toml", refused)]);
        let tree = CodeTree::of(&facts, []);
        let names = tree.names();

        assert_eq!(
            names
                .written
                .get("src/a.rs")
                .map(|names| format!("{:?}", names[0].node)),
            Some("Unknown { cause: UnknownCrate, spelled: \"b::f\" }".to_owned())
        );
    }

    /// `crate::facade::f` through `pub use b::f;` in 2015 and
    /// `pub use crate::b::f;` in 2018, `b` a root module: a rule judges
    /// both on the facade's file, which binds the name, and an edge
    /// follows both to `b.rs`.
    #[test]
    fn a_re_export_led_by_a_root_module_s_name_is_followed_as_one_led_by_crate() {
        let lib = "pub mod a;\npub mod b;\npub mod c;\npub mod facade;\n";
        let a = "pub fn g() {\n    crate::facade::f();\n}\n";
        let read_with = |manifest, facade| {
            let mut files = package("", manifest, lib, a);
            files.push(("src/facade.rs".to_owned(), facade));
            read(&files)
        };
        let edition_2015 = read_with(EDITION_2015, "pub use b::f;\n");
        let edition_2018 = read_with(EDITION_2018, "pub use crate::b::f;\n");

        assert_eq!(edition_2015, edition_2018);
        assert_eq!(
            edition_2015,
            (
                vec![
                    "src/a.rs:2 Node(\"src/facade.rs\")".to_owned(),
                    "src/c/d.rs:2 Node(\"src/facade.rs\")".to_owned()
                ],
                vec![
                    "src/a.rs -> src/b.rs 1".to_owned(),
                    "src/c/d.rs -> src/b.rs 1".to_owned()
                ]
            )
        );
    }

    /// [`LIB`] declaring `m` too.
    const LIB_AND_M: &str = "pub mod a;\npub mod b;\npub mod c;\npub mod m;\n";

    /// [`package`] whose root is `lib`, with `m/mod.rs`, which declares
    /// `deep`, and `m/deep.rs`, which defines `f` and `leaf`, an inline
    /// module.
    fn with_m<'f>(manifest: &'f str, lib: &'f str, a: &'f str) -> Vec<(String, &'f str)> {
        let mut files = package("", manifest, lib, a);
        files.push(("src/m/mod.rs".to_owned(), "pub mod deep;\n"));
        files.push((
            "src/m/deep.rs".to_owned(),
            "pub mod leaf {\n    pub fn f() {}\n}\npub fn f() {}\n",
        ));
        files
    }

    /// A glob led by a root module's name brings what that module holds,
    /// as one led by `crate` does.
    #[test]
    fn a_2015_glob_led_by_a_root_module_s_name_brings_its_names() {
        let a = "pub fn g() {\n    deep::f();\n}\n";
        let (names_2015, edges_2015) =
            read(&with_m(EDITION_2015, LIB_AND_M, &format!("use m::*;\n{a}")));
        let (names_2018, edges_2018) = read(&with_m(
            EDITION_2018,
            LIB_AND_M,
            &format!("use crate::m::*;\n{a}"),
        ));

        assert_eq!((&names_2015, &edges_2015), (&names_2018, &edges_2018));
        assert_eq!(
            names_2015,
            [
                "src/a.rs:1 Node(\"src/m/mod.rs\")",
                "src/a.rs:3 Node(\"src/m/deep.rs\")",
                "src/c/d.rs:1 Node(\"src/m/mod.rs\")",
                "src/c/d.rs:3 Node(\"src/m/deep.rs\")",
            ]
        );
    }

    /// The root binds `d` by a `use` led by a root module's name, and
    /// globs it: a 2015 `use` reads a name the glob brings, and so does
    /// one in a module inside a function, whose path starts at the root
    /// all the same.
    #[test]
    fn a_2015_use_path_reads_what_a_root_glob_through_a_root_use_brings() {
        let lib = "pub mod a;\npub mod b;\npub mod c;\npub mod m;\n\
                   pub use m::deep as d;\npub use d::*;\n";
        let a = "use leaf::f;\npub fn g() {\n    mod inner {\n        use m::deep::leaf::f;\n    }\n}\n";
        let (names, _) = read(&with_m(EDITION_2015, lib, a));

        assert_eq!(
            names,
            [
                "src/a.rs:1 Node(\"src/m/deep.rs\")",
                "src/a.rs:4 Node(\"src/m/deep.rs\")",
                "src/c/d.rs:1 Node(\"src/m/deep.rs\")",
                "src/c/d.rs:4 Node(\"src/m/deep.rs\")",
            ]
        );
    }

    /// `kit` an `extern crate` of the root binds, by its name and by an
    /// alias: the dependency, which no edge goes into.
    #[test]
    fn a_2015_use_path_led_by_a_root_extern_crate_names_that_crate() {
        let by_name = "pub mod a;\npub mod b;\npub mod c;\nextern crate kit;\n";
        let by_alias = "pub mod a;\npub mod b;\npub mod c;\nextern crate kit as k;\n";
        let (names, edges) = read(&package("", EDITION_2015, by_name, "use kit::f;\n"));

        assert_eq!(
            (&names, &edges),
            (
                &read(&package("", EDITION_2015, by_alias, "use k::f;\n")).0,
                &Vec::new()
            )
        );
        assert_eq!(
            names,
            ["src/a.rs:1 Node(\"kit\")", "src/c/d.rs:1 Node(\"kit\")"]
        );
    }

    /// A name the root holds by no item and no `use` but may by a glob is
    /// read as one led by `crate` is: an edge that does not resolve.
    #[test]
    fn a_2015_use_path_through_a_root_glob_is_unresolved_as_one_led_by_crate() {
        let unresolved = |manifest, a| {
            let lib = "pub mod a;\npub mod b;\npub mod c;\npub mod m;\npub use m::*;\n";
            let files = with_m(manifest, lib, a);
            let files: Vec<(&str, &str)> = files
                .iter()
                .map(|(path, text)| (path.as_str(), *text))
                .collect();
            let facts = facts(&files, &[]);
            let tree = CodeTree::of(&facts, []);
            let lines = tree.unresolved_imports("src/a.rs").into_iter();
            (
                lines.map(|import| import.line).collect::<Vec<_>>(),
                tree.spelled_imports(),
            )
        };

        let edition_2015 = unresolved(EDITION_2015, "use deep::f;\n");

        assert_eq!(
            edition_2015,
            unresolved(EDITION_2018, "use crate::deep::f;\n")
        );
        assert_eq!(edition_2015.0, [1]);
    }

    /// `b.rs` exports `mm`: a `use` of it led by its name, a path to it
    /// led by `crate` and its name alone name the file that defines it.
    #[test]
    fn a_2015_path_to_an_exported_macro_names_the_file_that_defines_it() {
        let a = "use mm;\npub fn g() {\n    crate::mm!();\n    mm!();\n}\n";
        let mut files = package("", EDITION_2015, LIB, a);
        for (path, text) in &mut files {
            if path == "src/b.rs" {
                *text = "#[macro_export]\nmacro_rules! mm {\n    () => {};\n}\n";
            }
        }
        let (names, _) = read(&files);

        assert_eq!(
            names,
            [
                "src/a.rs:1 Node(\"src/b.rs\")",
                "src/a.rs:3 Node(\"src/b.rs\")",
                "src/a.rs:4 Node(\"src/b.rs\")",
                "src/c/d.rs:1 Node(\"src/b.rs\")",
                "src/c/d.rs:3 Node(\"src/b.rs\")",
                "src/c/d.rs:4 Node(\"src/b.rs\")",
            ]
        );
    }

    #[test]
    fn an_edition_the_tool_does_not_know_reads_as_the_newest() {
        let manifest = "[package]\nname = \"app\"\nedition = \"2030\"\n";

        assert_eq!(read(&package("", manifest, LIB, "use b::f;\n")).0, [""; 0]);
    }
}
