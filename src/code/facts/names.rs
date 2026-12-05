//! What the code of each walked file names, outside its test code, as a
//! rule over the edges of the code tree judges it (`rule.rs`), each file
//! read once a tree, at the first rule that judges it (`judge.rs`): each
//! path a Rust file writes, by its named node (`reading.rs`); each macro
//! it invokes by name alone, by the file that defines it (`macros.rs`);
//! each path it leads out of its crate with a name that is a normal or
//! build dependency of its package, by the crate's node (`packages.rs`);
//! and each normal or build dependency a `Cargo.toml` states, by the
//! crate's node, once a kind and crate at the first line that states it.
//! A dependency of the registry or a git repository names no node, and
//! neither does a name no such dependency of the package is: a crate of
//! the registry, or a name in scope. Dev-dependencies, as test code, are
//! none.
//!
//! A name may name one of several files the reading cannot choose
//! between: a path that ends in a module several files hold as `cfg`
//! twins, or at a name several of them hold, and a macro several files of
//! the crate define or export. A name's node is unknown ([`Cause`]) where
//! the resolver cannot tell it, a `#[macro_use]` module the tree did not
//! read may define a macro invoked by name alone, or a crate's manifest
//! is unread or a dependency's crate is not one the walk holds. Such a
//! name, and one of several files, keeps its spelling for the judgment to
//! report. A file whose names are unknown whole stands apart: a source
//! file with no index, one of a language whose imports the index does not
//! read, a `Cargo.toml` with no index. A file of data or prose names
//! nothing.

use std::collections::BTreeMap;

use super::crate_graph::{Endpoint, Required};
use super::crates::MANIFEST;
use super::entry::Entry;
use super::imports::Resolver;
use super::macros::Invoked;
use super::packages::{Packages, is_judged};
use super::path::{file_name, parent};
use super::reading::{Named, NamedNode};
use super::tree::CodeTree;
use crate::code::index::{DependencyKind, FileKind, Invocation, Role};

/// Why a node a rule reads is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cause {
    /// A path into the crate whose named node the resolver cannot tell,
    /// or one of several files a rule allows in part.
    UnknownName,
    /// A source file the index has no index of.
    RefusedFile,
    /// A source file of a language whose imports the index does not read.
    UnreadLanguage,
    /// A crate whose manifest has no index or whose edition is unknown,
    /// or a dependency whose crate is no walked one: a path the walk does
    /// not hold, no workspace root, or none of the root's entries.
    UnknownCrate,
}

impl Cause {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownName => "unknown_name",
            Self::RefusedFile => "refused_file",
            Self::UnreadLanguage => "unread_language",
            Self::UnknownCrate => "unknown_crate",
        }
    }
}

/// A name a file's code writes: the line that writes it, and what it
/// names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Name<'i> {
    pub(super) line: usize,
    pub(super) node: NameNode<'i>,
}

/// What a name names: a node, or one of several, with the name as its
/// file spells it where the node is not one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NameNode<'i> {
    /// The path of its node.
    Node(&'i str),
    /// One of these files, sorted, which the reading cannot choose
    /// between.
    OneOf {
        files: Vec<&'i str>,
        spelled: String,
    },
    /// No node it can tell, and why.
    Unknown { cause: Cause, spelled: String },
}

/// What the walked files of a tree name.
#[derive(Debug, Default)]
pub(super) struct Names<'i> {
    /// The names each file writes that names any.
    pub(super) written: BTreeMap<&'i str, Vec<Name<'i>>>,
    /// The files whose names are unknown whole, and why.
    pub(super) unknown: BTreeMap<&'i str, Cause>,
}

impl<'i> CodeTree<'i> {
    /// Add to `names` what `file` names, read by `resolver` against
    /// `packages`.
    pub(super) fn read_file(
        &self,
        file: &'i str,
        (resolver, packages): (&mut Resolver<'_, 'i>, &Packages<'i>),
        names: &mut Names<'i>,
    ) {
        let Some(&(kind, index)) = self.files.get(file) else {
            return;
        };
        let file_role = self.facts.file_role(file);
        if file_role == Role::Test {
            return;
        }
        if let Some(cause) = unknown_whole(file, kind, self.facts.entries.get(file)) {
            names.unknown.insert(file, cause);
            return;
        }
        let crate_dir = self.places.get(file).and_then(|place| place.crate_dir);
        let code = |role: Role| role.or(file_role) == Role::Code;
        let mut written = Vec::new();
        for import in index.rust.imports.iter().filter(|import| code(import.role)) {
            let node = resolver.named(file, import);
            let named = Named {
                line: import.line,
                node,
            };
            let spelled = || index.rust.spelled(import.last);
            written.extend(written_by(packages, crate_dir, named, spelled));
        }
        let invocations = index.rust.invocations.iter();
        for invocation in invocations.filter(|invocation| code(invocation.role)) {
            let invoked = resolver.names.macros.invoked(file, &invocation.name);
            written.extend(invoked_name(invocation, invoked));
        }
        if file_name(file) == MANIFEST {
            written.extend(manifest_names(self.required.get(parent(file))));
        }
        if !written.is_empty() {
            names.written.insert(file, written);
        }
    }
}

/// The name `invocation`, a macro invoked by its name alone, makes,
/// where it names a file of its crate or may: `invoked`.
fn invoked_name<'i>(invocation: &Invocation, invoked: Invoked<'i>) -> Option<Name<'i>> {
    let spelled = || format!("{}!", invocation.name);
    let node = match invoked {
        Invoked::Nothing => return None,
        Invoked::Defined(files) => match files.as_slice() {
            [defined] => NameNode::Node(defined),
            [] | [_, _, ..] => NameNode::OneOf {
                files,
                spelled: spelled(),
            },
        },
        Invoked::Unseen => NameNode::Unknown {
            cause: Cause::UnknownName,
            spelled: spelled(),
        },
    };
    Some(Name {
        line: invocation.line,
        node,
    })
}

/// Why the names of `file`, a walked file of `kind` at `entry`, are
/// unknown whole; `None` where its index tells them, or it names none.
fn unknown_whole(file: &str, kind: FileKind, entry: Option<&Entry>) -> Option<Cause> {
    let unread = is_unread(entry);
    match kind {
        FileKind::Rust => unread.then_some(Cause::RefusedFile),
        FileKind::Toml => (unread && file_name(file) == MANIFEST).then_some(Cause::UnknownCrate),
        FileKind::Python
        | FileKind::TypeScript
        | FileKind::TypeScriptDeclarations
        | FileKind::Tsx
        | FileKind::C
        | FileKind::Cpp => Some(Cause::UnreadLanguage),
        // A file of data or prose names nothing, read or not.
        FileKind::Json | FileKind::Make | FileKind::Markdown => None,
    }
}

/// Whether `entry`, a walked file's, has no index.
const fn is_unread(entry: Option<&Entry>) -> bool {
    match entry {
        Some(Entry::File { index, .. }) => index.is_err(),
        Some(Entry::Directory | Entry::Unreached | Entry::Unindexed) | None => false,
    }
}

/// What a dependency's endpoint names, `spelled` as the name that leads
/// to it: a walked crate's directory, or an unknown crate.
fn node_of<'i>(to: Endpoint<'i>, spelled: impl FnOnce() -> String) -> NameNode<'i> {
    match to {
        Endpoint::Crate(dir) => NameNode::Node(dir),
        Endpoint::Unwalked(_) | Endpoint::NoWorkspaceRoot(_) | Endpoint::NotInWorkspace(_) => {
            NameNode::Unknown {
                cause: Cause::UnknownCrate,
                spelled: spelled(),
            }
        }
    }
}

/// The names `required`, the dependencies a manifest states, make: each
/// judged one that is an edge, once a kind and endpoint, at its first
/// line, spelled by the key it states there.
fn manifest_names<'i>(required: Option<&Vec<Required<'i>>>) -> impl Iterator<Item = Name<'i>> {
    let mut first: BTreeMap<(DependencyKind, Endpoint<'i>), (usize, &'i str)> = BTreeMap::new();
    for required in required.into_iter().flatten() {
        if let (true, Some(to)) = (is_judged(required.kind), required.to) {
            let stated = (required.line, required.name);
            let line = first.entry((required.kind, to)).or_insert(stated);
            *line = (*line).min(stated);
        }
    }
    first.into_iter().map(|((_, to), (line, key))| Name {
        line,
        node: node_of(to, || key.to_owned()),
    })
}

/// What `named`, a path a file of the crate at `dir` writes, names, the
/// crates by `packages`: its file or one of several, each node of
/// the judged dependency it leads out of the crate with, none for a name
/// no judged dependency of its package is or a file of no crate, or an
/// unknown node, the crate's too where its manifest is unread. `spelled`
/// gives the path as written, for what is not one node.
fn written_by<'i>(
    packages: &Packages<'i>,
    dir: Option<&str>,
    named: Named<'i>,
    spelled: impl Fn() -> String,
) -> Vec<Name<'i>> {
    let line = named.line;
    let name = |node| Name { line, node };
    let unknown = |cause| NameNode::Unknown {
        cause,
        spelled: spelled(),
    };
    match (named.node, dir) {
        (NamedNode::File(file), _) => vec![name(NameNode::Node(file))],
        (NamedNode::OneOf(files), _) => vec![name(NameNode::OneOf {
            files,
            spelled: spelled(),
        })],
        (NamedNode::Unknown, _) => vec![name(unknown(Cause::UnknownName))],
        (NamedNode::UnknownEdition, _) => vec![name(unknown(Cause::UnknownCrate))],
        (NamedNode::Outward(_), None) => Vec::new(),
        (NamedNode::Outward(crate_name), Some(dir)) => match packages.nodes(dir, crate_name) {
            Some(nodes) => nodes
                .iter()
                .map(|&to| name(node_of(to, &spelled)))
                .collect(),
            None => vec![name(unknown(Cause::UnknownCrate))],
        },
    }
}
