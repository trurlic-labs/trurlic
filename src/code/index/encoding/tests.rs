use super::room::COUNTS_BYTES;
use super::{Measure, decode, encode, max_entry_bytes};
use crate::code::index::file::RustFacts;
use crate::code::index::{
    DefinitionKind, FileIndex, FileKind, IndexFault, MAX_DOC_BYTES, SelfType, TestMark,
};
use crate::code::index::{FirstStep, ReadFrom};

/// Every file of the fixture corpus and of `src/code`, with its kind
/// and bytes.
fn corpus() -> Vec<(String, FileKind, Vec<u8>)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    for dir in [root.join("tests/fixtures/code"), root.join("src/code")] {
        for path in crate::code::testing::files_under(&dir) {
            let name = path.to_str().unwrap().trim_end_matches(".fixture");
            if let Some(kind) = FileKind::of(name) {
                found.push((name.to_owned(), kind, std::fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

/// Files of each kind drawn from a seeded source: runs of the pieces
/// of `PIECES`, many alike, as dense in items as a file gets.
fn generated() -> Vec<(String, FileKind, Vec<u8>)> {
    const PIECES: [(FileKind, &[&str]); 6] = [
        (
            FileKind::Rust,
            &[
                "mod a {",
                "}",
                "enum E { A, A, ",
                "struct S { a: u8, ",
                "fn b() {} ",
                "macro_rules! m { ($a:ident) => { struct $a; }; } ",
                "m!(X, Y); ",
                "impl T { fn f() {} } ",
                "pub use a::{self, self, ",
                "a, ",
                "(",
                ")",
                "\"",
                "mod b;",
            ],
        ),
        (
            FileKind::Python,
            &[
                "a,",
                "z = 0\n",
                "class C:\n    ",
                "def f(): pass\n",
                "    ",
                "x=1\n",
            ],
        ),
        (
            FileKind::Toml,
            &["[a]\n", "b=0\n", "[[c]]\n", "d.e=1\n", "f={g=1}\n"],
        ),
        (FileKind::Json, &["{", "}", "\"a\":0,", "[", "]", "\"z\":{"]),
        (FileKind::Make, &["t ", ": x\n", "a b c: d\n", "\techo\n"]),
        (
            FileKind::Markdown,
            &["# a\n", "## b\n", "text\n", "### c\n"],
        ),
    ];
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut draw = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % bound as u64).unwrap()
    };
    let mut found = Vec::new();
    for (kind, pieces) in PIECES {
        for file in 0..40 {
            let mut text = String::new();
            for _ in 0..draw(4_000) {
                text.push_str(pieces[draw(pieces.len())]);
            }
            found.push((
                format!("generated {kind:?} {file}"),
                kind,
                text.into_bytes(),
            ));
        }
    }
    found
}

/// A file of each kind as dense in definitions as the kind allows, of
/// about `bytes` bytes: the form [`densest`](super::room::densest) names
/// for it, repeated.
fn densest_files(bytes: usize) -> Vec<(FileKind, String)> {
    let list = |open: &str, item: &str, close: &str| {
        format!("{open}{}{close}", item.repeat(bytes / item.len()))
    };
    // Dotted keys of 60 one-byte tables each, under distinct tops.
    let dotted: String = (0..bytes / 124)
        .map(|top| format!("k{top}{}=0\n", ".a".repeat(59)))
        .collect();
    vec![
        (FileKind::Rust, list("enum E{", "A,", "}")),
        (FileKind::Python, list("", "a=", "0\n")),
        (FileKind::TypeScript, list("enum E{", "A,", "}")),
        (FileKind::Tsx, list("enum E{", "A,", "}")),
        (FileKind::C, list("enum{", "a,", "};")),
        (FileKind::Cpp, list("enum{", "a,", "};")),
        (FileKind::Toml, dotted),
        (FileKind::Json, list("{", "\"\":0,", "\"\":0}")),
        (FileKind::Make, list("", "a ", ":\n")),
        (FileKind::Markdown, list("", "#\n", "")),
    ]
}

#[test]
fn the_densest_file_of_each_kind_is_indexed_within_its_room() {
    for (kind, text) in densest_files(64 * 1024) {
        let indexed = crate::code::testing::index(kind, text.as_bytes());

        assert!(indexed.is_ok(), "{kind:?}: {indexed:?}");
        assert!(encode(&indexed).len() <= max_entry_bytes(kind, text.len()));
    }
}

/// A manifest that states each fact a manifest's entry holds.
const MANIFEST: &str = "\
[package]
name = 'a'
workspace = '..'
[dependencies]
b = { path = '../b' }
c = { workspace = true }
[workspace]
exclude = ['old']
[workspace.dependencies]
d = { path = 'd' }
e = '1'
";

#[test]
fn every_entry_a_write_makes_reads_back() {
    let variants = format!("enum E {{ {} }}", "A, ".repeat(5_000));
    let names = format!("{}z = 0\n", "a,".repeat(50_000));
    let long = "a ".repeat(1_000);
    let docs =
        format!("//! {long}\n/** {long} */\nfn f() {{}}\n/// b\nstruct S {{ /// c\n d: u8 }}");
    let cases = [
        ("variants".to_owned(), FileKind::Rust, variants.into_bytes()),
        ("names".to_owned(), FileKind::Python, names.into_bytes()),
        (
            "manifest".to_owned(),
            FileKind::Toml,
            MANIFEST.as_bytes().to_vec(),
        ),
        (
            "virtual".to_owned(),
            FileKind::Toml,
            b"[workspace]\n".to_vec(),
        ),
        ("docs".to_owned(), FileKind::Rust, docs.into_bytes()),
    ];
    for (name, kind, bytes) in &cases {
        let indexed = crate::code::testing::index(*kind, bytes);
        assert!(indexed.is_ok(), "{name}: {indexed:?}");
    }
    let densest = densest_files(16 * 1024)
        .into_iter()
        .map(|(kind, text)| (format!("densest {kind:?}"), kind, text.into_bytes()));
    for (name, kind, bytes) in cases
        .into_iter()
        .chain(densest)
        .chain(corpus())
        .chain(generated())
    {
        let indexed = crate::code::testing::index(kind, &bytes);
        assert_eq!(
            decode(&encode(&indexed), kind, bytes.len()),
            Some(indexed),
            "{name}"
        );
    }
    for fault in [
        IndexFault::NotUtf8 { at: 7 },
        IndexFault::Syntax { at: 300 },
        IndexFault::TooComplex,
        IndexFault::TooDeep,
        IndexFault::Grammar,
        IndexFault::TooManyIndentations { max: 256 },
        IndexFault::TooLarge {
            bytes: 5_000_000,
            max: 1 << 20,
        },
    ] {
        assert_eq!(
            decode(&encode(&Err(fault)), FileKind::Rust, 0),
            Some(Err(fault))
        );
    }
}

#[test]
fn bytes_that_break_the_form_are_no_index() {
    let text =
        b"//! F.\nmod a { /// B.\nfn b() {} }\nuse crate::a::{b as c, *};\npub use self::a::b;\n";
    let indexed = crate::code::testing::index(FileKind::Rust, text).unwrap();
    let bytes = encode(&Ok(indexed));

    let source = text.len();
    let decoded = |bytes: &[u8]| decode(bytes, FileKind::Rust, source);
    for cut in 0..bytes.len() {
        assert_eq!(decoded(&bytes[..cut]), None, "cut at {cut}");
    }
    let manifest = encode(&crate::code::testing::index(
        FileKind::Toml,
        MANIFEST.as_bytes(),
    ));
    for cut in 0..manifest.len() {
        let decoded = decode(&manifest[..cut], FileKind::Toml, MANIFEST.len());
        assert_eq!(decoded, None, "manifest cut at {cut}");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(decoded(&longer), None);
    // A scope whose parent is itself, one of no segment, and a count past
    // the bytes.
    assert_eq!(decoded(&[0, 1, 1, 0, 0, 0, 0]), None);
    assert_eq!(decoded(&[0, 1, 0, 0, 0, 0, 0, 0]), None);
    assert_eq!(decoded(&[0, 0x80, 0x80, 0x80, 0x80, 0x01]), None);
    assert_eq!(decoded(&[9]), None);
}

#[test]
fn a_step_reads_back_only_after_a_step_below_it_and_an_import_only_at_a_step() {
    let decoded = |bytes: &[u8]| decode(bytes, FileKind::Rust, 64);
    // No scope, definition or module file; one step `a` that starts a
    // path, one import of it in code at line 1; no macro invocation, macro
    // module, local scope, local binding or first step, doc or manifest.
    let whole = [
        0, 0, 0, 0, 1, 0, 0, 1, b'a', 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let Some(Ok(index)) = decoded(&whole) else {
        panic!("a step and its import are an index");
    };
    assert_eq!(index.rust.imports.len(), 1);

    let mut after_itself = whole;
    after_itself[5..7].copy_from_slice(&[1, 0]);
    let mut past_the_steps = whole;
    past_the_steps[10] = 1;
    let mut no_kind = whole;
    no_kind[12] = 3 << 1;
    let mut no_lead = whole;
    no_lead[12] = 3 << 3;
    for broken in [after_itself, past_the_steps, no_kind, no_lead] {
        assert_eq!(decoded(&broken), None, "{broken:?}");
    }
    // The same import as a `use` leaf, with what it binds.
    let used = |binds: u8| {
        [
            0,
            0,
            0,
            0,
            1,
            0,
            0,
            1,
            b'a',
            1,
            0,
            1,
            1 << 1,
            binds,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ]
    };
    assert!(matches!(decoded(&used(0)), Some(Ok(_))));
    assert_eq!(decoded(&used(4)), None);
    // The file's own module as holding a macro invocation, once and twice.
    let macros = |modules: &[u8]| {
        let mut entry = vec![0, 0, 0, 0, 0, 0, 0, u8::try_from(modules.len()).unwrap()];
        entry.extend(modules);
        entry.extend([0, 0, 0, 0, 0]);
        decoded(&entry)
    };
    let Some(Ok(index)) = macros(&[0]) else {
        panic!("a macro module is an index");
    };
    assert_eq!(index.rust.macro_modules(), [None]);
    assert_eq!(macros(&[0, 0]), None);
}

#[test]
fn macro_invocations_read_back_each_name_and_role_once_in_order() {
    let decoded = |bytes: &[u8]| decode(bytes, FileKind::Rust, 64);
    // Each invocation's name, line 1 and role, after no scope,
    // definition, module file, step or import; no binder, doc or
    // manifest.
    let invoked = |invocations: &[(u8, u8)]| {
        let mut entry = vec![0, 0, 0, 0, 0, 0, u8::try_from(invocations.len()).unwrap()];
        for &(name, role) in invocations {
            entry.extend([1, name, 1, role]);
        }
        entry.extend([0, 0, 0, 0, 0, 0]);
        decoded(&entry)
    };
    let Some(Ok(index)) = invoked(&[(b'a', 0), (b'a', 1), (b'b', 0)]) else {
        panic!("invocations in order are an index");
    };
    assert_eq!(index.rust.invocations.len(), 3);

    for broken in [
        [(b'a', 0), (b'a', 0)],
        [(b'b', 0), (b'a', 0)],
        [(b'a', 1), (b'a', 0)],
        [(b'a', 0), (b'b', 2)],
    ] {
        assert_eq!(invoked(&broken), None, "{broken:?}");
    }
}

#[test]
fn a_local_scope_reads_back_only_in_one_before_it_and_its_bindings_and_first_steps_at_their_places()
{
    let decoded = |bytes: &[u8]| decode(bytes, FileKind::Rust, 64);
    // The step `a` and its import; two local scopes, the second in the
    // first; a `use` of the second that binds `b` at step 0; the step 0
    // read from the second first; no doc or manifest.
    let whole = [
        0, 0, 0, 0, 1, 0, 0, 1, b'a', 1, 0, 1, 0, 0, 0, 2, 0, 1, 1, 1, 1, 1, b'b', 0, 1, 0, 2, 0, 0,
    ];
    let Some(Ok(index)) = decoded(&whole) else {
        panic!("local scopes, a binding and a first step are an index");
    };
    let read = (index.rust.local_scopes(), index.rust.first_steps());
    let first = FirstStep {
        step: 0,
        from: ReadFrom::Local(1),
    };
    assert_eq!(read, (&[None, Some(0)][..], &[first][..]));

    let broken = |at: usize, byte: u8| {
        let mut broken = whole;
        broken[at] = byte;
        broken
    };
    // An outer scope at its own place, a binding of no scope, one past
    // the steps, one of no kind, and a first step read from no scope.
    for broken in [
        broken(17, 2),
        broken(19, 2),
        broken(23, 1),
        broken(20, 3),
        broken(26, 3),
    ] {
        assert_eq!(decoded(&broken), None, "{broken:?}");
    }
}

#[test]
fn a_rust_files_imports_are_indexed_within_its_room_however_many_long_or_deep() {
    let lines = format!("mod a;\n{}", "use a::b;\n".repeat(100_000));
    let list = format!("use crate::{{{}}};", "a,".repeat(30_000));
    let names: String = (0..30_000).map(|n| format!("n{n},")).collect();
    let reexports = format!("pub use crate::{{{names}}};");
    let depth = 10_000;
    let nested = format!(
        "use crate::{{{}}};",
        "a, b::{".repeat(depth) + &"}".repeat(depth)
    );
    let segments = 5_000;
    let long = format!("fn f() {{ crate{}(); }}", "::a".repeat(segments));
    for (text, imports, steps) in [
        (&lines, 100_000, 200_000),
        (&list, 30_000, 30_001),
        (&reexports, 30_000, 30_001),
        // A leaf `a` in each list but the innermost, which is empty.
        (&nested, depth, 2 * depth),
        (&long, 1, segments + 1),
    ] {
        let indexed = crate::code::testing::index(FileKind::Rust, text.as_bytes());
        let Ok(index) = &indexed else {
            panic!("{indexed:?}");
        };
        assert_eq!(
            (index.rust.imports.len(), index.rust.steps.len()),
            (imports, steps)
        );
        let bytes = encode(&indexed);
        assert!(bytes.len() <= max_entry_bytes(FileKind::Rust, text.len()));
        assert_eq!(decode(&bytes, FileKind::Rust, text.len()), Some(indexed));
    }
}

/// An entry of no scope, definition, module file, step, import, macro
/// invocation, macro module, local scope, local binding, first step or
/// manifest, and a file doc of `code` and `text`.
fn file_doc_entry(code: u8, text: &[u8]) -> Vec<u8> {
    let length = u16::try_from(text.len()).unwrap();
    let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, code];
    entry.extend([0x80 | (length & 0x7f) as u8, (length >> 7) as u8]);
    entry.extend(text);
    entry.push(0);
    entry
}

#[test]
fn a_doc_reads_back_within_its_bound_and_none_past_it_empty_or_of_no_code() {
    let source = 4096;
    let decoded = |bytes: &[u8]| decode(bytes, FileKind::Rust, source);
    let at_bound = vec![b'a'; MAX_DOC_BYTES];
    let past = vec![b'a'; MAX_DOC_BYTES + 1];

    let Some(Ok(index)) = decoded(&file_doc_entry(2, &at_bound)) else {
        panic!("a cut doc at the bound is an index");
    };
    let doc = index.doc.unwrap();
    assert_eq!((doc.text().len(), doc.is_cut()), (MAX_DOC_BYTES, true));
    assert_eq!(decoded(&file_doc_entry(1, &past)), None);
    assert_eq!(decoded(&file_doc_entry(1, b"")), None);
    assert_eq!(decoded(&file_doc_entry(3, b"a")), None);
    assert_eq!(decoded(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0]), None);
}

/// An entry of `scopes` scopes of one segment of a one-byte name each,
/// and nothing else: five bytes apiece, no doc and no manifest.
fn forged(scopes: usize) -> Vec<u8> {
    let mut forged = vec![0];
    let mut count = scopes;
    while count >= 0x80 {
        forged.push(0x80 | (count & 0x7f) as u8);
        count >>= 7;
    }
    forged.push(count as u8);
    for _ in 0..scopes {
        forged.extend([0, 1, 0, 1, b'a']);
    }
    forged.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    forged
}

/// The memory glibc's malloc takes for `n` bytes on a 64-bit target.
fn malloc(n: usize) -> usize {
    match n {
        0 => 0,
        n => (n + 8).next_multiple_of(16).max(32),
    }
}

/// What the decode of [`forged`]`(scopes)` holds with its entry: the
/// scopes' 32-byte slots and their depths, and per scope a block of one
/// 48-byte segment and one of its one-byte name.
fn resident(scopes: usize) -> usize {
    let count = (usize::BITS - scopes.leading_zeros()).div_ceil(7).max(1) as usize;
    let entry = 1 + count + 5 * scopes + 11;
    entry + malloc(scopes * 32) + malloc(scopes * 8) + scopes * (64 + 32)
}

#[test]
fn a_forged_entry_decodes_to_no_more_than_the_room_of_its_file_as_the_allocator_takes_it() {
    let source = 64 * 1024;
    let room = max_entry_bytes(FileKind::Rust, source);
    let most = (1..).find(|&scopes| resident(scopes + 1) > room).unwrap();

    assert!(matches!(
        decode(&forged(most), FileKind::Rust, source),
        Some(Ok(_))
    ));
    assert_eq!(decode(&forged(most + 1), FileKind::Rust, source), None);
}

#[test]
fn a_file_past_its_kinds_size_reads_back_its_fault_alone() {
    let size = FileKind::Rust.max_bytes();
    let fault = Err(IndexFault::TooLarge {
        bytes: size + 1,
        max: size,
    });

    assert_eq!(
        decode(&encode(&fault), FileKind::Rust, size + 1),
        Some(fault)
    );
    assert_eq!(decode(&forged(0), FileKind::Rust, size + 1), None);
}

/// What [`Measure`] charges for what `index` holds, its counts added:
/// what the scope tree spent of the room.
fn measured(index: &FileIndex) -> usize {
    let mut previous = None;
    let definitions: usize = index
        .definitions
        .iter()
        .map(|definition| {
            let cost = Measure::definition(definition, previous);
            previous = Some(definition.span);
            cost
        })
        .sum();
    COUNTS_BYTES
        + definitions
        + index
            .scopes
            .iter()
            .map(|scope| Measure::scope(scope.parent, &scope.name))
            .sum::<usize>()
        + index
            .rust
            .module_files
            .iter()
            .map(Measure::module_file)
            .sum::<usize>()
        + index.rust.steps.iter().map(Measure::step).sum::<usize>()
        + index
            .rust
            .imports
            .iter()
            .map(Measure::import)
            .sum::<usize>()
        + index
            .rust
            .invocations
            .iter()
            .map(Measure::invocation)
            .sum::<usize>()
        + binders(&index.rust)
        + index.manifest.as_deref().map_or(0, Measure::manifest)
        + index.doc.as_ref().map_or(0, Measure::file_doc)
}

/// What the [`Binders`] of `rust` were charged: its box, where it holds
/// anything, and each of its parts.
fn binders(rust: &RustFacts) -> usize {
    let modules = rust.macro_modules().iter();
    let scopes = rust.local_scopes().iter();
    let bindings = rust.local_bindings().iter();
    let firsts = rust.first_steps().iter();
    rust.binders.as_ref().map_or(0, |_| Measure::binders())
        + modules
            .map(|module| Measure::macro_module(*module))
            .sum::<usize>()
        + scopes
            .map(|outer| Measure::local_scope(*outer))
            .sum::<usize>()
        + bindings.map(Measure::local_binding).sum::<usize>()
        + firsts
            .map(|first| Measure::first_step(*first))
            .sum::<usize>()
}

#[test]
fn an_entry_takes_no_more_than_its_parts_were_charged() {
    for (name, kind, bytes) in corpus() {
        let Ok(indexed) = crate::code::testing::index(kind, &bytes) else {
            continue;
        };
        let entry = encode(&Ok(indexed.clone())).len();
        assert!(entry <= measured(&indexed), "{name}");
        assert!(entry <= max_entry_bytes(kind, bytes.len()), "{name}");
    }
}

/// The `n`th of the shortest names, `a` to `z` then two letters on.
fn name_of(mut n: usize) -> String {
    let mut name = Vec::new();
    loop {
        name.push(b'a' + u8::try_from(n % 26).unwrap());
        n /= 26;
        if n == 0 {
            break;
        }
        n -= 1;
    }
    String::from_utf8(name).unwrap()
}

#[test]
fn an_entry_is_bounded_by_its_file_whatever_it_holds() {
    let variants = format!("enum E {{ {} }}", "A,".repeat(50_000));
    let fields = format!("struct S {{ {} }}", "a:u8,".repeat(20_000));
    let targets = format!("{}: x\n", "t ".repeat(50_000));
    let headings = "# a\n".repeat(25_000);
    let keys = format!("{{{}\"z\":0}}", "\"a\":0,".repeat(20_000));
    let tables: String = (0..10_000).map(|n| format!("[a{n}]\nb=0\n")).collect();
    let dependencies: String = (0..20_000)
        .map(|n| format!("a{n}.path=''\nb{n}.workspace=true\n"))
        .collect();
    let manifest = format!("[package]\n[dependencies]\n{dependencies}");
    let nested = format!("{}{}", "mod m{".repeat(60), "}".repeat(60));
    let names = format!("{}z = 0\n", "a,".repeat(50_000));
    let lines = "x=1\n".repeat(50_000);
    let reexported = format!(
        "pub use {}::{{{}}};",
        "a".repeat(100_000),
        "self,".repeat(20_000)
    );
    // Near the cap: an item with the shortest doc in seven bytes, a
    // paragraph of a megabyte, a doc past the bound every 600 bytes, and a
    // file doc of a megabyte.
    let documented = format!("enum E{{{}}}", "///a\nA,".repeat(149_000));
    let paragraph = format!(
        "{}fn f() {{}}",
        format!("/// {}\n", "a".repeat(95)).repeat(10_000)
    );
    let past_bound = format!("/// {}\nfn f() {{}}\n", "a".repeat(580)).repeat(1_700);
    let file_doc = "//! a\n".repeat(170_000);
    // A path led by a distinct name every 7.7 bytes on average, and one
    // led by a name a glob or an alias of its module may bind every five.
    // Every 16 bytes a block or a generic parameter that binds a name a
    // path in it leads with, read there.
    let outward: String = (0..60_000).map(|n| format!("{}::a;", name_of(n))).collect();
    let outward = format!("fn f() {{{outward}}}");
    let globbed = format!("use crate::a::*;\nfn f() {{{}}}", "b::a;".repeat(100_000));
    let aliased = format!("use crate::a as b;\nfn f() {{{}}}", "b::a;".repeat(100_000));
    let generic = "fn f<T>(){T::a;}".repeat(60_000);
    let block = format!("fn f() {{{}}}", "{use b::*;c::d;}".repeat(60_000));
    // A macro invoked by a distinct name every 7.7 bytes on average.
    let invoked: String = (0..60_000).map(|n| format!("{}!();", name_of(n))).collect();
    let invoked = format!("fn f() {{{invoked}}}");
    for (kind, text) in [
        (FileKind::Rust, documented.as_str()),
        (FileKind::Rust, paragraph.as_str()),
        (FileKind::Rust, past_bound.as_str()),
        (FileKind::Rust, file_doc.as_str()),
        (FileKind::Rust, variants.as_str()),
        (FileKind::Rust, fields.as_str()),
        (FileKind::Rust, nested.as_str()),
        (FileKind::Rust, reexported.as_str()),
        (FileKind::Rust, outward.as_str()),
        (FileKind::Rust, globbed.as_str()),
        (FileKind::Rust, aliased.as_str()),
        (FileKind::Rust, generic.as_str()),
        (FileKind::Rust, block.as_str()),
        (FileKind::Rust, invoked.as_str()),
        (FileKind::Make, targets.as_str()),
        (FileKind::Markdown, headings.as_str()),
        (FileKind::Json, keys.as_str()),
        (FileKind::Toml, tables.as_str()),
        (FileKind::Toml, manifest.as_str()),
        (FileKind::Python, names.as_str()),
        (FileKind::Python, lines.as_str()),
        (FileKind::Rust, ""),
    ] {
        let indexed = crate::code::testing::index(kind, text.as_bytes());
        assert!(indexed.is_ok(), "{kind:?} of {} bytes", text.len());
        let bytes = encode(&indexed);
        let bound = max_entry_bytes(kind, text.len());
        assert!(
            bytes.len() <= bound,
            "{kind:?} of {} bytes: {} bytes, over {bound}",
            text.len(),
            bytes.len()
        );
    }
}

#[test]
fn a_trait_impl_reads_back_how_it_writes_its_self_type() {
    let text = b"impl Display for T {}\nimpl From<T> for std::io::Error {}\n";
    let indexed = crate::code::testing::index(FileKind::Rust, text);

    let decoded = decode(&encode(&indexed), FileKind::Rust, text.len()).unwrap();

    let written: Vec<Option<SelfType>> = decoded
        .unwrap()
        .definitions
        .iter()
        .map(|definition| definition.self_type)
        .collect();
    assert_eq!(written, [Some(SelfType::Bare), Some(SelfType::Qualified)]);
}

/// The entry of `text`, a Rust file of one definition, with its marks'
/// self type bits set to `code`.
fn with_self_type_code(text: &[u8], code: u8) -> Vec<u8> {
    let mut index = crate::code::testing::index(FileKind::Rust, text).unwrap();
    let bare = encode(&Ok(index.clone()));
    for definition in &mut index.definitions {
        definition.self_type = match definition.self_type {
            Some(_) => None,
            None => Some(SelfType::Qualified),
        };
    }
    let flipped = encode(&Ok(index));
    let at = (0..bare.len())
        .find(|&at| bare.get(at) != flipped.get(at))
        .unwrap();
    let mut bytes = bare;
    bytes[at] = bytes[at] & 0b0011_1111 | code << 6;
    bytes
}

#[test]
fn a_self_type_code_past_the_set_or_on_a_kind_with_none_is_no_index() {
    let decoded = |text: &[u8], code: u8| {
        decode(&with_self_type_code(text, code), FileKind::Rust, text.len())
    };
    let trait_impl: &[u8] = b"impl Display for T {}\n";
    let function: &[u8] = b"fn f() {}\n";
    let kinds = |text: &[u8]| {
        let index = crate::code::testing::index(FileKind::Rust, text).unwrap();
        index
            .definitions
            .iter()
            .map(|definition| definition.kind)
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds(trait_impl), [DefinitionKind::Impl]);
    assert_eq!(kinds(function), [DefinitionKind::Function]);

    assert!(decoded(trait_impl, 1).is_some());
    for (text, code) in [
        (trait_impl, 3),
        (trait_impl, 0),
        (function, 1),
        (function, 2),
    ] {
        assert_eq!(decoded(text, code), None, "{code}");
    }
}

/// The kind byte of a definition shares its two bits above the kind's
/// code with the test mark: each mark reads back as written, and a code
/// past the set is no index.
#[test]
fn a_test_mark_reads_back_from_its_kind_byte_and_a_code_past_the_set_is_no_index() {
    let text: &[u8] = b"#[test]\nfn a() {}\n";
    let mut index = crate::code::testing::index(FileKind::Rust, text).unwrap();
    let marked = encode(&Ok(index.clone()));
    for definition in &mut index.definitions {
        definition.test = TestMark::NotTest;
    }
    let unmarked = encode(&Ok(index));
    let at = (0..marked.len())
        .find(|&at| marked.get(at) != unmarked.get(at))
        .unwrap();
    let marks = |code: u8| {
        let mut bytes = marked.clone();
        bytes[at] = bytes[at] & 0b1_1111 | code << 5;
        let index = decode(&bytes, FileKind::Rust, text.len())?.ok()?;
        Some(index.definitions.iter().map(|d| d.test).collect::<Vec<_>>())
    };

    let read: Vec<Option<Vec<TestMark>>> = (0..5).map(marks).collect();

    let each = TestMark::ALL.map(|mark| Some(vec![mark]));
    assert_eq!(read[..4], each);
    assert_eq!(read[4], None);
}
