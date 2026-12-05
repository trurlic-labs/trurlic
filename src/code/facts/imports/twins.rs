//! What a path reads of the module it stands in where several files hold
//! that module, `cfg` twins of which a build holds one: a name its own
//! file holds is read there alone, and one only another file holds is
//! unknown, neither the twin's nor the crates' ([`Resolver::seen`]).

use std::borrow::Cow;

use super::held::Holder;
use super::modules::ModuleKey;
use super::resolver::{Pending, Resolver, StepKey};

impl<'t, 'i> Resolver<'t, 'i> {
    /// The holders of `module` a path at the step `key` reads `segment`
    /// in: all of them where its file is the only one, or none of them, as
    /// a path read from the crate's root module (`editions.rs`); else its
    /// file's, where another file holds `segment` only where its file does
    /// too. `None` where another file alone holds it, which is unknown;
    /// `Err` with what to reach or gather first.
    pub(super) fn seen(
        &self,
        key: StepKey<'i>,
        module: ModuleKey<'i>,
        segment: &'i str,
    ) -> Result<Option<Cow<'t, [Holder<'i>]>>, Pending<'i>> {
        let holders = self.holders_of(module);
        let own = |(file, _): &Holder<'i>| *file == key.0;
        if holders.iter().all(own) || !holders.iter().any(own) {
            return Ok(Some(Cow::Borrowed(holders)));
        }
        let (own, others): (Vec<Holder<'i>>, Vec<Holder<'i>>) =
            holders.iter().partition(|(file, _)| *file == key.0);
        let others_hold = self.holds(&others, segment)?;
        let seen = !others_hold || self.holds(&own, segment)?;
        Ok(seen.then_some(Cow::Owned(own)))
    }

    /// Whether `holders` hold `segment`: define or declare it, bind it by
    /// a `use`, or bring it by a glob into the crate, one that may bring
    /// any name included. `Err` with what to reach or gather first.
    fn holds(&self, holders: &[Holder<'i>], segment: &'i str) -> Result<bool, Pending<'i>> {
        let names = &self.names;
        let held = holders.iter().any(|&(file, scope)| {
            let key = (file, scope, segment);
            names.defined.contains_key(&key)
                || names.bound.contains_key(&key)
                || names.bound_by_name.contains_key(&key)
        });
        if held {
            return Ok(true);
        }
        let (targets, opaque) = self.targets(self.globs_of(holders), segment)?;
        Ok(opaque || !targets.is_empty())
    }
}
