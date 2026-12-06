//! Which decisions a change touched, and how: each anchor judged against
//! the changed paths and the code of both sides.
//!
//! A symbol anchor on a changed file is touched when the code it names
//! differs between the sides: the set hash of its definitions differs, or
//! they are on one side alone. A symbol that names the definitions of
//! another path on each side is replaced, with both paths, whether its
//! definitions went and it now names a path it only ends, or a definition
//! of its whole path came and outranks the path it ended: what it names
//! now is other code than it was written for. A span hash covers a
//! definition's tokens with comments out, so an edit of a comment, of
//! layout, or of lines between definitions touches no symbol, and code that
//! only moved within its file is untouched. A symbol that cannot be judged
//! is touched with the cause, never left silent: its path a link, a
//! submodule or unmerged on a side, its file unread or of a kind no
//! resolver reads, its spelling out of the grammar, its name on several
//! paths, or no definition of it on either side. A file anchor is touched
//! by any change of its path, and a directory anchor by any changed path
//! under it but the graph's own files. The test a decision's proof names,
//! the governing proof's and a revision's, is judged as a symbol anchor is,
//! so a change to the code that holds a decision lists it with its proof
//! marked. A changed path that is a submodule on a side, whose files no
//! side reads, reaches every anchor and test at or under it, each unjudged
//! with that cause.
//!
//! A decision is touched through any of its anchors and listed in the
//! order of [`Reached::rank`] by its nearest touched anchor. One whose code
//! the change touched, a symbol's or a proof's, judged or not, is touched;
//! one reached through file and directory anchors alone is nearby, as any
//! edit of a file or below a directory reaches it. A decision the change
//! itself recorded is neither: the change wrote it for this code.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use crate::code::{Resolution, Sides, Target};
use crate::store::{Anchor, Decision, ProjectState, Proof, Reach, Reached};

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CodeEdit {
    /// Only the side after defines it.
    Added,
    /// Only the side before defines it.
    Removed,
    /// Each side defines it, as the definitions of another path: `was` on
    /// the side before and `now` on the side after, each spelled whole.
    Replaced { was: String, now: String },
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

/// One anchor a change touched, and how: one of the decision's anchors,
/// or the test its proof names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Touch<'s> {
    pub(crate) anchor: &'s Anchor,
    pub(crate) how: How,
    pub(crate) proof: bool,
}

impl Touch<'_> {
    /// Whether it touched the code the anchor names, judged or not, and
    /// not only its file or a path under its directory.
    pub(crate) const fn on_code(&self) -> bool {
        matches!(self.how, How::Code(_) | How::Unjudged(_))
    }
}

/// The decisions a change touched, by their code, and those near it, by
/// their files and directories alone, each in the order of
/// [`Reached::rank`].
#[derive(Debug, Clone, Default)]
pub(crate) struct Touches<'s> {
    pub(crate) touched: Vec<Touched<'s>>,
    pub(crate) nearby: Vec<Touched<'s>>,
}

/// The decisions of `state` with an anchor, or a test their proof names,
/// that reaches a path of `paths`, or that lies under one of them that
/// `submodules` holds, each by the nearest, in the order of
/// [`Reached::rank`]: those a change at `paths` may touch.
pub(crate) fn candidates<'s>(
    state: &'s ProjectState,
    paths: &'s [String],
    submodules: &BTreeSet<&str>,
) -> Vec<Reached<'s>> {
    let mut reached = state.decisions_on(paths);
    let on: BTreeSet<&str> = reached.iter().map(|reached| reached.name).collect();
    let rest = state
        .decisions
        .iter()
        .filter(|(name, _)| !on.contains(name.as_str()));
    let submodules: Vec<&'s str> = paths
        .iter()
        .map(String::as_str)
        .filter(|path| submodules.contains(path))
        .collect();
    reached.extend(rest.filter_map(|(name, decision)| {
        let nearest = paths.iter().flat_map(|path| {
            let tests = proof_tests(decision);
            tests.filter_map(move |anchor| Some((anchor.reach(path)?, path.as_str(), anchor)))
        });
        let under = decision.anchors.iter().chain(proof_tests(decision));
        let under = under.filter_map(|anchor| {
            let path = submodules
                .iter()
                .find(|path| is_under(anchor.file(), path))?;
            Some((anchor.reach(anchor.file())?, *path, anchor))
        });
        let (reach, path, anchor) = nearest.chain(under).min()?;
        Some(Reached {
            name,
            decision,
            asks_first: state.asks_first(decision),
            anchor,
            path,
            reach,
        })
    }));
    reached.sort_by_key(Reached::rank);
    reached
}

/// The changed paths of `changed` that are a submodule on a side, whose
/// files no side reads: what [`candidates`] reaches the anchors under.
pub(crate) fn submodules(changed: &BTreeMap<String, Change>) -> BTreeSet<&str> {
    let submodules = changed
        .iter()
        .filter(|(_, change)| change.unread == Some(Unread::Submodule));
    submodules.map(|(path, _)| path.as_str()).collect()
}

/// The changed paths of `changed` whose code a symbol of `candidates`
/// names, or a test their proofs name: the files a review reads on both
/// sides.
pub(crate) fn code_paths<'s>(
    candidates: &[Reached<'s>],
    changed: &BTreeMap<String, Change>,
) -> BTreeSet<&'s str> {
    let named = candidates.iter().flat_map(|reached| {
        let decision = reached.decision;
        let symbols = decision
            .anchors
            .iter()
            .filter(|anchor| anchor.symbol().is_some());
        symbols.chain(proof_tests(decision))
    });
    let named = named.map(Anchor::file);
    named.filter(|file| changed.contains_key(*file)).collect()
}

/// The tests the proofs of `decision` name, the governing one's and a
/// revision's.
fn proof_tests(decision: &Decision) -> impl Iterator<Item = &Anchor> {
    let proofs = decision.proofs();
    let proofs = [proofs.governing, proofs.proposed].into_iter().flatten();
    proofs.filter_map(|proof| match proof {
        Proof::Test(test) => Some(test.anchor()),
        Proof::Rule(_) => None,
    })
}

/// A decision a change touched: as its nearest touched anchor reaches a
/// changed path, and every anchor it touched, the nearest first.
#[derive(Debug, Clone)]
pub(crate) struct Touched<'s> {
    pub(crate) reached: Reached<'s>,
    pub(crate) touches: Vec<Touch<'s>>,
}

/// Of `candidates`, but those named in `recorded`, the decisions with an
/// anchor or a proof's test that reaches a path of `changed`, those the
/// change touched, judged on `sides`, the code of its changed paths that a
/// symbol or a test names, split by whether it touched their code.
pub(crate) fn touched<'s>(
    candidates: &[Reached<'s>],
    changed: &'s BTreeMap<String, Change>,
    sides: &Sides,
    recorded: &BTreeSet<&str>,
) -> Touches<'s> {
    let mut found: Vec<Touched<'s>> = candidates
        .iter()
        .filter(|reached| !recorded.contains(reached.name))
        .filter_map(|reached| judged(reached, changed, sides))
        .collect();
    found.sort_by_key(|touched| touched.reached.rank());
    let (touched, nearby) = found
        .into_iter()
        .partition(|touched| touched.touches.iter().any(Touch::on_code));
    Touches { touched, nearby }
}

/// How near a touched anchor is, the order a decision is reached by: its
/// reach, its path, the anchor, and whether it is a proof's test.
type Nearness<'s> = (Reach, &'s str, &'s Anchor, bool);

/// `reached` with every anchor the change touched, reached by the nearest
/// of them; `None` when it touched none.
fn judged<'s>(
    reached: &Reached<'s>,
    changed: &'s BTreeMap<String, Change>,
    sides: &Sides,
) -> Option<Touched<'s>> {
    let decision = reached.decision;
    let anchors = decision.anchors.iter().map(|anchor| (anchor, false));
    let tests: BTreeSet<&Anchor> = proof_tests(decision).collect();
    let mut found: Vec<(Nearness<'s>, How)> = anchors
        .chain(tests.into_iter().map(|anchor| (anchor, true)))
        .filter_map(|(anchor, proof)| {
            let (how, reach, path) = match proof {
                true => proof_touch(anchor, changed, sides)?,
                false => touch(anchor, changed, sides)?,
            };
            Some(((reach, path, anchor, proof), how))
        })
        .collect();
    found.sort_by_key(|(nearness, _)| *nearness);
    let &((reach, path, anchor, _), _) = found.first()?;
    let reached = Reached {
        anchor,
        path,
        reach,
        ..*reached
    };
    let touches = found
        .into_iter()
        .map(|((.., anchor, proof), how)| Touch { anchor, how, proof });
    Some(Touched {
        reached,
        touches: touches.collect(),
    })
}

/// Whether `file` lies under the directory `path`.
fn is_under(file: &str, path: &str) -> bool {
    file.strip_prefix(path)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The nearest changed path above `anchor`'s file that the change holds
/// as a submodule on a side, whose files no side reads; the touch of the
/// anchor there, unjudged with that cause.
fn in_submodule<'s>(
    anchor: &Anchor,
    changed: &'s BTreeMap<String, Change>,
) -> Option<(How, Reach, &'s str)> {
    let file = anchor.file();
    let above = file.match_indices('/').rev().map(|(at, _)| &file[..at]);
    let mut submodules = above.filter_map(|directory| {
        let (path, change) = changed.get_key_value(directory)?;
        (change.unread == Some(Unread::Submodule)).then_some(path.as_str())
    });
    let path = submodules.next()?;
    let how = How::Unjudged(Unjudged::Path(Unread::Submodule));
    Some((how, anchor.reach(file)?, path))
}

/// How the change touched `anchor`, with the reach and the changed path
/// of the touch: its own path when it changed, else the nearest changed
/// path under it, else a submodule above it.
fn touch<'s>(
    anchor: &Anchor,
    changed: &'s BTreeMap<String, Change>,
    sides: &Sides,
) -> Option<(How, Reach, &'s str)> {
    if let Some(touch) = in_submodule(anchor, changed) {
        return Some(touch);
    }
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

/// How the change touched the test `anchor` names, a proof's, as a symbol
/// anchor on its file: only an edit of its file reaches it.
fn proof_touch<'s>(
    anchor: &Anchor,
    changed: &'s BTreeMap<String, Change>,
    sides: &Sides,
) -> Option<(How, Reach, &'s str)> {
    if let Some(touch) = in_submodule(anchor, changed) {
        return Some(touch);
    }
    let (path, change) = changed.get_key_value(anchor.file())?;
    Some((code_touch(anchor, change, sides)?, Reach::Symbol, path))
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
            if let Some(replaced) = replaced(&before, &after) {
                return Some(How::Code(replaced));
            }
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

/// The paths a symbol names in `before` and in `after`, each spelled
/// whole, when they differ: its definitions went and it names a path it
/// only ends, a definition of its whole path came, or a container of the
/// path was renamed.
fn replaced(before: &Resolution, after: &Resolution) -> Option<CodeEdit> {
    let (Resolution::Resolved(Target::Symbol(was)), Resolution::Resolved(Target::Symbol(now))) =
        (before, after)
    else {
        return None;
    };
    (was.path() != now.path()).then(|| CodeEdit::Replaced {
        was: was.path().to_owned(),
        now: now.path().to_owned(),
    })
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
        Resolution::FileMissing
        | Resolution::Unreached
        | Resolution::SymbolMissing
        | Resolution::TraitAsName(_) => Judgement::Absent,
        // A symbol always resolves to definitions or not at all, so a file
        // or a directory is no answer for it; the rest leave its code
        // unread: a directory, a file no resolver or index reads, a
        // spelling out of the grammar, a name of several paths.
        Resolution::Resolved(Target::File | Target::Directory)
        | Resolution::SymbolOnDirectory
        | Resolution::Ambiguous(_)
        | Resolution::NoResolver(_)
        | Resolution::Unindexable(_)
        | Resolution::Malformed(_) => Judgement::Unread,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::code::testing::facts;
    use crate::code::{Ambiguity, Declarations, Entry, Sides};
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
        let candidates = candidates(state, &paths, &submodules(changed));
        let found = touched(&candidates, changed, sides, &BTreeSet::new());
        found
            .touched
            .into_iter()
            .chain(found.nearby)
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

    /// A module-level function removed beside a method of its name, in Rust
    /// and in Python: the symbol that named the function now names the
    /// method through a suffix, which the touch says with both paths, spelled
    /// whole; the method gone instead leaves the symbol naming what it named.
    #[test]
    fn a_definition_removed_whose_name_a_method_answers_is_replaced() {
        let cases = [
            (
                "src/lib.rs",
                "pub fn alpha() -> u32 { 1 }\npub struct S;\nimpl S {\n    pub fn alpha() -> u32 { 2 }\n}\n",
                "pub struct S;\nimpl S {\n    pub fn alpha() -> u32 { 2 }\n}\n",
                "pub fn alpha() -> u32 { 1 }\npub struct S;\n",
            ),
            (
                "m.py",
                "def alpha():\n    return 1\n\nclass S:\n    def alpha(self):\n        return 2\n",
                "class S:\n    def alpha(self):\n        return 2\n",
                "def alpha():\n    return 1\n\nclass S:\n    pass\n",
            ),
        ];
        for (path, before, function_gone, method_gone) in cases {
            let mut state = empty_state();
            anchored_at(&mut state, "alpha", "store", &[&format!("{path}::alpha")]);
            let judge = |after: &str| {
                let sides = Sides {
                    before: facts(&[(path, before)], &[]),
                    after: facts(&[(path, after)], &[]),
                };
                judged(&state, &modified(path), &sides)
            };

            let replaced = How::Code(CodeEdit::Replaced {
                was: "alpha".to_owned(),
                now: "S::alpha".to_owned(),
            });
            assert_eq!(judge(function_gone), [("alpha".to_owned(), vec![replaced])]);
            assert_eq!(judge(method_gone), [], "{path}");
        }
    }

    /// A symbol written as the suffix of a method's path names another path
    /// when a function of its whole path is added, which outranks the
    /// method, or when the method's type is renamed: each is replaced, with
    /// both paths. An edit of the method's body is a change of its code.
    #[test]
    fn a_symbol_whose_path_differs_between_the_sides_is_replaced_whichever_way() {
        let method = "pub struct S;\nimpl S {\n    pub fn alpha() -> u32 { 2 }\n}\n";
        let mut state = empty_state();
        anchored_at(&mut state, "alpha", "store", &["src/lib.rs::alpha"]);
        let judge = |after: &str| {
            let sides = Sides {
                before: facts(&[("src/lib.rs", method)], &[]),
                after: facts(&[("src/lib.rs", after)], &[]),
            };
            let found = judged(&state, &modified("src/lib.rs"), &sides);
            found
                .into_iter()
                .flat_map(|(_, hows)| hows)
                .collect::<Vec<How>>()
        };
        let replaced = |was: &str, now: &str| {
            let (was, now) = (was.to_owned(), now.to_owned());
            vec![How::Code(CodeEdit::Replaced { was, now })]
        };

        let added = judge(&format!("pub fn alpha() -> u32 {{ 1 }}\n{method}"));
        let renamed = judge(&method.replace('S', "T"));
        let edited = judge(&method.replace("{ 2 }", "{ 3 }"));

        assert_eq!(added, replaced("S::alpha", "alpha"));
        assert_eq!(renamed, replaced("S::alpha", "T::alpha"));
        assert_eq!(edited, [How::Code(CodeEdit::Changed)]);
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

        let how = How::Unjudged(Unjudged::Resolution(Resolution::NoResolver(
            Declarations::none(),
        )));
        assert_eq!(found, [("blob".to_owned(), vec![how])]);
    }

    /// A symbol that names definitions of several paths on a side is
    /// touched by a change of its file, its code unjudged with that cause,
    /// never judged absent.
    #[test]
    fn an_ambiguous_symbol_is_unjudged_not_absent() {
        let mut state = empty_state();
        anchored_at(&mut state, "on-new", "store", &["src/a.rs::new"]);
        let code =
            "struct A;\nstruct B;\nimpl A {\n    fn new() {}\n}\nimpl B {\n    fn new() {}\n}\n";
        let sides = Sides {
            before: facts(&[("src/a.rs", code)], &[]),
            after: facts(&[("src/a.rs", &format!("{code}\nfn more() {{}}\n"))], &[]),
        };

        let found = judged(&state, &modified("src/a.rs"), &sides);

        let how = How::Unjudged(Unjudged::Resolution(Resolution::Ambiguous(Ambiguity::of(
            &["A::new", "B::new"],
        ))));
        assert_eq!(found, [("on-new".to_owned(), vec![how])]);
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

    /// A submodule bumped reaches each anchor at or under it, a symbol's and
    /// a file's, unjudged as its files are read on no side; a path beside
    /// it of a like name is not under it.
    #[test]
    fn a_submodule_changed_reaches_every_anchor_under_it_unjudged() {
        let mut state = empty_state();
        anchored_at(&mut state, "symbol", "store", &["sub/lib.rs::s"]);
        anchored_at(&mut state, "file", "store", &["sub/lib.rs"]);
        anchored_at(&mut state, "beside", "store", &["subway/lib.rs"]);
        let bumped = Change {
            unread: Some(Unread::Submodule),
            ..change(Edit::Modified)
        };
        let changed = BTreeMap::from([("sub".to_owned(), bumped)]);
        let none = Sides {
            before: facts(&[], &[]),
            after: facts(&[], &[]),
        };

        let found = judged(&state, &changed, &none);

        let unjudged = || vec![How::Unjudged(Unjudged::Path(Unread::Submodule))];
        assert_eq!(
            found,
            [
                ("symbol".to_owned(), unjudged()),
                ("file".to_owned(), unjudged())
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
        let found = touched(&candidates, &changed, &sides, &BTreeSet::new());

        assert!(found.touched.is_empty());
        let ranked: Vec<(&str, Reach)> = found
            .nearby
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

    /// An edit of the test a decision's proof names lists the decision as
    /// touched, its proof marked, though no anchor of it reaches the file;
    /// an edit of the file elsewhere leaves it alone.
    #[test]
    fn an_edit_of_a_proof_s_test_touches_its_decision() {
        let mut state = empty_state();
        anchored_at(&mut state, "held", "store", &["src/b.rs"]);
        let test = crate::store::TestInput {
            file: "src/a.rs".into(),
            symbol: "edited".into(),
        };
        let proof = Proof::try_from(crate::store::ProofInput::Test(test)).unwrap();
        state.decisions.get_mut("held").unwrap().proof = Some(proof);
        let edited = BEFORE.replace("    2", "    3");
        let elsewhere = BEFORE.replace("    1", "    0");

        let touches = |after: &str| {
            let paths = vec!["src/a.rs".to_owned()];
            let candidates = candidates(&state, &paths, &BTreeSet::new());
            let changed = modified("src/a.rs");
            let found = touched(&candidates, &changed, &sides(after), &BTreeSet::new());
            let touched = found.touched.iter();
            let touched = touched.map(|t| (t.reached.name.to_owned(), t.touches.clone()));
            touched
                .map(|(name, touches)| {
                    let touches = touches.into_iter().map(|t| (t.how, t.proof));
                    (name, touches.collect::<Vec<_>>())
                })
                .collect::<Vec<_>>()
        };

        assert_eq!(
            touches(&edited),
            [(
                "held".to_owned(),
                vec![(How::Code(CodeEdit::Changed), true)]
            )]
        );
        assert_eq!(touches(&elsewhere), []);
    }

    /// A decision reached through its file or directory alone is nearby,
    /// one whose symbol's code changed is touched, and one the change
    /// recorded is neither.
    #[test]
    fn a_file_or_directory_reach_is_nearby_and_a_recorded_decision_is_left_out() {
        let mut state = empty_state();
        anchored_at(&mut state, "code", "store", &["src/a.rs::edited"]);
        anchored_at(&mut state, "file", "store", &["src/a.rs"]);
        anchored_at(&mut state, "new", "store", &["src/a.rs::edited"]);
        let after = BEFORE.replace("    2", "    3");
        let paths = vec!["src/a.rs".to_owned()];
        let candidates = candidates(&state, &paths, &BTreeSet::new());
        let changed = modified("src/a.rs");

        let found = touched(
            &candidates,
            &changed,
            &sides(&after),
            &BTreeSet::from(["new"]),
        );

        let touched: Vec<&str> = found.touched.iter().map(|t| t.reached.name).collect();
        let nearby: Vec<&str> = found.nearby.iter().map(|t| t.reached.name).collect();
        assert_eq!(touched, ["code"]);
        assert_eq!(nearby, ["file"]);
    }
}
