//! The modules of a tree's Rust files, as the resolver reads them
//! (`resolver.rs`): the holders of each, and the module each holder is.
//!
//! An edge reads a module by the directory of its root module's root
//! file, as a file's place does, so targets whose roots share a directory
//! share its modules. A reading of names keys each module by the root of
//! the target that reaches it ([`Modules::by_target`]), as rustc builds
//! each target apart: what only another target declares, defines or
//! binds is not seen. A file several targets reach, or one target at two
//! paths, holds a module of each, and its own paths are read in none.

use std::collections::{BTreeMap, BTreeSet};

use super::editions::{FirstRead, leads};
use super::held::{HeldNames, Holder, Reads};
use super::macros::Macros;
use super::resolver::StepKey;
use crate::code::facts::anchors::CodeFacts;
use crate::code::facts::crates::{Files, Root, Roots};
use crate::code::facts::modules::{
    Declared, Module, ModulePath, ModulePaths, Place, Reach, inline_modules, walk,
};
use crate::code::index::Role;

/// A module: the directory of its root module's root, or for a reading of
/// names the root file of the target that reaches it, and its path from
/// there.
pub(super) type ModuleKey<'i> = (&'i str, ModulePath);

/// The modules of a tree's Rust files: the holders of each, and the
/// module each holder is.
#[derive(Debug)]
pub(in crate::code::facts) struct Modules<'i> {
    pub(in crate::code::facts) holders: BTreeMap<ModuleKey<'i>, Vec<Holder<'i>>>,
    pub(super) of: BTreeMap<Holder<'i>, ModuleKey<'i>>,
}

/// What the walk of the targets builds on: the module paths it adds to,
/// and the pairs of a target and a module path it carried to a file, the
/// measure of its work.
#[derive(Debug)]
pub(in crate::code::facts) struct TargetWalk<'i> {
    pub(in crate::code::facts) paths: ModulePaths<'i>,
    pub(in crate::code::facts) carried: usize,
}

impl<'i> Modules<'i> {
    /// The modules of `files` at `places`, each by its root module's
    /// directory, `paths` gaining the path of each inline module.
    pub(in crate::code::facts) fn of(
        files: &Files<'i>,
        places: &BTreeMap<&'i str, Place<'i>>,
        paths: &mut ModulePaths<'i>,
    ) -> Self {
        let mut holders: BTreeMap<ModuleKey<'i>, Vec<Holder<'i>>> = BTreeMap::new();
        let mut of = BTreeMap::new();
        for (&file, (_, index)) in files {
            let Some(Module::Rust { root, path }) = places.get(file).map(|place| place.module)
            else {
                continue;
            };
            for (scope, path) in inline_modules(index, path, paths) {
                holders.entry((root, path)).or_default().push((file, scope));
                of.insert((file, scope), (root, path));
            }
        }
        Self { holders, of }
    }

    /// The modules of `files`, each keyed by the root of a target, one of
    /// `roots`, whose walk reaches its holders, at the path that walk
    /// reaches them at, which `target_walk`'s paths gain: a holder in the
    /// module of each such target, and the module of a holder only where
    /// one target reaches its file, at one path. A file only declarations
    /// in test code reach holds none, as no build of the code holds it:
    /// of `cfg` twins, the one a test's build alone holds.
    pub(in crate::code::facts) fn by_target(
        files: &Files<'i>,
        roots: &Roots<'i>,
        target_walk: &mut TargetWalk<'i>,
    ) -> Self {
        let targets = walk::<Targets<'_>>(files, &Files::new(), roots, target_walk).reached;
        let paths = &mut target_walk.paths;
        let mut holders: BTreeMap<ModuleKey<'i>, Vec<Holder<'i>>> = BTreeMap::new();
        let mut of = BTreeMap::new();
        for (file, Targets(reached)) in targets {
            let Some((_, index)) = files.get(file) else {
                continue;
            };
            let alone = reached.len() == 1;
            for (root, path) in reached {
                for (scope, path) in inline_modules(index, path, paths) {
                    holders.entry((root, path)).or_default().push((file, scope));
                    if alone {
                        of.insert((file, scope), (root, path));
                    }
                }
            }
        }
        Self { holders, of }
    }

    /// What the files of `files` that hold a module, at `paths`, define
    /// and bind, as `reads` reads it, the tree read from `facts`, and how
    /// the first steps of `first_reads` lead.
    pub(in crate::code::facts) fn names(
        &self,
        (files, paths): (&Files<'i>, &ModulePaths<'i>),
        (reads, first_reads): (Reads, &BTreeMap<StepKey<'i>, FirstRead>),
        facts: &CodeFacts,
    ) -> HeldNames<'i> {
        let holders = self.holders.values().flatten();
        let own: BTreeSet<&str> = holders
            .filter(|(_, scope)| scope.is_none())
            .map(|(file, _)| *file)
            .collect();
        let held = files.iter().map(|(&file, (_, index))| (file, *index));
        let held = held.filter(|(file, _)| own.contains(file));
        let macros = Macros::of(self, paths, files, facts);
        let leads = leads(first_reads, (files, self), &macros);
        HeldNames::of(held, reads, (macros, leads))
    }
}

/// The roots of the targets whose walk reaches a file, each with the
/// module path it reaches the file at. It rises once for each target and
/// path that reaches the file, so the walk follows each file once for
/// each (`modules/walk.rs`). A file no module path reaches, one a function
/// declares or one of two files of a declaration, is in no target's
/// module, nor is one a declaration in test code reaches.
#[derive(Debug, Clone)]
struct Targets<'i>(BTreeSet<(&'i str, ModulePath)>);

impl<'i> Reach<'i> for Targets<'i> {
    type Shared = TargetWalk<'i>;

    fn root(root: &Root<'i>) -> Self {
        Self(BTreeSet::from([(root.file, ModulePath::ROOT)]))
    }

    fn through(&self, declared: &Declared<'i>, walk: &mut TargetWalk<'i>) -> Self {
        let (None, Some(segments), Role::Code) =
            (declared.second_file, &declared.segments, declared.role)
        else {
            return Self(BTreeSet::new());
        };
        walk.carried += self.0.len();
        let paths = &mut walk.paths;
        let reached = self.0.iter().map(|&(root, path)| {
            let path = segments
                .iter()
                .fold(path, |path, segment| paths.child(path, segment));
            (root, path)
        });
        Self(reached.collect())
    }

    fn second_file(&self, declared: &Declared<'i>, walk: &mut TargetWalk<'i>) -> Option<Self> {
        Some(self.through(declared, walk))
    }

    fn join(&mut self, other: Self) -> Option<Self> {
        let rose: BTreeSet<_> = other.0.difference(&self.0).copied().collect();
        self.0.extend(&rose);
        (!rose.is_empty()).then_some(Self(rose))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::facts::tree::CodeTree;
    use crate::code::testing::facts;

    #[test]
    fn the_walk_of_targets_carries_each_target_to_each_file_it_reaches_once() {
        let (targets, modules) = (40, 20);
        let mut files = vec![
            ("Cargo.toml".to_owned(), "[package]\n".to_owned()),
            ("src/lib.rs".to_owned(), "\n".to_owned()),
        ];
        for target in 0..targets {
            files.push((format!("tests/t{target}.rs"), "mod common;\n".to_owned()));
        }
        let declared: String = (0..modules)
            .map(|module| format!("pub mod m{module};\n"))
            .collect();
        files.push(("tests/common/mod.rs".to_owned(), declared));
        for module in 0..modules {
            files.push((format!("tests/common/m{module}.rs"), "\n".to_owned()));
        }
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let facts = facts(&files, &[]);
        let tree = CodeTree::of_rules(&facts);
        let mut walk = TargetWalk {
            paths: tree.paths.clone(),
            carried: 0,
        };
        Modules::by_target(&tree.files, &tree.roots, &mut walk);

        assert_eq!(walk.carried, targets * (modules + 1));
    }
}
