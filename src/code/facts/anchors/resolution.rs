//! What an anchor names in the code facts of one tree ([`Resolution`]),
//! and the code it names there.

use std::collections::{BTreeMap, BTreeSet, btree_map};
use std::fmt;

use crate::store::Anchor;

use super::code_facts::{CodeFacts, indexed};
use super::definitions::{Definitions, spelled};
use super::entry::{Entry, FileFault};
use super::spellings::{Ambiguity, Declarations, Spellings};
use crate::code::index::{
    Definition, DefinitionKind, FileIndex, FileKind, Role, Scopes, Segment, SpanHash, Symbol,
    SymbolFault,
};
use crate::code::parse::{is_header, syntax_of};

/// Where a resolved anchor points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// A file-only anchor on a file: no span, no hash.
    File,
    /// A file-only anchor on a directory.
    Directory,
    /// The definitions of the one path the symbol names.
    Symbol(Definitions),
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File => f.write_str("the file"),
            Self::Directory => f.write_str("the directory"),
            Self::Symbol(definitions) => definitions.fmt(f),
        }
    }
}

/// What an anchor names in a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Resolution {
    Resolved(Target),
    /// Nothing at the anchor's path.
    FileMissing,
    /// A directory at the anchor's path that holds no file the walk
    /// reaches from it.
    Unreached,
    /// The file defines nothing the symbol names.
    SymbolMissing,
    /// The file defines nothing the symbol names as written; it names
    /// these paths once each of its names but the last that is a trait the
    /// file implements is read as that trait's `<Trait>` segment.
    TraitAsName(Spellings),
    /// The symbol names definitions of two or more paths, which a fuller
    /// spelling tells apart.
    Ambiguous(Ambiguity),
    /// A symbol on a directory, which defines nothing.
    SymbolOnDirectory,
    /// A symbol on a file of a kind no resolver reads, and the anchors on
    /// headers that declare it.
    NoResolver(Declarations),
    /// A symbol on a file whose index cannot be built.
    Unindexable(FileFault),
    /// A symbol that is not in the grammar of its file's kind.
    Malformed(SymbolFault),
}

impl fmt::Display for Resolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resolved(target) => write!(f, "resolves to {target}"),
            Self::FileMissing => f.write_str("nothing is at its path"),
            Self::Unreached => f.write_str("its directory holds no file the walk reaches"),
            Self::SymbolMissing => f.write_str("its file defines nothing its symbol names"),
            Self::TraitAsName(paths) => write!(
                f,
                "its file defines nothing its symbol names; with its trait as a `<Trait>` \
                 segment after the type, it names {paths}"
            ),
            Self::Ambiguous(paths) => paths.fmt(f),
            Self::SymbolOnDirectory => f.write_str("its symbol is on a directory"),
            Self::NoResolver(declarations) => write!(f, "{}{declarations}", Self::NO_RESOLVER),
            Self::Unindexable(fault) => write!(f, "its file {fault}"),
            Self::Malformed(fault) => write!(f, "its symbol {fault}"),
        }
    }
}

/// The code an anchor names, which a repair is held to between its read and
/// its write: the set hash of the definitions its symbol names and their
/// kinds; for a file anchor, of every definition its file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Code {
    hash: SpanHash,
    kinds: BTreeSet<DefinitionKind>,
}

impl Resolution {
    /// What [`Resolution::NoResolver`] says before the anchors it lists.
    pub(crate) const NO_RESOLVER: &str = "its symbol is on a kind of file no resolver reads";

    /// Whether this and `other` each resolve to the definitions of one
    /// path whose set hash is the same: the same code, wherever it is.
    pub(crate) fn same_code(&self, other: &Self) -> bool {
        let (Self::Resolved(Target::Symbol(ours)), Self::Resolved(Target::Symbol(theirs))) =
            (self, other)
        else {
            return false;
        };
        ours.hash() == theirs.hash()
    }
}

impl CodeFacts {
    /// For each of `anchors` whose symbol is one plain name on a code file
    /// and not the whole path of any definition there, so it resolves
    /// through a suffix, how many walked files of that file's kind hold a
    /// definition of that name at any depth: whether the name alone picks
    /// out a place. A file only an
    /// anchor brought in is not counted. One pass over the tree serves them
    /// all, and none is made when no anchor is such a name.
    pub(crate) fn spread<'a>(
        &self,
        anchors: impl IntoIterator<Item = &'a Anchor>,
    ) -> BTreeMap<&'a Anchor, usize> {
        let wanted: BTreeMap<&Anchor, (FileKind, String)> = anchors
            .into_iter()
            .filter_map(|anchor| Some((anchor, self.lone_name(anchor)?)))
            .collect();
        if wanted.is_empty() {
            return BTreeMap::new();
        }
        let names: BTreeSet<(FileKind, &str)> = wanted
            .values()
            .map(|(kind, name)| (*kind, name.as_str()))
            .collect();
        let mut definers: BTreeMap<(FileKind, &str), BTreeSet<&str>> = BTreeMap::new();
        for (path, scopes, definition, _) in self.definitions() {
            let Some(Entry::File { kind, .. }) = self.entries.get(path) else {
                continue;
            };
            let Some(Segment::Name(name)) = scopes.path_from_end(definition.scope).next() else {
                continue;
            };
            if self.walked.contains(path) && names.contains(&(*kind, name.as_str())) {
                definers
                    .entry((*kind, name.as_str()))
                    .or_default()
                    .insert(path);
            }
        }
        wanted
            .iter()
            .map(|(&anchor, (kind, name))| {
                let files = definers.get(&(*kind, name.as_str()));
                (anchor, files.map_or(0, BTreeSet::len))
            })
            .collect()
    }

    /// The one plain name `anchor`'s symbol is, with its file's kind, when
    /// that kind is code, the file has an index, and no definition there
    /// has the name as its whole path: a module-level item's name is the
    /// fullest spelling it has.
    fn lone_name(&self, anchor: &Anchor) -> Option<(FileKind, String)> {
        let Some(Entry::File {
            kind, index: Ok(_), ..
        }) = self.entries.get(anchor.file())
        else {
            return None;
        };
        let symbol = Symbol::parse(anchor.symbol()?, syntax_of(*kind)).ok()?;
        let [Segment::Name(name)] = symbol.segments() else {
            return None;
        };
        if self.defines_whole(anchor) {
            return None;
        }
        // clone: the name outlives the symbol parsed here.
        kind.is_code().then(|| (*kind, name.clone()))
    }

    /// Whether `anchor`'s file defines its symbol as the whole path of a
    /// definition, no outer segment left out: false where it resolves, it
    /// resolves through a path its symbol only ends.
    pub(crate) fn defines_whole(&self, anchor: &Anchor) -> bool {
        !self.whole(anchor).is_empty()
    }

    /// The kind and the role of each definition of `anchor`'s file whose
    /// whole path its symbol is: test code when the definition is or its
    /// file is, as far as these facts tell. Empty when there is none.
    fn whole(&self, anchor: &Anchor) -> BTreeSet<(DefinitionKind, Role)> {
        let Some((kind, index)) = self.entries.get(anchor.file()).and_then(indexed) else {
            return BTreeSet::new();
        };
        let Some(Ok(symbol)) = anchor.symbol().map(|s| Symbol::parse(s, syntax_of(kind))) else {
            return BTreeSet::new();
        };
        let scopes = Scopes(&index.scopes);
        let file_role = self.file_role(anchor.file());
        index
            .definitions
            .iter()
            .filter(|definition| {
                symbol.is_path_of(definition.kind, scopes.path_from_end(definition.scope))
            })
            .map(|definition| (definition.kind, definition.role.or(file_role)))
            .collect()
    }

    /// For each of `anchors` whose symbol another file of its kind here
    /// writes as an item's whole path ([`CodeFacts::writes`]), those files:
    /// the only ones its code can have moved into within this tree. One
    /// pass over the tree's definitions finds the files to ask for them
    /// all.
    pub(crate) fn writers<'a, 'f>(
        &'f self,
        anchors: impl IntoIterator<Item = &'a Anchor>,
    ) -> BTreeMap<&'a Anchor, BTreeSet<&'f str>> {
        let mut holders: BTreeMap<(FileKind, &Segment), BTreeSet<&str>> = BTreeMap::new();
        for (path, scopes, definition, _) in self.definitions() {
            let held = self.entries.get(path).and_then(indexed);
            if let (Some((kind, _)), Some(own)) =
                (held, scopes.path_from_end(definition.scope).next())
            {
                holders.entry((kind, own)).or_default().insert(path);
            }
        }
        let writers = |anchor: &Anchor| -> Option<BTreeSet<&'f str>> {
            let kind = FileKind::of(anchor.file())?;
            let symbol = Symbol::parse(anchor.symbol()?, syntax_of(kind)).ok()?;
            let files = holders.get(&(kind, symbol.segments().last()?))?.iter();
            let other = files.filter(|path| **path != anchor.file() && self.writes(path, &symbol));
            let other: BTreeSet<&str> = other.copied().collect();
            (!other.is_empty()).then_some(other)
        };
        anchors
            .into_iter()
            .filter_map(|anchor| Some((anchor, writers(anchor)?)))
            .collect()
    }

    /// Whether `anchor`'s file writes an item whose whole path its symbol
    /// is ([`CodeFacts::writes`]).
    pub(crate) fn writes_whole(&self, anchor: &Anchor) -> bool {
        let Some((kind, _)) = self.entries.get(anchor.file()).and_then(indexed) else {
            return false;
        };
        let Some(Ok(symbol)) = anchor.symbol().map(|s| Symbol::parse(s, syntax_of(kind))) else {
            return false;
        };
        self.writes(anchor.file(), &symbol)
    }

    /// Whether the file at `path` writes an item whose whole path `symbol`
    /// is: no re-export, no module, whose code is its file or its body.
    fn writes(&self, path: &str, symbol: &Symbol) -> bool {
        let Some((_, index)) = self.entries.get(path).and_then(indexed) else {
            return false;
        };
        let scopes = Scopes(&index.scopes);
        index.definitions.iter().any(|definition| {
            // Every other kind is an item whose code its own span holds.
            let code = !matches!(
                definition.kind,
                DefinitionKind::Reexport | DefinitionKind::Module
            );
            code && symbol.is_path_of(definition.kind, scopes.path_from_end(definition.scope))
        })
    }

    /// The kinds of the definitions whose whole path `anchor`'s symbol is.
    pub(crate) fn kinds(&self, anchor: &Anchor) -> BTreeSet<DefinitionKind> {
        let whole = self.whole(anchor).into_iter();
        whole.map(|(kind, _)| kind).collect()
    }

    /// The code `anchor` names here: `None` when it resolves to no
    /// definitions, or to a file with no index.
    pub(crate) fn code(&self, anchor: &Anchor) -> Option<Code> {
        match self.resolve(anchor) {
            Resolution::Resolved(Target::Symbol(definitions)) => Some(Code {
                hash: definitions.hash(),
                kinds: self.kinds(anchor),
            }),
            Resolution::Resolved(Target::File) => {
                let (_, index) = self.entries.get(anchor.file()).and_then(indexed)?;
                let mut hashes: Vec<SpanHash> = index.definitions.iter().map(|d| d.hash).collect();
                hashes.sort_unstable();
                Some(Code {
                    hash: SpanHash::of_members(&hashes),
                    kinds: index.definitions.iter().map(|d| d.kind).collect(),
                })
            }
            Resolution::Resolved(Target::Directory)
            | Resolution::FileMissing
            | Resolution::Unreached
            | Resolution::SymbolMissing
            | Resolution::TraitAsName(_)
            | Resolution::Ambiguous(_)
            | Resolution::SymbolOnDirectory
            | Resolution::NoResolver(_)
            | Resolution::Unindexable(_)
            | Resolution::Malformed(_) => None,
        }
    }

    /// What `anchor` names in this tree.
    pub(crate) fn resolve(&self, anchor: &Anchor) -> Resolution {
        let Some(entry) = self.entries.get(anchor.file()) else {
            return Resolution::FileMissing;
        };
        let Some(symbol) = anchor.symbol() else {
            return match entry {
                Entry::Directory => Resolution::Resolved(Target::Directory),
                Entry::Unreached => Resolution::Unreached,
                Entry::Unindexed | Entry::File { .. } => Resolution::Resolved(Target::File),
            };
        };
        match entry {
            Entry::Directory => Resolution::SymbolOnDirectory,
            Entry::Unreached => Resolution::Unreached,
            Entry::Unindexed => Resolution::NoResolver(self.declarations(symbol)),
            Entry::File {
                index: Err(fault), ..
            } => Resolution::Unindexable(*fault),
            Entry::File {
                kind,
                index: Ok(index),
                ..
            } => match Symbol::parse(symbol, syntax_of(*kind)) {
                Ok(symbol) => Self::find(index, &symbol, self.file_role(anchor.file())),
                Err(fault) => Resolution::Malformed(fault),
            },
        }
    }

    /// The anchors on the walked headers of these facts that the index
    /// reads and that define `symbol`'s whole path, each spelled
    /// `file::symbol`.
    fn declarations(&self, symbol: &str) -> Declarations {
        let headers = self
            .entries
            .iter()
            .filter(|(path, _)| is_header(path) && self.walked.contains(*path));
        let declaring = headers.filter(|(_, entry)| {
            let Some((kind, index)) = indexed(entry) else {
                return false;
            };
            let Ok(symbol) = Symbol::parse(symbol, syntax_of(kind)) else {
                return false;
            };
            let scopes = Scopes(&index.scopes);
            index.definitions.iter().any(|definition| {
                symbol.is_path_of(definition.kind, scopes.path_from_end(definition.scope))
            })
        });
        let anchors = declaring.map(|(path, _)| format!("{path}::{symbol}"));
        Declarations(Spellings::of(anchors.collect()))
    }

    /// The definitions of `index` that `symbol` names: those of the one
    /// path among them, its whole path winning over paths it ends; with
    /// definitions of several paths, `Ambiguous`; with none, what
    /// [`CodeFacts::trait_as_name`] reads. Each definition is test code by
    /// its own mark or by `file_role`.
    fn find(index: &FileIndex, symbol: &Symbol, file_role: Role) -> Resolution {
        let scopes = Scopes(&index.scopes);
        let named: Vec<&Definition> = index
            .definitions
            .iter()
            .filter(|definition| {
                symbol.names(definition.kind, scopes.path_from_end(definition.scope))
            })
            .collect();
        let whole: Vec<&Definition> = named
            .iter()
            .copied()
            .filter(|d| symbol.is_path_of(d.kind, scopes.path_from_end(d.scope)))
            .collect();
        let chosen = match whole.is_empty() {
            true => named,
            false => whole,
        };
        let sets = sets_by_path(chosen, scopes);
        if sets.len() > 1 {
            let paths = sets.keys().map(|path| spelled(path.iter().copied()));
            return Resolution::Ambiguous(Ambiguity(Spellings::of(paths.collect())));
        }
        match sets.into_iter().next() {
            None => Self::trait_as_name(index, symbol),
            Some((path, (first, rest))) => {
                let set = Definitions::of(&path, first, &rest, file_role);
                Resolution::Resolved(Target::Symbol(set))
            }
        }
    }

    /// What `symbol`, which names nothing in `index`, is once each of its
    /// names but the last that is a trait `index` implements is read as
    /// that trait's segment, of every argument: `TraitAsName` with the
    /// paths it names then, else `SymbolMissing`.
    fn trait_as_name(index: &FileIndex, symbol: &Symbol) -> Resolution {
        let traits: BTreeSet<&str> = index
            .scopes
            .iter()
            .flat_map(|scope| &scope.name)
            .filter_map(|segment| match segment {
                Segment::Impl { name, .. } => Some(name.as_str()),
                Segment::Name(_) => None,
            })
            .collect();
        let Some(bracketed) = symbol.with_traits(|name| traits.contains(name)) else {
            return Resolution::SymbolMissing;
        };
        let scopes = Scopes(&index.scopes);
        let paths: BTreeSet<String> = index
            .definitions
            .iter()
            .filter(|d| bracketed.names(d.kind, scopes.path_from_end(d.scope)))
            .map(|d| spelled(scopes.path_from_end(d.scope)))
            .collect();
        match paths.is_empty() {
            true => Resolution::SymbolMissing,
            false => Resolution::TraitAsName(Spellings::of(paths)),
        }
    }
}

/// The `definitions` of each path, as `scopes` spells it: the first of the
/// path, and the rest of its set.
fn sets_by_path<'d, 's>(
    definitions: Vec<&'d Definition>,
    scopes: Scopes<'s>,
) -> BTreeMap<Vec<&'s Segment>, (&'d Definition, Vec<&'d Definition>)> {
    let mut paths: BTreeMap<Vec<&Segment>, (&Definition, Vec<&Definition>)> = BTreeMap::new();
    for definition in definitions {
        let path = scopes.path_from_end(definition.scope).collect();
        match paths.entry(path) {
            btree_map::Entry::Vacant(vacant) => {
                vacant.insert((definition, Vec::new()));
            }
            btree_map::Entry::Occupied(mut occupied) => occupied.get_mut().1.push(definition),
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::testing::facts;

    /// What `file::symbol` resolves to in `facts`, as a cause reads it.
    fn resolved(facts: &CodeFacts, file: &str, symbol: &str) -> String {
        let anchor = Anchor::new(file.to_owned(), Some(symbol.to_owned())).unwrap();
        facts.resolve(&anchor).to_string()
    }

    const DISPLAYED: &str = "use std::fmt;\npub struct Config;\npub struct Other;\n\
        impl fmt::Display for Config {\n    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { Ok(()) }\n}\n\
        impl fmt::Display for Other {\n    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { Ok(()) }\n}\n";

    /// A trait written as a plain segment names nothing, and the cause
    /// names the paths it names as the trait's `<Trait>` segment; a name
    /// no impl of the file is a trait of, or a trait as the last segment,
    /// is read as written.
    #[test]
    fn a_trait_written_as_a_name_offers_the_paths_its_impl_segment_names() {
        let facts = facts(&[("src/lib.rs", DISPLAYED)], &[]);
        let offered = |paths: &str| {
            format!(
                "its file defines nothing its symbol names; with its trait as a `<Trait>` \
                 segment after the type, it names {paths}"
            )
        };

        let cases = [
            "Display::fmt",
            "Config::Display::fmt",
            "Debug::fmt",
            "Config::Display",
        ]
        .map(|symbol| resolved(&facts, "src/lib.rs", symbol));

        assert_eq!(
            cases,
            [
                offered("`Config::<Display>::fmt` and `Other::<Display>::fmt`"),
                offered("`Config::<Display>::fmt`"),
                Resolution::SymbolMissing.to_string(),
                Resolution::SymbolMissing.to_string(),
            ]
        );
    }

    /// A symbol on a file no resolver reads names the anchors on walked
    /// headers that define its whole path: not a source file that defines
    /// it, not a header that defines it under a namespace, not a header
    /// only an anchor brought in.
    #[test]
    fn a_symbol_no_resolver_reads_offers_the_headers_that_declare_its_whole_path() {
        let declared = "void add(float *a, int n);\n";
        let facts = facts(
            &[
                ("k/add.h", declared),
                ("k/add.c", "void add(float *a, int n) {}\n"),
                (
                    "k/space.hpp",
                    "namespace k { void add(float *a, int n); }\n",
                ),
                ("include/add.hpp", declared),
            ],
            &[
                ("k/add.cu", Entry::Unindexed),
                (
                    "k/anchored.h",
                    Entry::File {
                        kind: FileKind::Cpp,
                        lines: Some(1),
                        index: crate::code::testing::index(FileKind::Cpp, declared.as_bytes())
                            .map_err(FileFault::Index),
                    },
                ),
            ],
        );
        let unread = "its symbol is on a kind of file no resolver reads";

        let cases = ["add", "sub"].map(|symbol| resolved(&facts, "k/add.cu", symbol));

        assert_eq!(
            cases,
            [
                format!(
                    "{unread}; the anchors `include/add.hpp::add` and `k/add.h::add` name its \
                     declarations in headers the index reads"
                ),
                unread.to_owned(),
            ]
        );
    }
}
