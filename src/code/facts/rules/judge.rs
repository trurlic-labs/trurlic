//! The rules judged in one code tree ([`Judge`]): what the files under
//! each rule's judged nodes name (`names.rs`), each file read at the
//! first rule that judges it and lent to every rule after it, so a tree
//! no rule judges a file in reads no name.

use std::collections::BTreeSet;

use super::names::Names;
use super::rule::{Judgment, RuleEntries};
use crate::code::facts::crates::Packages;
use crate::code::facts::imports::{HeldNames, Modules, Reader, Reads, Resolver, TargetWalk};
use crate::code::facts::modules::{ModulePath, ModulePaths};
use crate::code::facts::tree::CodeTree;

/// The rules judged in one code tree, and what the files read so far
/// name.
pub(crate) struct Judge<'t, 'i> {
    tree: &'t CodeTree<'i>,
    /// What reading a name needs, built at the first file read.
    reading: Option<NameReading<'i>>,
    /// What the files read so far name.
    names: Names<'i>,
    /// The files read so far, a name or none.
    read: BTreeSet<&'i str>,
}

/// What reading the names of a tree's files needs beyond the tree: its
/// modules, each keyed by the target that reaches it
/// (`imports/modules.rs`), with the module paths they add, what their
/// holders define and bind, and the crates its code names.
struct NameReading<'i> {
    paths: ModulePaths<'i>,
    modules: Modules<'i>,
    held: HeldNames<'i>,
    packages: Packages<'i>,
}

impl<'t, 'i> Judge<'t, 'i> {
    /// The judge of the rules of `tree`, which has read no name yet.
    pub(crate) fn of(tree: &'t CodeTree<'i>) -> Self {
        Self {
            tree,
            reading: None,
            names: Names::default(),
            read: BTreeSet::new(),
        }
    }

    /// What `rule` finds in the tree ([`CodeTree::judge`]), the files
    /// under its judged nodes read first where no rule read them.
    pub(crate) fn judge<'e>(&mut self, rule: &RuleEntries<'_, 'e>) -> Judgment<'e, 'i> {
        let tree = self.tree;
        let judged = rule.nodes.iter().filter_map(|entry| tree.node(entry));
        let files = judged.flat_map(|node| tree.held_files(node));
        let unread: BTreeSet<&'i str> = files.filter(|file| !self.read.contains(file)).collect();
        self.read_names(unread);
        tree.judge(rule, &self.names)
    }

    /// Read what each of `files` names, by one resolver whose steps are
    /// each reached once for them all.
    fn read_names(&mut self, files: BTreeSet<&'i str>) {
        if files.is_empty() {
            return;
        }
        let tree = self.tree;
        let reading = self.reading.get_or_insert_with(|| NameReading::of(tree));
        let found = (&tree.files, &tree.places);
        let modules = (&reading.modules, &reading.held);
        let reader = Reader::Names(&reading.packages);
        let mut resolver = Resolver::of(found, &reading.paths, modules, reader, &tree.first_reads);
        for file in files {
            tree.read_file(file, (&mut resolver, &reading.packages), &mut self.names);
            self.read.insert(file);
        }
    }
}

impl<'i> NameReading<'i> {
    /// What reading the names of `tree`'s files needs.
    fn of(tree: &CodeTree<'i>) -> Self {
        let mut walk = TargetWalk {
            // clone: the targets' modules add paths the tree's edges never read.
            paths: tree.paths.clone(),
            carried: 0,
        };
        let modules = Modules::by_target(&tree.files, &tree.roots, &mut walk);
        let reads = (Reads::Names, &tree.first_reads);
        let held = modules.names((&tree.files, &walk.paths), reads, tree.facts);
        let mut packages = Packages::of(&tree.files, &tree.roots, &tree.crates, &tree.required);
        for &(file, name) in held.extern_crates.keys() {
            let is_root = modules.holders.contains_key(&(file, ModulePath::ROOT));
            let dir = tree.places.get(file).and_then(|place| place.crate_dir);
            if let (true, Some(dir)) = (is_root, dir) {
                packages.add_prelude(dir, name);
            }
        }
        Self {
            paths: walk.paths,
            modules,
            held,
            packages,
        }
    }
}

impl<'i> CodeTree<'i> {
    /// What every walked file of the tree names.
    #[cfg(test)]
    pub(super) fn names(&self) -> Names<'i> {
        let mut judge = Judge::of(self);
        judge.read_names(self.files.keys().copied().collect());
        judge.names
    }

    /// What every walked file of the tree names, as the tests of a part
    /// before `rules/` read it, which names no item of `rules/`: each
    /// name's file and line and the debug form of what it names, by file,
    /// then as written.
    #[cfg(test)]
    pub(in crate::code::facts) fn spelled_names(&self) -> Vec<(&'i str, usize, String)> {
        let written = self.names().written.into_iter();
        let spelled = written.flat_map(|(file, names)| {
            let names = names.into_iter();
            names.map(move |name| (file, name.line, format!("{:?}", name.node)))
        });
        spelled.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::testing::facts;

    #[test]
    fn what_a_block_glob_brings_is_gathered_once_however_many_paths_read_it() {
        let structs: String = (0..20).map(|n| format!("pub struct S{n};\n")).collect();
        let paths: String = (0..200).map(|n| format!("S{}::x();\n", n % 20)).collect();
        let lib = format!("{structs}fn f() {{\nuse crate::*;\n{paths}}}\n");
        let facts = facts(&[("Cargo.toml", "[package]\n"), ("src/lib.rs", &lib)], &[]);
        let tree = CodeTree::of_rules(&facts);
        let reading = NameReading::of(&tree);
        let modules = (&reading.modules, &reading.held);
        let reader = Reader::Names(&reading.packages);
        let found = (&tree.files, &tree.places);
        let mut resolver = Resolver::of(found, &reading.paths, modules, reader, &tree.first_reads);
        let mut names = Names::default();
        tree.read_file("src/lib.rs", (&mut resolver, &reading.packages), &mut names);

        assert_eq!(resolver.gathered, 1);
    }
}
