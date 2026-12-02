use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::PathBuf;

use tempfile::TempDir;

use super::findings::{anchor_paths, checked_findings, tree_findings};
use super::reads::{Reads, Scope, read_paths, read_tree};
use super::repair::{Seen, still_holding};
use crate::code::{
    CodeFacts, CodeTree, Entry, FileKind, MAX_SOURCE_BYTES, Resolution, SpanHash, Target,
};
use crate::store::corpus::Corpus;
use crate::store::testing::{empty_state, sample_decision, setup_store};
use crate::store::{Anchor, ProjectState, Store, SymbolsKey};

/// The per-construct fixture corpus, `tests/fixtures/code/`. Its manifests
/// are named `Cargo.toml.fixture`, so cargo takes no directory of the
/// repository for a package of its own; the copy names them `Cargo.toml`.
fn fixture_tree() -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code");
    let mut pending = vec![source.clone()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(&source).unwrap().to_str().unwrap();
            let target = tmp.path().join(relative.trim_end_matches(".fixture"));
            if path.is_dir() {
                fs::create_dir_all(&target).unwrap();
                pending.push(path);
            } else {
                fs::copy(&path, &target).unwrap();
            }
        }
    }
    let store = setup_store(tmp.path());
    (tmp, store)
}

fn anchor(file: &str, symbol: &str) -> Anchor {
    Anchor::new(
        file.to_owned(),
        (!symbol.is_empty()).then(|| symbol.to_owned()),
    )
    .unwrap()
}

/// What `resolution` is, without its spans and hash: `symbol` for one
/// definition, `n definitions` for the set of one path.
fn outcome(resolution: &Resolution) -> String {
    match resolution.to_string() {
        text if text.starts_with("resolves to lines") => SYMBOL.to_owned(),
        text => match text.strip_prefix("resolves to ") {
            Some(set) if set.contains(" definitions: ") => {
                set.split(':').next().unwrap_or_default().to_owned()
            }
            Some(_) | None => text,
        },
    }
}

/// The facts of the tree at `store`'s code root: every source the walk
/// takes and what is at each of `anchored`, the cache filled as a call
/// fills it.
fn gather<'a>(store: &Store, anchored: impl Iterator<Item = &'a str>) -> CodeFacts {
    let mut reads = Reads::of_tree(store);
    let (entries, walked) = read_tree(store, store.code_root(), Scope::Tree, anchored, &mut reads);
    reads.write(store);
    CodeFacts::new(entries, walked)
}

/// What each of `cases` resolves to in the tree of `store`.
fn resolve_all(store: &Store, cases: &[(&str, &str, &str)]) -> Vec<String> {
    let anchors: Vec<Anchor> = cases.iter().map(|(f, s, _)| anchor(f, s)).collect();
    let facts = gather(store, anchors.iter().map(Anchor::file));
    anchors
        .iter()
        .map(|anchor| format!("{anchor} -> {}", outcome(&facts.resolve(anchor))))
        .collect()
}

fn expected(cases: &[(&str, &str, &str)]) -> Vec<String> {
    cases
        .iter()
        .map(|(f, s, want)| format!("{} -> {want}", anchor(f, s)))
        .collect()
}

const SYMBOL: &str = "symbol";
/// The two definitions of one path a symbol names.
const TWO: &str = "2 definitions";
const TWO_PATHS: &str = "its symbol names definitions of 2 paths";
const DEEPER: &str = "its file nests a path deeper than 64 segments";
const MISSING: &str = "its file defines nothing its symbol names";
const LEDGER: &str = "crates/ledger/src/lib.rs";
const BOOKS: &str = "crates/ledger/src/books/mod.rs";
const RULES: &str = "crates/ledger/src/rules.rs";

/// One case per construct: the anchor's file and symbol, and what it
/// resolves to.
const RUST_CASES: &[(&str, &str, &str)] = &[
    (LEDGER, "PAGE_SIZE", SYMBOL),
    (LEDGER, "OPENED", SYMBOL),
    (LEDGER, "page_count", SYMBOL),
    (LEDGER, "tally", SYMBOL),
    (LEDGER, "helper_in_a_template", MISSING),
    (LEDGER, "Book", SYMBOL),
    (LEDGER, "archive::Book", SYMBOL),
    (LEDGER, "Book::title", SYMBOL),
    (LEDGER, "Book::pages", TWO),
    (LEDGER, "Book::pages()", SYMBOL),
    (LEDGER, "Book::title()", MISSING),
    (
        LEDGER,
        "Book::pages(n)",
        "its symbol holds something between the parentheses of its `()`",
    ),
    (
        LEDGER,
        "Book::<Display>()",
        "its symbol ends in `()` after a trait segment",
    ),
    (
        LEDGER,
        "Book::pages)",
        "its symbol has a parenthesis that does not pair",
    ),
    (LEDGER, "Book::new", SYMBOL),
    (LEDGER, "Book::close", SYMBOL),
    (LEDGER, "Weight", SYMBOL),
    (LEDGER, "PageCount", SYMBOL),
    (LEDGER, "Raw::bits", SYMBOL),
    (LEDGER, "Entry::Blank", SYMBOL),
    (LEDGER, "Amount", SYMBOL),
    (LEDGER, "Entry::Transfer::from", SYMBOL),
    (LEDGER, "from", "its symbol names definitions of 3 paths"),
    (LEDGER, "Book::<Display>::fmt", SYMBOL),
    (LEDGER, "Book::<fmt::Display>::fmt", SYMBOL),
    (LEDGER, "Book::fmt", SYMBOL),
    (LEDGER, "fmt", TWO_PATHS),
    (LEDGER, "Book::<Display>", SYMBOL),
    (LEDGER, "Weight::<Debug>", SYMBOL),
    (LEDGER, "Book::<From<Entry>>::from", SYMBOL),
    (LEDGER, "Book::<From<Entry>>", SYMBOL),
    (LEDGER, "<From<Weight>>", SYMBOL),
    (LEDGER, "Book::<From>::from", TWO_PATHS),
    (LEDGER, "Book::from", TWO_PATHS),
    (LEDGER, "From<Entry>", MISSING),
    (LEDGER, "Book::<Audit>::audit", SYMBOL),
    (LEDGER, "Book::<Audit>::Report", SYMBOL),
    (LEDGER, "Audit::audit", SYMBOL),
    (LEDGER, "audit", TWO_PATHS),
    (LEDGER, "Audit::Report", SYMBOL),
    (LEDGER, "Audit::summary", SYMBOL),
    (LEDGER, "DEPTH", TWO_PATHS),
    (LEDGER, "Audit::DEPTH", SYMBOL),
    (LEDGER, "books", SYMBOL),
    (LEDGER, "archive", SYMBOL),
    (LEDGER, "seal", SYMBOL),
    (LEDGER, "reconcile", SYMBOL),
    (LEDGER, "tests::reconcile", SYMBOL),
    (LEDGER, "reconcile::weigh", SYMBOL),
    (LEDGER, "moved", MISSING),
    (LEDGER, "Catalog", SYMBOL),
    (LEDGER, "Rack", SYMBOL),
    (LEDGER, "Shelf", MISSING),
    (LEDGER, "Imported", MISSING),
    (LEDGER, "external_total", SYMBOL),
    (LEDGER, "LedgerView", MISSING),
    (LEDGER, "CURRENT", MISSING),
    (LEDGER, "vanished", MISSING),
    (LEDGER, "Phantom", MISSING),
    (LEDGER, "LedgerView::book", MISSING),
    (LEDGER, "SPELLINGS", SYMBOL),
    (
        LEDGER,
        "Book::<Display",
        "its symbol has an angle bracket that does not pair",
    ),
    (LEDGER, "Book::", "its symbol has an empty segment"),
    (BOOKS, "CatalogId", MISSING),
    (BOOKS, "CatalogId::new", MISSING),
    (BOOKS, "NotAType", MISSING),
    (BOOKS, "book_id", SYMBOL),
    (RULES, "sign", SYMBOL),
    (RULES, "commented::helper", SYMBOL),
    (RULES, "Listed", SYMBOL),
    (RULES, "flush", TWO),
    (RULES, "flush()", TWO),
    (RULES, "Disc::A::K", SYMBOL),
    (
        RULES,
        "a::spread",
        "its symbol names definitions of 2 paths",
    ),
    (RULES, "x::a::spread", TWO),
    (RULES, "r#Raw", SYMBOL),
    (RULES, "Raw::<From<u8>>::from", SYMBOL),
];

const SHELF: &str = "python/shelf.py";

/// One case per Python construct and outcome.
const PYTHON_CASES: &[(&str, &str, &str)] = &[
    (SHELF, "CAPACITY", SYMBOL),
    (SHELF, "LABEL", SYMBOL),
    (SHELF, "DEPTH", SYMBOL),
    (SHELF, "REST", SYMBOL),
    (SHELF, "_REGISTRY", SYMBOL),
    (SHELF, "Shelves", SYMBOL),
    (SHELF, "Pair", SYMBOL),
    (SHELF, "Path", TWO),
    (SHELF, "loads", SYMBOL),
    (SHELF, "json", MISSING),
    (SHELF, "os", MISSING),
    (SHELF, "open_shelf", SYMBOL),
    (SHELF, "open_shelf()", SYMBOL),
    (SHELF, "open_shelf::check", SYMBOL),
    (SHELF, "found", MISSING),
    (SHELF, "fetch", SYMBOL),
    (SHELF, "width", "3 definitions"),
    (SHELF, "Shelf", SYMBOL),
    (SHELF, "Shelf::limit", SYMBOL),
    (SHELF, "Shelf::limit()", MISSING),
    (SHELF, "Shelf::size", TWO),
    (SHELF, "Shelf::path", MISSING),
    (SHELF, "Shelf::__init__", SYMBOL),
    (SHELF, "Shelf::_tidy::sort_key", SYMBOL),
    (SHELF, "Slot::take", SYMBOL),
    (SHELF, "Shelf.blank", MISSING),
    (SHELF, "index", SYMBOL),
    (SHELF, "Book::pages", SYMBOL),
    (
        SHELF,
        "take(x)",
        "its symbol holds something between the parentheses of its `()`",
    ),
    ("python/shelf.pyi", "Shelf::size", SYMBOL),
    ("python/shelf.pyi", "open_shelf()", SYMBOL),
    ("python/conftest.py", "make_shelf", SYMBOL),
    ("python/checks.py", "AuditCase::setUp", SYMBOL),
    ("python/gui.pyw", "main", SYMBOL),
    ("bounds/deep.py", "m", SYMBOL),
    ("bounds/deeper.py", "m", DEEPER),
    ("bounds/wide.py", "x", SYMBOL),
    (
        "bounds/wider.py",
        "x",
        "its file starts its lines at more than 256 indentation widths",
    ),
    (
        "bounds/commented.py",
        "x",
        "its file starts its lines at more than 256 indentation widths",
    ),
];

const SHELF_TS: &str = "typescript/shelf.ts";
const SHELF_TEST: &str = "typescript/shelf.test.ts";

/// One case per TypeScript and JavaScript construct and outcome.
const TYPESCRIPT_CASES: &[(&str, &str, &str)] = &[
    (SHELF_TS, "CAPACITY", SYMBOL),
    (SHELF_TS, "CAPACITY()", MISSING),
    (SHELF_TS, "half()", SYMBOL),
    (SHELF_TS, "opened", SYMBOL),
    (SHELF_TS, "legacy", SYMBOL),
    (SHELF_TS, "rest", SYMBOL),
    (SHELF_TS, "sizes", MISSING),
    (SHELF_TS, "open", "3 definitions"),
    (SHELF_TS, "open::check", SYMBOL),
    (SHELF_TS, "check::local", MISSING),
    (SHELF_TS, "settle", SYMBOL),
    (SHELF_TS, "scan", SYMBOL),
    (SHELF_TS, "ambient", SYMBOL),
    (SHELF_TS, "flag", SYMBOL),
    (SHELF_TS, "weigh", TWO_PATHS),
    (SHELF_TS, "Base::weigh", SYMBOL),
    (SHELF_TS, "Shelf::read", SYMBOL),
    (SHELF_TS, "Shelf::size", TWO),
    (SHELF_TS, "Shelf::make()", TWO),
    (SHELF_TS, "Shelf::#hidden", SYMBOL),
    (SHELF_TS, "Shelf::odd name", SYMBOL),
    (SHELF_TS, "Shelf::constructor", SYMBOL),
    (SHELF_TS, "Shelf::path", MISSING),
    (SHELF_TS, "Crate::carry", SYMBOL),
    (SHELF_TS, "Book", TWO),
    (SHELF_TS, "Book::author", SYMBOL),
    (SHELF_TS, "Book::isbn-13", SYMBOL),
    (SHELF_TS, "Point::norm()", SYMBOL),
    (SHELF_TS, "Point::x", SYMBOL),
    (SHELF_TS, "Width", SYMBOL),
    (SHELF_TS, "Color::Blue-ish", SYMBOL),
    (SHELF_TS, "shelf.config::load", SYMBOL),
    (SHELF_TS, "Index::Pages::find", SYMBOL),
    (SHELF_TS, "Pages::hidden", SYMBOL),
    (SHELF_TS, "Index::Pages::tools::make", SYMBOL),
    (SHELF_TS, "api::get", SYMBOL),
    (SHELF_TS, "api::post()", SYMBOL),
    (SHELF_TS, "api::limit", MISSING),
    (SHELF_TS, "Later", SYMBOL),
    (SHELF_TS, "Renamed", MISSING),
    (SHELF_TS, "readFile", MISSING),
    (SHELF_TEST, "Shelf::opens a path", SYMBOL),
    (SHELF_TEST, "made()", SYMBOL),
    (SHELF_TEST, "with %s books::holds ${count}", SYMBOL),
    (SHELF_TEST, "Shelf::reads a::b and calls run()", SYMBOL),
    (SHELF_TEST, "handles f(x)", SYMBOL),
    // `test.todo("weighs")` passes no function, so it is no test.
    (SHELF_TEST, "weighs", MISSING),
    ("typescript/card.tsx", "default", SYMBOL),
    ("typescript/card.tsx", "Badge()", SYMBOL),
    ("typescript/card.tsx", "Panel::render", SYMBOL),
    ("typescript/legacy.js", "resolveShelf", SYMBOL),
    ("typescript/legacy.js", "helpers::trim", SYMBOL),
    ("typescript/legacy.js", "Store::count", SYMBOL),
    ("typescript/legacy.js", "extra", MISSING),
    ("typescript/view.jsx", "default::render", SYMBOL),
    ("typescript/shelf.d.ts", "openShelf", SYMBOL),
    // tree-sitter-typescript reads the `<` that starts a call signature on
    // a line of its own as type arguments, where TypeScript reads a new
    // member: the parse fails, and the file defines nothing.
    ("typescript/signatures.ts", "after", MISSING),
    (
        "typescript/__tests__/helpers.js",
        "helpers::makes a shelf",
        SYMBOL,
    ),
    ("bounds/deep.ts", "x", SYMBOL),
    ("bounds/deeper.ts", "x", DEEPER),
    ("bounds/deep.js", "m", SYMBOL),
    ("bounds/deeper.js", "m", DEEPER),
];

const OTHER_CASES: &[(&str, &str, &str)] = &[
    ("Cargo.toml", "workspace", SYMBOL),
    ("Cargo.toml", "workspace::lints", SYMBOL),
    ("Cargo.toml", "lints::clippy::unwrap_used", SYMBOL),
    ("Cargo.toml", "clippy::expect_used", MISSING),
    ("Cargo.toml", "profile::release::panic", SYMBOL),
    ("Cargo.toml", "bench::name", TWO),
    ("Cargo.toml", "bench", SYMBOL),
    ("settings.json", "stages::order", SYMBOL),
    ("settings.json", "parallel", SYMBOL),
    ("settings.json", "dup", TWO),
    ("settings.json", "rules::name", TWO),
    ("settings.json", "order::stages", MISSING),
    (
        "broken.json",
        "stages",
        "its file does not parse, near byte 0",
    ),
    ("Makefile", "ci", SYMBOL),
    ("Makefile", "install", TWO),
    ("Makefile", "twice", SYMBOL),
    ("Makefile", "check-format", SYMBOL),
    ("Makefile", ".PHONY", SYMBOL),
    ("Makefile", "VERSION", MISSING),
    ("Makefile", "ci()", MISSING),
    ("Makefile", "lint", MISSING),
    ("Makefile", "fake", MISSING),
    ("Makefile", "TEMPLATE", MISSING),
    ("docs/guide.md", "Install::From source", SYMBOL),
    ("docs/guide.md", "Guide::Use", SYMBOL),
    ("docs/guide.md", "Notes", TWO),
    ("docs/guide.md", "Not a heading", MISSING),
    ("docs/guide.md", "source", MISSING),
    ("docs/guide.md", "Hidden by tildes", MISSING),
    ("docs/guide.md", "Guide::Store::open", SYMBOL),
    ("docs/guide.md", "Calling run()", SYMBOL),
    ("docs/guide.md", "Install (Linux)", SYMBOL),
    ("settings.json", "f()", SYMBOL),
    ("settings.json", "g(x)", SYMBOL),
    ("settings.json", "caf\u{e9}", SYMBOL),
    ("bounds/deep.json", "a", SYMBOL),
    ("bounds/deeper.json", "a", DEEPER),
    ("bounds/deep.toml", "key", SYMBOL),
    ("bounds/deeper.toml", "key", DEEPER),
    ("bounds/deep.md", "b", SYMBOL),
    ("bounds/deeper.md", "b", DEEPER),
    ("bounds/deep.rs", "m", SYMBOL),
    ("bounds/deeper.rs", "m", DEEPER),
    (
        "ci.yml",
        "on",
        "its symbol is on a kind of file no resolver reads",
    ),
    ("ci.yml", "", "resolves to the file"),
    (LEDGER, "", "resolves to the file"),
    ("docs", "", "resolves to the directory"),
    ("docs", "Guide", "its symbol is on a directory"),
    ("gone.rs", "", "nothing is at its path"),
    ("gone.rs", "x", "nothing is at its path"),
    ("docs/guide.md/x", "", "nothing is at its path"),
];

const SHELF_H: &str = "c/shelf.h";
const SHELF_C: &str = "c/shelf.c";
const SHELF_HPP: &str = "cpp/shelf.hpp";
const SHELF_CC: &str = "cpp/shelf.cc";

/// One case per C and C++ construct and outcome: a header and its source,
/// a prototype beside its definition, `#if` arms, overloads, a template
/// and its specialization, operators, a destructor, conversions, and what
/// the macro blanking reads and leaves.
const C_FAMILY_CASES: &[(&str, &str, &str)] = &[
    (SHELF_H, "shelf_open", SYMBOL),
    (SHELF_C, "shelf_open", SYMBOL),
    (SHELF_C, "shelf_open()", SYMBOL),
    (SHELF_C, "sort_books", TWO),
    (SHELF_C, "weigh", TWO),
    (SHELF_C, "legacy", SYMBOL),
    (SHELF_C, "pick", SYMBOL),
    (SHELF_C, "SWAP", SYMBOL),
    (SHELF_C, "shelf_open::local::unused", SYMBOL),
    (SHELF_H, "shelf", TWO),
    (SHELF_H, "book::pages", SYMBOL),
    (SHELF_H, "shelf::place::row", SYMBOL),
    (SHELF_H, "shelf::tag", SYMBOL),
    (SHELF_H, "shelf::full", MISSING),
    (SHELF_H, "shelf_state::SHELF_OPEN", SYMBOL),
    (SHELF_H, "SHELF_API", TWO),
    (SHELF_H, "shelf_visit", SYMBOL),
    (SHELF_HPP, "shelf::model::Book", SYMBOL),
    (SHELF_HPP, "Book::Book", TWO),
    (SHELF_HPP, "Book::~Book", SYMBOL),
    (SHELF_HPP, "Book::operator==", SYMBOL),
    (SHELF_HPP, "Book::operator()", SYMBOL),
    (SHELF_HPP, "Book::operator()()", SYMBOL),
    (SHELF_HPP, "Book::operator bool", SYMBOL),
    (SHELF_HPP, "Book::operator<", SYMBOL),
    (SHELF_HPP, "Book::pages()", SYMBOL),
    (SHELF_HPP, "Box", TWO),
    (SHELF_HPP, "Box::get", TWO),
    (SHELF_HPP, "heavier", TWO),
    (SHELF_HPP, "weigh", TWO),
    (SHELF_HPP, "edition::v2::number", SYMBOL),
    (SHELF_HPP, "hidden_count", SYMBOL),
    (SHELF_HPP, "Catalog", MISSING),
    (SHELF_CC, "Book::operator==", SYMBOL),
    (SHELF_CC, "Book::operator int", SYMBOL),
    (SHELF_CC, "Box::get", TWO),
    (SHELF_CC, "tidy", TWO),
    (SHELF_CC, "stocked", SYMBOL),
    (SHELF_CC, "shelf::stocked", MISSING),
    ("cpp/shelf_test.cc", "BookTest::StartsEmpty", SYMBOL),
];

#[test]
fn each_construct_of_the_fixture_corpus_resolves_as_stated() {
    let (_tmp, store) = fixture_tree();

    assert_eq!(resolve_all(&store, RUST_CASES), expected(RUST_CASES));
    assert_eq!(resolve_all(&store, PYTHON_CASES), expected(PYTHON_CASES));
    assert_eq!(
        resolve_all(&store, TYPESCRIPT_CASES),
        expected(TYPESCRIPT_CASES)
    );
    assert_eq!(resolve_all(&store, OTHER_CASES), expected(OTHER_CASES));
    assert_eq!(
        resolve_all(&store, C_FAMILY_CASES),
        expected(C_FAMILY_CASES)
    );
}

#[test]
fn a_resolved_symbol_carries_the_span_and_hash_of_its_definition() {
    let (tmp, store) = fixture_tree();
    let weigh = anchor(LEDGER, "reconcile::weigh");
    let resolution = gather(&store, [LEDGER].into_iter()).resolve(&weigh);
    let text = fs::read_to_string(tmp.path().join(LEDGER)).unwrap();
    let line = text.lines().position(|l| l.contains("fn weigh")).unwrap() + 1;

    assert_eq!(outcome(&resolution), SYMBOL, "{resolution}");
    assert!(
        resolution
            .to_string()
            .starts_with(&format!("resolves to lines {line}-{}", line + 3)),
        "{resolution}"
    );

    // A comment and a reformat leave the hash as it was; a token moves it.
    let path = tmp.path().join(LEDGER);
    let reformatted = text.replace(
        "        let _ = entry;\n        1\n",
        "        // Every entry weighs one.\n        let _ =   entry;   1\n",
    );
    fs::write(&path, &reformatted).unwrap();
    let hash = |resolution: &Resolution| {
        resolution
            .to_string()
            .rsplit(", ")
            .next()
            .unwrap()
            .to_owned()
    };
    let after = gather(&store, [LEDGER].into_iter()).resolve(&weigh);
    assert_eq!(hash(&after), hash(&resolution));
    fs::write(&path, reformatted.replace("1\n", "2\n")).unwrap();
    let changed = gather(&store, [LEDGER].into_iter()).resolve(&weigh);
    assert_ne!(hash(&changed), hash(&resolution));
}

/// The spans and the hash `resolution` names, when it is a symbol's.
fn named_set(resolution: &Resolution) -> (Vec<usize>, SpanHash) {
    match resolution {
        Resolution::Resolved(Target::Symbol(set)) => (
            set.spans().map(|span| span.first_line).collect(),
            set.hash(),
        ),
        other => panic!("{other}"),
    }
}

#[test]
fn a_symbol_of_one_path_resolves_to_each_of_its_definitions_with_one_hash() {
    let (tmp, store) = fixture_tree();
    let flush = anchor(RULES, "flush");
    let resolve = |anchor: &Anchor| gather(&store, [RULES].into_iter()).resolve(anchor);
    let text = fs::read_to_string(tmp.path().join(RULES)).unwrap();
    let lines: Vec<usize> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.starts_with("pub fn flush"))
        .map(|(at, _)| at)
        .collect();

    let (spans, hash) = named_set(&resolve(&flush));
    assert_eq!(
        spans, lines,
        "each twin, its attribute first, in file order"
    );

    // An edit to either twin moves the set's hash.
    let path = tmp.path().join(RULES);
    fs::write(
        &path,
        text.replacen("pub fn flush() {}", "pub fn flush() { 1; }", 1),
    )
    .unwrap();
    assert_ne!(named_set(&resolve(&flush)).1, hash);
    fs::write(
        &path,
        text.replace("pub fn flush() {}", "pub fn flush() { 2; }"),
    )
    .unwrap();
    assert_ne!(named_set(&resolve(&flush)).1, hash);
}

#[test]
fn hostile_files_are_refused_with_their_cause() {
    let (tmp, store) = fixture_tree();
    let big = File::create(tmp.path().join("big.json")).unwrap();
    big.set_len(u64::try_from(MAX_SOURCE_BYTES).unwrap() + 1)
        .unwrap();
    fs::write(tmp.path().join("bytes.md"), b"# Title\n\xff\n").unwrap();
    let mut cases = vec![
        (
            "big.json",
            "a",
            "its file is 4194305 bytes, over the 4194304 a source file may hold",
        ),
        ("bytes.md", "Title", "its file is not UTF-8 from byte 8"),
        ("big.json", "", "resolves to the file"),
    ];
    #[cfg(unix)]
    {
        let fifo = tmp.path().join("crates/ledger/src/fifo.rs");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        std::os::unix::fs::symlink("loop.rs", tmp.path().join("loop.rs")).unwrap();
        cases.extend([
            (
                "crates/ledger/src/fifo.rs",
                "x",
                "its file is not a regular file",
            ),
            ("crates/ledger/src/fifo.rs", "", "resolves to the file"),
            (
                "loop.rs",
                "x",
                "its file cannot be read: filesystem loop or indirection limit (e.g. symlink loop)",
            ),
            ("loop.rs", "", "resolves to the file"),
        ]);
    }

    assert_eq!(resolve_all(&store, &cases), expected(&cases));
}

/// The names of the cache's entries.
fn entries(store: &Store) -> BTreeSet<String> {
    let dir = store.root().join(".state/symbols");
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_warm_index_reads_the_cache_and_answers_as_a_cold_one() {
    let (_tmp, store) = fixture_tree();
    let cold = resolve_all(&store, RUST_CASES);
    let written = entries(&store);
    assert!(!written.is_empty());

    let warm = resolve_all(&store, RUST_CASES);

    assert_eq!(warm, cold);
    assert_eq!(entries(&store), written);
}

/// The line count and the index fault of each file of the tree at
/// `store`'s code root and of `anchored`, the cache filled as a call
/// fills it.
fn lines(store: &Store, anchored: &[&str]) -> BTreeMap<String, (Option<usize>, Option<String>)> {
    let mut reads = Reads::of_tree(store);
    let anchored = anchored.iter().copied();
    let (found, _) = read_tree(store, store.code_root(), Scope::Tree, anchored, &mut reads);
    reads.write(store);
    found
        .into_iter()
        .filter_map(|(path, entry)| match entry {
            Entry::File { lines, index, .. } => {
                Some((path, (lines, index.err().map(|fault| fault.to_string()))))
            }
            Entry::Directory | Entry::Unindexed => None,
        })
        .collect()
}

#[test]
fn a_file_read_has_its_line_count_cold_and_warm_refused_or_not_and_one_unread_has_none() {
    let (tmp, store) = tree_of(&[("final.rs", "fn a() {}\nfn b() {}\n"), ("empty.rs", "")]);
    fs::write(tmp.path().join("bytes.rs"), b"fn a() {}\n\xff\n").unwrap();
    let big = File::create(tmp.path().join("big.json")).unwrap();
    big.set_len(u64::try_from(MAX_SOURCE_BYTES).unwrap() + 1)
        .unwrap();
    let read = |count| (Some(count), None);
    let expected = BTreeMap::from([
        (
            "big.json".to_owned(),
            (
                None,
                Some("is 4194305 bytes, over the 4194304 a source file may hold".to_owned()),
            ),
        ),
        (
            "bytes.rs".to_owned(),
            (Some(2), Some("is not UTF-8 from byte 10".to_owned())),
        ),
        ("empty.rs".to_owned(), read(0)),
        ("final.rs".to_owned(), read(2)),
    ]);

    let cold = lines(&store, &["big.json"]);
    assert_eq!(cold, expected);
    assert!(!entries(&store).is_empty());
    assert_eq!(lines(&store, &["big.json"]), cold);
}

#[test]
fn an_entry_that_is_not_what_its_key_says_is_a_miss_and_is_replaced() {
    let (_tmp, store) = fixture_tree();
    let cold = resolve_all(&store, RUST_CASES);
    let dir = store.root().join(".state/symbols");
    let names: Vec<_> = entries(&store).into_iter().collect();
    // Every entry swapped with the next: each now holds another key.
    let bytes: Vec<_> = names
        .iter()
        .map(|n| fs::read(dir.join(n)).unwrap())
        .collect();
    for (name, other) in names.iter().zip(bytes.iter().cycle().skip(1)) {
        fs::write(dir.join(name), other).unwrap();
    }

    assert_eq!(resolve_all(&store, RUST_CASES), cold);
    for (name, before) in names.iter().zip(&bytes) {
        assert_eq!(&fs::read(dir.join(name)).unwrap(), before, "{name}");
    }
}

#[test]
fn a_busy_lock_skips_the_cache_write() {
    let (_tmp, store) = fixture_tree();
    let held = store.lock().unwrap();

    let cold = resolve_all(&store, RUST_CASES);
    assert!(entries(&store).is_empty());
    drop(held);

    assert_eq!(resolve_all(&store, RUST_CASES), cold);
    assert!(!entries(&store).is_empty());
}

/// The anchors of the graph are judged against the code root: `check`
/// names a planned anchor, `status`, which runs no git, gives it no
/// finding; both name a symbol on a directory malformed, and neither a
/// field and its getter, which resolve to one place.
#[test]
fn the_anchors_of_the_graph_are_judged_against_the_code_root() {
    let (tmp, store) = fixture_tree();
    let decision = r#"component = "project"
choice = "Books keep their pages"
reason = "A reason."
alternatives = ["None: rejected"]
status = "proposed"
created = "2026-01-01T00:00:00Z"
anchors = [
    { file = "crates/ledger/src/lib.rs", symbol = "Book::pages" },
    { file = "crates/ledger/src/lib.rs", symbol = "Book::torn" },
    { file = "docs" },
    { file = "docs", symbol = "intro" },
]
"#;
    fs::write(tmp.path().join(".trurlic/decisions/pages.toml"), decision).unwrap();
    let state = store.load_state().unwrap();

    let checked: Vec<String> = checked_findings(&store, &state.decisions)
        .findings
        .iter()
        .map(ToString::to_string)
        .collect();
    let unasked = tree_findings(&store, &state.decisions);

    let malformed =
        "anchor `docs::intro` of `pages` is malformed: its symbol is on a directory".to_owned();
    assert_eq!(
        checked,
        [
            malformed.clone(),
            format!(
                "anchor `{LEDGER}::Book::torn` of `pages` is planned: its file defines nothing its symbol names"
            )
        ]
    );
    let unasked: Vec<String> = unasked.iter().map(ToString::to_string).collect();
    assert_eq!(unasked, [malformed]);
}

/// A read of a few paths of another tree shares the call's one cache
/// write, so the keys of the calling tree stay live: the cache keeps them
/// however many entries the directory holds.
#[test]
fn a_read_of_another_tree_prunes_no_entry_of_the_calling_tree() {
    let (_tmp, store) = fixture_tree();
    let other = TempDir::new().unwrap();
    fs::write(other.path().join("lib.rs"), "pub fn elsewhere() {}").unwrap();
    resolve_all(&store, RUST_CASES);
    let written = entries(&store);
    // Strays past the bound a write of one live key would prune to.
    let dir = store.root().join(".state/symbols");
    for n in 0..300u32 {
        let mut key = [0; 32];
        key[..4].copy_from_slice(&n.to_le_bytes());
        fs::write(dir.join(SymbolsKey::new(key).to_string()), b"").unwrap();
    }

    let mut reads = Reads::of_tree(&store);
    let here = RUST_CASES.iter().map(|(file, _, _)| *file);
    read_tree(&store, store.code_root(), Scope::Tree, here, &mut reads);
    let there = BTreeSet::from(["lib.rs".to_owned()]);
    read_paths(&store, other.path(), there, &mut reads);
    reads.write(&store);

    assert!(entries(&store).is_superset(&written));
}

#[test]
fn a_file_at_the_cap_whose_parse_stack_runs_deep_is_indexed_on_the_worker_stack() {
    let tmp = TempDir::new().unwrap();
    let store = setup_store(tmp.path());
    // Each `(a|` keeps one more ambiguous link on the parse stack, within
    // the operations a byte: released by recursion, as the runtime once
    // did, this overflowed a 32 MiB stack and aborted the process.
    let cap = FileKind::TypeScript.max_bytes();
    let text = format!(
        "export const x = 1;\nlet y:{}",
        "(a|".repeat((cap - 26) / 3)
    );
    fs::write(tmp.path().join("deep.ts"), &text).unwrap();

    let facts = gather(&store, std::iter::empty());

    assert_eq!(outcome(&facts.resolve(&anchor("deep.ts", "x"))), SYMBOL);
}

/// Each definition of `facts`: its file and path, kind, role and
/// visibility, `-` for none.
fn statements(facts: &CodeFacts) -> Vec<String> {
    facts
        .definitions()
        .filter(|(file, ..)| !file.starts_with("bounds/"))
        .map(|(file, scopes, definition, role)| {
            let path = crate::code::testing::path(scopes, definition.scope);
            let visibility = definition
                .visibility
                .map_or("-".to_owned(), |v| format!("{v:?}"));
            format!(
                "{file} {} {:?} {role:?} {visibility}",
                path, definition.kind
            )
        })
        .collect()
}

/// Each definition of the fixture corpus as [`statements`] writes it: one
/// per kind of definition, the tests of each mark (`#[test]`,
/// `#[tokio::test]`, `#[bench]`, a `cfg` that holds only under `test`, an
/// inner `#![cfg(test)]`, a `proptest!` case, a file a `#[cfg(test)] mod`
/// declares, a file under `tests/`; a `test_*` function, a `Test*` class
/// and a `TestCase` subclass with what they hold, `conftest.py`,
/// `test_*.py` and a Python file under `tests/`; a `describe`, `it` or
/// `test` call, `*.test.ts`, `*.spec.jsx` and a file under `__tests__/`;
/// googletest's `TEST` and its kin, `*_test.cc` and a C file under
/// `tests/`) and each visibility.
const STATEMENTS: &[&str] = &[
    "Cargo.toml workspace Key Code -",
    "Cargo.toml workspace::members Key Code -",
    "Cargo.toml workspace::dependencies Key Code -",
    "Cargo.toml workspace::dependencies::ledger Key Code -",
    "Cargo.toml workspace::dependencies::ledger::path Key Code -",
    "Cargo.toml workspace::lints::clippy Key Code -",
    "Cargo.toml workspace::lints Key Code -",
    "Cargo.toml workspace::lints::clippy::unwrap_used Key Code -",
    "Cargo.toml workspace::lints::rust Key Code -",
    "Cargo.toml workspace::lints::rust::unsafe_code Key Code -",
    "Cargo.toml profile Key Code -",
    "Cargo.toml profile::release Key Code -",
    "Cargo.toml profile::release::panic Key Code -",
    "Cargo.toml profile::release::lto Key Code -",
    "Cargo.toml bench Key Code -",
    "Cargo.toml bench::name Key Code -",
    "Cargo.toml bench::name Key Code -",
    "Makefile .PHONY Target Code -",
    "Makefile ci Target Code -",
    "Makefile test Target Code -",
    "Makefile check-format Target Code -",
    "Makefile install Target Code -",
    "Makefile install Target Code -",
    "Makefile twice Target Code -",
    "Makefile twice Target Code -",
    "c/shelf.c SHELF_DONE Macro Code -",
    "c/shelf.c SWAP Macro Code -",
    "c/shelf.c ROOM Macro Code -",
    "c/shelf.c shelf_opened Variable Code Public",
    "c/shelf.c verbose Variable Code Private",
    "c/shelf.c sort_books Function Code Private",
    "c/shelf.c shelf_open Function Code Public",
    "c/shelf.c shelf_open::local Struct Code Public",
    "c/shelf.c shelf_open::local::unused Field Code Public",
    "c/shelf.c shelf_close Function Code Public",
    "c/shelf.c sort_books Function Code Private",
    "c/shelf.c shelf_scan Function Code Private",
    "c/shelf.c shelf_rank Function Code Private",
    "c/shelf.c weigh Function Code Private",
    "c/shelf.c weigh Function Code Private",
    "c/shelf.c pick Function Code Public",
    "c/shelf.c shelf_pick_pick Function Code Public",
    "c/shelf.c legacy Function Code Public",
    "c/shelf.c shelf_log Function Code Public",
    "c/shelf.c shelf_outside Function Code Public",
    "c/shelf.h SHELF_H Macro Code -",
    "c/shelf.h SHELF_API Macro Code -",
    "c/shelf.h SHELF_API Macro Code -",
    "c/shelf.h SHELF_PRINTF Macro Code -",
    "c/shelf.h SHELF_STATIC Macro Code -",
    "c/shelf.h SI Macro Code -",
    "c/shelf.h SHELF_STATIC Macro Code -",
    "c/shelf.h SI Macro Code -",
    "c/shelf.h SHELF_FLAG Macro Code -",
    "c/shelf.h SHELF_CAPACITY Macro Code -",
    "c/shelf.h SHELF_HALF Macro Code -",
    "c/shelf.h shelf TypeAlias Code Public",
    "c/shelf.h book Struct Code Public",
    "c/shelf.h book::pages Field Code Public",
    "c/shelf.h named_book_t TypeAlias Code Public",
    "c/shelf.h named_book Struct Code Public",
    "c/shelf.h named_book::pages Field Code Public",
    "c/shelf.h shelf_visit TypeAlias Code Public",
    "c/shelf.h shelf_state Enum Code Public",
    "c/shelf.h shelf_state::SHELF_OPEN Variant Code Public",
    "c/shelf.h shelf_state::SHELF_CLOSED Variant Code Public",
    "c/shelf.h shelf_state::SHELF_DONE Variant Code Public",
    "c/shelf.h shelf Struct Code Public",
    "c/shelf.h shelf::books Field Code Public",
    "c/shelf.h shelf::count Field Code Public",
    "c/shelf.h shelf::compare Field Code Public",
    "c/shelf.h shelf::place Field Code Public",
    "c/shelf.h shelf::place::row Field Code Public",
    "c/shelf.h shelf::place::column Field Code Public",
    "c/shelf.h shelf::id Field Code Public",
    "c/shelf.h shelf::tag Field Code Public",
    "c/shelf.h shelf_open Function Code Public",
    "c/shelf.h shelf_close Function Code Public",
    "c/shelf.h shelf_log Function Code Public",
    "c/shelf.h shelf_on_close Function Code Public",
    "c/shelf.h shelf_max Function Code Public",
    "c/shelf.h shelf_pick_pick Function Code Public",
    "c/shelf.h shelf_reset Function Code Public",
    "c/shelf.h shelf_title Function Code Public",
    "c/shelf.h shelf_opened Variable Code Public",
    "c/tests/shelf_check.c check_open Function Test Private",
    "c/tests/shelf_check.c main Function Test Public",
    "cpp/shelf.cc stocked Function Code Public",
    "cpp/shelf.cc shelf::model Module Code Public",
    "cpp/shelf.cc shelf::model::Book::count Variable Code Public",
    "cpp/shelf.cc shelf::model::Book::Book Function Code Public",
    "cpp/shelf.cc shelf::model::Book::Book Function Code Public",
    "cpp/shelf.cc shelf::model::Book::~Book Function Code Public",
    "cpp/shelf.cc shelf::model::Book::operator== Function Code Public",
    "cpp/shelf.cc shelf::model::Book::operator int Function Code Public",
    "cpp/shelf.cc shelf::model::Book::operator() Function Code Public",
    "cpp/shelf.cc shelf::model::Book::mark Function Code Public",
    "cpp/shelf.cc shelf::model::Book::mark::Marker Struct Code Public",
    "cpp/shelf.cc shelf::model::Book::mark::Marker::at Field Code Public",
    "cpp/shelf.cc shelf::model::operator< Function Code Public",
    "cpp/shelf.cc shelf::model::Box::get Function Code Public",
    "cpp/shelf.cc shelf::model::Box::get Function Code Public",
    "cpp/shelf.cc shelf::model::heavier Function Code Public",
    "cpp/shelf.cc shelf::model::Library::Index Struct Code Public",
    "cpp/shelf.cc shelf::model::Library::Index::Index Method Code Public",
    "cpp/shelf.cc shelf::model::Library::Index::size Field Code Public",
    "cpp/shelf.cc shelf::model::weigh Function Code Public",
    "cpp/shelf.cc shelf::model::weigh Function Code Public",
    "cpp/shelf.cc shelf::model::tidy Function Code Private",
    "cpp/shelf.cc shelf::model::tidy Function Code Private",
    "cpp/shelf.hpp SHELF_API Macro Code -",
    "cpp/shelf.hpp SHELF_CONSTEXPR Macro Code -",
    "cpp/shelf.hpp SHELF_BEGIN_NAMESPACE Macro Code -",
    "cpp/shelf.hpp SHELF_END_NAMESPACE Macro Code -",
    "cpp/shelf.hpp shelf::model Module Code Public",
    "cpp/shelf.hpp shelf::model::Format Enum Code Public",
    "cpp/shelf.hpp shelf::model::Format::kPaper Variant Code Public",
    "cpp/shelf.hpp shelf::model::Format::kDigital Variant Code Public",
    "cpp/shelf.hpp shelf::model::Book Class Code Public",
    "cpp/shelf.hpp shelf::model::Book::Book Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::Book Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::~Book Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::operator== Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::operator= Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::operator bool Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::operator int Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::operator() Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::pages Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::count Field Code Public",
    "cpp/shelf.hpp shelf::model::Book::total Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::read Method Code Public",
    "cpp/shelf.hpp shelf::model::Book::operator< Function Code Public",
    "cpp/shelf.hpp shelf::model::Book::swap Function Code Public",
    "cpp/shelf.hpp shelf::model::Book::title_type TypeAlias Code Public",
    "cpp/shelf.hpp shelf::model::Book::Page Struct Code Public",
    "cpp/shelf.hpp shelf::model::Book::Page::number Field Code Public",
    "cpp/shelf.hpp shelf::model::Book::mark Method Code Protected",
    "cpp/shelf.hpp shelf::model::Book::title_ Field Code Private",
    "cpp/shelf.hpp shelf::model::Book::pages_ Field Code Private",
    "cpp/shelf.hpp shelf::model::Ledger Class Code Public",
    "cpp/shelf.hpp shelf::model::Ledger::entries Field Code Private",
    "cpp/shelf.hpp shelf::model::Ledger::size Method Code Public",
    "cpp/shelf.hpp shelf::model::Spine Struct Code Public",
    "cpp/shelf.hpp shelf::model::Spine::width Field Code Public",
    "cpp/shelf.hpp shelf::model::Spine::glue Field Code Private",
    "cpp/shelf.hpp shelf::model::Box Class Code Public",
    "cpp/shelf.hpp shelf::model::Box::get Method Code Public",
    "cpp/shelf.hpp shelf::model::Box::value_ Field Code Private",
    "cpp/shelf.hpp shelf::model::Box Class Code Public",
    "cpp/shelf.hpp shelf::model::Box::get Method Code Public",
    "cpp/shelf.hpp shelf::model::heavier Function Code Public",
    "cpp/shelf.hpp shelf::model::heavier Function Code Public",
    "cpp/shelf.hpp shelf::model::weigh Function Code Public",
    "cpp/shelf.hpp shelf::model::weigh Function Code Public",
    "cpp/shelf.hpp shelf::model::Shelf TypeAlias Code Public",
    "cpp/shelf.hpp shelf::model::visit TypeAlias Code Public",
    "cpp/shelf.hpp shelf::model::by_pages Function Code Public",
    "cpp/shelf.hpp shelf::model::edition Module Code Public",
    "cpp/shelf.hpp shelf::model::edition::v2 Module Code Public",
    "cpp/shelf.hpp shelf::model::edition::v2::number Function Code Public",
    "cpp/shelf.hpp shelf::model::pick Function Code Public",
    "cpp/shelf.hpp shelf::model::pick_pick Function Code Public",
    "cpp/shelf.hpp shelf::model::larger Function Code Public",
    "cpp/shelf.hpp shelf::model::reset Function Code Public",
    "cpp/shelf.hpp shelf::model::Reader Class Code Public",
    "cpp/shelf.hpp shelf::model::Reader::Reader Method Code Public",
    "cpp/shelf.hpp shelf::model::Reader::raw Field Code Private",
    "cpp/shelf.hpp shelf::model::Reader::real Field Code Private",
    "cpp/shelf.hpp shelf::model::Reader::scan Method Code Private",
    "cpp/shelf.hpp shelf::model::Reader::scan::Cursor Struct Code Public",
    "cpp/shelf.hpp shelf::model::Reader::scan::Cursor::at Field Code Public",
    "cpp/shelf.hpp shelf::model::Reader::check Method Code Protected",
    "cpp/shelf.hpp shelf::model::Library Struct Code Public",
    "cpp/shelf.hpp shelf::model::Small Interface Code Public",
    "cpp/shelf.hpp shelf::model::first_shelf Variable Code Public",
    "cpp/shelf.hpp shelf::model::last_shelf Variable Code Public",
    "cpp/shelf.hpp hidden_count Variable Code Private",
    "cpp/shelf.hpp shelved Variable Code Private",
    "cpp/shelf_test.cc shelf::model Module Test Public",
    "cpp/shelf_test.cc shelf::model::ShelfTest Class Test Public",
    "cpp/shelf_test.cc shelf::model::ShelfTest::opened_ Field Test Protected",
    "cpp/shelf_test.cc shelf::model::BookTest::StartsEmpty Test Test -",
    "cpp/shelf_test.cc shelf::model::ShelfTest::Opens Test Test -",
    "cpp/shelf_test.cc shelf::model::ShelfTest::OpensEach Test Test -",
    "cpp/shelf_test.cc shelf::model::BoxTest Class Test Public",
    "cpp/shelf_test.cc shelf::model::BoxTest::Holds Test Test -",
    "cpp/shelf_test.cc shelf::model::BoxTest::HoldsEach Test Test -",
    "crates/ledger/Cargo.toml package Key Code -",
    "crates/ledger/Cargo.toml package::name Key Code -",
    "crates/ledger/src/abs.rs not_reached Function Code Public",
    "crates/ledger/src/books/mod.rs book_id Macro Code Private",
    "crates/ledger/src/books/mod.rs Catalog Struct Code Public",
    "crates/ledger/src/books/mod.rs Shelf Struct Code Public",
    "crates/ledger/src/books/mod.rs Imported Struct Code Public",
    "crates/ledger/src/books/mod.rs call_only Function Code Public",
    "crates/ledger/src/checks.rs balanced Function Test Public",
    "crates/ledger/src/docs.rs Journal Struct Code Public",
    "crates/ledger/src/docs.rs Journal::entries Field Code Public",
    "crates/ledger/src/docs.rs Journal::count Field Code Private",
    "crates/ledger/src/docs.rs Balance Enum Code Public",
    "crates/ledger/src/docs.rs Balance::Even Variant Code Public",
    "crates/ledger/src/docs.rs Balance::Owed Variant Code Public",
    "crates/ledger/src/docs.rs audit Function Code Public",
    "crates/ledger/src/docs.rs undocumented Function Code Public",
    "crates/ledger/src/docs.rs verbose Function Code Public",
    "crates/ledger/src/docs.rs terms Module Code Public",
    "crates/ledger/src/lib.rs PAGE_SIZE Constant Code Public",
    "crates/ledger/src/lib.rs OPENED Static Code Private",
    "crates/ledger/src/lib.rs page_count Function Code Crate",
    "crates/ledger/src/lib.rs SPELLINGS Constant Code Public",
    "crates/ledger/src/lib.rs tally Macro Code Private",
    "crates/ledger/src/lib.rs Book Struct Code Public",
    "crates/ledger/src/lib.rs Book::title Field Code Public",
    "crates/ledger/src/lib.rs Book::pages Field Code Private",
    "crates/ledger/src/lib.rs Weight Struct Code Public",
    "crates/ledger/src/lib.rs PageCount TypeAlias Code Public",
    "crates/ledger/src/lib.rs Raw Union Code Public",
    "crates/ledger/src/lib.rs Raw::bits Field Code Private",
    "crates/ledger/src/lib.rs Raw::float Field Code Private",
    "crates/ledger/src/lib.rs Entry Enum Code Public",
    "crates/ledger/src/lib.rs Entry::Blank Variant Code Public",
    "crates/ledger/src/lib.rs Entry::Amount Variant Code Public",
    "crates/ledger/src/lib.rs Entry::Transfer Variant Code Public",
    "crates/ledger/src/lib.rs Entry::Transfer::from Field Code Public",
    "crates/ledger/src/lib.rs Entry::Transfer::to Field Code Public",
    "crates/ledger/src/lib.rs Audit Trait Code Public",
    "crates/ledger/src/lib.rs Audit::Report AssociatedType Code Public",
    "crates/ledger/src/lib.rs Audit::DEPTH Constant Code Public",
    "crates/ledger/src/lib.rs Audit::audit Method Code Public",
    "crates/ledger/src/lib.rs Audit::summary Method Code Public",
    "crates/ledger/src/lib.rs Book::new Method Code Public",
    "crates/ledger/src/lib.rs Book::pages Method Code Public",
    "crates/ledger/src/lib.rs Book::<Display> Impl Code -",
    "crates/ledger/src/lib.rs Book::<Display>::fmt Method Code -",
    "crates/ledger/src/lib.rs Weight::<Debug> Impl Code -",
    "crates/ledger/src/lib.rs Weight::<Debug>::fmt Method Code -",
    "crates/ledger/src/lib.rs Book::<From<Entry>> Impl Code -",
    "crates/ledger/src/lib.rs Book::<From<Entry>>::from Method Code -",
    "crates/ledger/src/lib.rs Book::<From<Weight>> Impl Code -",
    "crates/ledger/src/lib.rs Book::<From<Weight>>::from Method Code -",
    "crates/ledger/src/lib.rs Book::<Audit> Impl Code -",
    "crates/ledger/src/lib.rs Book::<Audit>::Report AssociatedType Code -",
    "crates/ledger/src/lib.rs Book::<Audit>::DEPTH Constant Code -",
    "crates/ledger/src/lib.rs Book::<Audit>::audit Method Code -",
    "crates/ledger/src/lib.rs Book::close Method Code Public",
    "crates/ledger/src/lib.rs books Module Code Public",
    "crates/ledger/src/lib.rs docs Module Code Private",
    "crates/ledger/src/lib.rs marks Module Code Private",
    "crates/ledger/src/lib.rs rules Module Code Private",
    "crates/ledger/src/lib.rs checks Module Test Private",
    "crates/ledger/src/lib.rs archive Module Code Private",
    "crates/ledger/src/lib.rs archive::seal Function Code Public",
    "crates/ledger/src/lib.rs archive::Book Struct Code Public",
    "crates/ledger/src/lib.rs reconcile Function Code Private",
    "crates/ledger/src/lib.rs reconcile::weigh Function Code Private",
    "crates/ledger/src/lib.rs Catalog Reexport Code Public",
    "crates/ledger/src/lib.rs Rack Reexport Code Public",
    "crates/ledger/src/lib.rs external_total Function Code Private",
    "crates/ledger/src/lib.rs tests Module Test Private",
    "crates/ledger/src/lib.rs tests::reconcile Function Test Private",
    "crates/ledger/src/marks.rs for_the_parent Function Code Super",
    "crates/ledger/src/marks.rs for_a_path Function Code InPath",
    "crates/ledger/src/marks.rs for_itself Function Code Private",
    "crates/ledger/src/marks.rs the_old_spelling Function Code Crate",
    "crates/ledger/src/marks.rs runs_on_a_runtime Function Test Private",
    "crates/ledger/src/marks.rs measures Function Test Private",
    "crates/ledger/src/marks.rs only_under_test_on_unix Function Test Private",
    "crates/ledger/src/marks.rs also_built_for_benches Function Code Public",
    "crates/ledger/src/marks.rs never_under_test Function Code Private",
    "crates/ledger/src/marks.rs nested Module Test Crate",
    "crates/ledger/src/marks.rs nested::inside_a_test_module Function Test Public",
    "crates/ledger/src/rules.rs sign Function Code Public",
    "crates/ledger/src/rules.rs commented Module Test Private",
    "crates/ledger/src/rules.rs commented::helper Function Test Private",
    "crates/ledger/src/rules.rs Listed Reexport Code Public",
    "crates/ledger/src/rules.rs absolute Module Test Private",
    "crates/ledger/src/rules.rs scoped Function Code Private",
    "crates/ledger/src/rules.rs scoped::in_body Module Test Private",
    "crates/ledger/src/rules.rs flush Function Code Public",
    "crates/ledger/src/rules.rs flush Function Code Public",
    "crates/ledger/src/rules.rs Disc Enum Code Public",
    "crates/ledger/src/rules.rs Disc::A Variant Code Public",
    "crates/ledger/src/rules.rs Disc::A::K Constant Code Public",
    "crates/ledger/src/rules.rs recovered Function Code Private",
    "crates/ledger/src/rules.rs x Module Code Private",
    "crates/ledger/src/rules.rs x::a Module Code Public",
    "crates/ledger/src/rules.rs x::a::spread Function Code Public",
    "crates/ledger/src/rules.rs x::a::spread Function Code Public",
    "crates/ledger/src/rules.rs y Module Code Private",
    "crates/ledger/src/rules.rs y::a Module Code Public",
    "crates/ledger/src/rules.rs y::a::spread Function Code Public",
    "crates/ledger/src/rules.rs shadowed Function Code Private",
    "crates/ledger/src/rules.rs Raw Struct Code Public",
    "crates/ledger/src/rules.rs Raw::<From<u8>> Impl Code -",
    "crates/ledger/src/rules.rs Raw::<From<u8>>::from Method Code -",
    "crates/ledger/src/rules/in_body.rs reached_by_test Function Test Public",
    "crates/ledger/tests/flow.rs opened_book Function Test Private",
    "crates/ledger/tests/flow.rs a_book_opens Function Test Private",
    "crates/shelf/Cargo.toml package Key Code -",
    "crates/shelf/Cargo.toml package::name Key Code -",
    "crates/shelf/Cargo.toml dependencies Key Code -",
    "crates/shelf/Cargo.toml dependencies::ledger Key Code -",
    "crates/shelf/Cargo.toml dependencies::ledger::workspace Key Code -",
    "crates/shelf/Cargo.toml dev-dependencies Key Code -",
    "crates/shelf/Cargo.toml dev-dependencies::tally Key Code -",
    "crates/shelf/Cargo.toml dev-dependencies::tally::path Key Code -",
    "crates/tally/Cargo.toml package Key Code -",
    "crates/tally/Cargo.toml package::name Key Code -",
    "crates/tally/Cargo.toml dependencies Key Code -",
    "crates/tally/Cargo.toml dependencies::ledger Key Code -",
    "crates/tally/Cargo.toml dependencies::ledger::path Key Code -",
    "crates/tally/Cargo.toml build-dependencies Key Code -",
    "crates/tally/Cargo.toml build-dependencies::stamp Key Code -",
    "crates/tally/Cargo.toml build-dependencies::stamp::path Key Code -",
    "docs/guide.md Guide Heading Code -",
    "docs/guide.md Guide::Install Heading Code -",
    "docs/guide.md Guide::Install::From source Heading Code -",
    "docs/guide.md Guide::Install::From a package Heading Code -",
    "docs/guide.md Guide::Use Heading Code -",
    "docs/guide.md Guide::Store::open Heading Code -",
    "docs/guide.md Guide::Calling run() Heading Code -",
    "docs/guide.md Guide::Install (Linux) Heading Code -",
    "docs/guide.md Guide::Notes Heading Code -",
    "docs/guide.md Guide::Notes Heading Code -",
    "python/checks.py test_in_a_code_file Function Test Public",
    "python/checks.py test_in_a_code_file::inner Function Test Public",
    "python/checks.py TestAudit Class Test Public",
    "python/checks.py TestAudit::compare Method Test Public",
    "python/checks.py AuditCase Class Test Public",
    "python/checks.py AuditCase::setUp Method Test Public",
    "python/checks.py TypedCase Class Test Public",
    "python/checks.py TypedCase::check Method Test Public",
    "python/checks.py tested Function Code Public",
    "python/conftest.py shelf Function Test Public",
    "python/conftest.py make_shelf Function Test Public",
    "python/gui.pyw main Function Code Public",
    "python/shelf.py CAPACITY Variable Code Public",
    "python/shelf.py LABEL Variable Code Public",
    "python/shelf.py WIDTH Variable Code Public",
    "python/shelf.py DEPTH Variable Code Public",
    "python/shelf.py FIRST Variable Code Public",
    "python/shelf.py SECOND Variable Code Public",
    "python/shelf.py THIRD Variable Code Public",
    "python/shelf.py REST Variable Code Public",
    "python/shelf.py _REGISTRY Variable Code Private",
    "python/shelf.py __all__ Variable Code Public",
    "python/shelf.py Shelves TypeAlias Code Public",
    "python/shelf.py Pair TypeAlias Code Public",
    "python/shelf.py Path Variable Code Public",
    "python/shelf.py Path Variable Code Public",
    "python/shelf.py loads Function Code Public",
    "python/shelf.py open_shelf Function Code Public",
    "python/shelf.py open_shelf::check Function Code Public",
    "python/shelf.py fetch Function Code Public",
    "python/shelf.py _cached Function Code Private",
    "python/shelf.py width Function Code Public",
    "python/shelf.py width Function Code Public",
    "python/shelf.py width Function Code Public",
    "python/shelf.py tupled Function Code Public",
    "python/shelf.py Shelf Class Code Public",
    "python/shelf.py Shelf::limit Variable Code Public",
    "python/shelf.py Shelf::label Variable Code Public",
    "python/shelf.py Shelf::_hidden Variable Code Private",
    "python/shelf.py Shelf::__init__ Method Code Public",
    "python/shelf.py Shelf::size Method Code Public",
    "python/shelf.py Shelf::size Method Code Public",
    "python/shelf.py Shelf::blank Method Code Public",
    "python/shelf.py Shelf::_tidy Method Code Private",
    "python/shelf.py Shelf::_tidy::sort_key Function Code Public",
    "python/shelf.py Shelf::Slot Class Code Public",
    "python/shelf.py Shelf::Slot::index Variable Code Public",
    "python/shelf.py Shelf::Slot::take Method Code Public",
    "python/shelf.py Book Class Code Public",
    "python/shelf.py Book::title Variable Code Public",
    "python/shelf.py Book::pages Variable Code Public",
    "python/shelf.pyi CAPACITY Variable Code Public",
    "python/shelf.pyi open_shelf Function Code Public",
    "python/shelf.pyi Shelf Class Code Public",
    "python/shelf.pyi Shelf::limit Variable Code Public",
    "python/shelf.pyi Shelf::__init__ Method Code Public",
    "python/shelf.pyi Shelf::size Method Code Public",
    "python/test_shelf.py test_opens Function Test Public",
    "python/test_shelf.py TestShelf Class Test Public",
    "python/test_shelf.py TestShelf::test_size Method Test Public",
    "python/test_shelf.py TestShelf::stack Method Test Public",
    "python/test_shelf.py shared_setup Function Test Public",
    "python/tests/builders.py build_shelf Function Test Public",
    "settings.json stages Key Code -",
    "settings.json stages::order Key Code -",
    "settings.json stages::parallel Key Code -",
    "settings.json rules Key Code -",
    "settings.json rules::name Key Code -",
    "settings.json rules::name Key Code -",
    "settings.json esc\"aped Key Code -",
    "settings.json caf\u{e9} Key Code -",
    "settings.json f() Key Code -",
    "settings.json g(x) Key Code -",
    "settings.json dup Key Code -",
    "settings.json dup Key Code -",
    "typescript/__tests__/helpers.js makeShelf Function Test Public",
    "typescript/__tests__/helpers.js helpers Test Test -",
    "typescript/__tests__/helpers.js helpers::makes a shelf Test Test -",
    "typescript/card.spec.jsx Card Test Test -",
    "typescript/card.spec.jsx Card::renders its title Test Test -",
    "typescript/card.tsx default Function Code Public",
    "typescript/card.tsx Badge Function Code Public",
    "typescript/card.tsx Panel Class Code Public",
    "typescript/card.tsx Panel::render Method Code Public",
    "typescript/legacy.js path Variable Code Private",
    "typescript/legacy.js resolveShelf Function Code Public",
    "typescript/legacy.js internal Function Code Private",
    "typescript/legacy.js helpers Variable Code Public",
    "typescript/legacy.js helpers::trim Method Code Public",
    "typescript/legacy.js Store Class Code Public",
    "typescript/legacy.js Store::#count Field Code Private",
    "typescript/legacy.js Store::constructor Method Code Public",
    "typescript/legacy.js Store::count Method Code Public",
    "typescript/shelf.d.ts openShelf Function Code Public",
    "typescript/shelf.d.ts closeShelf Function Code Private",
    "typescript/shelf.d.ts VERSION Variable Code Public",
    "typescript/shelf.test.ts Shelf Test Test -",
    "typescript/shelf.test.ts Shelf::made Function Test Private",
    "typescript/shelf.test.ts Shelf::opens a path Test Test -",
    "typescript/shelf.test.ts Shelf::with %s books Test Test -",
    "typescript/shelf.test.ts Shelf::with %s books::holds ${count} Test Test -",
    "typescript/shelf.test.ts Shelf::reads a::b and calls run() Test Test -",
    "typescript/shelf.test.ts Shelf::handles f(x) Test Test -",
    "typescript/shelf.ts CAPACITY Variable Code Public",
    "typescript/shelf.ts half Function Code Public",
    "typescript/shelf.ts opened Variable Code Private",
    "typescript/shelf.ts legacy Function Code Private",
    "typescript/shelf.ts label Variable Code Public",
    "typescript/shelf.ts first Variable Code Public",
    "typescript/shelf.ts rest Variable Code Public",
    "typescript/shelf.ts open Function Code Public",
    "typescript/shelf.ts open Function Code Public",
    "typescript/shelf.ts open Function Code Public",
    "typescript/shelf.ts open::check Function Code Private",
    "typescript/shelf.ts open::settle Function Code Private",
    "typescript/shelf.ts scan Function Code Public",
    "typescript/shelf.ts ambient Function Code Private",
    "typescript/shelf.ts flag Variable Code Private",
    "typescript/shelf.ts Base Class Code Public",
    "typescript/shelf.ts Base::weigh Method Code Public",
    "typescript/shelf.ts Shelf Class Code Public",
    "typescript/shelf.ts Shelf::read Method Code Public",
    "typescript/shelf.ts Shelf::secret Field Code Private",
    "typescript/shelf.ts Shelf::#hidden Field Code Private",
    "typescript/shelf.ts Shelf::size Method Code Protected",
    "typescript/shelf.ts Shelf::size Method Code Public",
    "typescript/shelf.ts Shelf::make Method Code Public",
    "typescript/shelf.ts Shelf::make Method Code Public",
    "typescript/shelf.ts Shelf::odd name Method Code Public",
    "typescript/shelf.ts Shelf::weigh Method Code Public",
    "typescript/shelf.ts Shelf::constructor Method Code Public",
    "typescript/shelf.ts Crate Class Code Public",
    "typescript/shelf.ts Crate::carry Method Code Public",
    "typescript/shelf.ts Book Interface Code Public",
    "typescript/shelf.ts Book::title Field Code Public",
    "typescript/shelf.ts Book::pages Method Code Public",
    "typescript/shelf.ts Book::isbn-13 Field Code Public",
    "typescript/shelf.ts Book Interface Code Private",
    "typescript/shelf.ts Book::author Field Code Public",
    "typescript/shelf.ts Point TypeAlias Code Private",
    "typescript/shelf.ts Point::x Field Code Public",
    "typescript/shelf.ts Point::y Field Code Public",
    "typescript/shelf.ts Point::norm Method Code Public",
    "typescript/shelf.ts Width TypeAlias Code Public",
    "typescript/shelf.ts Color Enum Code Public",
    "typescript/shelf.ts Color::Red Variant Code Public",
    "typescript/shelf.ts Color::Green Variant Code Public",
    "typescript/shelf.ts Color::Blue-ish Variant Code Public",
    "typescript/shelf.ts shelf.config Module Code Public",
    "typescript/shelf.ts shelf.config::load Function Code Public",
    "typescript/shelf.ts Index::Pages Module Code Private",
    "typescript/shelf.ts Index::Pages::find Function Code Public",
    "typescript/shelf.ts Index::Pages::hidden Function Code Private",
    "typescript/shelf.ts Index::Pages::SIZE Variable Code Public",
    "typescript/shelf.ts Index::Pages::tools Variable Code Public",
    "typescript/shelf.ts Index::Pages::tools::make Method Code Public",
    "typescript/shelf.ts api Variable Code Public",
    "typescript/shelf.ts api::get Method Code Public",
    "typescript/shelf.ts api::post Method Code Public",
    "typescript/shelf.ts listed Function Code Public",
    "typescript/shelf.ts Later Class Code Public",
    "typescript/view.jsx default Variable Code Public",
    "typescript/view.jsx default::render Method Code Public",
    "typescript/view.jsx Title Function Code Public",
];

#[test]
fn each_definition_of_the_fixture_corpus_states_its_kind_role_and_visibility() {
    let (_tmp, store) = fixture_tree();
    let facts = gather(
        &store,
        ["Makefile", "docs/guide.md", "settings.json"].into_iter(),
    );

    assert_eq!(statements(&facts), STATEMENTS);
}

#[test]
fn a_file_outside_the_walk_is_read_against_the_trees_macros() {
    let tmp = TempDir::new().unwrap();
    let files = [
        (
            "include/api.h",
            "#define API __attribute__((visibility(\"default\")))\n",
        ),
        ("src/book.cc", "class API Book { int pages; };\n"),
        (
            "node_modules/x/shelf.cc",
            "class API Shelf { int size; };\n",
        ),
        ("node_modules/x/own.h", "#define API 1\n#define OWN\n"),
        ("node_modules/x/own.cc", "class OWN Own { int size; };\n"),
    ];
    for (path, text) in files {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let store = setup_store(tmp.path());
    let cases = [
        ("src/book.cc", "Book::pages", SYMBOL),
        ("node_modules/x/shelf.cc", "Shelf::size", SYMBOL),
        ("node_modules/x/own.cc", "Own::size", MISSING),
        ("node_modules/x/own.h", "OWN", SYMBOL),
    ];

    assert_eq!(resolve_all(&store, &cases), expected(&cases));
}

#[cfg(unix)]
#[test]
fn a_manifest_an_anchor_brings_governs_no_file_the_walk_took() {
    let tmp = TempDir::new().unwrap();
    let files = [
        ("Cargo.toml", "[package]\n"),
        ("shared.toml", "[package]\n"),
        ("sub/src/lib.rs", "pub struct T;\n"),
        ("sub/tests/t.rs", "pub fn helper() {}\n"),
    ];
    for (path, text) in files {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    // The walk takes no symlink, so the manifest is the anchor's alone.
    std::os::unix::fs::symlink("../shared.toml", tmp.path().join("sub/Cargo.toml")).unwrap();
    let store = setup_store(tmp.path());
    let t = anchor("sub/src/lib.rs", "T");
    let facts_of = |anchored: &[&str]| -> (String, Vec<String>) {
        let facts = gather(&store, anchored.iter().copied());
        let roles = facts
            .definitions()
            .filter(|(file, ..)| *file == "sub/tests/t.rs")
            .map(|(_, _, definition, role)| format!("{:?} {role:?}", definition.kind))
            .collect();
        (outcome(&facts.resolve(&t)), roles)
    };

    let without = facts_of(&["sub/src/lib.rs", "sub/tests/t.rs"]);
    assert_eq!(
        without,
        (SYMBOL.to_owned(), vec!["Function Code".to_owned()])
    );
    assert_eq!(
        facts_of(&["sub/Cargo.toml", "sub/src/lib.rs", "sub/tests/t.rs"]),
        without
    );
}
/// A tree of `files`, each a path under the code root and its text, and
/// its store.
fn tree_of(files: &[(&str, &str)]) -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    for (path, text) in files {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let store = setup_store(tmp.path());
    (tmp, store)
}

#[test]
fn a_headers_define_blanks_every_file_and_a_source_files_that_file_alone() {
    let (_tmp, store) = tree_of(&[
        ("include/api.h", "#define API\n"),
        ("tests/fake.h", "#define PORT\n"),
        ("lib/ftp.h", "typedef enum { PORT, DONE } ftpport;\n"),
        ("lib/ftp.c", "API int ftp(void);\n"),
        (
            "lib/tool.c",
            "#define DONE\n#define LOCAL\nLOCAL int tool(void);\n",
        ),
        ("tests/check.c", "PORT int check(void);\n"),
    ]);
    let cases = [
        ("lib/ftp.h", "ftpport::PORT", SYMBOL),
        ("lib/ftp.h", "ftpport::DONE", SYMBOL),
        ("lib/ftp.c", "ftp", SYMBOL),
        ("lib/tool.c", "tool", SYMBOL),
        ("tests/check.c", "check", SYMBOL),
    ];

    assert_eq!(resolve_all(&store, &cases), expected(&cases));
}

#[test]
fn a_define_added_to_a_header_indexes_anew_only_the_files_that_write_its_name() {
    let (tmp, store) = tree_of(&[
        ("include/api.h", "#define API\n"),
        ("src/uses.c", "API NEW int uses(void);\n"),
        ("src/other.c", "API int other(void);\n"),
        ("src/plain.cc", "int plain();\n"),
    ]);
    gather(&store, std::iter::empty());
    let before = entries(&store);
    // Each file's index and lexical pass.
    assert_eq!(before.len(), 8);
    fs::write(
        tmp.path().join("include/api.h"),
        "#define API\n#define NEW\n",
    )
    .unwrap();

    gather(&store, std::iter::empty());
    let added = entries(&store).difference(&before).count();

    // The header's index and lexical pass, and the index of `src/uses.c`.
    assert_eq!(added, 3);
}

#[test]
fn a_repair_held_again_under_the_lock_reads_its_file_as_the_tree_read_does() {
    let (_tmp, store) = tree_of(&[
        (
            "include/api.h",
            "#define API __attribute__((visibility(\"default\")))\n",
        ),
        (
            "src/book.cc",
            "class API Book {\n public:\n  int pages;\n};\n",
        ),
    ]);
    let (stale, repair) = (
        anchor("src/book.cc", "Book::leaves"),
        anchor("src/book.cc", "Book::pages"),
    );
    let read = gather(&store, std::iter::once("src/book.cc"));
    let seen = Seen {
        code: BTreeMap::from([(stale.clone(), read.code(&repair).unwrap())]),
        head: None,
    };
    let mut repairs = BTreeMap::from([(stale, repair)]);

    let dropped = still_holding(&store, &mut repairs, &seen);

    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(repairs.len(), 1);
}

/// What a warm call adds to the cache after `edits` to the tree of
/// `files` (a text of `None` removes its file), and whether its facts then
/// match a cold call's.
fn after_edit(files: &[(&str, &str)], edits: &[(&str, Option<&str>)]) -> (usize, bool) {
    let (tmp, store) = tree_of(files);
    gather(&store, std::iter::empty());
    let before = entries(&store);
    for (path, text) in edits {
        let path = tmp.path().join(path);
        match text {
            Some(text) => {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            None => fs::remove_file(path).unwrap(),
        }
    }
    let warm = statements(&gather(&store, std::iter::empty()));
    let added = entries(&store).difference(&before).count();
    fs::remove_dir_all(store.root().join(".state/symbols")).unwrap();
    let cold = statements(&gather(&store, std::iter::empty()));
    (added, warm == cold)
}

/// A header edit: its name, the tree before, the edits, and the cache
/// entries a warm call adds after them.
type HeaderEdit<'a> = (
    &'a str,
    &'a [(&'a str, &'a str)],
    &'a [(&'a str, Option<&'a str>)],
    usize,
);

#[test]
fn an_edit_of_a_header_indexes_anew_exactly_the_files_whose_index_it_changes() {
    let api = ("inc/api.h", "#define API\n");
    let a = ("src/a.cc", "class API A { int x; };\n");
    let b = ("src/b.cc", "int b();\n");
    // Each changed file's index and lexical pass, and the index of each
    // file whose blank set the edit changes.
    let edits: [HeaderEdit<'_>; 9] = [
        (
            "an attribute made a value",
            &[api, a, b],
            &[("inc/api.h", Some("#define API 1\n"))],
            3,
        ),
        (
            "a name made no attribute through another header",
            &[
                ("inc/api.h", "#define API EXPORT\n"),
                ("inc/exp.h", "#define EXPORT\n"),
                a,
                ("src/c.cc", "class EXPORT C { int y; };\n"),
                b,
            ],
            &[("inc/exp.h", Some("#define EXPORT 1\n"))],
            4,
        ),
        (
            "a static macro emptied",
            &[
                ("inc/m.h", "#define PRIVATE_FN static\n"),
                ("src/a.c", "PRIVATE_FN int f(void) { return 0; }\n"),
            ],
            &[("inc/m.h", Some("#define PRIVATE_FN\n"))],
            3,
        ),
        (
            "a namespace opening added",
            &[
                ("inc/ns.h", "#define END }\n"),
                ("src/a.cc", "namespace x {\nint f();\nEND\n"),
            ],
            &[(
                "inc/ns.h",
                Some("#define END }\n#define BEGIN namespace x {\n"),
            )],
            3,
        ),
        (
            "a header name a source file defines itself",
            &[
                ("inc/m.h", "#define FLAG\n"),
                (
                    "src/a.c",
                    "#define FLAG static\nFLAG int f(void) { return 0; }\n",
                ),
                ("src/b.c", "FLAG int g(void);\n"),
            ],
            &[("inc/m.h", Some("#define FLAG 1\n"))],
            4,
        ),
        (
            "an unrelated header",
            &[api, ("inc/other.h", "#define OTHER\n"), a, b],
            &[("inc/other.h", Some("#define OTHER\n#define MORE\n"))],
            2,
        ),
        ("a header emptied", &[api, a], &[("inc/api.h", Some(""))], 3),
        (
            "an include added",
            &[api, ("inc/b.h", "int b2();\n"), a, b],
            &[("src/b.cc", Some("#include \"../inc/b.h\"\nint b();\n"))],
            2,
        ),
        (
            "a header moved into a test place",
            &[
                ("inc/fake.h", "#define DONE\n"),
                ("src/a.c", "enum { DONE };\n"),
            ],
            &[
                ("inc/fake.h", None),
                ("tests/fake.h", Some("#define DONE\n")),
            ],
            1,
        ),
    ];
    for (name, files, edit, want) in edits {
        assert_eq!(after_edit(files, edit), (want, true), "{name}");
    }
}

#[test]
fn the_crates_of_the_fixture_workspace_are_its_manifests_with_their_edges() {
    let (_tmp, store) = fixture_tree();
    let facts = gather(&store, std::iter::empty());
    let tree = CodeTree::of(&facts, []);
    let crates: Vec<String> = ["", "crates/ledger", "crates/shelf", "crates/tally"]
        .into_iter()
        .map(|dir| tree.spelled_crate(dir))
        .collect();

    assert_eq!(
        crates,
        [
            " None Workspace: ",
            "crates/ledger Some(\"ledger\") Member: ",
            "crates/shelf Some(\"shelf\") Member: \
             Normal Crate(\"crates/ledger\"), Dev Crate(\"crates/tally\")",
            "crates/tally Some(\"tally\") Member: \
             Normal Crate(\"crates/ledger\"), Build Unwalked(\"../../../stamp\")",
        ]
    );
}

#[test]
fn a_python_and_a_c_tree_are_their_directory_trees() {
    let (_tmp, store) = fixture_tree();
    let facts = gather(&store, std::iter::empty());
    let tree = CodeTree::of(&facts, []);

    assert_eq!(
        tree.spelled_subtree(tree.node("python").unwrap()),
        [
            "python/tests directory",
            "  python/tests/builders.py file",
            "python/checks.py file",
            "python/conftest.py file",
            "python/gui.pyw file",
            "python/shelf.py file",
            "python/shelf.pyi file",
            "python/test_shelf.py file",
        ]
    );
    assert_eq!(
        tree.spelled_subtree(tree.node("c").unwrap()),
        [
            "c/tests directory",
            "  c/tests/shelf_check.c file",
            "c/shelf.c file",
            "c/shelf.h file",
        ]
    );
}

/// An anchored path where nothing is: under a directory the walk did not
/// list, under a directory that is not there either, and under a file.
#[test]
fn an_absent_anchored_path_is_missing_below_the_nearest_directory_that_exists() {
    let tmp = TempDir::new().unwrap();
    let store = setup_store(tmp.path());
    for (path, text) in [("src/lib.rs", ""), ("docs/guide.md", "# Guide\n")] {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let anchored = ["docs/gone.md", "old/deep/gone.rs", "src/lib.rs/inside"];
    let facts = gather(&store, anchored.into_iter());
    let tree = CodeTree::of(&facts, anchored);

    assert_eq!(
        tree.spelled_subtree(CodeTree::root()),
        [
            "docs directory",
            "  docs/gone.md missing",
            "src directory",
            "  src/lib.rs file",
            "    src/lib.rs/inside missing",
            "old missing",
            "  old/deep missing",
            "    old/deep/gone.rs missing",
        ]
    );
}

/// Each Rust file of this crate's own targets, under `src/`, `benches/`
/// and `tests/` but for `tests/fixtures/`, with its place, checked by
/// hand: one a line, sorted by path.
const PLACES: &str = include_str!("../../tests/fixtures/places.txt");

/// Whether the file at `path` is a Rust file of this crate's own targets.
fn is_own_rust(path: &str) -> bool {
    let own = ["src/", "benches/", "tests/"]
        .iter()
        .any(|dir| path.starts_with(dir));
    own && !path.starts_with("tests/fixtures/") && path.ends_with(".rs")
}

#[test]
fn each_rust_file_of_this_crate_is_at_its_hand_checked_place() {
    let (facts, walked) = super::testing::this_repository();
    let tree = CodeTree::of(facts, []);
    let found: BTreeSet<String> = walked
        .iter()
        .filter(|path| is_own_rust(path))
        .map(|path| format!("{path}: {}", tree.spelled_place(path)))
        .collect();
    let expected: BTreeSet<String> = PLACES.lines().map(str::to_owned).collect();

    let missing: Vec<&String> = expected.difference(&found).collect();
    let extra: Vec<&String> = found.difference(&expected).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "places listed but not found: {missing:#?}\nplaces found but not listed: {extra:#?}"
    );
}

/// The source tree a corpus writes is one crate at the code root, whose
/// `mod` declarations reach each of its Rust files, a suffixed
/// component's through its `#[path]` included.
#[test]
fn every_rust_file_of_the_corpus_tree_is_a_module_of_its_one_crate() {
    let tmp = TempDir::new().unwrap();
    let store = Corpus::new(Corpus::SIZES[2]).write(tmp.path()).unwrap();
    let mut reads = Reads::of_tree(&store);
    let anchored = std::iter::empty();
    let (entries, walked) = read_tree(&store, store.code_root(), Scope::Tree, anchored, &mut reads);
    // clone: the facts own the walked set, and the test iterates it after.
    let facts = CodeFacts::new(entries, walked.clone());
    let tree = CodeTree::of(&facts, []);

    let elsewhere: Vec<String> = walked
        .iter()
        .filter(|path| path.ends_with(".rs"))
        .map(|path| format!("{path}: {}", tree.spelled_place(path)))
        .filter(|place| !place.contains(": . src > "))
        .collect();

    assert_eq!(elsewhere, Vec::<String>::new());
}

/// For every node of every level of `tree`, the tree of `store`'s code
/// root with the anchors of `state`, the door the page takes answers: a
/// level for a directory or a missing node, a frame for a file, and the
/// text exactly where the frame says it is given; and a file's frame lists
/// each decision the level counts on the file. How many nodes.
fn assert_every_door_answers(tree: &CodeTree<'_>, store: &Store, state: &ProjectState) -> usize {
    let mut nodes = 0;
    let mut pending: Vec<Option<String>> = vec![None];
    while let Some(holder) = pending.pop() {
        let level = super::level_in(tree, state, holder.as_deref()).unwrap();
        for child in level.children {
            nodes += 1;
            if child.roles.kind != super::NodeKind::File {
                pending.push(Some(child.address));
                continue;
            }
            let address = child.address.as_str();
            let given = super::text::is_text_given(store, anchor_paths(state), address);
            let frame = super::frame_in(tree, state, address, given).unwrap();
            let at_or_below = |anchor: &Anchor| {
                let rest = anchor.file().strip_prefix(address);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            };
            let listed = frame.decisions.iter().filter(|listed| {
                let anchors = &state.decisions[&listed.decision].anchors;
                anchors.iter().any(at_or_below)
            });
            assert_eq!(listed.count(), child.decisions.total, "{address}");
            let bytes = super::served_bytes(store, anchor_paths(state), address);
            assert_eq!(bytes.is_ok(), frame.text_given, "{address}: {bytes:?}");
            assert!(super::decisions_in(tree, state, Some(address)).is_err());
        }
    }
    nodes
}

/// A shared graph's decisions anchored on `anchors`, one each.
fn anchored_state(anchors: &[&str]) -> ProjectState {
    let mut state = empty_state();
    for (at, anchor) in anchors.iter().enumerate() {
        let mut decision = sample_decision("store");
        let (file, symbol) = match anchor.split_once("::") {
            Some((file, symbol)) => (file, Some(symbol.to_owned())),
            None => (*anchor, None),
        };
        decision.anchors = BTreeSet::from([Anchor::new(file.to_owned(), symbol).unwrap()]);
        state.decisions.insert(format!("d{at}"), decision);
    }
    state
}

/// A project with anchors on a hidden file, on files the walk does not
/// take, on paths where nothing is, below a file among them, and on a
/// walked file's symbol.
#[test]
fn every_node_s_door_answers_on_a_project_of_files_the_walk_passes_over() {
    let tmp = TempDir::new().unwrap();
    let store = setup_store(tmp.path());
    for (path, text) in [
        ("Cargo.toml", "[package]\nname = 'app'\n"),
        ("src/lib.rs", "pub fn f() {}\n"),
        ("src/main.rs", "fn main() {}\n"),
        (".gitignore", "target\n"),
        ("README.md", "# App\n"),
        ("Makefile", "all:\n"),
        (".hidden/a.rs", "fn a() {}\n"),
    ] {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let state = anchored_state(&[
        ".gitignore",
        "README.md",
        "Makefile",
        ".hidden/a.rs",
        "src/main.rs/below",
        "docs/gone.md",
        "src/lib.rs::f",
    ]);

    let nodes = super::with_code_tree(&store, &state, |tree| {
        assert_every_door_answers(tree, &store, &state)
    });

    assert_eq!(nodes, 11);
}

#[test]
fn every_node_s_door_answers_on_this_repository() {
    let (state, facts) = super::testing::this_graph();
    let tmp = TempDir::new().unwrap();
    let cache = setup_store(tmp.path());
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store = Store::reached_from(cache.root().to_path_buf(), repository);
    let tree = CodeTree::of(facts, anchor_paths(state));

    let nodes = assert_every_door_answers(&tree, &store, state);

    assert!(nodes > 500, "{nodes}");
}
