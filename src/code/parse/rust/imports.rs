//! A Rust file's imports (`index::Import`): the paths its reading names
//! ([`Reading::paths`]) that a rule or an edge reads, each with the role of
//! the bytes it stands in, added to its index after the walk of its items,
//! with what binds their first names in its blocks (`locals.rs`), and the
//! macros it invokes by name alone (`index::Invocation`). Which path is an
//! import, of what kind and lead, is `leads.rs`'s.
//!
//! Each path is a chain of steps, each token's step added once: a list's
//! prefix is one chain for all its entries.

use std::collections::BTreeMap;
use std::ops::Range;

use super::leads::{Kept, Setting};
use super::locals;
use super::paths::{Paths, Spelled};
use super::reading::Reading;
use crate::code::index::{
    Before, DefinitionKind, Import, IndexFault, Invocation, PathStep, Role, ScopeId, Segment,
};
use crate::code::parse::tree_index::TreeIndex;

/// What the walk of a file's items finds of where its bytes stand.
#[derive(Default)]
pub(super) struct Regions<'t> {
    /// The bytes of each item that is test code where what holds it is
    /// not, so none is inside another.
    tests: Vec<Range<usize>>,
    /// The scope of each inline module, by the first byte of its `mod`
    /// item.
    pub(super) modules: BTreeMap<usize, ScopeId>,
    /// Each name an item that stands in a block, or a generic parameter
    /// of an item, binds, with the bytes it binds it over.
    pub(super) bound: Vec<(&'t str, Range<usize>)>,
    /// Those of `bound` a type of a block or a generic parameter binds,
    /// the file's own.
    pub(super) own: Vec<(&'t str, Range<usize>)>,
}

impl<'t> Regions<'t> {
    /// Note `name`, which an item in a block or a generic parameter binds
    /// over `bytes`.
    pub(super) fn add_bound(&mut self, name: &'t str, bytes: Range<usize>) {
        self.bound.push((name, bytes));
    }

    /// Note `name`, which a type of a block or a generic parameter binds
    /// over `bytes` as the file's own.
    pub(super) fn add_own(&mut self, name: &'t str, bytes: Range<usize>) {
        self.own.push((name, bytes));
    }

    /// Note `bytes`, an item that is test code where what holds it is not.
    pub(super) fn add_test(&mut self, bytes: Range<usize>) {
        self.tests.push(bytes);
    }

    /// Note `scope`, of the inline module whose `mod` item starts at byte
    /// `start`.
    pub(super) fn add_module(&mut self, start: usize, scope: ScopeId) {
        self.modules.insert(start, scope);
    }

    /// The role of the byte `at`, once the test items are sorted by their
    /// first byte ([`Regions::sorted`]).
    pub(super) fn role_at(&self, at: usize) -> Role {
        let after = self.tests.partition_point(|bytes| bytes.start <= at);
        let holder = after
            .checked_sub(1)
            .and_then(|holder| self.tests.get(holder));
        match holder.is_some_and(|bytes| at < bytes.end) {
            true => Role::Test,
            false => Role::Code,
        }
    }

    /// These regions, their test items sorted by their first byte.
    fn sorted(mut self) -> Self {
        self.tests.sort_unstable_by_key(|bytes| bytes.start);
        self
    }
}

/// Add to `build` the imports `reading`, the reading of its file, names,
/// with `regions`, what the walk found of the file's bytes: each step of
/// their paths once, then each import in the order of the file's paths,
/// its `extern crate`s last.
pub(super) fn add<'t>(
    reading: &Reading<'t>,
    regions: Regions<'t>,
    build: &mut TreeIndex<'_>,
) -> Result<(), IndexFault> {
    let paths = reading.paths();
    let regions = regions.sorted();
    let kept = Setting::of(reading, &paths, &regions, build).imports();
    let mut steps: Vec<Option<usize>> = vec![None; reading.tokens.len()];
    let mut lasts = Vec::with_capacity(kept.len());
    for kept in &kept {
        lasts.push(match kept {
            Some(kept) => Some(add_steps(kept, (reading, &paths), &mut steps, build)?),
            None => None,
        });
    }
    let mut order: Vec<(&Kept, usize)> = kept
        .iter()
        .zip(&lasts)
        .filter_map(|(kept, last)| Some((kept.as_ref()?, (*last)?)))
        .collect();
    // An `extern crate` among the paths, in the order of the file.
    order.sort_by_key(|(kept, _)| kept.first);
    for (kept, last) in order {
        let at = reading.tokens.get(kept.last).map_or(0, |token| token.start);
        build.add_import(Import {
            last,
            line: build.line(at),
            role: kept.role,
            // clone: the kept path is read again for its first step.
            kind: kept.kind.clone(),
            lead: kept.lead,
        })?;
    }
    add_invocations(reading, &paths, &regions, build)?;
    locals::add((reading, &paths, &regions), &kept, &lasts, &steps, build)
}

/// Add to `build` each macro `paths`, those of `reading`, invoke by name
/// alone, by name and the role `regions` give its bytes, at the line of
/// its first invocation. A metavariable names none. A `macro_rules!` of
/// the file's own that the invocation sees makes it none: one outside
/// test code is seen by all the file's code, one in test code by test
/// code alone.
fn add_invocations(
    reading: &Reading<'_>,
    paths: &Paths,
    regions: &Regions<'_>,
    build: &mut TreeIndex<'_>,
) -> Result<(), IndexFault> {
    let mut defined: BTreeMap<&str, Role> = BTreeMap::new();
    for definition in build.definitions() {
        let scope = build.scopes.get(definition.scope);
        let name = scope.map(|scope| scope.name.as_slice());
        if let (DefinitionKind::Macro, Some([Segment::Name(name)])) = (definition.kind, name) {
            let role = defined.entry(name).or_insert(definition.role);
            *role = (*role).min(definition.role);
        }
    }
    let mut first: BTreeMap<(&str, Role), usize> = BTreeMap::new();
    for token in paths
        .invoked
        .iter()
        .filter_map(|at| reading.tokens.get(*at))
    {
        let name = token.text.as_ref();
        let role = regions.role_at(token.start);
        let named = matches!(Spelled::of(name), Spelled::Name(_)) && !name.starts_with('$');
        if named && defined.get(name).is_none_or(|defined| *defined > role) {
            first.entry((name, role)).or_insert(token.start);
        }
    }
    for ((name, role), start) in first {
        let line = build.line(start);
        build.add_invocation(Invocation {
            name: name.to_owned(),
            line,
            role,
        })?;
    }
    Ok(())
}

/// Add each step of `kept`'s path that `steps`, the step of each token
/// added so far, does not hold, root first; the step of its last segment.
fn add_steps(
    kept: &Kept,
    (reading, paths): (&Reading<'_>, &Paths),
    steps: &mut [Option<usize>],
    build: &mut TreeIndex<'_>,
) -> Result<usize, IndexFault> {
    let added = |token: usize, steps: &[Option<usize>]| steps.get(token).copied().flatten();
    if let Some(step) = added(kept.last, steps) {
        return Ok(step);
    }
    let mut above = None;
    let mut unadded = Vec::new();
    let mut at = paths.before(kept.last);
    while let Some(token) = at {
        if let Some(step) = added(token, steps) {
            above = Some(step);
            break;
        }
        unadded.push(token);
        at = paths.before(token);
    }
    let mut add = |token: usize, above: Option<usize>| {
        let segment = reading.tokens.get(token).map_or("", |token| &token.text);
        let segment = kept.root.filter(|_| token == kept.first).unwrap_or(segment);
        let before = match above {
            None => Before::Start(kept.module),
            Some(step) => Before::Step(step),
        };
        let step = build.add_step(PathStep {
            before,
            segment: segment.to_owned(),
        })?;
        if let Some(slot) = steps.get_mut(token) {
            *slot = Some(step);
        }
        Ok(step)
    };
    for token in unadded.into_iter().rev() {
        above = Some(add(token, above)?);
    }
    add(kept.last, above)
}

#[cfg(test)]
mod tests {
    use crate::code::index::{Before, Binds, FileKind, ImportKind, Lead, Scopes};
    use crate::code::testing;

    /// Each import of `text`, a Rust file: its path, its kind and what it
    /// binds, the inline module it stands in, and its role.
    fn imports(text: &str) -> Vec<String> {
        let index = testing::index(FileKind::Rust, text.as_bytes()).unwrap();
        let steps = &index.rust.steps;
        index
            .rust
            .imports
            .iter()
            .map(|import| {
                let mut segments = Vec::new();
                let mut at = Some(import.last);
                let mut module = None;
                while let Some(step) = at.and_then(|at| steps.get(at)) {
                    segments.push(step.segment.as_str());
                    at = match step.before {
                        Before::Start(scope) => {
                            module = scope;
                            None
                        }
                        Before::Step(before) => Some(before),
                    };
                }
                segments.reverse();
                let binds = |binds: &Binds| match binds {
                    Binds::Last => String::new(),
                    Binds::Alias(name) => format!(" as {name}"),
                    Binds::Nothing => " as nothing".to_owned(),
                    Binds::Glob => " glob".to_owned(),
                };
                let kind = match &import.kind {
                    ImportKind::Code => "code".to_owned(),
                    ImportKind::Use(bound) => format!("use{}", binds(bound)),
                    ImportKind::Reexport(bound) => format!("reexport{}", binds(bound)),
                    ImportKind::ExternCrate(bound) => format!("extern crate{}", binds(bound)),
                };
                let kind = match import.lead {
                    Lead::Crate => kind,
                    Lead::Unresolvable => format!("{kind} unresolvable"),
                    Lead::Name => format!("{kind} by name"),
                };
                let module = module.map_or(String::new(), |scope| {
                    format!(" in {}", testing::path(Scopes(&index.scopes), scope))
                });
                let path = segments.join("::");
                format!("{path} {kind}{module} {:?}", import.role)
            })
            .collect()
    }

    #[test]
    fn each_path_its_code_writes_is_an_import_with_its_kind_module_and_role() {
        let text = "mod child;\n\
             mod inline { use super::child::A; fn f() { super::super::x(); } }\n\
             use crate::store as s;\n\
             use std::fmt;\n\
             use child::{self, B};\n\
             pub use crate::model::{C as D, *};\n\
             pub(crate) use self::child::E as _;\n\
             fn g() { s::x(); child::f(); crate::a::b(); fmt::write(); x::y(); child; }\n\
             #[serde(with = \"crate::serde::with\")]\n\
             struct S;\n\
             macro_rules! m { () => { $crate::macros::inner() } }\n\
             /// crate::doc::comment\n\
             #[cfg(test)]\n\
             mod tests { use super::*; }\n\
             #[test]\n\
             fn t() { crate::only::test(); }\n\
             pub(crate) use {crate::braced::X as Y};\n\
             fn k(v: u8) { v as crate::cast::T; m!(crate::gen::x()); }\n\
             keep! { pub(crate) use crate::kept::K; }\n";

        assert_eq!(
            imports(text),
            [
                "super::child::A use in inline Code",
                "super::super::x code in inline Code",
                "crate::store use as s Code",
                "std::fmt use by name Code",
                "child use Code",
                "child::B use Code",
                "crate::model::C reexport as D Code",
                "crate::model reexport glob Code",
                "self::child::E reexport as nothing Code",
                "s::x code by name Code",
                "child::f code Code",
                "crate::a::b code Code",
                "fmt::write code by name Code",
                "x::y code by name Code",
                "crate::serde::with code Code",
                "$crate::macros::inner code Code",
                "super use glob in tests Test",
                "crate::only::test code Test",
                "crate::braced::X reexport as Y Code",
                "crate::cast::T code Code",
                "crate::gen::x code Code",
                "crate::kept::K reexport as nothing Code",
            ]
        );
    }

    #[test]
    fn a_path_led_by_a_child_modules_name_where_it_may_be_bound_anew_is_unresolvable() {
        let text = "mod x;\nmod y;\nuse y::*;\n\
             fn a<x: G>() { x::g(); }\n\
             struct S<x>(x);\nimpl<x> S<x> { fn b() { x::g(); } }\n\
             fn c() { extern crate core as x; x::g(); }\n\
             fn d() { vec![{ mod x {} x::g() }]; }\n\
             fn e() { m!(); { x::g(); } }\n\
             fn f() { use crate::y::x; x(); x::g(); }\n\
             fn h() { mod x { pub fn g() {} } x::g(); }\n\
             fn k() { mod z {} x::g(); }\n\
             fn l<'x>() { let v = m!(); x::g(); }\n\
             fn n() { { use crate::y; } x::g(); m!(); }\n";

        assert_eq!(
            imports(text),
            [
                "y use glob Code",
                "x::g code unresolvable Code",
                "x::g code unresolvable Code",
                "core extern crate as nothing by name Code",
                "x::g code unresolvable Code",
                "x::g code unresolvable Code",
                "x::g code unresolvable Code",
                "crate::y::x use as nothing Code",
                "x::g code unresolvable Code",
                "x::g code unresolvable Code",
                "x::g code Code",
                "x::g code Code",
                "crate::y use as nothing Code",
                "x::g code unresolvable Code",
            ]
        );
    }

    #[test]
    fn each_macro_invoked_by_name_alone_is_held_once_a_name_and_role_at_its_first_line() {
        let text = "fn f() {\n\
             \x20   vec![1];\n\
             \x20   crate::m::g!();\n\
             \x20   vec![2];\n\
             \x20   format!(\"{}\", x!());\n\
             \x20   a != b;\n\
             \x20   own!();\n\
             \x20   tested!();\n\
             }\n\
             macro_rules! own { ($m:ident) => { inner!(); $m!() }; }\n\
             #[cfg(test)]\n\
             mod tests { fn t() { vec![3]; tested!(); own!(); } macro_rules! tested { () => {}; } }\n";
        let index = testing::index(FileKind::Rust, text.as_bytes()).unwrap();
        let invocations: Vec<String> = index
            .rust
            .invocations
            .iter()
            .map(|i| format!("{} {} {:?}", i.name, i.line, i.role))
            .collect();

        assert_eq!(
            invocations,
            [
                "format 5 Code",
                "inner 10 Code",
                "tested 8 Code",
                "vec 2 Code",
                "vec 12 Test",
                "x 5 Code",
            ]
        );
    }

    #[test]
    fn a_path_through_a_macros_metavariable_is_an_import_of_it() {
        let text = "macro_rules! m { ($m:ident) => { crate::$m::g(); }; }\n";

        assert_eq!(imports(text), ["crate::$m::g code Code"]);
    }

    #[test]
    fn a_file_test_code_whole_by_its_inner_attribute_imports_as_test_code() {
        let text = "#![cfg(test)]\nuse crate::a::b;\nfn f() { crate::c::d(); }\n";

        assert_eq!(
            imports(text),
            ["crate::a::b use Test", "crate::c::d code Test"]
        );
    }

    #[test]
    fn a_path_led_by_any_other_name_std_core_and_alloc_included_is_an_import_by_name() {
        let text = "mod m;\nuse std::fmt;\nuse serde::Serialize;\n\
             fn f() { fmt::x(); m::y(); Vec::new(); core::c(); alloc::d(); }\n";

        assert_eq!(
            imports(text),
            [
                "std::fmt use by name Code",
                "serde::Serialize use by name Code",
                "fmt::x code by name Code",
                "m::y code Code",
                "Vec::new code by name Code",
                "core::c code by name Code",
                "alloc::d code by name Code",
            ]
        );
    }

    #[test]
    fn a_path_led_by_self_the_type_or_a_metavariable_is_no_import() {
        let text = "fn f() { Self::e(); }\nmacro_rules! n { ($x:ident) => { $x::y() }; }\n";

        assert_eq!(imports(text), [""; 0]);
    }

    #[test]
    fn a_path_led_by_a_name_in_test_code_is_no_import() {
        let text = "#[test]\nfn t() { tokio::x(); crate::a::b(); }\n";

        assert_eq!(imports(text), ["crate::a::b code Test"]);
    }

    #[test]
    fn an_import_is_at_the_line_of_its_last_segment() {
        let text = "fn f() {\n serde_json::\n a();\n crate::\n b();\n}\n";
        let index = testing::index(FileKind::Rust, text.as_bytes()).unwrap();
        let lines: Vec<usize> = index.rust.imports.iter().map(|i| i.line).collect();

        assert_eq!(lines, [3, 5]);
    }

    #[test]
    fn an_extern_crate_is_an_import_of_its_name_marked_as_one_that_binds_it_or_its_alias() {
        let text = "extern crate kit;\nextern crate kit as k;\n\
             extern crate core;\nfn f() { extern crate tool; }\n";

        assert_eq!(
            imports(text),
            [
                "kit extern crate by name Code",
                "kit extern crate as k by name Code",
                "core extern crate by name Code",
                "tool extern crate as nothing by name Code",
            ]
        );
    }

    #[test]
    fn extern_crate_self_is_an_extern_crate_of_crate_that_binds_its_alias() {
        let text = "extern crate self as me;\n";

        assert_eq!(imports(text), ["crate extern crate as me Code"]);
    }

    #[test]
    fn imports_are_in_the_order_of_the_file_an_extern_crate_among_the_paths() {
        let text = "use crate::a;\nextern crate kit;\nuse crate::b;\n";

        assert_eq!(
            imports(text),
            [
                "crate::a use Code",
                "kit extern crate by name Code",
                "crate::b use Code"
            ]
        );
    }
}
