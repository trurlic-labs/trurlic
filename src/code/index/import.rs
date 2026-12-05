//! What a Rust file's index holds of the paths it names, as its segments
//! are spelled: each import, with the line of its last segment, where it
//! stands and what its first segment is, what binds a first name in a block
//! or an item, and the macros it invokes by name alone. The Rust resolver
//! writes them (`parse/rust/imports.rs`); the facts over a tree read them
//! (`facts/imports/resolver.rs`, `facts/imports/reading.rs`). What a path
//! resolves to depends on the other files of the tree, so no index holds
//! it, and an index stays a function of its file's kind and bytes.
//!
//! A path is a chain of steps, one a segment, each after the one before
//! it. The entries of a `use` list share the steps of its prefix, so what
//! a file's imports cost is linear in the file however deep its lists
//! nest.

use super::kinds::Role;
use super::scope::ScopeId;

/// One segment of a path, as spelled, a raw identifier as its name; the
/// `self` of `extern crate self` is `crate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PathStep {
    pub(in crate::code) before: Before,
    pub(in crate::code) segment: String,
}

/// What a step comes after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Before {
    /// Nothing: the step is its path's first segment, standing in the
    /// inline module of this scope, `None` for the file's own module.
    Start(Option<ScopeId>),
    /// The step at this place of the index's steps, which is below its
    /// own, so a path's chain of steps ends.
    Step(usize),
}

/// An import: a path a Rust file names whose first segment may name
/// something of the tree, ending at the step at `last` of its index's
/// steps, which is its first where the path is one segment (`use kit;`,
/// an `extern crate`). Its lead says whether it is a dependency of its
/// file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Import {
    pub(in crate::code) last: usize,
    /// The line of its last segment, counted from 1.
    pub(in crate::code) line: usize,
    /// Test code by what its file says of the bytes it stands in; the
    /// tree may make a whole file test code besides.
    pub(in crate::code) role: Role,
    pub(in crate::code) kind: ImportKind,
    pub(in crate::code) lead: Lead,
    /// Whether a macro is invoked by it (`a::m!()`): its last segment
    /// names a macro, which no module, type or function of the name is.
    pub(in crate::code) invoked: bool,
}

/// Where an import stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImportKind {
    /// In code, a macro's tokens or an attribute's string.
    Code,
    /// A leaf of a module's `use` with no visibility, of a `use` in a
    /// block whatever its visibility, or of one among a macro's tokens with
    /// none: the last two bind nothing in the module.
    Use(Binds),
    /// An `extern crate`, whatever its visibility: in a block it binds
    /// nothing, and at the root of a target its name is in every module of
    /// the target, rustc's extern prelude.
    ExternCrate(Binds),
    /// A leaf of a `use` a visibility opens, a module's or one among a
    /// macro's tokens (which binds nothing): a re-export, no dependency
    /// of its file.
    Reexport(Binds),
}

impl ImportKind {
    /// Whether it is a glob `use`, which binds whatever names the module
    /// it globs holds.
    pub(in crate::code) const fn is_glob(&self) -> bool {
        match self {
            Self::Use(binds) | Self::Reexport(binds) | Self::ExternCrate(binds) => match binds {
                Binds::Glob => true,
                Binds::Last | Binds::Alias(_) | Binds::Nothing => false,
            },
            Self::Code => false,
        }
    }
}

/// What an import's first segment is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lead {
    /// `crate`, `$crate`, `self`, `super`, or a child module the file
    /// declares where the path stands: a dependency of its file.
    Crate,
    /// A child module's name where a macro, an item of a block or a
    /// generic parameter may bind that name anew, by the rule of
    /// `parse/rust/rebinding.rs`: a dependency of its file that resolves
    /// to no file.
    Unresolvable,
    /// Any other name, `std`, `core` and `alloc` included, but `Self` and
    /// a metavariable, outside test code: no dependency of its file, read
    /// over the tree for what it names alone.
    Name,
}

/// The name a `use` leaf binds in the module it stands in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Binds {
    /// Its path's last segment: `b` of `use a::b` and of `use a::b::{self}`.
    Last,
    /// The name after `as`.
    Alias(String),
    /// No name it can tell: an alias `_`, or a `use` in a block or a
    /// macro's tokens.
    Nothing,
    /// Whatever names the module it globs holds: no one name.
    Glob,
}

/// A macro a Rust file invokes by its name alone (`name!(..)`), which
/// rustc finds by textual scope, not by a path, where no `macro_rules!` of
/// the file reaches the invocation: one a name and role, at the line of
/// its first such invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Invocation {
    pub(in crate::code) name: String,
    /// Counted from 1.
    pub(in crate::code) line: usize,
    /// Test code by what its file says of the bytes it stands in; the
    /// tree may make a whole file test code besides.
    pub(in crate::code) role: Role,
}

/// Where the first segment of the path at a step is read from, where it
/// is not the module the path stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FirstStep {
    /// The step, a path's first.
    pub(in crate::code) step: usize,
    pub(in crate::code) from: ReadFrom,
}

/// Where a first segment is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadFrom {
    /// The innermost local scope over it, by its place, and out from there.
    Local(usize),
    /// The crates alone, after a leading `::`.
    Crates,
}

/// What binds a name in a local scope: a block, or an item with generic
/// parameters, that binds a name a path in it may lead with, over its
/// bytes. A file's local scopes are each by its place among them, and
/// each stands in the one at its `outer` place, or in its module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalBinding {
    /// The place of its local scope.
    pub(in crate::code) scope: usize,
    pub(in crate::code) bound: LocalBound,
}

/// What a local scope binds, in the order a first segment is read in it:
/// what the file binds as its own, then each `use` and `extern crate`,
/// then each glob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LocalBound {
    /// An item of the type namespace, or a generic parameter: the file's
    /// own.
    Own(String),
    /// A `use` leaf or an `extern crate`, by the last step of its path.
    Use { name: String, last: usize },
    /// A glob `use`, by the last step of its path: whatever names it
    /// brings.
    Glob { last: usize },
}
