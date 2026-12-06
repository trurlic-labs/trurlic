//! The one path grammar: how an anchor's `file` and a rule's entry spell
//! a place under the code root, and why a path is refused.

use std::fmt;

use super::limits::MAX_ANCHOR_PATH_BYTES;
use super::text::{character_class, hidden_character};

/// The code root as a path a query names and as an address spells it,
/// which no anchor holds: every anchor lies below it.
pub(crate) const CODE_ROOT: &str = ".";

/// Why a path is no place under the code root in its one spelling: the
/// grammar of an anchor's `file` and of a rule's entry. Its text names no
/// key; the caller says whose path it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathFault {
    Empty,
    TooLong,
    Absolute,
    /// A `..` segment, which climbs out of the directory it names.
    Traversal,
    /// An empty or `.` segment: the path has a shorter spelling.
    Unnormalized,
    Backslash,
    /// A character no text may hold (`store::model::text`), at its byte offset.
    Character {
        found: char,
        at: usize,
    },
}

impl fmt::Display for PathFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("is empty"),
            Self::TooLong => write!(f, "is longer than {MAX_ANCHOR_PATH_BYTES} bytes"),
            Self::Absolute => f.write_str("must be relative to the code root"),
            Self::Traversal => f.write_str("must not hold a `..` segment"),
            Self::Unnormalized => {
                f.write_str("must not hold an empty or `.` segment, nor end with `/`")
            }
            Self::Backslash => f.write_str("separates segments with `/`"),
            Self::Character { found, at } => Character(*found, *at).fmt(f),
        }
    }
}

/// A hidden character at a byte offset, as a fault names it.
pub(super) struct Character(pub(super) char, pub(super) usize);

impl fmt::Display for Character {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(found, at) = *self;
        write!(
            f,
            "contains {} U+{:04X} at byte {at}",
            character_class(found).unwrap_or("character"),
            u32::from(found)
        )
    }
}

/// Why `path` is refused by the one path grammar, if it is: relative to
/// the code root, `/`-separated, with no `..`, empty or `.` segment.
pub(in crate::store) fn path_fault(path: &str) -> Option<PathFault> {
    let first = path.split('/').next().unwrap_or_default();
    if path.is_empty() {
        Some(PathFault::Empty)
    } else if path.len() > MAX_ANCHOR_PATH_BYTES {
        Some(PathFault::TooLong)
    } else if let Some((found, at)) = hidden_character(path) {
        Some(PathFault::Character { found, at })
    } else if path.contains('\\') {
        Some(PathFault::Backslash)
    } else if path.starts_with('/') || first.ends_with(':') {
        // `C:` and `C:/x` name a drive, not a directory below the root.
        Some(PathFault::Absolute)
    } else if path.split('/').any(|segment| segment == "..") {
        Some(PathFault::Traversal)
    } else if path
        .split('/')
        .any(|segment| segment.is_empty() || segment == ".")
    {
        Some(PathFault::Unnormalized)
    } else {
        None
    }
}
