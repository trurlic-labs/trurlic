//! What a node of the code tree is beside its path, as `map` shows it: its
//! kind, a walked file's place in the `mod` walk, its doc, and each role
//! it has, the root of a crate with what its manifest states, a Rust
//! module and the root of a cargo target. A level gives them of its holder
//! and of each child, and a frame of its file.

use std::collections::BTreeSet;

use crate::code::{
    self, CodeTree, Crate, DependencyKind, Edge, Endpoint, Module, Node, Shape, Standing,
    TargetRoot, Unresolved, address_of,
};

/// What a node is beside its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Roles {
    pub(crate) kind: NodeKind,
    /// A walked file's at no module path alone, why it is at none; one at
    /// a module path has `module`.
    pub(crate) place: Option<FilePlace>,
    /// A file's own, or a directory module's own file's
    /// ([`CodeTree::doc`]).
    pub(crate) doc: Option<Doc>,
    /// A directory's that holds a walked `Cargo.toml` alone.
    pub(crate) crate_root: Option<CrateRole>,
    /// A Rust module's alone ([`CodeTree::module`]).
    pub(crate) module: Option<ModuleRole>,
    /// The root of a cargo target's alone.
    pub(crate) target: Option<CargoTarget>,
}

/// What is at a node's path ([`Shape`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Directory,
    File,
    Missing,
}

impl NodeKind {
    pub(crate) const ALL: [Self; 3] = [Self::Directory, Self::File, Self::Missing];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::File => "file",
            Self::Missing => "missing",
        }
    }

    pub(super) const fn of(shape: Shape) -> Self {
        match shape {
            Shape::Directory => Self::Directory,
            Shape::File => Self::File,
            Shape::Missing => Self::Missing,
        }
    }
}

/// The kind of cargo target a file is the root of ([`TargetRoot`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CargoTarget {
    Lib,
    Bin,
    Build,
    Test,
    Bench,
    Example,
}

impl CargoTarget {
    pub(crate) const ALL: [Self; 6] = [
        Self::Lib,
        Self::Bin,
        Self::Build,
        Self::Test,
        Self::Bench,
        Self::Example,
    ];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Lib => "lib",
            Self::Bin => "bin",
            Self::Build => "build",
            Self::Test => "test",
            Self::Bench => "bench",
            Self::Example => "example",
        }
    }

    const fn of(target: TargetRoot) -> Self {
        match target {
            TargetRoot::Lib => Self::Lib,
            TargetRoot::Bin => Self::Bin,
            TargetRoot::Build => Self::Build,
            TargetRoot::Test => Self::Test,
            TargetRoot::Bench => Self::Bench,
            TargetRoot::Example => Self::Example,
        }
    }
}

/// What a crate's manifest states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CrateRole {
    /// `None` when its manifest is unread, a virtual workspace's, or names
    /// no package.
    pub(crate) name: Option<String>,
    pub(crate) standing: CrateStanding,
    /// `None` when its manifest is unread.
    pub(crate) dependencies: Option<Dependencies>,
}

/// Where a crate stands in the project ([`Standing`]), or that its
/// manifest is unread, so its standing is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CrateStanding {
    Member,
    PathDependency,
    Workspace,
    NotAManifest,
    Unread,
}

impl CrateStanding {
    pub(crate) const ALL: [Self; 5] = [
        Self::Member,
        Self::PathDependency,
        Self::Workspace,
        Self::NotAManifest,
        Self::Unread,
    ];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::PathDependency => "path_dependency",
            Self::Workspace => "workspace",
            Self::NotAManifest => "not_a_manifest",
            Self::Unread => "unread",
        }
    }

    const fn of(standing: Standing) -> Self {
        match standing {
            Standing::Member => Self::Member,
            Standing::PathDependency => Self::PathDependency,
            Standing::Workspace => Self::Workspace,
            Standing::NotAManifest => Self::NotAManifest,
        }
    }
}

/// The dependencies of a crate on other crates and paths, by the table of
/// its manifest that states them, each in the order of what it names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Dependencies {
    pub(crate) normal: Vec<Dependency>,
    pub(crate) dev: Vec<Dependency>,
    pub(crate) build: Vec<Dependency>,
    /// Those a page left out of the tables, every one, when the crate
    /// passes a page with them.
    pub(crate) omitted: usize,
}

/// What a dependency names: its endpoint, and the text that names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dependency {
    pub(crate) endpoint: EndpointKind,
    /// A crate's directory's address, an unwalked path as the manifest
    /// writes it, or a workspace dependency's name, as `endpoint` states.
    pub(crate) value: String,
}

/// What a dependency's endpoint is ([`Endpoint`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndpointKind {
    Crate,
    Unwalked,
    NoWorkspaceRoot,
    NotInWorkspace,
}

impl EndpointKind {
    pub(crate) const ALL: [Self; 4] = [
        Self::Crate,
        Self::Unwalked,
        Self::NoWorkspaceRoot,
        Self::NotInWorkspace,
    ];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Crate => "crate",
            Self::Unwalked => "unwalked",
            Self::NoWorkspaceRoot => "no_workspace_root",
            Self::NotInWorkspace => "not_in_workspace",
        }
    }
}

/// A Rust module ([`code::ModuleRole`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModuleRole {
    /// Its path's segments, outermost first, where the node's path does
    /// not spell them.
    pub(crate) path: Option<Vec<String>>,
}

/// Why a walked file is at no module path ([`Module`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilePlace {
    NoModule,
    Unreached,
    UnresolvedSeveral,
    UnresolvedInItem,
    UnresolvedTwoFiles,
}

impl FilePlace {
    pub(crate) const ALL: [Self; 5] = [
        Self::NoModule,
        Self::Unreached,
        Self::UnresolvedSeveral,
        Self::UnresolvedInItem,
        Self::UnresolvedTwoFiles,
    ];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::NoModule => "no_module",
            Self::Unreached => "unreached",
            Self::UnresolvedSeveral => "unresolved_several",
            Self::UnresolvedInItem => "unresolved_in_item",
            Self::UnresolvedTwoFiles => "unresolved_two_files",
        }
    }

    /// Why a file at `module` is at no module path; `None` for one at a
    /// module path.
    const fn of(module: Module<'_>) -> Option<Self> {
        match module {
            Module::Rust { .. } => None,
            Module::Directory => Some(Self::NoModule),
            Module::Unreached => Some(Self::Unreached),
            Module::Unresolved(Unresolved::Several) => Some(Self::UnresolvedSeveral),
            Module::Unresolved(Unresolved::InItem) => Some(Self::UnresolvedInItem),
            Module::Unresolved(Unresolved::TwoFiles) => Some(Self::UnresolvedTwoFiles),
        }
    }
}

/// The first doc paragraph the index holds of a node ([`CodeTree::doc`])
/// or a definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Doc {
    pub(crate) text: String,
    /// Whether the paragraph ran past the bytes the index holds of it.
    pub(crate) cut: bool,
}

impl Doc {
    /// `doc`, owned.
    pub(super) fn of(doc: &code::Doc) -> Self {
        Self {
            text: doc.text().to_owned(),
            cut: doc.is_cut(),
        }
    }
}

/// What `node` is beside its path.
pub(super) fn roles(tree: &CodeTree<'_>, node: Node<'_>) -> Roles {
    let module = tree.module(node).map(|module| ModuleRole {
        path: module.path.map(|path| {
            let segments = tree.module_path(path).into_iter();
            segments.map(str::to_owned).collect()
        }),
    });
    Roles {
        kind: NodeKind::of(tree.shape(node)),
        place: tree.place_of(node).and_then(FilePlace::of),
        doc: tree.doc(node).map(Doc::of),
        crate_root: tree.crate_root(node).map(crate_role),
        module,
        target: tree.target_root(node).map(CargoTarget::of),
    }
}

/// What the manifest of `found` states.
fn crate_role(found: &Crate<'_>) -> CrateRole {
    match found {
        Crate::Read {
            name,
            edges,
            standing,
        } => CrateRole {
            name: name.map(str::to_owned),
            standing: CrateStanding::of(*standing),
            dependencies: Some(dependencies(edges)),
        },
        Crate::Unread => CrateRole {
            name: None,
            standing: CrateStanding::Unread,
            dependencies: None,
        },
    }
}

/// The dependencies `edges` state, each in its table.
fn dependencies(edges: &BTreeSet<Edge<'_>>) -> Dependencies {
    let mut dependencies = Dependencies::default();
    for edge in edges {
        let table = match edge.kind {
            DependencyKind::Normal => &mut dependencies.normal,
            DependencyKind::Dev => &mut dependencies.dev,
            DependencyKind::Build => &mut dependencies.build,
        };
        let (endpoint, value) = match edge.to {
            Endpoint::Crate(dir) => (EndpointKind::Crate, address_of(dir).to_owned()),
            Endpoint::Unwalked(path) => (EndpointKind::Unwalked, path.to_owned()),
            Endpoint::NoWorkspaceRoot(name) => (EndpointKind::NoWorkspaceRoot, name.to_owned()),
            Endpoint::NotInWorkspace(name) => (EndpointKind::NotInWorkspace, name.to_owned()),
        };
        table.push(Dependency { endpoint, value });
    }
    dependencies
}
