//! The crates of a tree and their edges, read from the walked manifests
//! (`Cargo.toml`) alone: no other language's manifest, and none an anchor
//! brought from outside the walk.
//!
//! A crate is the directory of each walked manifest, read or not, named
//! by its `package.name`. Its edges are its path and workspace
//! dependencies ([`Manifest`]), each once a kind. A path is read from the
//! manifest's directory. A `workspace = true` dependency is read through
//! its workspace root, found as cargo finds it. It is the directory the
//! crate's `package.workspace` names, taken as named. Else the search goes
//! up from the crate's directory to the first walked manifest that has a
//! `[workspace]` whose `exclude` does not cover the crate, which is the
//! root, or that is a package whose `package.workspace` names one, taken
//! as named. An `exclude` entry, a path from the root with no glob, covers
//! its directory and every directory below it; one with a `..` segment
//! covers nothing, as cargo compares the joined path as written. `members`
//! is not read, so a crate both name is skipped where cargo keeps it. A
//! manifest that cannot be read ends the search, as what it states is
//! unknown. The root's
//! `[workspace.dependencies]` entry of the dependency's name gives a path
//! from the root; an entry with no path (a version, a git repository) is
//! no edge, as a registry dependency is none. What a path names is a crate
//! when a walked manifest is in its directory, and stated as unwalked when
//! none is.
//!
//! A crate's standing is read from the same search ([`Standing`]). A
//! package whose workspace root is another crate is a member. Any other
//! package, in no workspace or its own workspace's root, is a path
//! dependency when a walked crate names it that neither lies at or below
//! its directory nor has it as its workspace root, and a member otherwise.
//! What stays inexact: `members` is not read, so a crate below a root its
//! `members` leaves out is still a member, and so is a member of a
//! vendored workspace, though the project is not its workspace; an
//! `exclude` is read in the upward search alone, so a `package.workspace`
//! naming a root whose `exclude` covers the crate finds that root, and one
//! naming a directory with no manifest finds none, where cargo refuses
//! both; and two packages whose workspace root is no other crate that name
//! each other are both path dependencies.
//!
//! A package's edition is its own, edition 2015 where it states none, or
//! for `edition.workspace = true` its workspace root's `[workspace.package]
//! edition`, the root found by the same search. It is unknown where the
//! value read is no string, and where no root is found, the root is
//! unread or states no edition ([`editions`]).

use std::collections::{BTreeMap, BTreeSet};

use super::layout::{Crates, Files, MANIFEST};
use crate::code::facts::path::{ancestors, is_below, join, resolve};
use crate::code::index::{
    Dependency, DependencyKind, DependencySource, Edition, Manifest, Package, PackageEdition,
};

/// A crate of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Crate<'i> {
    /// Its manifest has an index.
    Read {
        /// `None` for a virtual workspace, a package whose name is missing
        /// or no string, or a manifest with neither a `[package]` nor a
        /// `[workspace]`.
        name: Option<&'i str>,
        edges: BTreeSet<Edge<'i>>,
        standing: Standing,
    },
    /// Its manifest has no index (a syntax error mid-edit, a file past
    /// its size): its name and edges are unknown.
    Unread,
}

/// Where a crate stands in the project, as the module's doc reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// A package of the project's own.
    Member,
    /// A package the project depends on.
    PathDependency,
    /// A manifest with a `[workspace]` and no `[package]`: a virtual
    /// workspace's root.
    Workspace,
    /// A `Cargo.toml` with neither table, which cargo refuses.
    NotAManifest,
}

/// What a read manifest states of its crate, before its standing is
/// known.
struct Stated<'i> {
    name: Option<&'i str>,
    required: Vec<Required<'i>>,
    /// Its standing where the manifest and the search for its workspace
    /// root give it; `None` for a package whose workspace root is no other
    /// crate, whose standing the crates that name it give.
    standing: Option<Standing>,
    /// The directory of its workspace root, when the search finds one.
    root: Option<&'i str>,
}

impl<'i> Stated<'i> {
    /// The crate at `dir` this states, `named` holding the directories of
    /// the crates a walked crate's dependency names.
    fn into_crate(self, dir: &str, named: &BTreeSet<&str>) -> (Crate<'i>, Vec<Required<'i>>) {
        let standing = self.standing.unwrap_or(match named.contains(dir) {
            true => Standing::PathDependency,
            false => Standing::Member,
        });
        let found = Crate::Read {
            name: self.name,
            edges: self.edges().collect(),
            standing,
        };
        (found, self.required)
    }

    /// Its edges: each dependency that names a crate or a path, once a
    /// kind and endpoint.
    fn edges(&self) -> impl Iterator<Item = Edge<'i>> + '_ {
        let to = |required: &Required<'i>| required.to.map(|to| (required.kind, to));
        self.required
            .iter()
            .filter_map(to)
            .map(|(kind, to)| Edge { kind, to })
    }
}

/// A dependency a read package's manifest states, of any kind: what its
/// code spells it by, where the manifest states it, and what it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::code::facts) struct Required<'i> {
    pub(in crate::code::facts) kind: DependencyKind,
    /// Its key as written, each `-` of which the code spells `_`.
    pub(in crate::code::facts) name: &'i str,
    /// The line of its key.
    pub(in crate::code::facts) line: usize,
    /// `None` for a dependency of the registry or a git repository, which
    /// is no edge.
    pub(in crate::code::facts) to: Option<Endpoint<'i>>,
}

/// A dependency of a crate on another: one per kind and endpoint, a
/// dev-dependency and a normal one on one crate being two.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Edge<'i> {
    pub(crate) kind: DependencyKind,
    pub(crate) to: Endpoint<'i>,
}

/// What a dependency names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Endpoint<'i> {
    /// The crate of the walked manifest in this directory.
    Crate(&'i str),
    /// A path, as a manifest writes it, whose directory holds no walked
    /// manifest: it leaves the tree, or the walk passed over it.
    Unwalked(&'i str),
    /// A `workspace = true` dependency, by its name, whose crate has no
    /// workspace root the walked manifests show.
    NoWorkspaceRoot(&'i str),
    /// A `workspace = true` dependency, by its name, that its root's
    /// `[workspace.dependencies]` does not name, which cargo refuses.
    NotInWorkspace(&'i str),
}

/// What the walk found of a crate's manifest.
#[derive(Debug, Clone, Copy)]
enum Found<'i> {
    /// Its index, and what it states as a manifest.
    Read(Option<&'i Manifest>),
    Unread,
}

/// The crates of a tree, by directory, and the dependencies each read
/// package states.
pub(in crate::code::facts) struct CrateGraph<'i> {
    pub(in crate::code::facts) crates: BTreeMap<&'i str, Crate<'i>>,
    pub(in crate::code::facts) required: BTreeMap<&'i str, Vec<Required<'i>>>,
    /// The edition of each package whose edition is known.
    pub(in crate::code::facts) editions: BTreeMap<&'i str, Edition>,
}

/// The walked manifests of `files`, by directory: one `layout` holds as
/// walked, unread where `files` lacks it or `unread` holds it.
fn manifests<'i>(
    files: &Files<'i>,
    layout: &Crates<'i>,
    unread: &BTreeSet<&str>,
) -> BTreeMap<&'i str, Found<'i>> {
    let found = layout.walked().iter().map(|&dir| {
        let path = join(dir, MANIFEST);
        let index = files
            .get(path.as_str())
            .filter(|_| !unread.contains(path.as_str()));
        let found = match index {
            Some((_, index)) => Found::Read(index.manifest.as_deref()),
            None => Found::Unread,
        };
        (dir, found)
    });
    found.collect()
}

/// The edition of each package of `files`, the walked files whose crates
/// `layout` holds, whose edition is known, by directory; a manifest
/// `files` lacks or `unread` holds is unread.
pub(in crate::code::facts) fn editions<'i>(
    files: &Files<'i>,
    layout: &Crates<'i>,
    unread: &BTreeSet<&str>,
) -> BTreeMap<&'i str, Edition> {
    Graph::of(&manifests(files, layout, unread)).editions()
}

/// The crates of `files`, the walked files whose crates `layout` holds,
/// those of `unread` having no index.
pub(in crate::code::facts) fn crates<'i>(
    files: &Files<'i>,
    layout: &Crates<'i>,
    unread: &BTreeSet<&str>,
) -> CrateGraph<'i> {
    let manifests = manifests(files, layout, unread);
    let graph = Graph::of(&manifests);
    let editions = graph.editions();
    let stated: BTreeMap<&str, Option<Stated<'i>>> = manifests
        .iter()
        .map(|(&dir, found)| {
            let stated = match found {
                Found::Read(manifest) => Some(graph.stated(dir, *manifest)),
                Found::Unread => None,
            };
            (dir, stated)
        })
        .collect();
    let named = named_from_outside(&stated);
    let mut graph = CrateGraph {
        crates: BTreeMap::new(),
        required: BTreeMap::new(),
        editions,
    };
    for (dir, stated) in stated {
        let Some(stated) = stated else {
            graph.crates.insert(dir, Crate::Unread);
            continue;
        };
        let (found, required) = stated.into_crate(dir, &named);
        graph.crates.insert(dir, found);
        graph.required.insert(dir, required);
    }
    graph
}

/// The directories of the crates a walked crate's naming makes path
/// dependencies, as the module's doc reads it, of `stated`, what each
/// read manifest states by its directory.
fn named_from_outside<'i>(stated: &BTreeMap<&'i str, Option<Stated<'i>>>) -> BTreeSet<&'i str> {
    stated
        .iter()
        .filter_map(|(&from, stated)| Some((from, stated.as_ref()?)))
        .flat_map(|(from, stated)| stated.edges().map(move |edge| (from, stated.root, edge)))
        .filter_map(|(from, root, edge)| match edge.to {
            Endpoint::Crate(to) if from != to && !is_below(to, from) && root != Some(to) => {
                Some(to)
            }
            Endpoint::Crate(_)
            | Endpoint::Unwalked(_)
            | Endpoint::NoWorkspaceRoot(_)
            | Endpoint::NotInWorkspace(_) => None,
        })
        .collect()
}

/// The walked manifests by directory, each workspace root's entries by
/// its directory and their name, and the directories each root excludes.
struct Graph<'m, 'i> {
    manifests: &'m BTreeMap<&'i str, Found<'i>>,
    inherited: BTreeMap<(&'i str, &'i str), Option<&'i str>>,
    excluded: BTreeMap<&'i str, BTreeSet<String>>,
}

impl<'m, 'i> Graph<'m, 'i> {
    fn of(manifests: &'m BTreeMap<&'i str, Found<'i>>) -> Self {
        let roots = manifests.iter().filter_map(|(&dir, found)| match found {
            Found::Read(manifest) => Some((dir, manifest.as_ref()?.workspace.as_ref()?)),
            Found::Unread => None,
        });
        let mut inherited = BTreeMap::new();
        let mut excluded = BTreeMap::new();
        for (dir, workspace) in roots {
            for entry in &workspace.dependencies {
                inherited.insert((dir, entry.name.as_str()), entry.path.as_deref());
            }
            let paths = workspace.exclude.iter();
            let plain = paths.filter(|path| !path.split('/').any(|segment| segment == ".."));
            excluded.insert(dir, plain.filter_map(|path| resolve(dir, path)).collect());
        }
        Self {
            manifests,
            inherited,
            excluded,
        }
    }

    /// What the read manifest at `dir`, stating `manifest`, states of its
    /// crate.
    fn stated(&self, dir: &str, manifest: Option<&'i Manifest>) -> Stated<'i> {
        let unnamed = |standing| Stated {
            name: None,
            required: Vec::new(),
            standing: Some(standing),
            root: None,
        };
        let Some(manifest) = manifest else {
            return unnamed(Standing::NotAManifest);
        };
        let Some(package) = manifest.package.as_ref() else {
            return unnamed(Standing::Workspace);
        };
        let root = self.workspace_root(dir, package.workspace.as_deref());
        Stated {
            name: package.name.as_deref(),
            required: self.required(dir, root, package),
            // A package that is its own workspace's root, as a vendored crate
            // detaches, stands as one in no workspace does.
            standing: root.filter(|root| *root != dir).map(|_| Standing::Member),
            root,
        }
    }

    /// The dependencies of `package`, whose manifest is at `dir` and
    /// whose workspace root is at `root`.
    fn required(
        &self,
        dir: &str,
        root: Option<&'i str>,
        package: &'i Package,
    ) -> Vec<Required<'i>> {
        let endpoint = |dependency: &'i Dependency| match &dependency.source {
            DependencySource::Path(path) => Some(self.at(dir, path)),
            DependencySource::Workspace => {
                let name = dependency.name.as_str();
                let Some(root) = root else {
                    return Some(Endpoint::NoWorkspaceRoot(name));
                };
                match self.inherited.get(&(root, name)) {
                    None => Some(Endpoint::NotInWorkspace(name)),
                    Some(path) => path.map(|path| self.at(root, path)),
                }
            }
        };
        let required = package.dependencies.iter().map(|dependency| Required {
            kind: dependency.kind,
            name: &dependency.name,
            line: dependency.line,
            to: endpoint(dependency),
        });
        required.collect()
    }

    /// The edition of each package whose edition is known, by directory.
    fn editions(&self) -> BTreeMap<&'i str, Edition> {
        let packages = self
            .manifests
            .iter()
            .filter_map(|(&dir, found)| match found {
                Found::Read(manifest) => Some((dir, manifest.as_ref()?.package.as_ref()?)),
                Found::Unread => None,
            });
        let editions = packages.filter_map(|(dir, package)| {
            let edition = match package.edition {
                PackageEdition::Own(edition) => edition?,
                PackageEdition::Workspace => {
                    let root = self.workspace_root(dir, package.workspace.as_deref())?;
                    let Found::Read(Some(manifest)) = *self.manifests.get(root)? else {
                        return None;
                    };
                    manifest.workspace.as_ref()?.edition?
                }
            };
            Some((dir, edition))
        });
        editions.collect()
    }

    /// The crate `path`, written in the manifest at `dir`, names.
    fn at(&self, dir: &str, path: &'i str) -> Endpoint<'i> {
        let found =
            resolve(dir, path).and_then(|target| self.manifests.get_key_value(target.as_str()));
        match found {
            Some((&target, _)) => Endpoint::Crate(target),
            None => Endpoint::Unwalked(path),
        }
    }

    /// The directory of the workspace root of the crate at `dir`, as the
    /// module's doc states it: `named_root` from `dir` when it names one,
    /// or else the nearest. `None` when the named one is no root, when
    /// none is found, or when an unread manifest ends the search.
    fn workspace_root(&self, dir: &str, named_root: Option<&str>) -> Option<&'i str> {
        if let Some(named) = named_root {
            return self.named_root(dir, named);
        }
        for candidate in std::iter::once(dir).chain(ancestors(dir)) {
            let Some((&root, found)) = self.manifests.get_key_value(candidate) else {
                continue;
            };
            match found {
                Found::Unread => return None,
                Found::Read(_) if is_root(*found) => {
                    if !self.excludes(root, dir) {
                        return Some(root);
                    }
                }
                Found::Read(manifest) => {
                    let package = manifest.and_then(|manifest| manifest.package.as_ref());
                    if let Some(named) = package.and_then(|package| package.workspace.as_deref()) {
                        return self.named_root(candidate, named);
                    }
                }
            }
        }
        None
    }

    /// The root `named`, a `package.workspace` of the manifest at `dir`,
    /// names; `None` when its directory's walked manifest has no
    /// `[workspace]`.
    fn named_root(&self, dir: &str, named: &str) -> Option<&'i str> {
        let (&root, found) = self
            .manifests
            .get_key_value(resolve(dir, named)?.as_str())?;
        is_root(*found).then_some(root)
    }

    /// Whether an `exclude` path of the root at `root` covers the crate at
    /// `dir`: names it or a directory above it.
    fn excludes(&self, root: &str, dir: &str) -> bool {
        let Some(excluded) = self.excluded.get(root) else {
            return false;
        };
        std::iter::once(dir)
            .chain(ancestors(dir))
            .any(|above| excluded.contains(above))
    }
}

/// Whether a manifest the walk found is read and has a `[workspace]`.
fn is_root(found: Found<'_>) -> bool {
    match found {
        Found::Read(manifest) => manifest.is_some_and(|manifest| manifest.workspace.is_some()),
        Found::Unread => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::facts::path::parent;
    use crate::code::facts::tree::CodeTree;
    use crate::code::testing::facts;

    /// A workspace at `ws/`, a crate outside every workspace, and one
    /// whose `package.workspace` names its root.
    const WORKSPACE: &[(&str, &str)] = &[
        (
            "ws/Cargo.toml",
            "[workspace]\n[workspace.dependencies]\ncore = { path = 'core' }\nserde = '1'\nfar = { path = '../../far' }\n",
        ),
        (
            "ws/app/Cargo.toml",
            "[package]\nname = 'app'\n\
             [dependencies]\ncore = { workspace = true }\nutil = { path = '../util', package = 'util-lib' }\n\
             serde = { workspace = true }\nfar = { workspace = true }\nmissing = { path = '../missing' }\n\
             unknown = { workspace = true }\nregex = '1'\n\
             [dev-dependencies]\ncore = { workspace = true }\n\
             [build-dependencies]\ngen = { path = '../gen' }\n\
             [target.'cfg(unix)'.dependencies]\nutil = { path = '../util' }\n",
        ),
        ("ws/core/Cargo.toml", "[package]\nname = 'core'\n"),
        ("ws/util/Cargo.toml", "[package]\nname = 'util-lib'\n"),
        ("ws/gen/Cargo.toml", "[package]\nname.workspace = true\n"),
        (
            "lone/Cargo.toml",
            "[package]\nname = 'lone'\n[dependencies]\ncore = { workspace = true }\n",
        ),
        (
            "pointed/Cargo.toml",
            "[package]\nname = 'pointed'\nworkspace = '../ws'\n[dependencies]\ncore = { workspace = true }\n",
        ),
    ];

    /// Each crate of `files`: its directory, its name and its edges.
    fn crates_of(files: &[(&str, &str)]) -> Vec<String> {
        let facts = facts(files, &[]);
        let tree = CodeTree::of(&facts, []);
        files
            .iter()
            .map(|(path, _)| tree.spelled_crate(parent(path)))
            .collect()
    }

    #[test]
    fn a_crates_edges_are_its_path_and_workspace_dependencies_once_a_kind() {
        assert_eq!(
            crates_of(WORKSPACE),
            [
                "ws None Workspace: ",
                "ws/app Some(\"app\") Member: \
                 Normal Crate(\"ws/core\"), Normal Crate(\"ws/util\"), \
                 Normal Unwalked(\"../../far\"), Normal Unwalked(\"../missing\"), \
                 Normal NotInWorkspace(\"unknown\"), \
                 Dev Crate(\"ws/core\"), Build Crate(\"ws/gen\")",
                "ws/core Some(\"core\") Member: ",
                "ws/util Some(\"util-lib\") Member: ",
                "ws/gen None Member: ",
                "lone Some(\"lone\") Member: Normal NoWorkspaceRoot(\"core\")",
                "pointed Some(\"pointed\") Member: Normal Crate(\"ws/core\")",
            ]
        );
    }

    #[test]
    fn a_root_whose_exclude_covers_a_crate_is_passed_over_for_the_next_one_above() {
        let files = [
            (
                "Cargo.toml",
                "[workspace]\n[workspace.dependencies]\nx = { path = 'outer' }\n",
            ),
            (
                "inner/Cargo.toml",
                "[workspace]\nexclude = ['c']\n[workspace.dependencies]\nx = { path = 'x' }\n",
            ),
            (
                "inner/c/d/Cargo.toml",
                "[package]\n[dependencies]\nx = { workspace = true }\n",
            ),
            (
                "inner/e/Cargo.toml",
                "[package]\n[dependencies]\nx = { workspace = true }\n",
            ),
            ("outer/Cargo.toml", "[package]\n"),
            ("inner/x/Cargo.toml", "[package]\n"),
        ];

        assert_eq!(
            crates_of(&files)[2..4],
            [
                "inner/c/d None Member: Normal Crate(\"outer\")",
                "inner/e None Member: Normal Crate(\"inner/x\")",
            ]
        );
    }

    #[test]
    fn a_package_on_the_way_up_that_names_its_root_ends_the_search_there() {
        let files = [
            (
                "a/Cargo.toml",
                "[workspace]\n[workspace.dependencies]\nx = { path = 'xa' }\n",
            ),
            (
                "other/Cargo.toml",
                "[workspace]\n[workspace.dependencies]\nx = { path = 'xo' }\n",
            ),
            ("a/mid/Cargo.toml", "[package]\nworkspace = '../../other'\n"),
            (
                "a/mid/c/Cargo.toml",
                "[package]\n[dependencies]\nx = { workspace = true }\n",
            ),
            ("a/xa/Cargo.toml", "[package]\n"),
            ("other/xo/Cargo.toml", "[package]\n"),
        ];

        assert_eq!(
            crates_of(&files)[3],
            "a/mid/c None Member: Normal Crate(\"other/xo\")"
        );
    }

    #[test]
    fn an_exclude_entry_with_a_parent_segment_covers_nothing() {
        let files = [
            (
                "Cargo.toml",
                "[workspace]\n[workspace.dependencies]\nx = { path = 'outer' }\n",
            ),
            (
                "inner/Cargo.toml",
                "[workspace]\nexclude = ['../inner/c']\n[workspace.dependencies]\nx = { path = 'x' }\n",
            ),
            (
                "inner/c/Cargo.toml",
                "[package]\n[dependencies]\nx = { workspace = true }\n",
            ),
            ("outer/Cargo.toml", "[package]\n"),
            ("inner/x/Cargo.toml", "[package]\n"),
        ];

        assert_eq!(
            crates_of(&files)[2],
            "inner/c None Member: Normal Crate(\"inner/x\")"
        );
    }

    #[test]
    fn an_unread_manifest_is_a_crate_whose_name_and_edges_are_unknown() {
        let files = [
            (
                "a/Cargo.toml",
                "[package]\nname = 'a'\n[dependencies]\nb = { path = '../b' }\n",
            ),
            ("b/Cargo.toml", "[package\n"),
        ];

        assert_eq!(
            crates_of(&files),
            ["a Some(\"a\") Member: Normal Crate(\"b\")", "b unread"]
        );
    }

    #[test]
    fn an_unread_manifest_ends_the_search_for_a_workspace_root() {
        let files = [
            (
                "Cargo.toml",
                "[workspace]\n[workspace.dependencies]\nx = { path = 'x' }\n",
            ),
            ("mid/Cargo.toml", "[workspace\n"),
            (
                "mid/c/Cargo.toml",
                "[package]\n[dependencies]\nx = { workspace = true }\n",
            ),
        ];

        assert_eq!(
            crates_of(&files)[2],
            "mid/c None Member: Normal NoWorkspaceRoot(\"x\")"
        );
    }

    /// A virtual workspace with a member another member names by path, a
    /// crate its `exclude` covers that a member names, one that is its own
    /// workspace's root that a member names, a crate in no
    /// workspace that nothing names, an unread manifest and one with
    /// neither table.
    #[test]
    fn a_crate_s_standing_is_read_from_its_workspace_root_and_whether_a_crate_names_it() {
        let files = [
            ("Cargo.toml", "[workspace]\nexclude = ['vendor']\n"),
            (
                "app/Cargo.toml",
                "[package]\nname = 'app'\n[dependencies]\ncore = { path = '../core' }\n\
                 shim = { path = '../vendor/shim' }\nlib = { path = '../vendor/lib' }\n",
            ),
            ("core/Cargo.toml", "[package]\nname = 'core'\n"),
            ("vendor/shim/Cargo.toml", "[package]\nname = 'shim'\n"),
            (
                "vendor/lib/Cargo.toml",
                "[package]\nname = 'lib'\n[workspace]\n",
            ),
            ("vendor/tool/Cargo.toml", "[package]\nname = 'tool'\n"),
            ("broken/Cargo.toml", "[package\n"),
            ("plain/Cargo.toml", "[profile.release]\n"),
        ];

        assert_eq!(
            crates_of(&files),
            [
                " None Workspace: ",
                "app Some(\"app\") Member: Normal Crate(\"core\"), Normal Crate(\"vendor/lib\"), \
                 Normal Crate(\"vendor/shim\")",
                "core Some(\"core\") Member: ",
                "vendor/shim Some(\"shim\") PathDependency: ",
                "vendor/lib Some(\"lib\") PathDependency: ",
                "vendor/tool Some(\"tool\") Member: ",
                "broken unread",
                "plain None NotAManifest: ",
            ]
        );
    }

    /// A package with a fuzz crate below it in its own workspace that names
    /// it by `..`, and a helper it dev-depends on that names it back.
    #[test]
    fn a_crate_named_only_from_at_or_below_its_own_directory_is_its_project_s_own() {
        let files = [
            (
                "Cargo.toml",
                "[package]\nname = 'app'\n[dev-dependencies]\nhelper = { path = 'helper' }\n",
            ),
            (
                "fuzz/Cargo.toml",
                "[package]\nname = 'fuzz'\n[dependencies]\napp = { path = '..' }\n[workspace]\n",
            ),
            (
                "helper/Cargo.toml",
                "[package]\nname = 'helper'\n[dependencies]\napp = { path = '..' }\n",
            ),
        ];

        assert_eq!(
            crates_of(&files),
            [
                " Some(\"app\") Member: Dev Crate(\"helper\")",
                "fuzz Some(\"fuzz\") Member: Normal Crate(\"\")",
                "helper Some(\"helper\") PathDependency: Normal Crate(\"\")",
            ]
        );
    }

    /// A workspace whose root is a package, with a member outside its
    /// directory, which names its root as `package.workspace` does.
    #[test]
    fn a_member_of_a_root_s_workspace_naming_the_root_makes_it_no_dependency() {
        let files = [
            (
                "ws/Cargo.toml",
                "[package]\nname = 'ws'\n[workspace]\nmembers = ['m', '../tool']\n\
                 [dependencies]\nm = { path = 'm' }\n",
            ),
            (
                "tool/Cargo.toml",
                "[package]\nname = 'tool'\nworkspace = '../ws'\n[dependencies]\n\
                 ws = { path = '../ws' }\n",
            ),
            ("ws/m/Cargo.toml", "[package]\nname = 'm'\n"),
        ];

        assert_eq!(
            crates_of(&files),
            [
                "ws Some(\"ws\") Member: Normal Crate(\"ws/m\")",
                "tool Some(\"tool\") Member: Normal Crate(\"ws\")",
                "ws/m Some(\"m\") Member: ",
            ]
        );
    }

    #[test]
    fn thousands_of_dependencies_are_indexed_and_resolved_within_the_files_room() {
        let count = 20_000;
        let entries: String = (0..count)
            .map(|n| format!("d{n} = {{ path = 'd' }}\nw{n} = {{ workspace = true }}\n"))
            .collect();
        let inherited: String = (0..count)
            .map(|n| format!("w{n} = {{ path = 'w' }}\n"))
            .collect();
        let manifest = format!("[package]\n[dependencies]\n{entries}");
        let root = format!("[workspace.dependencies]\n{inherited}");
        let files = [
            ("Cargo.toml", root.as_str()),
            ("x/Cargo.toml", manifest.as_str()),
            ("x/d/Cargo.toml", "[package]\n"),
            ("w/Cargo.toml", "[package]\n"),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let found = tree.crate_root(tree.node("x").unwrap());
        let Some(Crate::Read { edges, .. }) = found else {
            panic!("{found:?}");
        };
        let edges: Vec<&Endpoint<'_>> = edges.iter().map(|edge| &edge.to).collect();

        assert_eq!(edges, [&Endpoint::Crate("w"), &Endpoint::Crate("x/d")]);
    }
}
