//! What an item's attributes and modifier state of it: whether it is
//! test code, whether it is a test, and its visibility.
//!
//! An attribute makes its item test code when its path ends in `test`
//! (`#[test]`, `#[tokio::test]`, `#[async_std::test]`) or is `bench`, or
//! when it is a `cfg` whose predicate holds only under `test`:
//! `cfg(test)`, an `all(..)` that holds `test`, an `any(..)` whose every
//! member does. `cfg(any(test, feature = "x"))` is code a feature
//! builds, and `cfg(not(test))` code no test builds: neither is test
//! code. The attribute is read from its tokens.
//!
//! An attribute whose path ends in `test` also makes a function a test,
//! and so does one a `cfg_attr` applies. One whose path starts with no
//! name of [`BUILT_IN`] is a macro the index does not expand, which may
//! make the function a test (`#[rstest]`), so the index cannot tell.
//!
//! The attributes before a `mod name;` name its file: a `#[path = ".."]`,
//! and each one a `cfg_attr` applies, its string read in any form of a
//! string literal ([`module_paths`]). A file a `cfg_attr` names only
//! under `test` is test code, and so is the module's own where a
//! `cfg_attr` names another file under `not(test)`.

use std::ops::ControlFlow;

use tree_sitter::Node;

use crate::code::index::{Role, TestMark, Visibility};
use crate::code::parse::parser::text_of;
use crate::code::parse::tokens::{self, Token};

use super::lexicon::LEXICON;

/// What an attribute says of the item it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Marks {
    pub(super) role: Role,
    /// Whether the attributes make a function a test; a function's alone
    /// is read.
    pub(super) test: TestMark,
    /// `#[macro_export]`, or a `cfg_attr` that applies it.
    pub(super) macro_export: bool,
    /// `#[macro_use]`, or a `cfg_attr` that applies it: on a module, its
    /// macros stay in scope past its end.
    pub(super) macro_use: bool,
}

impl Marks {
    /// What these and `more`, the marks of a later attribute, say
    /// together.
    pub(super) fn and(self, more: Self) -> Self {
        Self {
            role: self.role.or(more.role),
            test: self.test.max(more.test),
            macro_export: self.macro_export || more.macro_export,
            macro_use: self.macro_use || more.macro_use,
        }
    }
}

/// What `attribute`, an `attribute_item` or `inner_attribute_item`, says
/// of the item it is on.
pub(super) fn attribute_item_marks(attribute: Node<'_>, text: &str) -> Marks {
    let Some(tokens) = attribute_tokens(attribute, text) else {
        return Marks {
            role: Role::Code,
            test: TestMark::NotTest,
            macro_export: false,
            macro_use: false,
        };
    };
    let tokens: Vec<&str> = tokens.iter().map(|(token, _)| *token).collect();
    let applied = applied(&tokens, |token| token);
    let applies = |name| {
        applied
            .iter()
            .any(|(attribute, _)| attribute.first() == Some(&name))
    };
    let tests = applied
        .iter()
        .map(|(attribute, _)| attribute_test_mark(attribute));
    Marks {
        role: attribute_role(&tokens),
        test: tests.max().unwrap_or(TestMark::NotTest),
        macro_export: applies("macro_export"),
        macro_use: applies("macro_use"),
    }
}

/// An attribute's token: its text and its node.
type AttributeToken<'t, 'n> = (&'t str, Node<'n>);

/// The tokens between the brackets of `attribute`, an `attribute_item`
/// or `inner_attribute_item`; `None` where it holds no attribute.
fn attribute_tokens<'t, 'n>(
    attribute: Node<'n>,
    text: &'t str,
) -> Option<Vec<AttributeToken<'t, 'n>>> {
    let mut cursor = attribute.walk();
    let inner = attribute
        .named_children(&mut cursor)
        .find(|child| child.kind() == "attribute")?;
    let tokens = tokens_of(inner, text).into_iter();
    Some(tokens.map(|token| (text_of(token, text), token)).collect())
}

/// The files the attributes of `attached`, those before a `mod name;`,
/// name for its module: the string of the last `#[path = ".."]`; that of
/// each one a `cfg_attr` applies ([`applied`]), in order, with test code
/// where one of its predicates holds only under `test`; and test code
/// where one `cfg_attr` alone applies a path under a predicate that holds
/// in every build but a test's, as `not(test)` does, so that the file
/// named without it is a test's alone.
pub(super) fn module_paths(
    attached: &[Node<'_>],
    text: &str,
) -> (Option<String>, Vec<(String, Role)>, Role) {
    let mut path = None;
    let mut cfg_paths = Vec::new();
    let mut own = Role::Code;
    let attributes = attached
        .iter()
        .filter(|node| node.kind() == "attribute_item");
    for tokens in attributes.filter_map(|attribute| attribute_tokens(*attribute, text)) {
        for (attribute, predicates) in applied(&tokens, |(token, _)| token) {
            let Some(value) = path_value(attribute, text) else {
                continue;
            };
            let predicates: Vec<Vec<&str>> = predicates
                .iter()
                .map(|predicate| predicate.iter().map(|(token, _)| *token).collect())
                .collect();
            if let [only] = predicates.as_slice()
                && let ["not", "(", negated @ .., ")"] = only.as_slice()
                && holds_only_under_test(negated)
            {
                own = Role::Test;
            }
            let under_test = predicates
                .iter()
                .any(|predicate| holds_only_under_test(predicate));
            match (predicates.is_empty(), under_test) {
                (true, _) => path = Some(value),
                (false, true) => cfg_paths.push((value, Role::Test)),
                (false, false) => cfg_paths.push((value, Role::Code)),
            }
        }
    }
    (path, cfg_paths, own)
}

/// The string a `path = ".."` spelled by `tokens` names; `None` for any
/// other attribute, and for a value that is no string literal.
fn path_value(tokens: &[AttributeToken<'_, '_>], text: &str) -> Option<String> {
    match tokens {
        [("path", _), ("=", _), (_, literal)] => literal_value(*literal, text),
        _ => None,
    }
}

/// The string `literal`, a string literal of `text`, holds, raw or not,
/// its escapes read; `None` for a literal of another kind or an escape
/// that is no character's.
fn literal_value(literal: Node<'_>, text: &str) -> Option<String> {
    if !matches!(literal.kind(), "string_literal" | "raw_string_literal") {
        return None;
    }
    let mut cursor = literal.walk();
    let parts = literal.named_children(&mut cursor);
    parts
        .map(|part| match part.kind() {
            "string_content" => Some(text_of(part, text).to_owned()),
            "escape_sequence" => escaped(text_of(part, text)).map(String::from),
            _ => None,
        })
        .collect()
}

/// The character `escape`, an escape of a string literal, stands for;
/// `None` for a line's continuation, which no path holds.
fn escaped(escape: &str) -> Option<char> {
    let code = |digits: &str| u32::from_str_radix(&digits.replace('_', ""), 16).ok();
    match escape.strip_prefix('\\')? {
        "n" => Some('\n'),
        "r" => Some('\r'),
        "t" => Some('\t'),
        "0" => Some('\0'),
        "\\" => Some('\\'),
        "'" => Some('\''),
        "\"" => Some('"'),
        rest => match (rest.strip_prefix('x'), rest.strip_prefix("u{")) {
            (Some(byte), _) => code(byte)
                .filter(|code| *code < 0x80)
                .and_then(char::from_u32),
            (_, Some(unicode)) => code(unicode.strip_suffix('}')?).and_then(char::from_u32),
            (None, None) => None,
        },
    }
}

/// What an attribute spelled by `tokens`, those between its brackets,
/// makes of its item.
fn attribute_role(tokens: &[&str]) -> Role {
    let arguments = tokens
        .iter()
        .position(|token| matches!(*token, "(" | "="))
        .unwrap_or(tokens.len());
    let (path, predicate) = tokens.split_at(arguments);
    let test = match path {
        ["cfg"] => holds_only_under_test(predicate),
        [.., "test"] | ["bench"] => true,
        _ => false,
    };
    match test {
        true => Role::Test,
        false => Role::Code,
    }
}

/// The first segments of the paths of the attributes rustc defines that
/// may stand on a function, and of the tools it registers (`rustfmt`,
/// `clippy`): none of them makes a function a test. `test` itself is read
/// by the end of its path, and `cfg_attr` by the attributes it applies.
const BUILT_IN: [&str; 35] = [
    "allow",
    "bench",
    "cfg",
    "clippy",
    "cold",
    "coverage",
    "deny",
    "deprecated",
    "diagnostic",
    "doc",
    "expect",
    "export_name",
    "forbid",
    "ignore",
    "inline",
    "instruction_set",
    "link_name",
    "link_section",
    "miri",
    "must_use",
    "naked",
    "no_mangle",
    "optimize",
    "panic_handler",
    "proc_macro",
    "proc_macro_attribute",
    "proc_macro_derive",
    "rust_analyzer",
    "rustfmt",
    "should_panic",
    "target_feature",
    "track_caller",
    "unsafe",
    "used",
    "warn",
];

/// What an attribute spelled by `tokens`, one no `cfg_attr` is, makes of
/// a function: a test when its path ends in `test`, no test when its path
/// starts with a name of [`BUILT_IN`], else what a macro may make it.
fn attribute_test_mark(tokens: &[&str]) -> TestMark {
    let arguments = tokens
        .iter()
        .position(|token| matches!(*token, "(" | "="))
        .unwrap_or(tokens.len());
    match tokens.split_at(arguments).0 {
        [.., "test"] => TestMark::Test,
        [first, ..] if BUILT_IN.contains(first) => TestMark::NotTest,
        // A path of no built-in attribute: a macro's, or none at all.
        _ => TestMark::UnreadAttribute,
    }
}

/// Each attribute `tokens`, those between an attribute's brackets, each
/// spelled as `text` gives it, applies, in order: itself, or for a
/// `cfg_attr` each attribute it applies after its predicate, nested ones
/// included, with the predicates around it, outermost first. The one
/// reading of a `cfg_attr`; its nesting is walked from a list, so no
/// depth of it costs a call stack.
fn applied<T>(tokens: &[T], text: impl Fn(&T) -> &str) -> Vec<(&[T], Vec<&[T]>)> {
    let mut applied = Vec::new();
    let mut pending = vec![(tokens, Vec::new())];
    while let Some((attribute, predicates)) = pending.pop() {
        let [first, arguments @ ..] = attribute else {
            continue;
        };
        if text(first) != "cfg_attr" {
            applied.push((attribute, predicates));
            continue;
        }
        let parts = parts(arguments, &text);
        let Some((predicate, attributes)) = parts.split_first() else {
            continue;
        };
        for attribute in attributes.iter().rev() {
            // clone: each attribute applied keeps the predicates around it.
            let mut around = predicates.clone();
            around.push(*predicate);
            pending.push((*attribute, around));
        }
    }
    applied
}

/// The arguments of a `cfg_attr`, from `arguments`, its tokens from its
/// opening parenthesis, each spelled as `text` gives it: its predicate,
/// then each attribute it applies, split at the commas outside every
/// inner bracket. None for arguments its parenthesis does not close.
fn parts<T>(arguments: &[T], text: impl Fn(&T) -> &str) -> Vec<&[T]> {
    let [open, inside @ .., close] = arguments else {
        return Vec::new();
    };
    if (text(open), text(close)) != ("(", ")") {
        return Vec::new();
    }
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0usize, 0);
    for (at, token) in inside.iter().enumerate() {
        match text(token) {
            "(" | "[" | "{" => depth = depth.saturating_add(1),
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                parts.extend(inside.get(start..at));
                start = at + 1;
            }
            // Every other token is part of the argument it is in.
            _ => {}
        }
    }
    parts.extend(inside.get(start..));
    parts.retain(|part| !part.is_empty());
    parts
}

/// How a `cfg` operator combines the truths of its members.
enum Operator {
    All,
    Any,
    /// `not`, or a name `cfg` does not know: never only under `test`.
    Other,
}

impl Operator {
    fn named(word: &str) -> Self {
        match word {
            "all" => Self::All,
            "any" => Self::Any,
            _ => Self::Other,
        }
    }

    /// Whether the operator over members of `values` holds only under
    /// `test`.
    fn holds_only_under_test(&self, values: &[bool]) -> bool {
        match self {
            Self::All => values.contains(&true),
            Self::Any => !values.is_empty() && !values.contains(&false),
            Self::Other => false,
        }
    }
}

/// Whether the `cfg` predicate spelled by `tokens`, from its opening
/// parenthesis, holds only when `test` does. One pass with an explicit
/// stack; a malformed predicate holds under no `test` alone.
fn holds_only_under_test(tokens: &[&str]) -> bool {
    let mut frames: Vec<(Operator, Vec<bool>)> = Vec::new();
    let mut at = 0;
    while let Some(&token) = tokens.get(at) {
        let next = tokens.get(at + 1).copied();
        at += 1;
        let value = match (token, next) {
            ("(", _) => {
                frames.push((Operator::All, Vec::new()));
                continue;
            }
            (",", _) => continue,
            (")", _) => match frames.pop() {
                Some((operator, values)) => operator.holds_only_under_test(&values),
                None => return false,
            },
            (word, Some("(")) => {
                at += 1;
                frames.push((Operator::named(word), Vec::new()));
                continue;
            }
            // `feature = "x"`: its literal is passed over too.
            (_, Some("=")) => {
                at += 2;
                false
            }
            (word, _) => word == "test",
        };
        match frames.last_mut() {
            Some((_, values)) => values.push(value),
            None => return value && at == tokens.len(),
        }
    }
    false
}

/// `role`, or test code when an inner attribute among the children of
/// `node` (`#![cfg(test)]`) makes it.
pub(super) fn inner_role(node: Node<'_>, role: Role, text: &str) -> Role {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| child.kind() == "inner_attribute_item")
        .map(|attribute| attribute_item_marks(attribute, text).role)
        .fold(role, Role::or)
}

/// The nodes of the tokens of `node`, in order: its leaves, a literal as
/// one token, comments left out (`tokens::tokens`).
fn tokens_of<'n>(node: Node<'n>, text: &str) -> Vec<Node<'n>> {
    let mut found = Vec::new();
    tokens::tokens(node, text, &LEXICON, |token| {
        if let Token::Node(node) = token {
            found.push(node);
        }
        ControlFlow::Continue(())
    });
    found
}

/// The text a string literal holds, raw or not, between its first and
/// last quotes; escapes are kept as written, which a path or a doc rarely
/// holds.
pub(super) fn string_value<'t>(literal: Node<'_>, text: &'t str) -> &'t str {
    quoted(text_of(literal, text))
}

/// What `spelled`, a string literal's text, holds between its first and
/// last quotes.
fn quoted(spelled: &str) -> &str {
    let inside = spelled
        .find('"')
        .zip(spelled.rfind('"'))
        .and_then(|(first, last)| spelled.get(first + 1..last));
    inside.unwrap_or_default()
}

/// The visibility `item`'s modifier states, `Private` when it has none.
/// The modifier is read from its tokens, so a comment inside it
/// (`pub(/* why */ crate)`) changes nothing.
pub(super) fn visibility_of(item: Node<'_>, text: &str) -> Visibility {
    let mut cursor = item.walk();
    let Some(modifier) = item
        .named_children(&mut cursor)
        .find(|child| child.kind() == "visibility_modifier")
    else {
        return Visibility::Private;
    };
    let tokens: Vec<&str> = tokens_of(modifier, text)
        .into_iter()
        .map(|token| text_of(token, text))
        .collect();
    Visibility::of_modifier(&tokens.join(" ")).unwrap_or(Visibility::Private)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::index::{DefinitionKind, FileKind, Visibility};
    use crate::code::testing;

    fn role(attribute: &str) -> Role {
        let tokens: Vec<&str> = attribute.split(' ').collect();
        attribute_role(&tokens)
    }

    #[test]
    fn an_attribute_makes_test_code_only_when_it_holds_only_under_test() {
        for (attribute, expected) in [
            ("test", Role::Test),
            ("tokio :: test", Role::Test),
            ("tokio :: test ( flavor = \"current_thread\" )", Role::Test),
            ("bench", Role::Test),
            ("cfg ( test )", Role::Test),
            ("cfg ( all ( test , feature = \"x\" ) )", Role::Test),
            (
                "cfg ( all ( unix , any ( test , all ( test , windows ) ) ) )",
                Role::Test,
            ),
            ("cfg ( any ( test , feature = \"bench\" ) )", Role::Code),
            ("cfg ( not ( test ) )", Role::Code),
            ("cfg ( any ( ) )", Role::Code),
            ("cfg ( unix )", Role::Code),
            ("cfg ( test", Role::Code),
            ("cfg ( test ) )", Role::Code),
            ("test_case ( 1 )", Role::Code),
            ("derive ( Debug )", Role::Code),
            ("cfg_attr ( test , derive ( Debug ) )", Role::Code),
        ] {
            assert_eq!(role(attribute), expected, "{attribute}");
        }
    }

    /// A helper of a test module is test code and no test; a function
    /// under an attribute macro the index does not expand may be one.
    #[test]
    fn a_function_is_a_test_by_its_own_attribute_and_unread_under_a_macro_rustc_does_not_define() {
        let text = "#[cfg(test)]\nmod tests {\n\
                    #[test]\nfn a() {}\n\
                    #[tokio::test(flavor = \"current_thread\")]\nasync fn b() {}\n\
                    #[cfg_attr(not(miri), test)]\nfn c() {}\n\
                    #[rstest]\n#[case(1)]\nfn d() {}\n\
                    #[cfg_attr(feature = \"x\", rstest)]\nfn e() {}\n\
                    #[track_caller]\n#[allow(dead_code)]\n/// Doc.\nfn helper() {}\n\
                    #[cfg_attr(feature = \"x\", inline, must_use)]\nfn f() {}\n\
                    #[test]\nstruct S;\n}\n";
        let indexed = testing::index(FileKind::Rust, text.as_bytes()).unwrap();
        let marks: Vec<(DefinitionKind, Role, TestMark)> = indexed
            .definitions
            .iter()
            .map(|d| (d.kind, d.role, d.test))
            .collect();

        let function = |mark| (DefinitionKind::Function, Role::Test, mark);
        assert_eq!(
            marks,
            [
                (DefinitionKind::Module, Role::Test, TestMark::NotTest),
                function(TestMark::Test),
                function(TestMark::Test),
                function(TestMark::Test),
                function(TestMark::UnreadAttribute),
                function(TestMark::UnreadAttribute),
                function(TestMark::NotTest),
                function(TestMark::NotTest),
                (DefinitionKind::Struct, Role::Test, TestMark::NotTest),
            ]
        );
    }

    #[test]
    fn a_macro_is_exported_by_its_attribute_not_by_a_word_in_its_docs() {
        let text = "/// Not #[macro_export]: local.\nmacro_rules! local { () => {} }\n#[cfg_attr(feature = \"x\", macro_export)]\nmacro_rules! maybe { () => {} }\n#[macro_export]\nmacro_rules! shared { () => {} }\n";
        let indexed = testing::index(FileKind::Rust, text.as_bytes()).unwrap();
        let visibility: Vec<_> = indexed.definitions.iter().map(|d| d.visibility).collect();

        assert_eq!(
            visibility,
            [
                Some(Visibility::Private),
                Some(Visibility::Public),
                Some(Visibility::Public)
            ]
        );
    }
}
