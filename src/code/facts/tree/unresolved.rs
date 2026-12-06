//! The imports of a file that resolve to no file, those a level counts in
//! its unresolved imports, listed as a file's frame gives them
//! ([`CodeTree::unresolved_imports`]): each read again by the rule its
//! edges were read by (`imports/resolver.rs`), so the list holds what the
//! count counts. None is known of code whose imports the index does not
//! read ([`CodeTree::is_code_with_unread_imports`]).

use super::code_tree::CodeTree;
use crate::code::facts::anchors::Entry;
use crate::code::facts::crates::MANIFEST;
use crate::code::facts::imports::{Reader, Resolver};
use crate::code::facts::path::file_name;
use crate::code::index::{FileIndex, FileKind};

/// An import of a file that resolves to no file: the line of its last
/// segment, and its path as spelled, a glob's ending `::*` and a macro
/// invoked by name alone ending `!`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct UnresolvedImport {
    pub(crate) line: usize,
    pub(crate) path: String,
}

impl CodeTree<'_> {
    /// The imports of the file at `path` that resolve to no file, by line,
    /// then path: none of a file of data, prose or a kind no resolver
    /// reads, and none in a tree that reads no edge. `None` for code whose
    /// imports the index does not read.
    pub(crate) fn unresolved_imports(&self, path: &str) -> Option<Vec<UnresolvedImport>> {
        if self.is_code_with_unread_imports(path) {
            return None;
        }
        let (Some(held), Some((&file, &(_, index)))) =
            (&self.edge_names, self.files.get_key_value(path))
        else {
            return Some(Vec::new());
        };
        let found = (&self.files, &self.places);
        let modules = (&self.resolved, held);
        let reads = &self.first_reads;
        let mut resolver = Resolver::of(found, &self.paths, modules, Reader::Edges, reads);
        Some(resolver.unresolved(file, index))
    }

    /// Whether the file at `path` is code whose imports the index does not
    /// read, so which of them resolve is unknown: the one answer of a
    /// level's count of such files and of the files a rule's names leave
    /// unknown whole (`rules/names.rs`). Source and manifests are code; the
    /// imports of one the walk takes are read where the index holds it and
    /// reads its language's imports ([`FileKind::imports_are_read`]). Code
    /// an anchor brings from outside the walk is read with no edge
    /// followed, so its imports are not. A file of data, prose or a kind no
    /// resolver reads is no code: the index holds no import of it and
    /// counts none, and no rule judges a name in it.
    pub(crate) fn is_code_with_unread_imports(&self, path: &str) -> bool {
        let is_code = |kind: FileKind| kind.is_code() || file_name(path) == MANIFEST;
        let Some(&(kind, _)) = self.files.get(path).filter(|(kind, _)| is_code(*kind)) else {
            return FileKind::of(path).is_some_and(is_code);
        };
        let indexed = match self.facts.entries.get(path) {
            Some(Entry::File { index, .. }) => index.is_ok(),
            // A file the walk takes has a file's entry.
            Some(Entry::Directory | Entry::Unreached | Entry::Unindexed) | None => false,
        };
        !(indexed && kind.imports_are_read())
    }
}

impl<'i> Resolver<'_, 'i> {
    /// The imports of `file`, whose index is `index`, that its edges count
    /// unresolved, by line, then path.
    fn unresolved(&mut self, file: &'i str, index: &'i FileIndex) -> Vec<UnresolvedImport> {
        let mut unresolved = Vec::new();
        for import in &index.rust.imports {
            if self.edge_target(file, import) == Some(None) {
                let mut path = index.rust.spelled(import.last);
                if import.kind.is_glob() {
                    path.push_str("::*");
                }
                let line = import.line;
                unresolved.push(UnresolvedImport { line, path });
            }
        }
        for invocation in &index.rust.invocations {
            if self.invoked_target(file, invocation) == Some(None) {
                let path = format!("{}!", invocation.name);
                let line = invocation.line;
                unresolved.push(UnresolvedImport { line, path });
            }
        }
        unresolved.sort_unstable();
        unresolved
    }
}

#[cfg(test)]
mod tests {
    use super::super::code_tree::CodeTree;
    use crate::code::testing::facts;

    #[test]
    fn a_files_unresolved_imports_are_listed_as_spelled_by_line() {
        let files = [
            ("Cargo.toml", "[package]\n"),
            ("src/lib.rs", "mod a;\nmod b;\nmod c;\nmod user;\n"),
            ("src/a.rs", "pub use crate::b::*;\n"),
            ("src/b.rs", "macro_rules! mm {\n    () => {};\n}\n"),
            (
                "src/c.rs",
                "macro_rules! mm {\n    () => {};\n}\npub fn h() {}\n",
            ),
            (
                "src/user.rs",
                "use crate::nowhere::*;\nfn f() {\n    crate::a::x();\n    mm!();\n    crate::c::h();\n}\n",
            ),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);

        let listed: Vec<String> = tree
            .unresolved_imports("src/user.rs")
            .unwrap()
            .into_iter()
            .map(|import| format!("{} {}", import.line, import.path))
            .collect();

        assert_eq!(listed, ["1 crate::nowhere::*", "3 crate::a::x", "4 mm!"]);
    }
}
