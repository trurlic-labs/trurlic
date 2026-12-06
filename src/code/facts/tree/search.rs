//! A search of the code tree: the nodes and the definitions whose name
//! or path holds a text, each in the one rank that orders them.
//!
//! A node's path is its path from the code root, `.` for the code root,
//! and its name the last segment of that path. A definition's path is its
//! segments joined by `::`, as an anchor's symbol spells them, and its
//! name the last of them. The text is matched with the ASCII letters of
//! either case alike. A search is one pass over the tree's nodes and the
//! definitions of its file nodes the index read, walked or anchored, and a
//! sort of its hits.

use std::cmp::Ordering;

use super::code_tree::{CodeTree, Node, Shape};
use super::frame::spelled;
use crate::code::facts::path::file_name;
use crate::code::index::{DefinitionKind, ScopeId, Scopes, Segment};

/// How a hit matched the text, the better first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Match {
    /// Its name is the text.
    ExactName,
    /// Its name starts with the text.
    NamePrefix,
    /// Its path holds the text.
    PathSubstring,
}

/// A node or a definition a search found.
pub(crate) struct Hit<'i> {
    pub(crate) matched: Match,
    pub(crate) found: Found<'i>,
}

/// What a hit is.
pub(crate) enum Found<'i> {
    Node(Node<'i>),
    Definition(FoundDefinition<'i>),
}

/// A definition a search found, in the file node `file`.
pub(crate) struct FoundDefinition<'i> {
    pub(crate) file: Node<'i>,
    /// Its path's segments joined by `::`.
    path: String,
    pub(crate) kind: DefinitionKind,
    pub(crate) first_line: usize,
    pub(crate) last_line: usize,
    scopes: Scopes<'i>,
    scope: ScopeId,
}

impl FoundDefinition<'_> {
    /// Its path's segments as the index spells them, outermost first.
    pub(crate) fn segments(&self) -> Vec<String> {
        spelled(self.scopes, self.scope)
    }
}

impl<'i> Hit<'i> {
    /// The path the hit is matched and ranked by.
    fn path(&self) -> &str {
        match &self.found {
            Found::Node(node) => node.address(),
            Found::Definition(definition) => &definition.path,
        }
    }
}

impl<'i> CodeTree<'i> {
    /// Every node and every definition of the file nodes whose name or
    /// path holds `text`, in the rank [`rank`] states.
    pub(crate) fn search(&self, text: &str) -> Vec<Hit<'i>> {
        let needle = text.to_ascii_lowercase();
        let mut lowered = String::new();
        let mut hits: Vec<Hit<'i>> = self
            .nodes()
            .filter_map(|(node, _)| {
                let address = node.address();
                let matched = matched(file_name(address), address, &needle, &mut lowered)?;
                Some(Hit {
                    matched,
                    found: Found::Node(node),
                })
            })
            .collect();
        self.add_definition_hits(&needle, &mut lowered, &mut hits);
        hits.sort_by(rank);
        hits
    }

    /// Add to `hits` each definition of the file nodes whose name or path
    /// holds `needle`, an ASCII-lowercased text; `lowered` is a buffer a
    /// path is lowercased into.
    fn add_definition_hits(&self, needle: &str, lowered: &mut String, hits: &mut Vec<Hit<'i>>) {
        for (file, _) in self.nodes().filter(|(_, shape)| *shape == Shape::File) {
            let Some((_, index)) = self.file_index(file.path()) else {
                continue;
            };
            let scopes = Scopes(&index.scopes);
            for definition in &index.definitions {
                let (path, name_at) = joined(scopes, definition.scope);
                let name = path.get(name_at..).unwrap_or_default();
                let Some(matched) = matched(name, &path, needle, lowered) else {
                    continue;
                };
                hits.push(Hit {
                    matched,
                    found: Found::Definition(FoundDefinition {
                        file,
                        path,
                        kind: definition.kind,
                        first_line: definition.span.first_line,
                        last_line: definition.span.last_line,
                        scopes,
                        scope: definition.scope,
                    }),
                });
            }
        }
    }
}

/// The one rank of hits: how they matched (an exact name, a name's
/// prefix, then a path's substring), then the shorter path, then the path
/// by its bytes; then a node before a definition, definitions by file,
/// lines and kind. Two nodes never tie, as no two share a path.
fn rank(a: &Hit<'_>, b: &Hit<'_>) -> Ordering {
    let key = |hit: &Hit<'_>| (hit.matched, hit.path().len());
    key(a)
        .cmp(&key(b))
        .then_with(|| a.path().cmp(b.path()))
        .then_with(|| match (&a.found, &b.found) {
            (Found::Node(a), Found::Node(b)) => a.cmp(b),
            (Found::Node(_), Found::Definition(_)) => Ordering::Less,
            (Found::Definition(_), Found::Node(_)) => Ordering::Greater,
            (Found::Definition(a), Found::Definition(b)) => (
                a.file,
                a.first_line,
                a.last_line,
                a.kind,
            )
                .cmp(&(b.file, b.first_line, b.last_line, b.kind)),
        })
}

/// How `name` and `path` match `needle`, an ASCII-lowercased text, by
/// their best match; `lowered` is a buffer the path is lowercased into.
fn matched(name: &str, path: &str, needle: &str, lowered: &mut String) -> Option<Match> {
    if let Some(matched) = name_match(name, needle) {
        return Some(matched);
    }
    lowered.clear();
    lowered.push_str(path);
    lowered.make_ascii_lowercase();
    lowered.contains(needle).then_some(Match::PathSubstring)
}

/// How `name` matches `needle`, an ASCII-lowercased text: whole, by its
/// start, or not at all.
fn name_match(name: &str, needle: &str) -> Option<Match> {
    let head = name.as_bytes().get(..needle.len())?;
    if !head.eq_ignore_ascii_case(needle.as_bytes()) {
        return None;
    }
    match name.len() == needle.len() {
        true => Some(Match::ExactName),
        false => Some(Match::NamePrefix),
    }
}

/// The path of `scope` with its segments joined by `::`, and the byte its
/// last segment starts at.
fn joined(scopes: Scopes<'_>, scope: ScopeId) -> (String, usize) {
    let mut segments: Vec<&Segment> = scopes.path_from_end(scope).collect();
    segments.reverse();
    let mut joined = String::new();
    let mut name_at = 0;
    for (at, segment) in segments.into_iter().enumerate() {
        if at > 0 {
            joined.push_str("::");
        }
        name_at = joined.len();
        joined.push_str(&segment.to_string());
    }
    (joined, name_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::testing::facts;

    /// What a search of `text` in `tree` finds, each hit by its kind of
    /// path and the path, in rank.
    fn found(tree: &CodeTree<'_>, text: &str) -> Vec<String> {
        let hits = tree.search(text).into_iter();
        let spelled = hits.map(|hit| match &hit.found {
            Found::Node(node) => format!("{:?} node {}", hit.matched, node.address()),
            Found::Definition(definition) => format!(
                "{:?} {} {}",
                hit.matched,
                definition.file.address(),
                definition.path
            ),
        });
        spelled.collect()
    }

    #[test]
    fn a_node_is_found_by_its_path_and_its_last_segment_and_an_anchored_one_too() {
        let files = [
            (
                "Cargo.toml",
                "[package]
",
            ),
            (
                "src/lib.rs",
                "mod alpha;
",
            ),
            (
                "src/alpha.rs",
                "mod beta;
",
            ),
            (
                "src/alpha/beta.rs",
                "pub fn beta() {}
",
            ),
        ];
        let entries = [("README.md", crate::code::Entry::Unindexed)];
        let facts = facts(&files, &entries);
        let tree = CodeTree::of(&facts, ["README.md"]);

        assert_eq!(
            found(&tree, "BETA"),
            [
                "ExactName src/alpha.rs beta",
                "ExactName src/alpha/beta.rs beta",
                "NamePrefix node src/alpha/beta.rs",
            ],
            "a `mod` declaration is a definition of its file"
        );
        assert_eq!(
            found(&tree, "a/b"),
            ["PathSubstring node src/alpha/beta.rs"],
            "a module's path is matched no more: `alpha::b` finds nothing"
        );
        assert_eq!(found(&tree, "alpha::b"), Vec::<String>::new());
        assert_eq!(found(&tree, "readme"), ["NamePrefix node README.md"]);
    }

    #[test]
    fn hits_of_one_match_are_ranked_by_the_shorter_path_then_its_bytes() {
        let files = [
            ("ab.rs", ""),
            ("b/ab.rs", ""),
            ("a/ab.rs", ""),
            (
                "abc.rs",
                "fn ab() {}
",
            ),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        assert_eq!(
            found(&tree, "ab"),
            [
                "ExactName abc.rs ab",
                "NamePrefix node ab.rs",
                "NamePrefix node abc.rs",
                "NamePrefix node a/ab.rs",
                "NamePrefix node b/ab.rs",
            ]
        );
    }
}
