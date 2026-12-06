//! The imports of a file that resolve to no file, those a level counts in
//! its unresolved imports, listed as a file's frame gives them
//! ([`CodeTree::unresolved_imports`]): each read again by the rule its
//! edges were read by (`imports/resolver.rs`), so the list holds what the
//! count counts. None is known of a file whose imports the index does not
//! read ([`CodeTree::imports_are_read`]).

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
    /// then path: none of a file of data or prose, and none in a tree that
    /// reads no edge. `None` where the index does not read its imports.
    pub(crate) fn unresolved_imports(&self, path: &str) -> Option<Vec<UnresolvedImport>> {
        if !self.imports_are_read(path) {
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

    /// Whether the index reads the imports of the file at `path`, so which
    /// of them resolve is known: the one answer of a level's count and of
    /// a rule's names (`rules/names.rs`). A source file or a manifest the
    /// walk takes is read where it holds an index of it and its language's
    /// imports ([`FileKind::imports_are_read`]). Data, prose and a file of
    /// no kind import nothing; code an anchor brings from outside the walk
    /// is read with no edge followed, so its imports are not.
    pub(crate) fn imports_are_read(&self, path: &str) -> bool {
        let is_code = |kind: FileKind| kind.is_code() || file_name(path) == MANIFEST;
        let Some(&(kind, _)) = self.files.get(path).filter(|(kind, _)| is_code(*kind)) else {
            return !FileKind::of(path).is_some_and(is_code);
        };
        let indexed = match self.facts.entries.get(path) {
            Some(Entry::File { index, .. }) => index.is_ok(),
            // A file the walk takes has a file's entry.
            Some(Entry::Directory | Entry::Unreached | Entry::Unindexed) | None => false,
        };
        indexed && kind.imports_are_read()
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
