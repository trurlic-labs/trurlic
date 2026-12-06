//! What the globs of a module or of a block bring a first segment, as the
//! reading of names reads them (`reading.rs`): what a glob into each
//! module brings gathered once, then the one module of them that holds
//! the segment as a module, a type or a binding of either.

use std::collections::BTreeSet;

use super::held::Holder;
use super::modules::ModuleKey;
use super::resolver::{Advance, At, Brought, Naming, Pending, Position, Reader, Resolver, StepKey};

/// The crates of the sysroot a path may lead with, which a glob led by
/// one brings no name a rule reads from.
const SYSROOT: [&str; 3] = ["std", "core", "alloc"];

impl<'i> Resolver<'_, 'i> {
    /// What `segment`, the first of a path at the step `key`, reaches
    /// through the globs whose last steps are `globs`: the one module of
    /// their targets that holds it as a module, a type or a binding of
    /// either, unknown for two or where one may bring any name and none
    /// holds it. `None` where none brings it, and for the first
    /// name of a `use` that a crate goes by, which rustc refuses where a
    /// glob brings it too.
    pub(super) fn through_globs(
        &self,
        key: StepKey<'i>,
        globs: impl IntoIterator<Item = StepKey<'i>>,
        segment: &'i str,
    ) -> Option<Advance<'i>> {
        if self.names.use_firsts.contains(&key) && self.goes_by(key.0, segment) {
            return None;
        }
        let (targets, opaque) = match self.targets(globs, segment) {
            Ok(targets) => targets,
            Err(pending) => return Some(pending.into()),
        };
        let mut found = None;
        for target in targets {
            match self.own(key, (target, self.holders_of(target)), segment) {
                Some(Advance::Known(_)) if found.is_some() => {
                    return Some(Advance::Known(At::NOWHERE));
                }
                Some(Advance::Known(at)) => found = Some(at),
                pending @ Some(Advance::Needs { .. } | Advance::Brought(_)) => return pending,
                // A function, a `const`, a `static` or a macro brings no
                // name a path leads with.
                None => {}
            }
        }
        match (found, opaque) {
            (Some(at), _) => Some(Advance::Known(at)),
            (None, true) => Some(Advance::Known(At::NOWHERE)),
            (None, false) => None,
        }
    }

    /// The targets of the globs whose last steps are `globs` that bring
    /// `segment`, and whether one may bring any name; `Err` with what to
    /// reach or gather first.
    pub(super) fn targets(
        &self,
        globs: impl IntoIterator<Item = StepKey<'i>>,
        segment: &str,
    ) -> Result<(BTreeSet<ModuleKey<'i>>, bool), Pending<'i>> {
        let mut targets = BTreeSet::new();
        let mut opaque = false;
        for step in globs {
            let target = self.reached.get(&step).ok_or(Pending::Step(step))?;
            let target = match target.position {
                Position::Module(target) | Position::ModuleOrItem { child: target, .. } => target,
                // An enum's variants, which a glob of an item brings, lead
                // no path.
                Position::Item { .. } => continue,
                // What a glob out of the crate brings is of a crate its own
                // path names.
                Position::Unresolved => {
                    opaque |= match target.naming {
                        Naming::Outward(_) => false,
                        Naming::Open | Naming::File(_) | Naming::OneOf(_) | Naming::Unknown => true,
                    };
                    continue;
                }
            };
            let brought = self.brought.get(&target).ok_or(Pending::Gather(target))?;
            opaque |= brought.opaque;
            if brought.names.contains(segment) {
                targets.insert(target);
            }
        }
        Ok((targets, opaque))
    }

    /// The last step of each glob `use` into the crate of `holders`.
    pub(super) fn globs_of(&self, holders: &[Holder<'i>]) -> Vec<StepKey<'i>> {
        let globs = holders.iter().flat_map(|holder| {
            let lasts = self.names.globs.get(holder).into_iter().flatten();
            lasts.map(|&last| (holder.0, last))
        });
        globs.collect()
    }

    /// What a glob into `target` brings: each name it holds as a module, a
    /// type or a binding, and whether a file of it may bind any name.
    pub(super) fn gather(&self, target: ModuleKey<'i>) -> Brought<'i> {
        let names = &self.names;
        let (root, path) = target;
        let mut brought = Brought::default();
        for (name, child) in self.paths.children(path) {
            if self.modules.holders.contains_key(&(root, child)) {
                brought.names.insert(name);
            }
        }
        for &(file, scope) in self.holders_of(target) {
            let from = (file, scope, "");
            let held = |&(at, own, _): &(&str, _, &str)| at == file && own == scope;
            let types = names.types.range(from..).take_while(|key| held(key));
            let bound = names.bound.range(from..).map(|(key, _)| key);
            let by_name = names.bound_by_name.range(from..).map(|(key, _)| key);
            let bound = bound.take_while(|key| held(key));
            let by_name = by_name.take_while(|key| held(key));
            brought
                .names
                .extend(types.chain(bound).chain(by_name).map(|&(_, _, name)| name));
            brought.opaque |=
                names.opaque.contains(&(file, scope)) || self.globs_any((file, scope));
        }
        brought
    }

    /// Whether a glob `use` of `holder` led by a name may bring any name:
    /// one led by a name other than a sysroot crate's, or by one a judged
    /// dependency of its crate is keyed as.
    fn globs_any(&self, (file, scope): Holder<'i>) -> bool {
        let leads = self.names.globbed_by_name.get(&(file, scope));
        let dir = self.places.get(file).and_then(|place| place.crate_dir);
        let keyed = |lead: &str| match (self.reader, dir) {
            (Reader::Names(packages), Some(dir)) => packages.is_keyed(dir, lead),
            // A file of no crate has no dependency, and an edge reads no
            // glob led by a name.
            (Reader::Names(_), None) | (Reader::Edges, _) => false,
        };
        leads
            .into_iter()
            .flatten()
            .any(|lead| !SYSROOT.contains(lead) || keyed(lead))
    }
}
