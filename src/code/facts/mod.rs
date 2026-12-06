//! Facts over a whole tree of indexes, which no one file's index states:
//! which crate holds each file, which files are test code whole, what an
//! anchor names in the tree, and the code tree, the directory tree of the
//! walked and anchored paths, with each node's roles and the links between
//! its files, read a level at a time and each node by its path, a file's
//! definitions and where anchors lie in it, a search of its paths, and a
//! rule over its edges judged.
//! Each is made from what the shell hands in ([`CodeFacts`]), after every
//! file's own index, so a file's cached index stays a function of its
//! kind and bytes alone.
//!
//! Its parts depend one way, each naming only the parts before it: the
//! paths of a tree (`path.rs`), what the manifests state (`crates/`), the
//! `mod` walk (`modules/`), what the shell hands in and what an anchor
//! names in it (`anchors/`), where each path a file writes leads
//! (`imports/`), the code tree (`tree/`) and a rule over its edges judged
//! (`rules/`).

mod anchors;
mod crates;
mod imports;
mod modules;
mod path;
mod rules;
mod tree;

#[cfg(test)]
pub(crate) use anchors::Declarations;
pub(crate) use anchors::{
    Ambiguity, Code, CodeFacts, Entry, FileFault, Member, ReadFault, Resolution, Sides, Target,
};
pub(crate) use crates::{Crate, Edge, Endpoint, MANIFEST, Standing};
pub(crate) use modules::{Module, Unresolved};
pub(crate) use rules::{Judge, RuleEntries};
#[cfg(test)]
pub(crate) use tree::Weight;
pub(crate) use tree::{
    CodeTree, Coverage, FileDefinition, Found, Hit, Impls, Level, Match, Node, Shape, Sums,
    SymbolAnchor, Weights, address_of,
};

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use crate::purity::Crate;

    /// The parts of the code facts, each after every part its code may
    /// name.
    pub(crate) const PARTS: [&str; 7] = [
        "path", "crates", "modules", "anchors", "imports", "tree", "rules",
    ];

    /// What every part may name outside the code facts: its layer of the
    /// code index, with the store's value an anchor is and its spelling of
    /// the code root.
    pub(crate) const OUTSIDE: [&str; 4] = [
        "code::index",
        "code::parse",
        "store::Anchor",
        "store::CODE_ROOT",
    ];

    /// A part names another's items through that part, never through the
    /// re-exports of the root, which hide the part an item belongs to, and
    /// names outside the code facts only [`OUTSIDE`]. `crate::purity`
    /// states what the check cannot see.
    #[test]
    pub(crate) fn each_part_of_the_code_facts_names_only_the_parts_before_it() {
        let source = Crate::read(Path::new(env!("CARGO_MANIFEST_DIR")));
        let parts: Vec<String> = PARTS
            .iter()
            .map(|part| format!("code::facts::{part}"))
            .collect();
        for (index, part) in parts.iter().enumerate() {
            let within: Vec<&str> = parts[..=index]
                .iter()
                .map(String::as_str)
                .chain(OUTSIDE)
                .collect();

            let found = source.places_beyond(part, &within);

            assert_eq!(found, Vec::<String>::new(), "{part}");
        }
    }
}
