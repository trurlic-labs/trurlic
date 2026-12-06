//! An anchor: where a decision applies in the code, a path and a symbol
//! in it, read in its one spelling; the test a proof names, which is one;
//! and how an anchor reaches a path.

use std::fmt;

use serde::Deserialize;

use super::limits::MAX_ANCHOR_SYMBOL_BYTES;
use super::path::{CODE_ROOT, Character, PathFault, path_fault};
use super::proof::ProofFault;
use super::text::hidden_character;

/// Where a decision applies in the code: a file or a directory, relative to
/// the code root, and optionally a symbol in it. An anchor always holds a
/// path in its one spelling, so two anchors are equal exactly when they name
/// the same place.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "AnchorFields")]
pub struct Anchor {
    file: String,
    /// Empty for an anchor with no symbol: the grammar refuses an empty
    /// symbol, so a [`Test`] reads its own without a branch. Empty orders
    /// first, as `None` would.
    symbol: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnchorFields {
    file: String,
    symbol: Option<String>,
}

impl TryFrom<AnchorFields> for Anchor {
    type Error = AnchorFault;

    fn try_from(fields: AnchorFields) -> Result<Self, AnchorFault> {
        Self::new(fields.file, fields.symbol)
    }
}

impl Anchor {
    /// `file`, `/`-separated and relative to the code root, refused when it
    /// could name a place outside the root or name one place two ways.
    pub(crate) fn new(file: String, symbol: Option<String>) -> Result<Self, AnchorFault> {
        path_fault(&file).map_or(Ok(()), |fault| Err(AnchorFault::Path(fault)))?;
        if let Some(symbol) = &symbol {
            symbol_fault(symbol).map_or(Ok(()), Err)?;
        }
        let symbol = symbol.unwrap_or_default();
        Ok(Self { file, symbol })
    }

    #[must_use]
    pub fn file(&self) -> &str {
        &self.file
    }

    #[must_use]
    pub(crate) fn symbol(&self) -> Option<&str> {
        (!self.symbol.is_empty()).then_some(self.symbol.as_str())
    }

    /// How this anchor reaches `path`, a file or a directory in an
    /// anchor's spelling, compared by whole segments: `None` when it names
    /// another place or one under `path`. An anchor on a directory above
    /// reaches it whatever its symbol, which `check` finds malformed.
    #[must_use]
    pub(crate) fn reach(&self, path: &str) -> Option<Reach> {
        let rest = path.strip_prefix(self.file.as_str())?;
        if rest.is_empty() {
            return Some(match self.symbol() {
                Some(_) => Reach::Symbol,
                None => Reach::File,
            });
        }
        rest.starts_with('/').then(|| Reach::Directory {
            levels: rest.matches('/').count(),
        })
    }

    /// Whether this anchor names a place under `path`, compared by whole
    /// segments: one that [`Anchor::reach`] does not reach. Every anchor
    /// is under the code root, [`CODE_ROOT`].
    #[must_use]
    pub(crate) fn is_under(&self, path: &str) -> bool {
        let rest = self.file.strip_prefix(path);
        path == CODE_ROOT || rest.is_some_and(|rest| rest.starts_with('/'))
    }
}

/// The test a proof names: an anchor that names a symbol, which the
/// judgement borrows as it borrows every anchor. Only [`Test::of`] builds
/// one, so its anchor always names a symbol.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Test(Anchor);

impl Test {
    /// `anchor` as a test, or the fault when it names no symbol.
    pub(crate) fn of(anchor: Anchor) -> Result<Self, ProofFault> {
        anchor.symbol().ok_or(ProofFault::NoSymbol)?;
        Ok(Self(anchor))
    }

    #[must_use]
    pub(crate) const fn anchor(&self) -> &Anchor {
        &self.0
    }

    #[must_use]
    pub(crate) fn file(&self) -> &str {
        &self.0.file
    }

    #[must_use]
    pub(crate) fn symbol(&self) -> &str {
        &self.0.symbol
    }
}

/// How an anchor reaches a path, the nearest first: at a symbol in it, as
/// the path itself, or as a directory above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reach {
    Symbol,
    File,
    /// `levels` segments above the path: 1 for the directory that holds it.
    Directory {
        levels: usize,
    },
}

impl fmt::Display for Anchor {
    /// `file` or `file::symbol`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.file)?;
        match self.symbol() {
            Some(symbol) => write!(f, "::{symbol}"),
            None => Ok(()),
        }
    }
}

/// Why an anchor is refused: its `file` out of the path grammar
/// ([`PathFault`]), or its `symbol` empty, too long or holding a hidden
/// character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorFault {
    Path(PathFault),
    EmptySymbol,
    SymbolTooLong,
    /// A character no text may hold (`store::model::text`), at its byte offset.
    SymbolCharacter {
        found: char,
        at: usize,
    },
}

impl fmt::Display for AnchorFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(fault) => write!(f, "an anchor's `file` {fault}"),
            Self::EmptySymbol => f.write_str("an anchor's `symbol` is empty"),
            Self::SymbolTooLong => write!(
                f,
                "an anchor's `symbol` is longer than {MAX_ANCHOR_SYMBOL_BYTES} bytes"
            ),
            Self::SymbolCharacter { found, at } => {
                write!(f, "an anchor's `symbol` {}", Character(*found, *at))
            }
        }
    }
}

fn symbol_fault(symbol: &str) -> Option<AnchorFault> {
    if symbol.trim().is_empty() {
        Some(AnchorFault::EmptySymbol)
    } else if symbol.len() > MAX_ANCHOR_SYMBOL_BYTES {
        Some(AnchorFault::SymbolTooLong)
    } else if let Some((found, at)) = hidden_character(symbol) {
        Some(AnchorFault::SymbolCharacter { found, at })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::store::model::limits::MAX_ANCHOR_PATH_BYTES;

    #[test]
    fn an_anchor_path_has_one_spelling_below_the_root() {
        for (file, fault) in [
            ("", PathFault::Empty),
            ("/etc/passwd", PathFault::Absolute),
            ("C:/x.rs", PathFault::Absolute),
            ("D:", PathFault::Absolute),
            ("../x.rs", PathFault::Traversal),
            ("src/../../x.rs", PathFault::Traversal),
            ("src\\x.rs", PathFault::Backslash),
            ("src/\u{0}x.rs", PathFault::Character { found: '\0', at: 4 }),
            ("src/\nx.rs", PathFault::Character { found: '\n', at: 4 }),
            (
                "src/x\u{202E}.rs",
                PathFault::Character {
                    found: '\u{202E}',
                    at: 5,
                },
            ),
            ("./src/x.rs", PathFault::Unnormalized),
            (".", PathFault::Unnormalized),
            ("src//x.rs", PathFault::Unnormalized),
            ("src/", PathFault::Unnormalized),
        ] {
            assert_eq!(
                Anchor::new(file.into(), None),
                Err(AnchorFault::Path(fault)),
                "{file:?}"
            );
        }
        let long = "x".repeat(MAX_ANCHOR_PATH_BYTES + 1);
        assert_eq!(
            Anchor::new(long, None),
            Err(AnchorFault::Path(PathFault::TooLong))
        );
        for file in ["src/store", "src/a..b.rs", "src/a:b.rs", "README.md"] {
            assert!(Anchor::new(file.into(), None).is_ok(), "{file}");
        }
    }

    #[test]
    fn an_anchor_symbol_is_one_non_blank_line() {
        let anchor = |symbol: &str| Anchor::new("src/a.rs".into(), Some(symbol.into()));
        assert_eq!(anchor(" "), Err(AnchorFault::EmptySymbol));
        assert_eq!(
            anchor("a\nb"),
            Err(AnchorFault::SymbolCharacter { found: '\n', at: 1 })
        );
        assert_eq!(
            anchor("a\u{200B}b"),
            Err(AnchorFault::SymbolCharacter {
                found: '\u{200B}',
                at: 1
            })
        );
        assert_eq!(
            anchor(&"s".repeat(MAX_ANCHOR_SYMBOL_BYTES + 1)),
            Err(AnchorFault::SymbolTooLong)
        );
        assert_eq!(
            anchor("Store::load_state").unwrap().to_string(),
            "src/a.rs::Store::load_state"
        );
    }

    #[test]
    fn an_anchor_reaches_its_own_path_and_the_paths_below_by_whole_segments() {
        let anchor = |file: &str, symbol: Option<&str>| {
            Anchor::new(file.into(), symbol.map(str::to_owned)).unwrap()
        };
        let path = "src/store/load.rs";
        let cases = [
            (anchor(path, Some("load")), Some(Reach::Symbol)),
            (anchor(path, None), Some(Reach::File)),
            (
                anchor("src/store", None),
                Some(Reach::Directory { levels: 1 }),
            ),
            (
                anchor("src", Some("x")),
                Some(Reach::Directory { levels: 2 }),
            ),
            (anchor("src/store/load.rs/x", None), None),
            (anchor("src/sto", None), None),
            (anchor("src/store/load", None), None),
            (anchor("lib", None), None),
        ];
        for (anchor, reach) in cases {
            assert_eq!(anchor.reach(path), reach, "{anchor}");
        }
    }

    #[test]
    fn anchors_order_by_file_then_symbol_with_the_bare_file_first() {
        let anchor = |file: &str, symbol: Option<&str>| {
            Anchor::new(file.into(), symbol.map(str::to_owned)).unwrap()
        };
        let set: BTreeSet<Anchor> = [
            anchor("b.rs", None),
            anchor("a.rs", Some("g")),
            anchor("a.rs", None),
            anchor("a.rs", Some("f")),
        ]
        .into();
        let order: Vec<String> = set.iter().map(ToString::to_string).collect();
        assert_eq!(order, ["a.rs", "a.rs::f", "a.rs::g", "b.rs"]);
    }
}
