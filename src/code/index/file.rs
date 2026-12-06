//! A file's index: the scopes of its paths, the definitions it holds,
//! each with its scope, what it is, its span and span hash, for Rust the
//! module files and the imports a second step follows, and for a Cargo
//! manifest what it states of its crate. An index is a function of the
//! file's kind and bytes alone, so a cache keyed by the two holds it
//! whatever path or tree the bytes are under.

use std::fmt;

use super::import::{Before, FirstStep, Import, Invocation, LocalBinding, PathStep};
use super::kinds::{DefinitionKind, Role, SelfType, TestMark, Visibility};
use super::manifest::Manifest;
use super::scope::{MAX_NESTING, Scope, ScopeId};
use super::span::{Span, SpanHash};

/// The largest file a tree-sitter grammar indexes. A parse's budget of
/// work and allocation is per byte of its file (`work.rs`), so this bounds
/// the budget of one parse.
pub(in crate::code) const TREE_SITTER_MAX_BYTES: usize = 1024 * 1024;

/// The largest file a lexical resolver indexes.
pub(in crate::code) const LEXICAL_MAX_BYTES: usize = 4 * 1024 * 1024;

/// The largest file of any kind the index reads.
pub(crate) const MAX_SOURCE_BYTES: usize = if TREE_SITTER_MAX_BYTES > LEXICAL_MAX_BYTES {
    TREE_SITTER_MAX_BYTES
} else {
    LEXICAL_MAX_BYTES
};

/// The most bytes of a doc an index holds: the whole first paragraph of
/// nearly every item and module doc a person writes, and no more of one
/// that runs on.
pub(in crate::code) const MAX_DOC_BYTES: usize = 512;

/// What indexing a file's bytes gave.
pub(crate) type Indexed = Result<FileIndex, IndexFault>;

/// A kind of file the index has a resolver for: Rust's own, a language
/// the general resolver reads by its row (`parse/language/`, which also
/// holds what a kind is read as), or a lexical kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FileKind {
    Rust,
    Python,
    TypeScript,
    /// A TypeScript declaration file, `.d.ts`, whose top is an ambient
    /// context.
    TypeScriptDeclarations,
    /// TSX, and JavaScript, which the TSX grammar reads.
    Tsx,
    C,
    /// C++, and every C or C++ header, which the C++ grammar reads.
    Cpp,
    Toml,
    Json,
    Make,
    Markdown,
}

impl FileKind {
    /// The kind of the file at `path`, by its name; `None` for a kind with
    /// no resolver.
    pub(crate) fn of(path: &str) -> Option<Self> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let (stem, extension) = name
            .rsplit_once('.')
            .map_or((name, None), |(stem, extension)| (stem, Some(extension)));
        match (name, extension) {
            ("Makefile" | "makefile" | "GNUmakefile", _) | (_, Some("mk")) => Some(Self::Make),
            (_, Some("rs")) => Some(Self::Rust),
            (_, Some("py" | "pyi" | "pyw")) => Some(Self::Python),
            (_, Some("ts" | "mts" | "cts")) if stem.ends_with(".d") => {
                Some(Self::TypeScriptDeclarations)
            }
            (_, Some("ts" | "mts" | "cts")) => Some(Self::TypeScript),
            (_, Some("tsx" | "js" | "jsx" | "mjs" | "cjs")) => Some(Self::Tsx),
            (_, Some("c")) => Some(Self::C),
            (_, Some("h" | "cc" | "cpp" | "cxx" | "hpp" | "hh")) => Some(Self::Cpp),
            (_, Some("toml")) => Some(Self::Toml),
            (_, Some("json")) => Some(Self::Json),
            (_, Some("md")) => Some(Self::Markdown),
            _ => None,
        }
    }

    /// Whether a file of this kind is source code, which the tree's facts
    /// hold whoever anchors it, rather than data or prose, read when an
    /// anchor names it.
    pub(crate) const fn is_code(self) -> bool {
        match self {
            Self::Rust
            | Self::Python
            | Self::TypeScript
            | Self::TypeScriptDeclarations
            | Self::Tsx
            | Self::C
            | Self::Cpp => true,
            Self::Toml | Self::Json | Self::Make | Self::Markdown => false,
        }
    }

    /// Whether the index reads the imports of a file of this kind that it
    /// holds an index of: Rust's, and data's and prose's, of which it
    /// holds no import and counts none; no other language's.
    pub(crate) const fn imports_are_read(self) -> bool {
        match self {
            Self::Rust | Self::Toml | Self::Json | Self::Make | Self::Markdown => true,
            Self::Python
            | Self::TypeScript
            | Self::TypeScriptDeclarations
            | Self::Tsx
            | Self::C
            | Self::Cpp => false,
        }
    }

    /// Whether its files blank the macros their tree defines as
    /// attributes, which a C or C++ file does.
    pub(crate) const fn blanks_macros(self) -> bool {
        match self {
            Self::C | Self::Cpp => true,
            Self::Rust
            | Self::Python
            | Self::TypeScript
            | Self::TypeScriptDeclarations
            | Self::Tsx
            | Self::Toml
            | Self::Json
            | Self::Make
            | Self::Markdown => false,
        }
    }

    /// The largest file of the kind the index reads.
    pub(crate) const fn max_bytes(self) -> usize {
        match self {
            Self::Rust
            | Self::Python
            | Self::TypeScript
            | Self::TypeScriptDeclarations
            | Self::Tsx
            | Self::C
            | Self::Cpp => TREE_SITTER_MAX_BYTES,
            Self::Toml | Self::Json | Self::Make | Self::Markdown => LEXICAL_MAX_BYTES,
        }
    }
}

/// One definition: its scope, whose path names it, what it is, where it
/// is, and the hash of what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Definition {
    pub(crate) scope: ScopeId,
    pub(crate) kind: DefinitionKind,
    pub(in crate::code) span: Span,
    pub(in crate::code) hash: SpanHash,
    /// Test code by what its file says of it; the tree may make a whole
    /// file test code besides (`CodeFacts::definitions`).
    pub(in crate::code) role: Role,
    /// `None` where the source states none: a trait impl and its members,
    /// whose visibility is the trait's, and every lexical definition.
    pub(crate) visibility: Option<Visibility>,
    /// `None` where it has none, and for a re-export and every definition
    /// of a file that is not Rust, whose docs the index does not read.
    pub(in crate::code) doc: Option<Doc>,
    /// How a Rust trait impl writes its self type; `None` for every other
    /// definition. No part of its path, so no anchor names it.
    pub(in crate::code) self_type: Option<SelfType>,
    /// Whether it is itself a test, apart from `role`.
    pub(in crate::code) test: TestMark,
}

/// The first paragraph of a doc as the Rust resolver reads it
/// (`parse/rust/docs.rs`): never empty, at most [`MAX_DOC_BYTES`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Doc {
    text: Box<str>,
    cut: bool,
}

impl Doc {
    /// The doc of `text`, cut short at [`MAX_DOC_BYTES`] when `cut`;
    /// `None` when `text` is empty or past that bound.
    pub(in crate::code) fn new(text: String, cut: bool) -> Option<Self> {
        let within = !text.is_empty() && text.len() <= MAX_DOC_BYTES;
        within.then(|| Self {
            text: text.into_boxed_str(),
            cut,
        })
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Whether the paragraph ran past [`MAX_DOC_BYTES`], so the text holds
    /// its first bytes up to a char boundary and no more.
    pub(crate) const fn is_cut(&self) -> bool {
        self.cut
    }
}

/// A `mod name;` whose items are in a file of their own: the module's
/// scope, the role of each file it may name, the file a
/// `#[path = ".."]` names, each file a `cfg_attr` may name instead, and
/// whether its macros stay in scope past it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModuleFile {
    pub(in crate::code) scope: ScopeId,
    /// The role of the file `path` or the module's name gives: the
    /// declaration's, and test code where a `cfg_attr` names another file
    /// in every build but a test's.
    pub(in crate::code) role: Role,
    /// The string of the last `#[path = ".."]`.
    pub(in crate::code) path: Option<String>,
    /// The string of each `#[path = ".."]` a `cfg_attr` applies, nested
    /// ones included, in order, with the role of its file: the
    /// declaration's, and test code where its `cfg_attr`s hold only under
    /// `test`. Whether a predicate holds is not known otherwise, so the
    /// module's file may be any of these or the one `path` or the
    /// module's name gives.
    pub(in crate::code) cfg_paths: Vec<(String, Role)>,
    /// Whether `#[macro_use]`, or a `cfg_attr` that may apply it, keeps
    /// the module's macros in scope past its declaration.
    pub(in crate::code) macro_use: bool,
}

/// What a file of a kind with a resolver defines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FileIndex {
    pub(crate) scopes: Vec<Scope>,
    /// Sorted by span, then scope.
    pub(crate) definitions: Vec<Definition>,
    /// The file's own doc, a Rust file's inner one; `None` for a file of
    /// any other kind.
    pub(in crate::code) doc: Option<Doc>,
    /// Empty for every kind but Rust.
    pub(in crate::code) rust: RustFacts,
    /// `None` for every file but a TOML document cargo reads as a
    /// manifest. Boxed, so the index of every other file carries a
    /// pointer, not a manifest's size, for what one file in many holds.
    pub(in crate::code) manifest: Option<Box<Manifest>>,
}

impl FileIndex {
    /// The index of a file that defines and declares nothing.
    pub(in crate::code) const EMPTY: Self = Self {
        scopes: Vec::new(),
        definitions: Vec::new(),
        doc: None,
        rust: RustFacts {
            module_files: Vec::new(),
            steps: Vec::new(),
            imports: Vec::new(),
            invocations: Vec::new(),
            binders: None,
        },
        manifest: None,
    };
}

/// What a Rust file holds besides its definitions, which the second step
/// over its crate follows: the modules declared to be in files of their
/// own, the paths it names into its crate, and the macros it invokes by
/// name alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::code) struct RustFacts {
    /// In the order of the file.
    pub(in crate::code) module_files: Vec<ModuleFile>,
    /// The steps of the imports' paths, each after the step it comes
    /// after.
    pub(in crate::code) steps: Vec<PathStep>,
    /// In the order of the file.
    pub(in crate::code) imports: Vec<Import>,
    /// Sorted by name, then role. A name the file defines by
    /// `macro_rules!` where the invocation sees that definition is none:
    /// test code sees each of the file's, other code those outside test
    /// code.
    pub(in crate::code) invocations: Vec<Invocation>,
    /// `None` where nothing past its modules' items and `use`s binds a
    /// name a path leads with, as in most files.
    pub(in crate::code) binders: Option<Box<Binders>>,
}

/// What binds a name a path of a Rust file leads with past its modules'
/// items and `use`s, which few files hold, so a box of its own: what a
/// macro may bind, and what a block or an item binds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::code) struct Binders {
    /// Each module, by its inline module's scope or `None` for the file's
    /// own, that holds a macro invocation as an item, which may define
    /// any name in it: each once, in order.
    pub(in crate::code) macro_modules: Vec<Option<ScopeId>>,
    /// The local scope each local scope stands in, by place, each below
    /// its own; `None` for its module.
    pub(in crate::code) local_scopes: Vec<Option<usize>>,
    /// By the place of their local scope, then in the order a first
    /// segment is read in it.
    pub(in crate::code) local_bindings: Vec<LocalBinding>,
    /// Each step a first segment is read at not from its module first,
    /// by step.
    pub(in crate::code) first_steps: Vec<FirstStep>,
}

impl RustFacts {
    pub(in crate::code) fn macro_modules(&self) -> &[Option<ScopeId>] {
        self.binders
            .as_deref()
            .map_or(&[], |binders| &binders.macro_modules)
    }

    pub(in crate::code) fn local_scopes(&self) -> &[Option<usize>] {
        self.binders
            .as_deref()
            .map_or(&[], |binders| &binders.local_scopes)
    }

    pub(in crate::code) fn local_bindings(&self) -> &[LocalBinding] {
        self.binders
            .as_deref()
            .map_or(&[], |binders| &binders.local_bindings)
    }

    pub(in crate::code) fn first_steps(&self) -> &[FirstStep] {
        self.binders
            .as_deref()
            .map_or(&[], |binders| &binders.first_steps)
    }

    /// The path whose last step is at `last`, its segments as spelled,
    /// joined by `::`.
    pub(in crate::code) fn spelled(&self, last: usize) -> String {
        let mut segments = Vec::new();
        let mut at = last;
        while let Some(step) = self.steps.get(at) {
            segments.push(step.segment.as_str());
            match step.before {
                Before::Step(before) if before < at => at = before,
                // Each step's own is below it, so the walk back ends.
                Before::Step(_) | Before::Start(_) => break,
            }
        }
        segments.reverse();
        segments.join("::")
    }

    /// The first step of the path the step at `at` is of, where its chain
    /// of steps starts.
    pub(in crate::code) fn first_of(&self, at: usize) -> usize {
        let mut at = at;
        while let Some(Before::Step(before)) = self.steps.get(at).map(|step| step.before) {
            // Each step's own is below it, so the walk back ends.
            if before >= at {
                break;
            }
            at = before;
        }
        at
    }
}

/// Why a file's bytes give no index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IndexFault {
    /// The bytes are not UTF-8 from byte `at` on.
    NotUtf8 { at: usize },
    /// A TOML or JSON file that does not parse, from about byte `at`.
    Syntax { at: usize },
    /// The parse, the work after it, or the entry it gives ran past its
    /// budget for the file's size.
    TooComplex,
    /// The file is `bytes` long, over the `max` its kind indexes.
    TooLarge { bytes: usize, max: usize },
    /// A path of more than [`MAX_NESTING`] segments.
    TooDeep,
    /// The grammar is of an ABI the parser does not read, or its query
    /// does not compile.
    Grammar,
    /// A Python file whose lines start at more than `max` widths, past
    /// which its grammar's scanner aborts the process.
    TooManyIndentations { max: usize },
}

impl fmt::Display for IndexFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUtf8 { at } => write!(f, "is not UTF-8 from byte {at}"),
            Self::Syntax { at } => write!(f, "does not parse, near byte {at}"),
            Self::TooComplex => f.write_str("takes the index past its budget of work or size"),
            Self::TooLarge { bytes, max } => {
                write!(
                    f,
                    "is {bytes} bytes, over the {max} its kind is indexed within"
                )
            }
            Self::TooDeep => write!(f, "nests a path deeper than {MAX_NESTING} segments"),
            Self::Grammar => f.write_str("has a grammar or query the parser does not load"),
            Self::TooManyIndentations { max } => {
                write!(f, "starts its lines at more than {max} indentation widths")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_kind_is_read_from_its_name() {
        for (path, kind) in [
            ("src/lib.rs", Some(FileKind::Rust)),
            ("tools/run.py", Some(FileKind::Python)),
            ("pkg/__init__.pyi", Some(FileKind::Python)),
            ("tools/gui.pyw", Some(FileKind::Python)),
            ("src/app.ts", Some(FileKind::TypeScript)),
            ("types/index.d.ts", Some(FileKind::TypeScriptDeclarations)),
            ("types/index.d.mts", Some(FileKind::TypeScriptDeclarations)),
            ("types/d.ts", Some(FileKind::TypeScript)),
            ("lib/a.mts", Some(FileKind::TypeScript)),
            ("lib/a.cts", Some(FileKind::TypeScript)),
            ("ui/App.tsx", Some(FileKind::Tsx)),
            ("lib/a.js", Some(FileKind::Tsx)),
            ("ui/App.jsx", Some(FileKind::Tsx)),
            ("lib/a.mjs", Some(FileKind::Tsx)),
            ("lib/a.cjs", Some(FileKind::Tsx)),
            ("lib/a.json", Some(FileKind::Json)),
            ("Cargo.toml", Some(FileKind::Toml)),
            ("a/b.json", Some(FileKind::Json)),
            ("Makefile", Some(FileKind::Make)),
            ("sub/GNUmakefile", Some(FileKind::Make)),
            ("rules.mk", Some(FileKind::Make)),
            ("README.md", Some(FileKind::Markdown)),
            ("ci.yml", None),
            ("rs", None),
            ("Makefile.am", None),
        ] {
            assert_eq!(FileKind::of(path), kind, "{path}");
        }
    }
}
