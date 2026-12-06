//! An argument the spec refuses: where it sits in a call's arguments and
//! why, as a tool refusal names it.

use std::fmt;

use crate::sources::QueryFault;
use crate::store::PathFault;
use crate::tools::message::{Argument, Message};
use crate::tools::result::ToolError;

/// Where a value sits in a call's arguments, as the spec's walk reaches
/// it.
#[derive(Clone, Copy)]
pub(in crate::tools) enum At<'a> {
    Root,
    Field(&'a At<'a>, &'a str),
    Item(&'a At<'a>, usize),
}

impl At<'_> {
    /// The argument at this place; `None` at the root, the arguments
    /// whole, and for an item of it, which no call holds as the arguments
    /// are an object.
    fn argument(self) -> Option<Argument> {
        match self {
            Self::Root | Self::Item(Self::Root, _) => None,
            Self::Field(Self::Root, name) => Some(Argument::from(name)),
            Self::Field(parent, name) => Some(parent.argument()?.key(name)),
            Self::Item(parent, index) => Some(parent.argument()?.item(index)),
        }
    }
}

/// An argument the spec refuses, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::tools) struct InvalidArgument {
    /// The argument at fault, `None` where the fault is the arguments'
    /// whole, as a refusal of too few or too many of their keys is.
    pub field: Option<Argument>,
    pub fault: Fault,
}

impl InvalidArgument {
    pub(super) fn new(at: At<'_>, fault: Fault) -> Self {
        Self {
            field: at.argument(),
            fault,
        }
    }
}

/// A refusal that names the argument at fault, or the arguments whole
/// where none is.
impl From<InvalidArgument> for ToolError {
    fn from(invalid: InvalidArgument) -> Self {
        let InvalidArgument { field, fault } = invalid;
        match field {
            None => Self::invalid_arguments(format!("the arguments {fault}")),
            Some(field) => {
                // clone: the refusal holds the field, and its message names it.
                let message = Message::default().argument(field.clone());
                Self::invalid(field, message.text(&format!(" {fault}")))
            }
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
    /// A path below the code root that is not UTF-8.
    NotUtf8,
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
            Self::NotUtf8 => {
                f.write_str("names a path not in UTF-8, which no anchor or address holds")
            }
        }
    }
}
