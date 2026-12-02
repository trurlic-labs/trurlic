//! Which decisions a change touched, and how: each anchor judged against
//! the changed paths and the code of both sides.
//!
//! A symbol anchor on a changed file is touched when the code it names
//! differs between the sides: the set hash of its definitions differs, or
//! they are on one side alone. A span hash covers a definition's tokens
//! with comments out, so an edit of a comment, of layout, or of lines
//! between definitions touches no symbol, and code that only moved within
//! its file is untouched. A symbol that cannot be judged is touched with
//! the cause, never left silent: its path a link, a submodule or unmerged
//! on a side, its file unread or of a kind no resolver reads, its spelling
//! out of the grammar, its name on several paths, or no definition of it
//! on either side. A file anchor is touched by any change of its path, and
//! a directory anchor by any changed path under it but the graph's own
//! files. A decision is touched through any of its anchors, and listed in
//! the order of [`Reached::rank`] by its nearest touched anchor, so a
//! symbol it touched leads a file and a directory.

use std::collections::BTreeMap;
use std::ops::Bound;

use crate::code::{Resolution, Sides, Target};
use crate::store::{Anchor, Reach, Reached};

/// How a changed path differs between the two sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    Added,
    Deleted,
    Modified,
}

/// One changed path: how it differs, what keeps its code from being read
/// on a side, and whether it is a file of the graph, which a directory
/// anchor does not reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) edit: Edit,
    pub(crate) unread: Option<Unread>,
    pub(crate) graph: bool,
}

/// Why a changed path's code is read on no side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unread {
    /// It is a symbolic link on a side.
    Link,
    /// It is a submodule on a side.
    Submodule,
    /// The index holds it unmerged.
    Unmerged,
}

/// Why the code a symbol names cannot be judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unjudged {
    /// Its path's code is read on no side.
    Path(Unread),
    /// What it resolves to on the side after, or else before, where its
    /// code cannot be read.
    Resolution(Resolution),
    /// Neither side defines what it names.
    Undefined,
}

/// What a change did to the definitions a symbol names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodeEdit {
    /// Only the side after defines it.
    Added,
    /// Only the side before defines it.
    Removed,
    /// Both define it, with other code.
    Changed,
}

/// How a change touched one anchor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum How {
    /// The code its symbol names.
    Code(CodeEdit),
    /// Its file changed, and its symbol cannot be judged.
    Unjudged(Unjudged),
    /// The file it names.
    File(Edit),
    /// This many changed paths under the directory it names.
    Directory(usize),
}

/// One anchor a change touched, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Touch<'s> {
    pub(crate) anchor: &'s Anchor,
    pub(crate) how: How,
}

/// A decision a change touched: as its nearest touched anchor reaches a
/// changed path, and every anchor it touched, the nearest first.
#[derive(Debug, Clone)]
pub(crate) struct Touched<'s> {
    pub(crate) reached: Reached<'s>,
    pub(crate) touches: Vec<Touch<'s>>,
}

/// Of `candidates`, the decisions with an anchor that reaches a path of
/// `changed`, those the change touched, judged on `sides`, the code of its
/// changed paths that a symbol anchor names, in the order of
/// [`Reached::rank`].
pub(crate) fn touched<'s>(
    candidates: &[Reached<'s>],
    changed: &'s BTreeMap<String, Change>,
    sides: &Sides,
) -> Vec<Touched<'s>> {
    let mut touched: Vec<Touched<'s>> = candidates
        .iter()
        .filter_map(|reached| judged(reached, changed, sides))
        .collect();
    touched.sort_by_key(|touched| touched.reached.rank());
    touched
}

/// `reached` with every anchor the change touched, reached by the nearest
/// of them; `None` when it touched none.
fn judged<'s>(
    reached: &Reached<'s>,
    changed: &'s BTreeMap<String, Change>,
    sides: &Sides,
) -> Option<Touched<'s>> {
    let mut found: Vec<((Reach, &'s str, &'s Anchor), How)> = reached
        .decision
        .anchors
        .iter()
        .filter_map(|anchor| {
            let (how, reach, path) = touch(anchor, changed, sides)?;
            Some(((reach, path, anchor), how))
        })
        .collect();
    found.sort_by_key(|(nearness, _)| *nearness);
    let &((reach, path, anchor), _) = found.first()?;
    let reached = Reached {
        anchor,
        path,
        reach,
        ..*reached
    };
    let touches = found
        .into_iter()
        .map(|((.., anchor), how)| Touch { anchor, how });
    Some(Touched {
        reached,
        touches: touches.collect(),
    })
}

/// How the change touched `anchor`, with the reach and the changed path
/// of the touch: its own path when it changed, else the nearest changed
/// path under it.
fn touch<'s>(
    anchor: &Anchor,
    changed: &'s BTreeMap<String, Change>,
    sides: &Sides,
) -> Option<(How, Reach, &'s str)> {
    let file = anchor.file();
    let from = (Bound::Included(file), Bound::Unbounded);
    let at_or_under = changed
        .range::<str, _>(from)
        .take_while(|(path, _)| path.starts_with(file));
    let mut under = 0;
    let mut nearest: Option<(Reach, &'s str)> = None;
    for (path, change) in at_or_under {
        let Some(reach) = anchor.reach(path) else {
            continue;
        };
        match reach {
            Reach::Symbol => return Some((code_touch(anchor, change, sides)?, reach, path)),
            Reach::File => return Some((How::File(change.edit), reach, path)),
            Reach::Directory { .. } if change.graph => {}
            Reach::Directory { .. } => {
                under += 1;
                let this = (reach, path.as_str());
                nearest = Some(nearest.map_or(this, |other| other.min(this)));
            }
        }
    }
    let (reach, path) = nearest?;
    Some((How::Directory(under), reach, path))
}

/// How `change` of its file touched the code `anchor`'s symbol names on
/// `sides`; `None` when the code is the same on both.
fn code_touch(anchor: &Anchor, change: &Change, sides: &Sides) -> Option<How> {
    if let Some(unread) = change.unread {
        return Some(How::Unjudged(Unjudged::Path(unread)));
    }
    let before = sides.before.resolve(anchor);
    let after = sides.after.resolve(anchor);
    let how = match (judgement(&before), judgement(&after)) {
        (Judgement::Code, Judgement::Code) => {
            return (!before.same_code(&after)).then_some(How::Code(CodeEdit::Changed));
        }
        (Judgement::Code, Judgement::Absent) => How::Code(CodeEdit::Removed),
        (Judgement::Absent, Judgement::Code) => How::Code(CodeEdit::Added),
        (Judgement::Absent, Judgement::Absent) => How::Unjudged(Unjudged::Undefined),
        (Judgement::Code | Judgement::Absent | Judgement::Unread, Judgement::Unread) => {
            How::Unjudged(Unjudged::Resolution(after))
        }
        (Judgement::Unread, Judgement::Code | Judgement::Absent) => {
            How::Unjudged(Unjudged::Resolution(before))
        }
    };
    Some(how)
}

/// What a symbol's resolution on one side says of its code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Judgement {
    /// The definitions it names, whose set hash is their code.
    Code,
    /// Nothing it names is there.
    Absent,
    /// Whether its code is there cannot be read.
    Unread,
}

fn judgement(resolution: &Resolution) -> Judgement {
    match resolution {
        Resolution::Resolved(Target::Symbol(_)) => Judgement::Code,
        Resolution::FileMissing | Resolution::SymbolMissing => Judgement::Absent,
        // A symbol always resolves to definitions or not at all, so a file
        // or a directory is no answer for it; the rest leave its code
        // unread: a directory, a file no resolver or index reads, a
        // spelling out of the grammar, a name of several paths.
        Resolution::Resolved(Target::File | Target::Directory)
        | Resolution::SymbolOnDirectory
        | Resolution::Ambiguous(_)
        | Resolution::NoResolver
        | Resolution::Unindexable(_)
        | Resolution::Malformed(_) => Judgement::Unread,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::code::testing::facts;
    use crate::code::{Entry, Sides};
    use crate::store::testing::{empty_state, sample_decision};
    use crate::store::{Anchor, PROJECT_COMPONENT, ProjectState, Reach};

    use super::*;

    const BEFORE: &str = "fn kept() {\n    1\n}\n\nfn edited() {\n    2\n}\n\nfn gone() {}\n";

    /// `name` of `component`, anchored at each of `anchors`, `file` or
    /// `file::symbol`.
    fn anchored_at(state: &mut ProjectState, name: &str, component: &str, anchors: &[&str]) {
        let mut decision = sample_decision(component);
        decision.anchors = anchors
            .iter()
            .map(|anchor| match anchor.split_once("::") {
                Some((file, symbol)) => Anchor::new(file.into(), Some(symbol.into())),
                None => Anchor::new((*anchor).into(), None),
            })
            .map(Result::unwrap)
            .collect();
        state.decisions.insert(name.into(), decision);
    }

    /// The sides of `src/a.rs` from [`BEFORE`] to `after`.
    fn sides(after: &str) -> Sides {
        Sides {
            before: facts(&[("src/a.rs", BEFORE)], &[]),
            after: facts(&[("src/a.rs", after)], &[]),
        }
    }

    /// What `changed` touched of `state`'s decisions on `sides`: each
    /// decision's name with how each of its anchors was touched.
    fn judged(
        state: &ProjectState,
        changed: &BTreeMap<String, Change>,
        sides: &Sides,
    ) -> Vec<(String, Vec<How>)> {
        let paths: Vec<String> = changed.keys().cloned().collect();
        let candidates = state.decisions_on(&paths);
        touched(&candidates, changed, sides)
            .into_iter()
            .map(|t| {
                let hows = t.touches.into_iter().map(|touch| touch.how).collect();
                (t.reached.name.to_owned(), hows)
            })
            .collect()
    }

    /// A change of `edit`, its code read and no file of the graph.
    fn change(edit: Edit) -> Change {
        Change {
            edit,
            unread: None,
            graph: false,
        }
    }

    fn modified(path: &str) -> BTreeMap<String, Change> {
        BTreeMap::from([(path.to_owned(), change(Edit::Modified))])
    }

    /// An edit inside one function touches its decision alone; a symbol
    /// gone and one new are removed and added.
    #[test]
    fn a_symbol_is_touched_when_its_code_differs_between_the_sides() {
        let mut state = empty_state();
        for name in ["kept", "edited", "gone", "new"] {
            anchored_at(&mut state, name, "store", &[&format!("src/a.rs::{name}")]);
        }
        let after = BEFORE
            .replace("    2", "    2 + 2")
            .replace("fn gone() {}\n", "fn new() {}\n");

        let found = judged(&state, &modified("src/a.rs"), &sides(&after));

        let code = |edit| vec![How::Code(edit)];
        assert_eq!(
            found,
            [
                ("edited".to_owned(), code(CodeEdit::Changed)),
                ("gone".to_owned(), code(CodeEdit::Removed)),
                ("new".to_owned(), code(CodeEdit::Added)),
            ]
        );
    }

    /// A comment, a blank line and a function inserted between two others
    /// change no symbol's code, and code that moved down its file is the
    /// same code: only the file anchor is touched.
    #[test]
    fn comments_layout_and_insertions_between_definitions_touch_no_symbol() {
        let mut state = empty_state();
        anchored_at(&mut state, "kept", "store", &["src/a.rs::kept"]);
        anchored_at(&mut state, "edited", "store", &["src/a.rs::edited"]);
        anchored_at(&mut state, "file", "store", &["src/a.rs"]);
        let after = BEFORE
            .replace("    1\n", "    // one\n\n    1\n")
            .replace("fn edited", "fn inserted() {}\n\nfn edited");
        let after = format!("// moved\n\n{after}");

        let found = judged(&state, &modified("src/a.rs"), &sides(&after));

        assert_eq!(
            found,
            [("file".to_owned(), vec![How::File(Edit::Modified)])]
        );
    }

    /// A symbol on a file of a kind no resolver reads cannot be judged,
    /// so a change of the file touches it, with the cause.
    #[test]
    fn a_symbol_that_cannot_be_judged_is_touched_with_its_cause() {
        let mut state = empty_state();
        anchored_at(&mut state, "blob", "store", &["data.bin::x"]);
        let sides = Sides {
            before: facts(&[], &[("data.bin", Entry::Unindexed)]),
            after: facts(&[], &[("data.bin", Entry::Unindexed)]),
        };

        let found = judged(&state, &modified("data.bin"), &sides);

        let how = How::Unjudged(Unjudged::Resolution(Resolution::NoResolver));
        assert_eq!(found, [("blob".to_owned(), vec![how])]);
    }

    /// A symbol neither side defines, as one a macro expands to, is
    /// touched by a change of its file, with the cause; so is one on a
    /// path read on no side, whatever the code holds.
    #[test]
    fn a_symbol_no_side_defines_or_reads_is_touched_with_its_cause() {
        let mut state = empty_state();
        anchored_at(&mut state, "generated", "store", &["src/a.rs::generated"]);
        anchored_at(&mut state, "kept", "store", &["src/b.rs::kept"]);
        let after = BEFORE.replace("fn gone() {}", "make!(generated, 2);");
        let sides = Sides {
            before: facts(
                &[
                    (
                        "src/a.rs",
                        &BEFORE.replace("fn gone() {}", "make!(generated, 1);"),
                    ),
                    ("src/b.rs", BEFORE),
                ],
                &[],
            ),
            after: facts(&[("src/a.rs", &after), ("src/b.rs", BEFORE)], &[]),
        };
        let mut changed = modified("src/a.rs");
        let link = Change {
            unread: Some(Unread::Link),
            ..change(Edit::Modified)
        };
        changed.insert("src/b.rs".to_owned(), link);

        let found = judged(&state, &changed, &sides);

        assert_eq!(
            found,
            [
                (
                    "generated".to_owned(),
                    vec![How::Unjudged(Unjudged::Undefined)]
                ),
                (
                    "kept".to_owned(),
                    vec![How::Unjudged(Unjudged::Path(Unread::Link))]
                ),
            ]
        );
    }

    /// A file of the graph is reached by an anchor that names it, as any
    /// file is, and by no directory anchor above it.
    #[test]
    fn a_file_of_the_graph_is_reached_by_its_own_anchors_alone() {
        let mut state = empty_state();
        anchored_at(&mut state, "bar", "store", &[".trurlic/project.toml"]);
        anchored_at(&mut state, "graph", "store", &[".trurlic"]);
        let graph = Change {
            graph: true,
            ..change(Edit::Modified)
        };
        let changed = BTreeMap::from([(".trurlic/project.toml".to_owned(), graph)]);
        let none = Sides {
            before: facts(&[], &[]),
            after: facts(&[], &[]),
        };

        let found = judged(&state, &changed, &none);

        assert_eq!(found, [("bar".to_owned(), vec![How::File(Edit::Modified)])]);
    }

    /// A directory anchor counts the changed paths under it, by whole
    /// segments; a sibling of a like name is not under it.
    #[test]
    fn a_directory_is_touched_by_each_changed_path_under_it() {
        let mut state = empty_state();
        anchored_at(&mut state, "src", "store", &["src"]);
        anchored_at(&mut state, "store", "store", &["src/store"]);
        let changed = BTreeMap::from([
            ("src/storage.rs".to_owned(), change(Edit::Added)),
            ("src/store/a.rs".to_owned(), change(Edit::Deleted)),
            ("src/store/b/c.rs".to_owned(), change(Edit::Modified)),
        ]);
        let none = Sides {
            before: facts(&[], &[]),
            after: facts(&[], &[]),
        };

        let found = judged(&state, &changed, &none);

        assert_eq!(
            found,
            [
                ("src".to_owned(), vec![How::Directory(3)]),
                ("store".to_owned(), vec![How::Directory(2)]),
            ]
        );
    }

    /// A decision ranks by its nearest touched anchor, not by its nearest
    /// anchor: an untouched symbol leaves it ranked by its directory, after
    /// a decision whose file was touched; asking first leads either.
    #[test]
    fn a_decision_ranks_by_its_nearest_touched_anchor() {
        let mut state = empty_state();
        anchored_at(&mut state, "a-dir", "store", &["src/a.rs::kept", "src"]);
        anchored_at(&mut state, "b-file", "store", &["src/a.rs"]);
        anchored_at(&mut state, "c-rule", PROJECT_COMPONENT, &["src"]);
        let after = BEFORE.replace("    2", "    3");

        let paths = vec!["src/a.rs".to_owned()];
        let candidates = state.decisions_on(&paths);
        let changed = modified("src/a.rs");
        let sides = sides(&after);
        let found = touched(&candidates, &changed, &sides);

        let ranked: Vec<(&str, Reach)> = found
            .iter()
            .map(|t| (t.reached.name, t.reached.reach))
            .collect();
        let directory = Reach::Directory { levels: 1 };
        assert_eq!(
            ranked,
            [
                ("c-rule", directory),
                ("b-file", Reach::File),
                ("a-dir", directory)
            ]
        );
    }
}
