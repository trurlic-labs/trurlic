//! What a Cargo manifest states of its crate, as a TOML document's index
//! holds it: the package's name and edition, its targets and their
//! discovery, its `path` and workspace dependencies, each with its name and
//! the line of its key, and a workspace root's dependencies, excluded paths
//! and edition. The TOML resolver reads them from any document
//! (`lexical/manifest.rs`), so an index stays a function of its kind and
//! bytes; the facts over a tree read them for a `Cargo.toml` alone
//! (`facts/crates/crate_graph.rs`, `facts/crates/targets.rs`).

/// A TOML document that has a `[package]` table, a `[workspace]` table or
/// both: what cargo reads as a manifest. One of the two is always
/// present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Manifest {
    /// `None` for a virtual workspace's manifest.
    pub(in crate::code) package: Option<Package>,
    /// `None` without a `[workspace]` table.
    pub(in crate::code) workspace: Option<Workspace>,
}

/// What `[workspace]` states of the crates below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Workspace {
    /// Every entry of `[workspace.dependencies]`.
    pub(in crate::code) dependencies: Vec<WorkspaceDependency>,
    /// The strings of `exclude`, each a path from the root's directory
    /// as written.
    pub(in crate::code) exclude: Vec<String>,
    /// `[workspace.package] edition`, which a package's
    /// `edition.workspace = true` takes; `None` where it states none.
    pub(in crate::code) edition: Option<Edition>,
}

/// What `[package]` states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Package {
    /// `package.name` when it is a string; `None` when it is missing or
    /// anything else (`name.workspace = true`, which cargo refuses).
    pub(in crate::code) name: Option<String>,
    /// `package.workspace`, the path of its workspace root's directory
    /// as written, when it is a string.
    pub(in crate::code) workspace: Option<String>,
    pub(in crate::code) edition: PackageEdition,
    /// `[lib]`, each `[[bin]]`, `[[test]]`, `[[bench]]` and `[[example]]`
    /// that is a table, and `package.build` when it is a string, in the
    /// order of [`TargetKind::ALL`], those of one kind as written.
    pub(in crate::code) targets: Vec<Target>,
    /// Whether cargo discovers the targets of a kind by their files, by
    /// kind, where `package.autolib`, `autobins`, `autotests`,
    /// `autobenches`, `autoexamples` or `build` states it as a bool; a kind
    /// none states is absent.
    pub(in crate::code) discovery: Vec<(TargetKind, bool)>,
    /// Those of the top-level tables and of each `[target.<cfg>]`'s.
    pub(in crate::code) dependencies: Vec<Dependency>,
}

impl Package {
    /// The targets of `kind` the manifest states.
    pub(in crate::code) fn targets_of(&self, kind: TargetKind) -> impl Iterator<Item = &Target> {
        self.targets
            .iter()
            .filter(move |target| target.kind == kind)
    }

    /// Whether cargo discovers the targets of `kind` by their files, as
    /// the manifest states it; `None` where it states nothing of it.
    pub(in crate::code) fn discovery_of(&self, kind: TargetKind) -> Option<bool> {
        let stated = self.discovery.iter().find(|(each, _)| *each == kind);
        stated.map(|(_, on)| *on)
    }
}

/// The edition `package.edition` states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PackageEdition {
    /// Its own: edition 2015 where the key is absent, as cargo reads it;
    /// `None` for a value that is no edition.
    Own(Option<Edition>),
    /// `edition.workspace = true`: its workspace root's.
    Workspace,
}

/// The editions whose rules the reading of paths and the discovery of
/// targets tell apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edition {
    Rust2015,
    /// Edition 2018 and every later one, whose rules here are 2018's: a
    /// year the tool does not know included, as a newer edition.
    Rust2018,
}

/// The kind of a cargo target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TargetKind {
    Lib,
    Bin,
    Build,
    Test,
    Bench,
    Example,
}

impl TargetKind {
    pub(in crate::code) const ALL: [Self; 6] = [
        Self::Lib,
        Self::Bin,
        Self::Build,
        Self::Test,
        Self::Bench,
        Self::Example,
    ];

    /// Whether cargo gives a target of this kind its package's library:
    /// every kind but the library itself and the build script.
    pub(in crate::code) const fn uses_library(self) -> bool {
        match self {
            Self::Bin | Self::Test | Self::Bench | Self::Example => true,
            Self::Lib | Self::Build => false,
        }
    }
}

/// A target a manifest states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(in crate::code) kind: TargetKind,
    /// Its `name` when it is a string: the library's name its code spells
    /// it by, and for any other kind what finds its file where it states
    /// no `path`. `None` for a build script.
    pub(in crate::code) name: Option<String>,
    /// Its `path` from the manifest's directory as written, when it is a
    /// string.
    pub(in crate::code) path: Option<String>,
}

/// A dependency that names a crate of the tree, or may: one with a
/// `path`, or one inherited from the workspace. One of the registry or a
/// git repository alone is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dependency {
    pub(in crate::code) kind: DependencyKind,
    /// Its key, as written, whatever `package` it renames: the crate's
    /// code spells it by this name, each `-` an `_`.
    pub(in crate::code) name: String,
    /// The line of its key, counted from 1.
    pub(in crate::code) line: usize,
    pub(in crate::code) source: DependencySource,
}

/// The table a dependency is in, top-level or under a `[target.<cfg>]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DependencyKind {
    /// `[dependencies]`.
    Normal,
    /// `[dev-dependencies]`: the tests', benches' and examples' alone.
    Dev,
    /// `[build-dependencies]`: the build script's alone.
    Build,
}

impl DependencyKind {
    pub(in crate::code) const ALL: [Self; 3] = [Self::Normal, Self::Dev, Self::Build];

    /// The key of its table in a manifest.
    pub(in crate::code) const fn table(self) -> &'static str {
        match self {
            Self::Normal => "dependencies",
            Self::Dev => "dev-dependencies",
            Self::Build => "build-dependencies",
        }
    }
}

/// Where a dependency's crate is, as its manifest writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DependencySource {
    /// `x = { path = ".." }`: the path, from the manifest's directory.
    Path(String),
    /// `x = { workspace = true }`: its name, which the workspace root's
    /// `[workspace.dependencies]` resolves. It wins over a `path` beside
    /// it, which cargo ignores.
    Workspace,
}

/// An entry of `[workspace.dependencies]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkspaceDependency {
    pub(in crate::code) name: String,
    /// The path from the workspace root's directory; `None` for an entry
    /// of the registry or a git repository.
    pub(in crate::code) path: Option<String>,
}
