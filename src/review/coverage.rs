//! The changed definitions no decision covers: the third layer of a
//! change, below the decisions it touched and those near it.
//!
//! Each changed line of the side after, in a file the index reads as code,
//! but a blank one, which changes no definition and is outside none,
//! goes to the innermost definition that holds it, a field or a variant
//! never, as one is part of what holds it; a run of lines the change took
//! out goes to the definition that holds the lines on both sides of it. A
//! definition is covered when a changed line of it lies in a span a symbol
//! anchor resolves to; an anchor on its file or on a directory above is no
//! cover, as any edit reaches it. The definitions of test code are counted
//! apart, and the lines outside every definition count once per file. The
//! changed paths left out are counted by cause: not code to the index (a
//! manifest, a document, a decision's file), unindexed, under a crate the
//! project depends on by path, and passed over by the walk. A file is
//! unindexed as `map` counts one: of a kind no resolver reads, or of code
//! the index refused. No line of it is judged, so it is named with its
//! cause, after every file with uncovered code, never counted as covered
//! or as lines outside every definition; the others are left out by rule
//! and counted alone. The hunks of a file
//! left out carry its cause, never an uncovered run. A file deleted has no
//! side after and no line here. Code a tool generated, of a kind the index
//! reads, is counted as written.

use std::collections::{BTreeMap, BTreeSet};

use crate::code::{
    CodeTree, Crate, DefinitionKind, Entry, FileDefinition, FileFault, FileKind, Role, Standing,
    address_of,
};
use crate::store::{Anchor, Reached};

use super::touched::{Change, Edit};

/// The lines a change put on the side after of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NewLines {
    /// Every line: a file added, or one no patch gives lines for.
    Whole,
    /// Each run of lines a hunk put there; a run of none stands before
    /// line `start`, where the change took lines out.
    Runs(Vec<Run>),
}

/// Lines `start..start + count` of the side after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) start: usize,
    pub(crate) count: usize,
}

/// The changed definitions of a change and how many no decision covers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Coverage {
    /// The changed definitions of code that is not a test.
    pub(crate) definitions: usize,
    /// Of them, those no symbol anchor covers.
    pub(crate) uncovered: usize,
    /// The changed definitions of test code, counted apart.
    pub(crate) test_definitions: usize,
    /// The files with a changed line outside every definition.
    pub(crate) outside: usize,
    /// The changed paths of a kind the index reads as data or prose.
    pub(crate) not_code: usize,
    /// The changed files the index holds none of.
    pub(crate) unindexed: usize,
    /// The changed files under a crate the project depends on by path.
    pub(crate) path_dependency: usize,
    /// The changed files of code the walk passes over.
    pub(crate) passed_over: usize,
    /// Each file with an uncovered definition or a line outside every
    /// definition, by path, then each unindexed, by path, so a page cut
    /// short leaves out the unindexed first.
    pub(crate) files: Vec<UncoveredFile>,
}

/// A changed file's code no decision covers, or a changed file the index
/// holds none of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UncoveredFile {
    pub(crate) path: String,
    /// The change added the file.
    pub(crate) added: bool,
    /// Those the change wrote whole first, then by line.
    pub(crate) definitions: Vec<UncoveredDefinition>,
    /// Its changed lines outside every definition.
    pub(crate) outside_lines: usize,
    /// Why the index holds none of it, where it holds none; then it has no
    /// definition and no line outside one.
    pub(crate) unindexed: Option<Unindexed>,
}

/// Why the index holds none of a changed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unindexed {
    /// Its kind is one no resolver reads ([`Entry::Unindexed`]).
    NoResolver,
    /// A resolver reads its kind, and the index refused it.
    Refused(FileFault),
}

/// A changed definition no decision covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UncoveredDefinition {
    /// Its path's segments joined with `::`, as an anchor names it.
    pub(crate) name: String,
    pub(crate) kind: DefinitionKind,
    pub(crate) first_line: usize,
    pub(crate) last_line: usize,
    /// Every line of it is the change's: written whole by it.
    pub(crate) written: bool,
}

/// The hunks of one changed file on the side after, for the gutter, and
/// why the coverage leaves the file out, where it does: then no line of it
/// is judged, and no hunk has an uncovered run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hunks {
    pub(crate) left_out: Option<LeftOut>,
    pub(crate) hunks: Vec<Hunk>,
}

/// One hunk of a file's side after: its run, and the runs of it that no
/// decision covers, counted as [`Coverage`] counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hunk {
    pub(crate) run: Run,
    pub(crate) uncovered: Vec<Run>,
}

/// Where the code of one changed file lies, line by line.
struct Read<'t> {
    /// The definitions a changed line goes to, by their index in `units`.
    changed: BTreeMap<usize, Vec<usize>>,
    units: Vec<FileDefinition<'t>>,
    /// The changed lines outside every definition.
    outside: Vec<usize>,
    covered: BTreeSet<usize>,
}

/// The blank lines of each changed file on the side after, by path.
pub(crate) type Blank = BTreeMap<String, BTreeSet<usize>>;

/// The coverage of the change `changed`, its lines on the side after
/// `lines`, those `blank` holds left out, in `tree`, the code tree of that
/// side, by the symbol anchors of `candidates`, the decisions on its
/// paths.
pub(crate) fn coverage(
    tree: &CodeTree<'_>,
    changed: &BTreeMap<String, Change>,
    lines: &BTreeMap<String, NewLines>,
    blank: &Blank,
    candidates: &[Reached<'_>],
) -> Coverage {
    let anchors = symbol_anchors(candidates);
    let mut coverage = Coverage::default();
    for (path, change) in changed {
        if change.edit == Edit::Deleted {
            continue;
        }
        let added = change.edit == Edit::Added;
        match left_out(tree, path) {
            Some(LeftOut::NotCode) => coverage.not_code += 1,
            Some(LeftOut::Unindexed(unindexed)) => {
                coverage.unindexed += 1;
                coverage.files.push(UncoveredFile {
                    path: path.to_owned(),
                    added,
                    definitions: Vec::new(),
                    outside_lines: 0,
                    unindexed: Some(unindexed),
                });
            }
            Some(LeftOut::PathDependency) => coverage.path_dependency += 1,
            Some(LeftOut::PassedOver) => coverage.passed_over += 1,
            None => {
                let Some(new) = lines.get(path) else {
                    continue;
                };
                let read = read(tree, path, new, blank.get(path), &anchors);
                count(&mut coverage, path, added, &read);
            }
        }
    }
    // Stable: each group stays in path order.
    coverage.files.sort_by_key(|file| file.unindexed.is_some());
    coverage
}

/// The hunks of the file at `path` on the side after, each with the runs
/// of it no decision covers, a line of `blank` never one, and why the
/// coverage leaves the file out, where it does.
pub(crate) fn hunks(
    tree: &CodeTree<'_>,
    path: &str,
    new: &NewLines,
    blank: Option<&BTreeSet<usize>>,
    candidates: &[Reached<'_>],
) -> Hunks {
    let runs = match new {
        // clone: each hunk owns its run, the lines borrowed.
        NewLines::Runs(runs) => runs.clone(),
        NewLines::Whole => vec![Run {
            start: 1,
            count: line_count(tree, path),
        }],
    };
    let left_out = left_out(tree, path);
    let uncovered: BTreeSet<usize> = match left_out {
        Some(_) => BTreeSet::new(),
        None => {
            let anchors = symbol_anchors(candidates);
            uncovered_lines(&read(tree, path, new, blank, &anchors))
        }
    };
    let hunks = runs.into_iter().map(|run| Hunk {
        run,
        uncovered: runs_of((run.start..run.start + run.count).filter(|l| uncovered.contains(l))),
    });
    Hunks {
        left_out,
        hunks: hunks.collect(),
    }
}

/// Why a changed path is left out of the coverage; `None` for code it
/// counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeftOut {
    NotCode,
    Unindexed(Unindexed),
    PathDependency,
    PassedOver,
}

fn left_out(tree: &CodeTree<'_>, path: &str) -> Option<LeftOut> {
    let Some(kind) = FileKind::of(path) else {
        return Some(LeftOut::Unindexed(Unindexed::NoResolver));
    };
    if !kind.is_code() {
        return Some(LeftOut::NotCode);
    }
    match tree.entry(path) {
        None => return Some(LeftOut::PassedOver),
        Some(Entry::File {
            index: Err(fault), ..
        }) => return Some(LeftOut::Unindexed(Unindexed::Refused(*fault))),
        // Indexed, or no file of a kind with a resolver.
        Some(
            Entry::File { index: Ok(_), .. }
            | Entry::Directory
            | Entry::Unreached
            | Entry::Unindexed,
        ) => {}
    }
    let mut crates = ancestors(path).filter_map(|dir| tree.crate_root(tree.node(address_of(dir))?));
    match crates.next() {
        Some(Crate::Read {
            standing: Standing::PathDependency,
            ..
        }) => Some(LeftOut::PathDependency),
        Some(_) | None => None,
    }
}

/// The directories above `path`, the nearest first, the code root's,
/// `""`, last.
fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(path);
    std::iter::from_fn(move || {
        let current = rest?;
        let parent = current.rfind('/').map_or("", |at| &current[..at]);
        rest = (!current.is_empty()).then_some(parent);
        rest
    })
}

/// The symbol anchors of `candidates`, each once.
fn symbol_anchors<'s>(candidates: &[Reached<'s>]) -> Vec<&'s Anchor> {
    let anchors = candidates
        .iter()
        .flat_map(|reached| &reached.decision.anchors);
    let anchors: BTreeSet<&Anchor> = anchors.filter(|a| a.symbol().is_some()).collect();
    anchors.into_iter().collect()
}

/// The lines of the file at `path`; 0 when its bytes were not read.
fn line_count(tree: &CodeTree<'_>, path: &str) -> usize {
    match tree.entry(path) {
        Some(Entry::File {
            lines: Some(lines), ..
        }) => *lines,
        Some(_) | None => 0,
    }
}

/// Where the changed lines `new` of the walked file at `path`, but those
/// `blank` holds, lie among its definitions and the spans `anchors`
/// resolve to.
fn read<'t>(
    tree: &CodeTree<'t>,
    path: &str,
    new: &NewLines,
    blank: Option<&BTreeSet<usize>>,
    anchors: &[&Anchor],
) -> Read<'t> {
    let units: Vec<FileDefinition<'t>> = tree
        .file_definitions(path)
        .into_iter()
        .filter(|definition| {
            !matches!(
                definition.kind,
                DefinitionKind::Field | DefinitionKind::Variant
            )
        })
        .collect();
    let keyed = anchors
        .iter()
        .enumerate()
        .map(|(key, anchor)| (key, *anchor));
    let coverage = tree.coverage(path, keyed);
    let covered = coverage
        .ranges
        .iter()
        .filter(|range| !range.keys.is_empty());
    let covered = covered
        .flat_map(|range| range.first_line..=range.last_line)
        .collect();
    let mut read = Read {
        changed: BTreeMap::new(),
        units,
        outside: Vec::new(),
        covered,
    };
    let mut points = points(tree, path, new, blank);
    for (line, between, unit) in innermost(&read.units, &mut points) {
        // A run taken out lies between the line before `line` and `line`.
        let at = line.saturating_sub(usize::from(between));
        match unit {
            Some(unit) => read.changed.entry(unit).or_default().push(at),
            None if between => {}
            None => read.outside.push(at),
        }
    }
    read
}

/// The points of the changed lines `new` of the file at `path`, but those
/// `blank` holds: each line written, and the line after each run taken
/// out, which stands between it and the line before.
fn points(
    tree: &CodeTree<'_>,
    path: &str,
    new: &NewLines,
    blank: Option<&BTreeSet<usize>>,
) -> Vec<(usize, bool)> {
    let points: Vec<(usize, bool)> = match new {
        NewLines::Whole => (1..=line_count(tree, path))
            .map(|line| (line, false))
            .collect(),
        NewLines::Runs(runs) => runs
            .iter()
            .flat_map(|run| match run.count {
                0 => vec![(run.start, true)],
                count => (run.start..run.start + count)
                    .map(|line| (line, false))
                    .collect(),
            })
            .collect(),
    };
    let is_blank = |line: &usize| blank.is_some_and(|blank| blank.contains(line));
    points
        .into_iter()
        .filter(|(line, between)| *between || !is_blank(line))
        .collect()
}

/// Each of `points`, a line and whether it stands between that line and
/// the one before, with the innermost of `units` that holds it: of those
/// that start at or before it (before it, for a point between) and end at
/// or after it, the one that starts last, the shortest of those. One sweep
/// over both in line order: the units that start by a point stand on a
/// stack, and those that end before it leave from its top, so the top is
/// the unit pushed last among those still open.
fn innermost(
    units: &[FileDefinition<'_>],
    points: &mut [(usize, bool)],
) -> Vec<(usize, bool, Option<usize>)> {
    let mut order: Vec<usize> = (0..units.len()).collect();
    let key = |at: &usize| {
        let unit = units.get(*at);
        unit.map(|d| (d.first_line, std::cmp::Reverse(d.last_line)))
    };
    order.sort_by_key(key);
    // At one line, a point between comes before the line's own.
    points.sort_by_key(|&(line, between)| (line, !between));
    let mut pending = order.into_iter().peekable();
    let mut open: Vec<usize> = Vec::new();
    let mut found = Vec::with_capacity(points.len());
    for &(line, between) in points.iter() {
        let starts = |at: &usize| {
            units.get(*at).is_some_and(|d| match between {
                false => d.first_line <= line,
                true => d.first_line < line,
            })
        };
        while let Some(at) = pending.next_if(starts) {
            open.push(at);
        }
        let ended = |at: &usize| units.get(*at).is_none_or(|d| d.last_line < line);
        while open.last().is_some_and(ended) {
            open.pop();
        }
        found.push((line, between, open.last().copied()));
    }
    found
}

/// The changed lines of `read` that no decision covers: those of a
/// definition of code no anchor covers, and those outside every one.
fn uncovered_lines(read: &Read<'_>) -> BTreeSet<usize> {
    let mut lines: BTreeSet<usize> = read.outside.iter().copied().collect();
    for (unit, changed) in &read.changed {
        let Some(definition) = read.units.get(*unit) else {
            continue;
        };
        if definition.role == Role::Code && !changed.iter().any(|l| read.covered.contains(l)) {
            lines.extend(changed);
        }
    }
    lines
}

/// Add what `read`, of the file at `path`, holds to `coverage`.
fn count(coverage: &mut Coverage, path: &str, added: bool, read: &Read<'_>) {
    let mut uncovered = Vec::new();
    for (unit, changed) in &read.changed {
        let Some(definition) = read.units.get(*unit) else {
            continue;
        };
        if definition.role == Role::Test {
            coverage.test_definitions += 1;
            continue;
        }
        coverage.definitions += 1;
        if changed.iter().any(|line| read.covered.contains(line)) {
            continue;
        }
        coverage.uncovered += 1;
        let span = definition.last_line + 1 - definition.first_line;
        uncovered.push(UncoveredDefinition {
            name: definition.path.join("::"),
            kind: definition.kind,
            first_line: definition.first_line,
            last_line: definition.last_line,
            written: added || changed.len() >= span,
        });
    }
    let outside: BTreeSet<usize> = read.outside.iter().copied().collect();
    coverage.outside += usize::from(!outside.is_empty());
    if uncovered.is_empty() && outside.is_empty() {
        return;
    }
    uncovered.sort_by_key(|definition| (!definition.written, definition.first_line));
    coverage.files.push(UncoveredFile {
        path: path.to_owned(),
        added,
        definitions: uncovered,
        outside_lines: outside.len(),
        unindexed: None,
    });
}

/// The runs `lines`, in order, make.
fn runs_of(lines: impl Iterator<Item = usize>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for line in lines {
        match runs.last_mut() {
            Some(run) if run.start + run.count == line => run.count += 1,
            Some(_) | None => runs.push(Run {
                start: line,
                count: 1,
            }),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use crate::code::IndexFault;
    use crate::code::testing::facts;
    use crate::store::Anchor;
    use crate::store::testing::{empty_state, sample_decision};

    use super::super::touched::candidates;
    use super::*;

    /// Two functions and a test module: lines 1-3 `kept`, 5-7 `anchored`,
    /// 12-14 the test `checks`, line 4 a comment between them and line 8
    /// blank.
    const CODE: &str = "pub fn kept() -> u32 {\n    1\n}\n// between\npub fn anchored() -> u32 {\n    2\n}\n\n\
                        #[cfg(test)]\nmod tests {\n    #[test]\n    fn checks() {\n        \
                        assert!(true);\n    }\n}\n";

    /// The coverage and the hunks of `src/lib.rs` changed at `runs`, and
    /// of `tests/new.rs` added, by a decision on `src/lib.rs::anchored`.
    fn covered(runs: &[(usize, usize)]) -> (Coverage, Hunks) {
        covered_in(CODE, runs)
    }

    /// [`covered`] with `code` as `src/lib.rs`, its blank lines as a read
    /// gives them.
    fn covered_in(code: &str, runs: &[(usize, usize)]) -> (Coverage, Hunks) {
        let mut state = empty_state();
        let mut decision = sample_decision("project");
        let anchor = Anchor::new("src/lib.rs".into(), Some("anchored".into()));
        decision.anchors = BTreeSet::from([anchor.unwrap()]);
        state.decisions.insert("on-anchored".into(), decision);
        let new_test = "#[test]\nfn fresh() {\n    assert!(true);\n}\n";
        let after = facts(&[("src/lib.rs", code), ("tests/new.rs", new_test)], &[]);
        let tree = CodeTree::of_rules(&after);
        let change = |edit| Change {
            edit,
            unread: None,
            graph: false,
        };
        let changed = BTreeMap::from([
            ("src/lib.rs".to_owned(), change(Edit::Modified)),
            ("tests/new.rs".to_owned(), change(Edit::Added)),
        ]);
        let runs = runs
            .iter()
            .map(|&(start, count)| Run { start, count })
            .collect();
        let lines = BTreeMap::from([
            ("src/lib.rs".to_owned(), NewLines::Runs(runs)),
            ("tests/new.rs".to_owned(), NewLines::Whole),
        ]);
        let lines_of = code.lines().enumerate();
        let blank = lines_of.filter(|(_, line)| line.trim().is_empty());
        let blank = Blank::from([(
            "src/lib.rs".to_owned(),
            blank.map(|(at, _)| at + 1).collect(),
        )]);
        let paths: Vec<String> = changed.keys().cloned().collect();
        let candidates = candidates(&state, &paths, &BTreeSet::new());
        let new = &lines["src/lib.rs"];
        let hunks = hunks(
            &tree,
            "src/lib.rs",
            new,
            blank.get("src/lib.rs"),
            &candidates,
        );
        (
            coverage(&tree, &changed, &lines, &blank, &candidates),
            hunks,
        )
    }

    /// A blank line changes no definition and lies outside none: one
    /// changed between two functions, or inside one, counts nowhere, where
    /// a changed line of text beside it counts.
    #[test]
    fn a_blank_line_changes_no_definition_and_is_outside_none() {
        let between = covered(&[(8, 1)]).0;
        assert_eq!((between.definitions, between.outside), (0, 0));

        let spaced = "pub fn spaced() {\n\n    work();\n}\n";
        let (inside, hunks) = covered_in(spaced, &[(2, 1)]);
        assert_eq!((inside.definitions, inside.outside), (0, 0));
        assert_eq!(hunks.hunks[0].uncovered, []);
        let written = covered_in(spaced, &[(2, 2)]).0;
        assert_eq!((written.definitions, written.uncovered), (1, 1));
    }

    /// A changed line inside a span a symbol anchor resolves to is covered;
    /// one in another definition, and one outside every definition, are
    /// not; the lines of a test, and a test file added, count apart.
    #[test]
    fn a_line_outside_every_anchored_span_is_uncovered_and_a_test_counts_apart() {
        let (coverage, hunks) = covered(&[(2, 1), (4, 1), (6, 1), (13, 1)]);

        assert_eq!(
            (
                coverage.definitions,
                coverage.uncovered,
                coverage.test_definitions
            ),
            (2, 1, 2)
        );
        assert_eq!(coverage.outside, 1);
        let [file] = coverage.files.as_slice() else {
            panic!("{:?}", coverage.files);
        };
        assert_eq!((file.path.as_str(), file.outside_lines), ("src/lib.rs", 1));
        let names: Vec<&str> = file.definitions.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["kept"]);
        assert_eq!(hunks.left_out, None);
        let uncovered: Vec<Vec<Run>> = hunks.hunks.into_iter().map(|h| h.uncovered).collect();
        let line = |start| vec![Run { start, count: 1 }];
        assert_eq!(uncovered, [line(2), line(4), vec![], vec![]]);
    }

    /// A definition is covered when one of its changed lines lies in an
    /// anchored span, though another does not: a field anchored is part of
    /// its struct, whose other changed field is its too.
    #[test]
    fn a_definition_one_of_whose_changed_lines_is_anchored_is_covered() {
        let fields = "pub struct anchored {\n    a: u32,\n    b: u32,\n}\n";
        let mut state = empty_state();
        let mut decision = sample_decision("project");
        let anchor = Anchor::new("src/lib.rs".into(), Some("anchored::a".into()));
        decision.anchors = BTreeSet::from([anchor.unwrap()]);
        state.decisions.insert("on-a".into(), decision);
        let after = facts(&[("src/lib.rs", fields)], &[]);
        let tree = CodeTree::of_rules(&after);
        let change = Change {
            edit: Edit::Modified,
            unread: None,
            graph: false,
        };
        let changed = BTreeMap::from([("src/lib.rs".to_owned(), change)]);
        let runs = vec![Run { start: 2, count: 2 }];
        let lines = BTreeMap::from([("src/lib.rs".to_owned(), NewLines::Runs(runs))]);
        let paths: Vec<String> = changed.keys().cloned().collect();
        let candidates = candidates(&state, &paths, &BTreeSet::new());

        let coverage = coverage(&tree, &changed, &lines, &Blank::new(), &candidates);

        assert_eq!((coverage.definitions, coverage.uncovered), (1, 0));
    }

    /// Over nested and side by side definitions, each point goes to the
    /// one a scan of every definition finds innermost.
    #[test]
    fn the_sweep_finds_the_innermost_definition_a_scan_finds() {
        let code = "mod outer {\n    pub fn one() {\n        work();\n    }\n\n    pub fn two() \
                    {\n        fn inner() {}\n        work();\n    }\n}\npub fn three() {}\n";
        let after = facts(&[("src/lib.rs", code)], &[]);
        let tree = CodeTree::of_rules(&after);
        let units = tree.file_definitions("src/lib.rs");
        let mut points: Vec<(usize, bool)> =
            (1..=12).flat_map(|l| [(l, false), (l, true)]).collect();

        let swept = innermost(&units, &mut points);

        assert!(units.len() >= 5, "{units:?}");
        for (line, between, unit) in swept {
            let holds = |d: &FileDefinition<'_>| match between {
                false => d.first_line <= line && line <= d.last_line,
                true => d.first_line < line && line <= d.last_line,
            };
            let scanned = units
                .iter()
                .enumerate()
                .filter(|(_, d)| holds(d))
                .max_by_key(|(_, d)| (d.first_line, std::cmp::Reverse(d.last_line)));
            assert_eq!(unit, scanned.map(|(at, _)| at), "{line} {between}");
        }
    }

    /// The coverage of a change of line 1 of each of `changed`, and the
    /// hunks of each, in the tree of `files`, by no decision.
    fn left_alone(files: &[(&str, &str)], changed: &[&str]) -> (Coverage, Vec<Hunks>) {
        let tree_facts = facts(files, &[]);
        let tree = CodeTree::of_rules(&tree_facts);
        let change = Change {
            edit: Edit::Modified,
            unread: None,
            graph: false,
        };
        let changes = changed.iter().map(|path| ((*path).to_owned(), change));
        let line = NewLines::Runs(vec![Run { start: 1, count: 1 }]);
        let lines = changed
            .iter()
            .map(|path| ((*path).to_owned(), line.clone()));
        let (changes, lines) = (changes.collect(), lines.collect());
        let hunks = changed
            .iter()
            .map(|path| hunks(&tree, path, &line, None, &[]));
        let coverage = coverage(&tree, &changes, &lines, &Blank::new(), &[]);
        (coverage, hunks.collect())
    }

    /// A changed file of code the index refused, past the bytes its kind is
    /// indexed within, is counted unindexed and named with its fault: none
    /// of its lines is outside every definition.
    #[test]
    fn a_file_the_index_refused_is_unindexed_never_outside_every_definition() {
        let big = "x".repeat(FileKind::Rust.max_bytes() + 1);

        let (coverage, _) = left_alone(&[("src/big.rs", &big)], &["src/big.rs"]);

        assert_eq!((coverage.outside, coverage.unindexed), (0, 1));
        let [file] = coverage.files.as_slice() else {
            panic!("{:?}", coverage.files);
        };
        let refused = Unindexed::Refused(FileFault::Index(IndexFault::TooLarge {
            bytes: big.len(),
            max: FileKind::Rust.max_bytes(),
        }));
        assert_eq!(
            (file.path.as_str(), file.unindexed, file.outside_lines),
            ("src/big.rs", Some(refused), 0)
        );
    }

    /// A changed file of a kind no resolver reads is counted unindexed and
    /// named; one of a kind a resolver reads as data or prose is not code.
    #[test]
    fn a_file_of_a_kind_no_resolver_reads_is_unindexed_and_prose_is_not_code() {
        let changed = ["kernels/add.cu", "README.md"];

        let (coverage, _) = left_alone(&[], &changed);

        assert_eq!((coverage.not_code, coverage.unindexed), (1, 1));
        let unindexed: Vec<(&str, Option<Unindexed>)> = coverage
            .files
            .iter()
            .map(|file| (file.path.as_str(), file.unindexed))
            .collect();
        assert_eq!(unindexed, [("kernels/add.cu", Some(Unindexed::NoResolver))]);
    }

    /// The hunks of a file the coverage leaves out carry its cause, for
    /// each cause, and no uncovered run; those of a file it judges carry
    /// none.
    #[test]
    fn the_hunks_of_a_file_left_out_carry_its_cause_and_no_uncovered_run() {
        let files = [
            (
                "Cargo.toml",
                "[package]\nname = 'app'\n[dependencies]\nlib = { path = 'vendor/lib' }\n",
            ),
            ("src/lib.rs", "pub fn f() {}\n"),
            ("vendor/lib/Cargo.toml", "[package]\nname = 'lib'\n"),
            ("vendor/lib/src/lib.rs", "pub fn g() {}\n"),
        ];
        let changed = [
            "README.md",
            "kernels/add.cu",
            "vendor/lib/src/lib.rs",
            "target/gen.rs",
            "src/lib.rs",
        ];

        let (_, hunks) = left_alone(&files, &changed);

        let causes: Vec<Option<LeftOut>> = hunks.iter().map(|h| h.left_out).collect();
        assert_eq!(
            causes,
            [
                Some(LeftOut::NotCode),
                Some(LeftOut::Unindexed(Unindexed::NoResolver)),
                Some(LeftOut::PathDependency),
                Some(LeftOut::PassedOver),
                None,
            ]
        );
        let uncovered = |at: usize| hunks[at].hunks.iter().any(|h| !h.uncovered.is_empty());
        assert!((0..4).all(|at| !uncovered(at)));
        assert!(uncovered(4));
    }

    /// A definition every line of which the change wrote is marked written
    /// and listed first; lines taken out go to the definition around them.
    #[test]
    fn a_definition_written_whole_comes_first_and_a_removal_goes_to_its_holder() {
        let (coverage, _) = covered(&[(2, 0), (5, 3)]);

        assert_eq!((coverage.definitions, coverage.uncovered), (2, 1));
        let [file] = coverage.files.as_slice() else {
            panic!("{:?}", coverage.files);
        };
        let listed: Vec<(&str, bool)> = file
            .definitions
            .iter()
            .map(|d| (d.name.as_str(), d.written))
            .collect();
        assert_eq!(listed, [("kept", false)]);
    }
}
