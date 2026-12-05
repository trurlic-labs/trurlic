//! What the tests read an index through: a file's index, alone or in a
//! tree of C and C++ headers, the facts of a tree of files, the files
//! under a directory and those of a fixture tree, each definition's path
//! and the text of its span, and the inputs several modules' tests share,
//! a chain of modules among them. The boundary tests (`crate::purity`) read a
//! Rust file's tree, its tokens and its paths through the index's one
//! reader of Rust paths, and a manifest's index, through it too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::facts::{CodeFacts, Entry, FileFault};
use super::index::{FileKind, Indexed, ScopeId, Symbol};
use super::parse::{BlankMacros, FileMacros, Rules, lexed, syntax_of};

pub(crate) use super::index::Scopes;
pub(crate) use super::parse::{
    End, Led, PathKind, Reading, is_attribute, is_comment, is_inline_module, joined, lead, parse,
    text_of,
};

/// The index of `bytes`, a file of `kind` alone in its tree: a C or C++
/// file blanks what its own `#define`s make blankable.
pub(crate) fn index(kind: FileKind, bytes: &[u8]) -> Indexed {
    index_in("", kind, bytes, &BlankMacros::default())
}

/// The facts of a tree of `files`, each a path and its text, indexed by
/// the kind its name gives and taken by the walk, and of `other` entries
/// as they are, which only an anchor brought in.
pub(crate) fn facts(files: &[(&str, &str)], other: &[(&str, Entry)]) -> CodeFacts {
    let walked: BTreeSet<String> = files.iter().map(|(path, _)| (*path).to_owned()).collect();
    let mut entries: BTreeMap<String, Entry> = files
        .iter()
        .map(|(path, text)| {
            let kind = FileKind::of(path).unwrap();
            let file = Entry::File {
                kind,
                lines: Some(super::index::line_count(text.as_bytes())),
                index: index(kind, text.as_bytes()).map_err(FileFault::Index),
            };
            ((*path).to_owned(), file)
        })
        .collect();
    entries.extend(
        other
            .iter()
            .map(|(path, entry)| ((*path).to_owned(), entry.clone())),
    );
    CodeFacts::new(entries, walked)
}

/// A crate of `count` files beside its root, `src/m0.rs` on, its root and
/// each declaring the next as `m` by a `#[path]`: a chain of modules one
/// segment deeper in each file, the last declaring a file that is not.
pub(crate) fn module_chain(count: usize) -> Vec<(String, String)> {
    let declare = |n: usize| format!("#[path = \"m{n}.rs\"]\nmod m;\n");
    let mut files = vec![
        ("Cargo.toml".to_owned(), "[package]\n".to_owned()),
        ("src/lib.rs".to_owned(), declare(0)),
    ];
    files.extend((0..count).map(|n| (format!("src/m{n}.rs"), declare(n + 1))));
    files
}

/// Each file under `dir` of `tests/fixtures/`, by its path from `dir`,
/// with its text: a manifest's name loses its `.fixture`, which keeps
/// cargo from taking its directory for a package.
pub(crate) fn fixture(dir: &str) -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(dir);
    let files = files_under(&root).into_iter().map(|path| {
        let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
        let name = name.trim_end_matches(".fixture").to_owned();
        (name, std::fs::read_to_string(&path).unwrap())
    });
    files.collect()
}

/// Every file under `root`, a directory of the crate's, in path order.
pub(crate) fn files_under(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => pending.push(path),
                false => files.push(path),
            }
        }
    }
    files.sort();
    files
}

/// The index of `bytes`, the file at `path` of `kind`, in a tree whose
/// headers' sets are `tree`.
pub(super) fn index_in(path: &str, kind: FileKind, bytes: &[u8], tree: &BlankMacros) -> Indexed {
    let macros = match kind.blanks_macros() {
        true => tree.of_file(path, &lexed(bytes)),
        false => FileMacros::default(),
    };
    super::dispatch::index(kind, bytes, &macros)
}

/// Each definition of `text`, a file of `kind`, as its path joined by
/// `::` and the text of its span, in the index's order.
pub(super) fn defined(kind: FileKind, text: &str) -> Vec<(String, &str)> {
    let index = index(kind, text.as_bytes()).unwrap();
    let scopes = Scopes(&index.scopes);
    index
        .definitions
        .iter()
        .map(|d| (path(scopes, d.scope), &text[d.span.start..d.span.end]))
        .collect()
}

/// The path of `scope`, its segments joined by `::`.
pub(crate) fn path(scopes: Scopes<'_>, scope: ScopeId) -> String {
    let mut segments: Vec<String> = scopes
        .path_from_end(scope)
        .map(ToString::to_string)
        .collect();
    segments.reverse();
    segments.join("::")
}

/// The text of each definition of `text`, a file of `kind`, that
/// `symbol` names.
pub(super) fn named<'t>(kind: FileKind, text: &'t str, symbol: &str) -> Vec<&'t str> {
    let symbol = Symbol::parse(symbol, syntax_of(kind)).unwrap();
    let index = index(kind, text.as_bytes()).unwrap();
    let scopes = Scopes(&index.scopes);
    index
        .definitions
        .iter()
        .filter(|d| symbol.names(d.kind, scopes.path_from_end(d.scope)))
        .map(|d| &text[d.span.start..d.span.end])
        .collect()
}

/// The rules of `source`, a Python query of a test.
pub(in crate::code) fn python_rules(source: &str) -> Rules {
    Rules::compile(tree_sitter_python::LANGUAGE.into(), source).unwrap()
}

/// A file whose blocks nest `depth` deep, each one space deeper, whose
/// innermost line holds an f-string: the input that, past some 380
/// widths, makes tree-sitter-python's scanner abort the process.
pub(super) fn nested_ifs(depth: usize) -> String {
    let mut text = String::new();
    for level in 0..depth {
        text.push_str(&format!("{}if x:\n", " ".repeat(level)));
    }
    text.push_str(&format!("{}y = f\"{{z}}\"\n", " ".repeat(depth)));
    text
}
