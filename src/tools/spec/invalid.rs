//! An argument the spec refuses: where it sits in a call's arguments and
//! why, as a tool refusal names it.

use std::fmt;

use crate::sources::QueryFault;
use crate::store::PathFault;
use crate::tools::result::ToolError;

/// Where a value sits in a call's arguments, rendered as `ops[2].name`.
#[derive(Clone, Copy)]
pub(in crate::tools) enum At<'a> {
    Root,
    Field(&'a At<'a>, &'a str),
    Item(&'a At<'a>, usize),
}

impl fmt::Display for At<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Root => Ok(()),
            Self::Field(Self::Root, name) => f.write_str(name),
            Self::Field(parent, name) => write!(f, "{parent}.{name}"),
            Self::Item(parent, index) => write!(f, "{parent}[{index}]"),
        }
    }
}

/// An argument the spec refuses, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::tools) struct InvalidArgument {
    /// The argument's path, `ops[2].name`.
    pub field: String,
    pub fault: Fault,
}

impl InvalidArgument {
    pub(super) fn new(at: At<'_>, fault: Fault) -> Self {
        Self {
            field: at.to_string(),
            fault,
        }
    }
}

/// The argument by its path, or the arguments whole where the fault is
/// theirs, as a refusal of too few or too many of their keys is.
impl fmt::Display for InvalidArgument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.field.as_str() {
            "" => write!(f, "the arguments {}", self.fault),
            field => write!(f, "`{field}` {}", self.fault),
        }
    }
}

/// A refusal that names the argument at fault, or none where the fault
/// is the arguments' whole.
impl From<InvalidArgument> for ToolError {
    fn from(invalid: InvalidArgument) -> Self {
        let message = invalid.to_string();
        match invalid.field.as_str() {
            "" => Self::invalid_arguments(message),
            field => Self::invalid(field, message),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::tools) enum Fault {
    Unknown,
    Missing,
    /// Of another JSON type; names the one the spec holds, "a string".
    Expected(&'static str),
    TooLong {
        bytes: usize,
        max_bytes: usize,
    },
    TooMany {
        items: usize,
        max_items: usize,
    },
    TooFew {
        items: usize,
        min_items: usize,
    },
    NotOneOf(Vec<&'static str>),
    /// An object that holds none of these keys, or several, where it
    /// holds exactly one.
    NotOneKeyOf(Vec<&'static str>),
    /// A text that is no search's query.
    Query(QueryFault),
    /// A path out of the grammar of an anchor's `file`, which a path is
    /// held to.
    Path(PathFault),
    /// An absolute path that names no place under the code root, as the
    /// code root is displayed.
    OutsideCodeRoot(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("is not declared by this tool"),
            Self::Missing => f.write_str("is required"),
            Self::Expected(kind) => write!(f, "must be {kind}"),
            Self::TooLong { bytes, max_bytes } => {
                write!(f, "is {bytes} bytes, over the limit of {max_bytes}")
            }
            Self::TooMany { items, max_items } => {
                write!(f, "has {items} items, over the limit of {max_items}")
            }
            Self::TooFew { items, min_items } => {
                write!(f, "has {items} items, under the least of {min_items}")
            }
            Self::NotOneOf(names) => write!(f, "must be one of: {}", names.join(", ")),
            Self::NotOneKeyOf(names) => {
                write!(f, "must hold exactly one of: {}", names.join(", "))
            }
            Self::Query(fault) => fault.fmt(f),
            Self::Path(fault) => write!(f, "is a path in an anchor's grammar, and {fault}"),
            Self::OutsideCodeRoot(root) => write!(f, "names a place outside the code root {root}"),
        }
    }
}
