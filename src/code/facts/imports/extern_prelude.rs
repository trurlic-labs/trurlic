//! What a path's first name reads in the crates, the last place a reading
//! of names reads it in ([`Resolver::crates`]): the extern prelude, as
//! rustc names the crates a path may lead with.
//!
//! A name an `extern crate` at the target's root binds is that crate, and
//! `extern crate self`'s the root. The name a crate's code spells its
//! package's library by is that library, unknown where the walk reads no
//! root of it (`crates/targets.rs`); any other name leads out of the
//! crate, which `rules/names.rs` reads against the package's manifest.

use super::modules::ModuleKey;
use super::resolver::{Advance, At, Naming, Position, Reader, Resolver, StepKey};
use crate::code::facts::modules::ModulePath;

impl<'i> Resolver<'_, 'i> {
    /// Whether a crate goes by `name` for the code of `file`
    /// (`crates/packages.rs`).
    pub(super) fn goes_by(&self, file: &str, name: &str) -> bool {
        let dir = self.places.get(file).and_then(|place| place.crate_dir);
        match self.reader {
            Reader::Names(packages) => packages.goes_by(dir, name),
            // An edge reads no name a crate goes by.
            Reader::Edges => false,
        }
    }

    /// What `segment`, a name no scope of the step `key` in `module`
    /// binds, names in the crates: what an `extern crate` at the root of
    /// its target binds it to ([`Resolver::prelude`]); else the library
    /// of its crate where it is the name its code spells that library by,
    /// unknown where the walk reads no root of that library; any
    /// other name out of the crate.
    pub(super) fn crates(
        &self,
        key: StepKey<'i>,
        module: Option<ModuleKey<'i>>,
        segment: &'i str,
    ) -> Advance<'i> {
        if let Some(bound) = self.prelude(key, module, segment) {
            return bound;
        }
        let dir = self.places.get(key.0).and_then(|place| place.crate_dir);
        let library = match (self.reader, dir) {
            (Reader::Names(packages), Some(dir)) => packages.library(dir),
            // A file of no crate has no library, and an edge reads no
            // crate.
            (Reader::Names(_), None) | (Reader::Edges, _) => None,
        };
        let read = |root: &ModuleKey<'i>| self.modules.holders.contains_key(root);
        Advance::Known(match library {
            Some((name, root)) if name == segment => {
                match root.map(|root| (root, ModulePath::ROOT)).filter(read) {
                    Some(root) => At {
                        position: Position::Module(root),
                        naming: Naming::Open,
                    },
                    None => At::NOWHERE,
                }
            }
            Some(_) | None => At {
                position: Position::Unresolved,
                naming: Naming::Outward(segment),
            },
        })
    }

    /// What `segment` reaches where an `extern crate` at the root of the
    /// target of `module` binds it, the step `key` in it, which rustc adds
    /// to every module of the target: what that `extern crate` names. A
    /// path in no one module is unknown where such a root of its crate
    /// may bind it. `None` where none does, and for the `extern crate`'s
    /// own name.
    fn prelude(
        &self,
        key: StepKey<'i>,
        module: Option<ModuleKey<'i>>,
        segment: &'i str,
    ) -> Option<Advance<'i>> {
        let Some((root, _)) = module else {
            let dir = self.places.get(key.0).and_then(|place| place.crate_dir);
            let bound = match (self.reader, dir) {
                (Reader::Names(packages), Some(dir)) => packages.in_prelude(dir, segment),
                // A file of no crate is no target's, and an edge reads no
                // crate.
                (Reader::Names(_), None) | (Reader::Edges, _) => false,
            };
            return bound.then_some(Advance::Known(At::NOWHERE));
        };
        let lasts = self.names.extern_crates.get(&(root, segment))?;
        let mut lasts = lasts.iter().filter(|&&last| (root, last) != key);
        let binding = (root, *lasts.next()?);
        if lasts.next().is_some() {
            return Some(Advance::Known(At::NOWHERE));
        }
        let Some(bound) = self.reached.get(&binding) else {
            let cycle = At::NOWHERE;
            return Some(Advance::Needs {
                step: binding,
                cycle,
            });
        };
        Some(Advance::Known(*bound))
    }
}
