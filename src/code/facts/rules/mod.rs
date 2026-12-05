//! A rule over the edges of the code tree, judged: what the code of each
//! file names, read once a tree, and each rule's judgment of it.

mod judge;
mod names;
mod rule;

pub(crate) use judge::Judge;
pub(crate) use rule::RuleEntries;
