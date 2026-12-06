//! What a TOML document states as a Cargo manifest ([`Manifest`]), read
//! from the parsed document of any TOML file, so its index stays a
//! function of its kind and bytes.
//!
//! A dependency is read from `[dependencies]`, `[dev-dependencies]` and
//! `[build-dependencies]`, top-level or under any `[target.<cfg>]`,
//! whether written inline or as its own table. One whose value is a
//! table with `workspace = true` is the workspace's, whatever else it
//! holds, as cargo reads it; else one with a string `path` is a path
//! dependency; anything else (a version, a git repository) is not read.
//! `[workspace.dependencies]` keeps every entry, with its string `path`
//! when it has one, and `[workspace]` the strings of its `exclude`. A
//! target is read from `[lib]` and each `[[bin]]`, `[[test]]`,
//! `[[bench]]` and `[[example]]` that is a table, with its string `name`
//! and `path`, and from a string `package.build`; the discovery of a kind
//! from a bool `package.autolib`, `autobins`, `autotests`, `autobenches`,
//! `autoexamples` or `build`. The edition is read from `package.edition`
//! and `[workspace.package] edition` ([`edition_of`]). Not read: the
//! underscore spellings (`dev_dependencies`) that edition 2024 refuses,
//! `[patch]`, `[replace]` and the workspace's `members`.

use toml::de::{DeTable, DeValue};

use crate::code::index::{
    Dependency, DependencyKind, DependencySource, Edition, Lines, Manifest, Package,
    PackageEdition, Target, TargetKind, Workspace, WorkspaceDependency,
};

/// The manifest `document`, whose lines are `lines`, is; `None` when it
/// has neither a `[package]` nor a `[workspace]` table.
pub(super) fn manifest(document: &DeTable<'_>, lines: &Lines) -> Option<Manifest> {
    let package = table(document, "package").map(|package| {
        let (targets, discovery) = targets(document, package);
        Package {
            name: string(package, "name"),
            workspace: string(package, "workspace"),
            edition: package_edition(package),
            targets,
            discovery,
            dependencies: dependencies(document, lines),
        }
    });
    let workspace = table(document, "workspace").map(|workspace| Workspace {
        dependencies: table(workspace, "dependencies")
            .map_or_else(Vec::new, workspace_dependencies),
        exclude: workspace
            .get("exclude")
            .and_then(|exclude| exclude.get_ref().as_array())
            .map_or_else(Vec::new, |paths| {
                let strings = paths.iter().filter_map(|path| path.get_ref().as_str());
                strings.map(str::to_owned).collect()
            }),
        edition: table(workspace, "package")
            .and_then(|package| package.get("edition"))
            .and_then(|edition| edition_of(edition.get_ref())),
    });
    (package.is_some() || workspace.is_some()).then_some(Manifest { package, workspace })
}

/// The edition `package`, a `[package]`, states: edition 2015 where it
/// has no `edition`, its workspace root's for `edition.workspace = true`.
fn package_edition(package: &DeTable<'_>) -> PackageEdition {
    let Some(edition) = package.get("edition").map(|edition| edition.get_ref()) else {
        return PackageEdition::Own(Some(Edition::Rust2015));
    };
    let inherited = edition
        .as_table()
        .and_then(|edition| edition.get("workspace"))
        .and_then(|workspace| workspace.get_ref().as_bool());
    match inherited {
        Some(true) => PackageEdition::Workspace,
        Some(false) | None => PackageEdition::Own(edition_of(edition)),
    }
}

/// The edition `value`, an `edition` key's value, states: 2015 for the
/// string `"2015"`, the newest rules for any other string, a year the
/// tool does not know included; `None` for a value that is no string,
/// which cargo refuses.
fn edition_of(value: &DeValue<'_>) -> Option<Edition> {
    value.as_str().map(|year| match year {
        "2015" => Edition::Rust2015,
        _ => Edition::Rust2018,
    })
}

/// The targets `document`, whose `[package]` is `package`, states, in the
/// order of [`TargetKind::ALL`], and the discovery of each kind it states.
fn targets(
    document: &DeTable<'_>,
    package: &DeTable<'_>,
) -> (Vec<Target>, Vec<(TargetKind, bool)>) {
    let mut targets = Vec::new();
    let mut discovery = Vec::new();
    for kind in TargetKind::ALL {
        let Some((key, auto)) = keys(kind) else {
            let build = package.get("build").map(|build| build.get_ref());
            targets.extend(build.and_then(DeValue::as_str).map(|path| Target {
                kind,
                name: None,
                path: Some(path.to_owned()),
            }));
            discovery.extend(build.and_then(DeValue::as_bool).map(|on| (kind, on)));
            continue;
        };
        let value = document.get(key).map(|value| value.get_ref());
        let listed = value.and_then(DeValue::as_array).into_iter().flatten();
        let tables = value
            .and_then(DeValue::as_table)
            .into_iter()
            .chain(listed.filter_map(|entry| entry.get_ref().as_table()));
        targets.extend(tables.map(|table| Target {
            kind,
            name: string(table, "name"),
            path: string(table, "path"),
        }));
        let stated = package.get(auto).and_then(|auto| auto.get_ref().as_bool());
        discovery.extend(stated.map(|on| (kind, on)));
    }
    (targets, discovery)
}

/// The key of the tables that state targets of `kind`, and the
/// `[package]` key that states their discovery; `None` for a build
/// script, which `package.build` states alone.
const fn keys(kind: TargetKind) -> Option<(&'static str, &'static str)> {
    match kind {
        TargetKind::Lib => Some(("lib", "autolib")),
        TargetKind::Bin => Some(("bin", "autobins")),
        TargetKind::Test => Some(("test", "autotests")),
        TargetKind::Bench => Some(("bench", "autobenches")),
        TargetKind::Example => Some(("example", "autoexamples")),
        TargetKind::Build => None,
    }
}

/// The path and workspace dependencies of `document`'s tables.
fn dependencies(document: &DeTable<'_>, lines: &Lines) -> Vec<Dependency> {
    let targets = table(document, "target").into_iter().flat_map(|targets| {
        targets
            .values()
            .filter_map(|target| target.get_ref().as_table())
    });
    let mut found = Vec::new();
    for holder in std::iter::once(document).chain(targets) {
        for kind in DependencyKind::ALL {
            let Some(entries) = table(holder, kind.table()) else {
                continue;
            };
            found.extend(entries.iter().filter_map(|(name, value)| {
                Some(Dependency {
                    kind,
                    name: name.get_ref().to_string(),
                    line: lines.line(name.span().start),
                    source: source(value.get_ref().as_table()?)?,
                })
            }));
        }
    }
    found
}

/// Where the dependency whose value is `entry` is.
fn source(entry: &DeTable<'_>) -> Option<DependencySource> {
    let inherited = entry
        .get("workspace")
        .and_then(|value| value.get_ref().as_bool());
    if inherited == Some(true) {
        return Some(DependencySource::Workspace);
    }
    string(entry, "path").map(DependencySource::Path)
}

/// Every entry of `[workspace.dependencies]`, with its string `path` when
/// its value is a table that has one.
fn workspace_dependencies(entries: &DeTable<'_>) -> Vec<WorkspaceDependency> {
    entries
        .iter()
        .map(|(name, value)| WorkspaceDependency {
            name: name.get_ref().to_string(),
            path: value
                .get_ref()
                .as_table()
                .and_then(|entry| string(entry, "path")),
        })
        .collect()
}

/// The table `table` holds at `key`.
fn table<'d, 't>(table: &'d DeTable<'t>, key: &str) -> Option<&'d DeTable<'t>> {
    table.get(key)?.get_ref().as_table()
}

/// The string `table` holds at `key`.
fn string(table: &DeTable<'_>, key: &str) -> Option<String> {
    table.get(key)?.get_ref().as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::index::FileKind;

    /// What the TOML document `text` states as a manifest.
    fn read(text: &str) -> Option<Manifest> {
        crate::code::testing::index(FileKind::Toml, text.as_bytes())
            .unwrap()
            .manifest
            .map(|manifest| *manifest)
    }

    fn path(kind: DependencyKind, name: &str, line: usize, path: &str) -> Dependency {
        Dependency {
            kind,
            name: name.to_owned(),
            line,
            source: DependencySource::Path(path.to_owned()),
        }
    }

    fn inherited(kind: DependencyKind, name: &str, line: usize) -> Dependency {
        Dependency {
            kind,
            name: name.to_owned(),
            line,
            source: DependencySource::Workspace,
        }
    }

    #[test]
    fn a_dependency_with_a_path_or_from_the_workspace_is_read_with_its_key_and_line_from_each_table()
     {
        let text = "\
[package]
name = 'app'
workspace = '..'

[dependencies]
a = { path = '../a', package = 'renamed' }
b = { workspace = true }
both = { path = '../both', workspace = true }
registry = '1'
git = { git = 'git.example/x' }
off = { workspace = false }

[dependencies.table]
path = '../table'

[dev-dependencies]
c = { path = '../c' }

[build-dependencies]
d = { workspace = true }

[dev_dependencies]
old = { path = '../old' }

[target.'cfg(unix)'.dependencies]
e = { path = '../e' }
";
        let package = read(text).and_then(|manifest| manifest.package).unwrap();
        let mut dependencies = package.dependencies;
        dependencies.sort_by_key(|dependency| format!("{dependency:?}"));

        assert_eq!(package.name.as_deref(), Some("app"));
        assert_eq!(package.workspace.as_deref(), Some(".."));
        assert_eq!(
            dependencies,
            [
                inherited(DependencyKind::Build, "d", 20),
                path(DependencyKind::Dev, "c", 17, "../c"),
                path(DependencyKind::Normal, "a", 6, "../a"),
                inherited(DependencyKind::Normal, "b", 7),
                inherited(DependencyKind::Normal, "both", 8),
                path(DependencyKind::Normal, "e", 26, "../e"),
                path(DependencyKind::Normal, "table", 13, "../table"),
            ]
        );
    }

    #[test]
    fn a_target_is_read_from_a_table_of_its_kind_and_a_kind_s_discovery_from_a_package_bool() {
        let text = "\
example = ['no table']

[package]
name = 'app'
build = 'gen/build.rs'
autobins = false
autotests = true
autoexamples = 'no'

[lib]
name = 'core'
path = 'src/core.rs'

[[bin]]
name = 'tool'

[[bin]]
path = 'cli/main.rs'

[[test]]
name = 7
path = 'it/flow.rs'
";
        let target = |kind, name: Option<&str>, path: Option<&str>| Target {
            kind,
            name: name.map(str::to_owned),
            path: path.map(str::to_owned),
        };
        let package = read(text).and_then(|manifest| manifest.package).unwrap();
        let off = read("[package]\nbuild = false\n").and_then(|manifest| manifest.package);

        assert_eq!(
            package.targets,
            [
                target(TargetKind::Lib, Some("core"), Some("src/core.rs")),
                target(TargetKind::Bin, Some("tool"), None),
                target(TargetKind::Bin, None, Some("cli/main.rs")),
                target(TargetKind::Build, None, Some("gen/build.rs")),
                target(TargetKind::Test, None, Some("it/flow.rs")),
            ]
        );
        assert_eq!(
            package.discovery,
            [(TargetKind::Bin, false), (TargetKind::Test, true)]
        );
        assert_eq!(
            off.map(|package| package.discovery),
            Some(vec![(TargetKind::Build, false)])
        );
    }

    #[test]
    fn a_package_s_edition_is_2015_without_the_key_and_the_workspace_s_where_it_inherits() {
        let edition = |package: &str| {
            let text = format!("[package]\n{package}");
            read(&text)
                .and_then(|manifest| manifest.package)
                .map(|package| package.edition)
        };
        let root = read("[workspace]\n[workspace.package]\nedition = '2015'\n");

        let own = |edition| Some(PackageEdition::Own(edition));

        assert_eq!(edition(""), own(Some(Edition::Rust2015)));
        assert_eq!(edition("edition = '2015'\n"), own(Some(Edition::Rust2015)));
        assert_eq!(edition("edition = '2021'\n"), own(Some(Edition::Rust2018)));
        assert_eq!(edition("edition = '2030'\n"), own(Some(Edition::Rust2018)));
        for unknown in ["7", "[]", "{ workspace = false }", "{}"] {
            assert_eq!(edition(&format!("edition = {unknown}\n")), own(None));
        }
        assert_eq!(
            edition("edition.workspace = true\n"),
            Some(PackageEdition::Workspace)
        );
        assert_eq!(
            edition("edition = { workspace = true }\n"),
            Some(PackageEdition::Workspace)
        );
        assert_eq!(
            root.and_then(|manifest| manifest.workspace)
                .map(|workspace| workspace.edition),
            Some(Some(Edition::Rust2015))
        );
    }

    #[test]
    fn a_workspace_root_keeps_every_dependency_and_its_excluded_paths() {
        let text = "\
[workspace]
members = ['a']
exclude = ['old', 7]

[workspace.dependencies]
a = { path = 'crates/a' }
serde = '1'
";
        let entry = |name: &str, path: Option<&str>| WorkspaceDependency {
            name: name.to_owned(),
            path: path.map(str::to_owned),
        };

        assert_eq!(
            read(text),
            Some(Manifest {
                package: None,
                workspace: Some(Workspace {
                    dependencies: vec![entry("a", Some("crates/a")), entry("serde", None)],
                    exclude: vec!["old".to_owned()],
                    edition: None,
                }),
            })
        );
        assert_eq!(
            read("[workspace]\n").and_then(|manifest| manifest.workspace),
            Some(Workspace {
                dependencies: Vec::new(),
                exclude: Vec::new(),
                edition: None,
            })
        );
    }

    #[test]
    fn a_document_with_no_package_or_workspace_table_is_no_manifest() {
        assert_eq!(read("[dependencies]\na = { path = 'a' }\n"), None);
        assert_eq!(read("package = 'x'\n"), None);
    }

    #[test]
    fn a_package_name_that_is_no_string_is_none() {
        let package = read("[package]\nname.workspace = true\n").and_then(|m| m.package);

        assert_eq!(package.map(|package| package.name), Some(None));
    }
}
