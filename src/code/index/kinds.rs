//! What a definition is, beside where: its kind, whether it is test code,
//! and its visibility. A resolver states each from the file's bytes; the
//! second step adds what the tree says of a whole file
//! (`facts/modules/roles.rs`). The kinds and visibilities are every
//! language's: a query file names them by [`DefinitionKind::name`] and
//! [`Visibility::name`], and a language uses those its source can state.

/// The kind of a definition. A kind is a different thing in the source,
/// never a guess: a `static` is no constant, a `union` no struct, a
/// `pub use` leaf a re-export of something defined elsewhere, a Python or
/// TypeScript `class` no struct, and a TypeScript `interface` no trait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DefinitionKind {
    /// A `mod`, inline or declared; a TypeScript `namespace` or `module`.
    Module,
    Struct,
    Union,
    Enum,
    Trait,
    /// A trait impl, `Type::<Trait>`.
    Impl,
    /// A `fn` outside every `impl` and trait: in a module, in a body, in
    /// an `extern` block; a function a language declares, or a function
    /// expression bound to a name.
    Function,
    /// A `fn` of an `impl` or a trait, with a receiver or without; a
    /// function a class, an interface or an object literal holds, its
    /// accessors and constructor included.
    Method,
    /// A named field of a struct, a union or a struct variant; a
    /// property a class, an interface or a type literal declares.
    Field,
    /// A variant of a Rust enum, a member of a TypeScript one.
    Variant,
    /// A `const`, at any level.
    Constant,
    Static,
    /// A `type` outside every `impl` and trait.
    TypeAlias,
    /// A trait's `type`, or the one an `impl` gives it.
    AssociatedType,
    /// A `macro_rules!` macro.
    Macro,
    /// A `pub use` leaf: the name a module gives what another defines.
    Reexport,
    /// A TOML or JSON key.
    Key,
    /// A Makefile target.
    Target,
    /// A Markdown heading.
    Heading,
    /// A class: Python's `class`.
    Class,
    /// A name a module or a class binds by assignment, not a function's
    /// local: Python's `x = 1`, `x: int`, TypeScript's `const x = 1`.
    Variable,
    /// A TypeScript `interface`.
    Interface,
    /// A test a call defines (`it("opens")` under `describe("Store")`),
    /// named by the strings it is called with.
    Test,
}

impl DefinitionKind {
    /// Whether it is a function or a method, what a `()` suffix names.
    pub(in crate::code) const fn is_function(self) -> bool {
        match self {
            Self::Function | Self::Method => true,
            Self::Module
            | Self::Struct
            | Self::Union
            | Self::Enum
            | Self::Trait
            | Self::Impl
            | Self::Field
            | Self::Variant
            | Self::Constant
            | Self::Static
            | Self::TypeAlias
            | Self::AssociatedType
            | Self::Macro
            | Self::Reexport
            | Self::Key
            | Self::Target
            | Self::Heading
            | Self::Class
            | Self::Variable
            | Self::Interface
            | Self::Test => false,
        }
    }

    /// The kind's name in a query file, and in `map`'s JSON.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Module => "module",
            Self::Struct => "struct",
            Self::Union => "union",
            Self::Enum => "enum",
            Self::Trait => "trait",
            Self::Impl => "impl",
            Self::Function => "function",
            Self::Method => "method",
            Self::Field => "field",
            Self::Variant => "variant",
            Self::Constant => "constant",
            Self::Static => "static",
            Self::TypeAlias => "type_alias",
            Self::AssociatedType => "associated_type",
            Self::Macro => "macro",
            Self::Reexport => "reexport",
            Self::Key => "key",
            Self::Target => "target",
            Self::Heading => "heading",
            Self::Class => "class",
            Self::Variable => "variable",
            Self::Interface => "interface",
            Self::Test => "test",
        }
    }

    /// The kind a query file names `name`; none for `impl`, a Rust trait
    /// impl, which the Rust resolver alone makes, with its self type.
    pub(in crate::code) fn of_name(name: &str) -> Option<Self> {
        let named = Self::ALL.into_iter().find(|kind| kind.name() == name);
        named.filter(|kind| *kind != Self::Impl)
    }

    /// Every kind, in the order of their codes in a cache entry.
    pub(crate) const ALL: [Self; 23] = [
        Self::Module,
        Self::Struct,
        Self::Union,
        Self::Enum,
        Self::Trait,
        Self::Impl,
        Self::Function,
        Self::Method,
        Self::Field,
        Self::Variant,
        Self::Constant,
        Self::Static,
        Self::TypeAlias,
        Self::AssociatedType,
        Self::Macro,
        Self::Reexport,
        Self::Key,
        Self::Target,
        Self::Heading,
        Self::Class,
        Self::Variable,
        Self::Interface,
        Self::Test,
    ];
}

/// What a definition is, beside where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::code) struct What {
    pub(in crate::code) kind: DefinitionKind,
    pub(in crate::code) role: Role,
    pub(in crate::code) visibility: Option<Visibility>,
    /// A trait impl's alone.
    pub(in crate::code) self_type: Option<SelfType>,
    pub(in crate::code) test: TestMark,
}

impl What {
    /// A definition of `kind` that is no trait impl, and that nothing
    /// marks a test.
    pub(in crate::code) const fn new(
        kind: DefinitionKind,
        role: Role,
        visibility: Option<Visibility>,
    ) -> Self {
        Self {
            kind,
            role,
            visibility,
            self_type: None,
            test: TestMark::NotTest,
        }
    }

    /// A trait impl, its self type `written` so; its visibility is its
    /// trait's, which the source does not state.
    pub(in crate::code) const fn trait_impl(role: Role, written: SelfType) -> Self {
        Self {
            kind: DefinitionKind::Impl,
            role,
            visibility: None,
            self_type: Some(written),
            test: TestMark::NotTest,
        }
    }
}

/// Whether a definition is itself a test, one a test runner runs, as far
/// as its source lets a resolver say. It is apart from the [`Role`]: a
/// helper of a test module is test code and no test. A resolver that
/// cannot tell says why, so a reader never takes a guess for a fact.
/// Ordered by how far the source makes it a test, the least first: of
/// the definitions of one path in test code, the greatest judges a proof
/// that names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TestMark {
    /// No test: a definition no runner runs (a type, a field, a
    /// variable), or a Rust function under no attribute that could make
    /// it one, since every Rust test is under one.
    NotTest,
    /// A function, a method or a class of a language other than Rust that
    /// no form its query reads makes a test: its runners also find tests
    /// in forms the index does not read, by names, settings or calls.
    UnreadForm,
    /// A Rust function under an attribute that rustc does not define and
    /// whose path does not end in `test` (`#[rstest]`, `#[test_case(1)]`):
    /// a macro the index does not expand, which may make it a test.
    UnreadAttribute,
    /// A test: a Rust function under an attribute whose path ends in
    /// `test`, or a definition of kind [`DefinitionKind::Test`].
    Test,
}

impl TestMark {
    /// Every mark, in the order of their codes in a cache entry.
    pub(in crate::code) const ALL: [Self; 4] = [
        Self::NotTest,
        Self::UnreadForm,
        Self::UnreadAttribute,
        Self::Test,
    ];
}

/// How a Rust trait impl writes its self type, which no path of the index
/// holds: the segment its path is given is the type's last name either
/// way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::code) enum SelfType {
    /// No path before the name its segment holds, its generics, references
    /// and `dyn` aside: `T`, `&T<U>`, `dyn T`, and `Box<a::X>`, bare by
    /// `Box`. And every self type with no name, spelled whole, which names
    /// no type: `[a::X; 3]`, `(a::X)`, `fn(X)`.
    Bare,
    /// A path of two segments or more: `std::io::Error`, `crate::x::T`,
    /// `super::T`.
    Qualified,
}

impl SelfType {
    /// Every way, in the order of their codes in a cache entry.
    pub(in crate::code) const ALL: [Self; 2] = [Self::Bare, Self::Qualified];
}

/// Whether a definition is test code or the code a project ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Role {
    Code,
    Test,
}

impl Role {
    /// Test code when either is.
    pub(in crate::code) const fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Code, Self::Code) => Self::Code,
            (Self::Test, _) | (_, Self::Test) => Self::Test,
        }
    }
}

/// Who may name a definition, as its source states it: Rust's modifiers,
/// a language's rule (a Python name with a leading underscore is
/// private), or TypeScript's `export` and member modifiers. A
/// `pub(in path)` keeps no path: no reader needs which.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Visibility {
    /// No modifier, or `pub(self)`; a TypeScript declaration its module
    /// does not export, a `private` or `#` member.
    Private,
    /// `pub(crate)`, or the old `crate`.
    Crate,
    /// `pub(super)`.
    Super,
    /// `pub(in path)`.
    InPath,
    Public,
    /// A TypeScript `protected` member: its class and those that extend
    /// it.
    Protected,
}

impl Visibility {
    /// Every visibility, in the order of their codes in a cache entry.
    pub(crate) const ALL: [Self; 6] = [
        Self::Private,
        Self::Crate,
        Self::Super,
        Self::InPath,
        Self::Public,
        Self::Protected,
    ];

    /// The visibility's name in a query file, and in `map`'s JSON.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Crate => "crate",
            Self::Super => "super",
            Self::InPath => "in_path",
            Self::Public => "public",
            Self::Protected => "protected",
        }
    }

    /// The visibility a query file names `name`.
    pub(in crate::code) fn of_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|visibility| visibility.name() == name)
    }

    /// The visibility a modifier's text states (`pub`, `pub ( crate )`);
    /// `None` for a text that is no modifier.
    pub(in crate::code) fn of_modifier(modifier: &str) -> Option<Self> {
        let modifier = modifier.trim();
        if modifier == "crate" {
            return Some(Self::Crate);
        }
        let restricted = modifier.strip_prefix("pub")?.trim();
        if restricted.is_empty() {
            return Some(Self::Public);
        }
        let scope = restricted.strip_prefix('(')?.strip_suffix(')')?.trim();
        match scope {
            "crate" => Some(Self::Crate),
            "super" => Some(Self::Super),
            "self" => Some(Self::Private),
            _ => scope
                .strip_prefix("in")
                .filter(|path| path.starts_with(char::is_whitespace))
                .map(|_| Self::InPath),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modifier_states_its_visibility_whatever_its_spaces() {
        for (modifier, visibility) in [
            ("pub", Some(Visibility::Public)),
            ("pub ( crate )", Some(Visibility::Crate)),
            ("crate", Some(Visibility::Crate)),
            ("pub(super)", Some(Visibility::Super)),
            ("pub(self)", Some(Visibility::Private)),
            ("pub(in crate::a)", Some(Visibility::InPath)),
            ("pub(inner)", None),
            ("public", None),
        ] {
            assert_eq!(Visibility::of_modifier(modifier), visibility, "{modifier}");
        }
    }
}
