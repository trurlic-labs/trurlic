//! The macros a Rust file invokes by name alone (`index::Invocation`),
//! with what of them its own `macro_rules!` shadow by textual scope,
//! which within one file is read exactly.
//!
//! A `macro_rules!` is in scope from its end to the end of the block or
//! inline module it stands in, the modules declared after it in there
//! included; an inline module that `#[macro_use]` marks carries its macros
//! on to the end of the scope it stands in. An invocation in scope of the
//! file's own macro of its name names that macro, so the index holds it
//! not; any other names a macro another file may define. A definition in
//! test code is in scope of test code alone, as a build without test code
//! holds none of it.

use std::collections::BTreeMap;
use std::ops::Range;

use super::imports::Regions;
use super::paths::{Paths, Spelled};
use super::reading::Reading;
use crate::code::index::{IndexFault, Invocation, Role};
use crate::code::parse::tree_index::TreeIndex;

/// A `macro_rules!` of the file: its name, its role, and the bytes it is
/// in scope over, from its end to the end of its textual scope.
pub(super) struct OwnMacro<'t> {
    pub(super) name: &'t str,
    pub(super) role: Role,
    pub(super) scope: Range<usize>,
}

/// Add to `build` each macro `paths`, those of `reading`, invoke by name
/// alone that no own macro of `regions` shadows, by name and the role
/// `regions` give its bytes, at the line of the first such invocation. A
/// metavariable names none. One sweep in the order of the file, the own
/// macros entering and leaving scope as it passes their bounds.
pub(super) fn add(
    reading: &Reading<'_>,
    paths: &Paths,
    regions: &Regions<'_>,
    build: &mut TreeIndex<'_>,
) -> Result<(), IndexFault> {
    let mut bounds: Vec<(usize, isize, &str, Role)> = Vec::new();
    for own in &regions.macros {
        bounds.push((own.scope.start, 1, own.name, own.role));
        bounds.push((own.scope.end, -1, own.name, own.role));
    }
    bounds.sort_unstable_by_key(|(at, ..)| *at);
    let mut bounds = bounds.into_iter().peekable();
    let mut in_scope: BTreeMap<(&str, Role), isize> = BTreeMap::new();
    let mut first: BTreeMap<(&str, Role), usize> = BTreeMap::new();
    let tokens = paths
        .invoked
        .iter()
        .filter_map(|at| reading.tokens.get(*at));
    for token in tokens {
        while let Some((_, change, name, role)) = bounds.next_if(|(at, ..)| *at <= token.start) {
            *in_scope.entry((name, role)).or_default() += change;
        }
        let name = token.text.as_ref();
        let role = regions.role_at(token.start);
        let seen = |by: Role| in_scope.get(&(name, by)).is_some_and(|count| *count > 0);
        let shadowed = seen(Role::Code) || (role == Role::Test && seen(Role::Test));
        let named = matches!(Spelled::of(name), Spelled::Name(_)) && !name.starts_with('$');
        if named && !shadowed {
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

#[cfg(test)]
mod tests {
    use crate::code::index::FileKind;
    use crate::code::testing;

    /// Each macro `text`, a Rust file, invokes by name alone, as its
    /// index holds it: its name, line and role.
    fn invocations(text: &str) -> Vec<String> {
        let index = testing::index(FileKind::Rust, text.as_bytes()).unwrap();
        let invocations = index.rust.invocations.iter();
        let spelled = invocations.map(|i| format!("{} {} {:?}", i.name, i.line, i.role));
        spelled.collect()
    }

    #[test]
    fn each_macro_invoked_by_name_alone_is_held_once_a_name_and_role_at_its_first_unshadowed_line()
    {
        let text = "fn f() {\n\
             \x20   vec![1];\n\
             \x20   crate::m::g!();\n\
             \x20   vec![2];\n\
             \x20   format!(\"{}\", x!());\n\
             \x20   a != b;\n\
             \x20   mm!();\n\
             }\n\
             macro_rules! mm { ($m:ident) => { inner!(); $m!() }; }\n\
             fn g() { mm!(); }\n\
             #[cfg(test)]\n\
             mod tests { fn t() { vec![3]; } }\n";

        assert_eq!(
            invocations(text),
            [
                "format 5 Code",
                "inner 9 Code",
                "mm 7 Code",
                "vec 2 Code",
                "vec 12 Test",
                "x 5 Code",
            ]
        );
    }

    #[test]
    fn a_files_own_macro_shadows_only_the_invocations_its_textual_scope_reaches() {
        let text = "mod inner {\n\
             \x20   macro_rules! hidden { () => {}; }\n\
             }\n\
             #[macro_use]\n\
             mod carried {\n\
             \x20   macro_rules! out { () => {}; }\n\
             }\n\
             fn f() {\n\
             \x20   { macro_rules! local { () => {}; } local!(); }\n\
             \x20   local!();\n\
             \x20   hidden!();\n\
             \x20   out!();\n\
             }\n\
             #[cfg(test)]\n\
             macro_rules! tested { () => {}; }\n\
             fn g() { tested!(); }\n\
             #[cfg(test)]\n\
             mod tests { fn t() { tested!(); } }\n";

        assert_eq!(
            invocations(text),
            ["hidden 11 Code", "local 10 Code", "tested 16 Code"]
        );
    }
}
