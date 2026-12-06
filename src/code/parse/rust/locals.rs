//! What binds a path's first name in a block or an item, as the facts read
//! it (`facts/imports/reading.rs`): each local scope, a block or an item
//! with generic parameters that binds a name, with what it binds, and the
//! innermost local scope over each path's first step led by a name.
//!
//! A block binds a name by a type it holds as an item, a `use` leaf or an
//! `extern crate` it holds, over the whole block, and any name by a glob
//! `use`; an item binds its generic parameters over the item. A function, a
//! `const`, a `static` or a `macro_rules!` of a block binds no name a path
//! with segments after it leads with. A macro statement's output is not
//! seen. A path led by `::` is read from the crates alone, or in an edition
//! 2015 crate from its root module (`facts/imports/editions.rs`).

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;

use super::imports::Regions;
use super::leads::{Kept, binds};
use super::paths::{End, PathKind, Paths, Spelled};
use super::reading::Reading;
use crate::code::index::{FirstStep, IndexFault, LocalBinding, LocalBound, ReadFrom};
use crate::code::parse::tree_index::TreeIndex;

/// A binding before its scope's place is known: its scope's bytes, its
/// order in the scope, and what it binds.
type Found = (Range<usize>, u8, LocalBound);

/// Add the local scopes of a file, what each binds, and the first steps
/// read from them: `kept` the import of each path of `paths` and then of
/// each `extern crate` of `reading`, `lasts` the last step of each and
/// `steps` the step of each token.
pub(super) fn add(
    (reading, paths, regions): (&Reading<'_>, &Paths, &Regions<'_>),
    kept: &[Option<Kept>],
    lasts: &[Option<usize>],
    steps: &[Option<usize>],
    build: &mut TreeIndex<'_>,
) -> Result<(), IndexFault> {
    let mut found = bindings((reading, paths, regions), lasts);
    found.sort_by_key(|(bytes, order, _)| (bytes.start, Reverse(bytes.end), *order));
    let spans = add_scopes(&found, build)?;
    for (bytes, _, bound) in found {
        let scope = spans.partition_point(|span| span.start < bytes.start);
        let scope = (scope..spans.len()).find(|at| spans.get(*at) == Some(&bytes));
        if let Some(scope) = scope {
            build.add_local_binding(LocalBinding { scope, bound })?;
        }
    }
    add_firsts((reading, &spans), kept, steps, build)
}

/// Add the first step of each of `kept`, the imports of a file whose
/// reading is `reading`, read not from its module first: from the crates
/// where `::` leads it, else from the innermost local scope of `spans`
/// over it. `steps` is the step of each token.
fn add_firsts(
    (reading, spans): (&Reading<'_>, &[Range<usize>]),
    kept: &[Option<Kept>],
    steps: &[Option<usize>],
    build: &mut TreeIndex<'_>,
) -> Result<(), IndexFault> {
    let mut firsts = BTreeMap::new();
    for kept in kept.iter().flatten() {
        let (Some(token), Some(&Some(step))) =
            (reading.tokens.get(kept.first), steps.get(kept.first))
        else {
            continue;
        };
        if let Spelled::Crate | Spelled::Current | Spelled::Parent = Spelled::of(&token.text) {
            continue;
        }
        let leading = kept
            .first
            .checked_sub(1)
            .and_then(|at| reading.tokens.get(at));
        let from = match leading.is_some_and(|token| token.text == "::") {
            true => Some(ReadFrom::Crates),
            false => innermost(spans, build, token.start).map(ReadFrom::Local),
        };
        if let Some(from) = from {
            firsts.insert(step, from);
        }
    }
    for (step, from) in firsts {
        build.add_first_step(FirstStep { step, from })?;
    }
    Ok(())
}

/// What each block and item binds: its own types and generic parameters
/// first, then each `use` leaf and `extern crate` of a block, then each
/// glob `use` of a block. `lasts` is the last step of each path of
/// `paths`, then of each `extern crate` of `reading`.
fn bindings(
    (reading, paths, regions): (&Reading<'_>, &Paths, &Regions<'_>),
    lasts: &[Option<usize>],
) -> Vec<Found> {
    let own = regions.own.iter();
    // clone: each binding's bytes are its own, and the regions keep theirs.
    let own = own.map(|(name, bytes)| (bytes.clone(), 0, LocalBound::Own((*name).to_owned())));
    let mut found: Vec<Found> = own.collect();
    for (named, last) in paths.named.iter().zip(lasts) {
        let (PathKind::InBlock, Some(last)) = (named.kind, *last) else {
            continue;
        };
        let first = reading.tokens.get(named.first);
        let Some(block) = first.and_then(|first| reading.use_block(first.start)) else {
            continue;
        };
        let bound = match (named.end, binds(named, reading, paths)) {
            (End::Glob, _) => (2, LocalBound::Glob { last }),
            (End::Path | End::Alias(_), Some(name)) => {
                let name = name.to_owned();
                (1, LocalBound::Use { name, last })
            }
            (End::Path | End::Alias(_), None) => continue,
        };
        // clone: as above.
        found.push((block.clone(), bound.0, bound.1));
    }
    let crates = reading
        .crates
        .iter()
        .zip(lasts.get(paths.named.len()..).unwrap_or(&[]));
    for (named, last) in crates {
        if let (Some(block), Some(last)) = (&named.block, *last) {
            let name = named.bound.to_owned();
            // clone: as above.
            found.push((block.clone(), 1, LocalBound::Use { name, last }));
        }
    }
    found
}

/// Add a local scope for each distinct bytes of `found`, sorted by their
/// first byte, the outer first: each in the one it stands in. Their
/// bytes, by place.
fn add_scopes(found: &[Found], build: &mut TreeIndex<'_>) -> Result<Vec<Range<usize>>, IndexFault> {
    let mut spans: Vec<Range<usize>> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for (bytes, _, _) in found {
        if spans.last() == Some(bytes) {
            continue;
        }
        while open
            .last()
            .and_then(|at| spans.get(*at))
            .is_some_and(|outer| outer.end < bytes.end || outer.end <= bytes.start)
        {
            open.pop();
        }
        let at = build.add_local_scope(open.last().copied())?;
        open.push(at);
        // clone: the scope's bytes are kept to place the bindings and the
        // first steps.
        spans.push(bytes.clone());
    }
    Ok(spans)
}

/// The innermost local scope over the byte `at`, of those at `spans`.
fn innermost(spans: &[Range<usize>], build: &TreeIndex<'_>, at: usize) -> Option<usize> {
    let after = spans.partition_point(|span| span.start <= at);
    let mut scope = after.checked_sub(1);
    while let Some(place) = scope {
        if spans.get(place).is_some_and(|span| span.contains(&at)) {
            return Some(place);
        }
        scope = build.local_scope_outer(place);
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::code::index::{Before, FileIndex, FileKind, LocalBound, ReadFrom};
    use crate::code::testing;

    fn index(text: &str) -> FileIndex {
        testing::index(FileKind::Rust, text.as_bytes()).unwrap()
    }

    /// The path whose last step is `last` in `index`.
    fn path(index: &FileIndex, last: usize) -> String {
        let mut segments = Vec::new();
        let mut at = Some(last);
        while let Some(step) = at.and_then(|at| index.rust.steps.get(at)) {
            segments.push(step.segment.as_str());
            at = match step.before {
                Before::Start(_) => None,
                Before::Step(before) => Some(before),
            };
        }
        segments.reverse();
        segments.join("::")
    }

    /// Each local scope of `text`, a Rust file: its place, the one it
    /// stands in, and what it binds, in order.
    fn scopes(text: &str) -> Vec<String> {
        let index = index(text);
        let rust = &index.rust;
        let spelled = |scope: usize| {
            let bindings = rust.local_bindings().iter();
            let bindings = bindings.filter(|binding| binding.scope == scope);
            let bound = bindings.map(|binding| match &binding.bound {
                LocalBound::Own(name) => format!("own {name}"),
                LocalBound::Use { name, last } => format!("use {name} {}", path(&index, *last)),
                LocalBound::Glob { last } => format!("glob {}", path(&index, *last)),
            });
            bound.collect::<Vec<_>>().join(", ")
        };
        let scopes = rust.local_scopes().iter().enumerate();
        let scopes = scopes.map(|(scope, outer)| match outer {
            Some(outer) => format!("{scope} in {outer}: {}", spelled(scope)),
            None => format!("{scope}: {}", spelled(scope)),
        });
        scopes.collect()
    }

    /// Each first step of `text` read not from its module first: its
    /// segment, and the local scope it is read from or the crates.
    fn firsts(text: &str) -> Vec<String> {
        let index = index(text);
        let firsts = index.rust.first_steps().iter();
        let firsts = firsts.map(|first| {
            let from = match first.from {
                ReadFrom::Local(scope) => scope.to_string(),
                ReadFrom::Crates => "crates".to_owned(),
            };
            format!("{} from {from}", path(&index, first.step))
        });
        firsts.collect()
    }

    #[test]
    fn a_block_binds_its_types_modules_uses_and_globs_and_no_value() {
        let text = "fn f() {\n\
             struct A; enum B {} union C { c: u8 } trait D {} mod e {} type F = u8;\n\
             fn g() {} const H: u8 = 0; static I: u8 = 0; macro_rules! j { () => {} }\n\
             use crate::k::{L, M as N, *}; extern crate o as p;\n}\n";

        assert_eq!(
            scopes(text),
            ["0: own A, own B, own C, own D, own e, own F, \
                 use L crate::k::L, use N crate::k::M, use p o, glob crate::k"]
        );
    }

    #[test]
    fn an_item_binds_its_type_parameters_over_itself_and_no_lifetime_or_const() {
        let text = "fn f<'a, T, const N: usize>() {}\nstruct S<U>(U);\n";

        assert_eq!(scopes(text), ["0: own T", "1: own U"]);
    }

    #[test]
    fn a_local_scope_stands_in_the_innermost_one_around_it() {
        let text = "fn f<T>() {\n use crate::a;\n { struct B; }\n}\nfn g() { struct C; }\n";

        assert_eq!(
            scopes(text),
            [
                "0: own T",
                "1 in 0: use a crate::a",
                "2 in 1: own B",
                "3: own C"
            ]
        );
    }

    #[test]
    fn a_path_led_by_a_name_is_read_from_the_innermost_local_scope_over_it() {
        let text = "fn f<T>() {\n x::a();\n { struct B; y::b(); }\n}\nfn g() { z::c(); }\n";

        assert_eq!(firsts(text), ["x from 0", "y from 1"]);
    }

    #[test]
    fn a_path_led_by_two_colons_is_read_from_the_crates() {
        let text = "fn f<T>() { ::kit::a(); }\nfn g() { ::kit::b(); }\n";

        assert_eq!(firsts(text), ["kit from crates", "kit from crates"]);
    }
}
