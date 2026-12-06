//! What the shell hands in, each path of a tree with what was found
//! there, the files test code whole read from them, and what an anchor
//! names in them.

mod code_facts;
mod definitions;
mod entry;
mod resolution;
mod spellings;

pub(crate) use code_facts::{CodeFacts, Sides};
pub(crate) use definitions::Member;
pub(crate) use entry::{Entry, FileFault, ReadFault};
pub(crate) use resolution::{Code, Resolution, Target};
pub(crate) use spellings::Ambiguity;
#[cfg(test)]
pub(crate) use spellings::Declarations;
