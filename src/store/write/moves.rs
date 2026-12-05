//! Which decision a step of a shared graph's history moved from one name
//! to another: the one rule that the walk of hand acceptances carries a
//! mark by and that a review's renames are chained from. A step moved a
//! decision where it took one file away and added another that holds the
//! same decision, the same accepted text, or, for a tool's step, the same
//! `created`, which a rename keeps whatever else its batch rewrote. A
//! hand step is matched by its text alone, so a hand edit that copies a
//! `created` moves nothing.

use std::collections::BTreeMap;

use crate::git::graph::{FileBlobs, LogCommit, Oid};
use crate::store::graph::ProjectState;
use crate::store::model::{DECISIONS_DIR, Decision, Text};

use super::message::Tool;

/// What wrote a step of the stretch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Writer {
    /// The owner's answers.
    Accept,
    /// Any other tool.
    Tool,
    /// A `hand edit` commit, a commit no tool made, or the disk, whose
    /// side before the revision `parent` holds.
    Hand { parent: String },
}

impl Writer {
    /// The writer of `commit`, by its subject.
    pub(super) fn of(commit: &LogCommit) -> Self {
        match Tool::of_subject(&commit.subject) {
            Some(Tool::Accept) => Self::Accept,
            Some(Tool::Init | Tool::Fmt | Tool::Migrate | Tool::Apply) => Self::Tool,
            None => Self::Hand {
                parent: format!("{}^", commit.id),
            },
        }
    }
}

/// A file a step took away or added, by name, with the decision it held
/// before or holds after; `None` where it holds none that reads, which no
/// rule matches.
type Moving<'d> = (&'d str, Option<&'d Decision>);

/// Whether a file taken away and one added hold the same of something.
type Rule<'r> = &'r dyn Fn(&Decision, &Decision) -> bool;

/// The files a step of `writer` added that hold the decision of a file it
/// took away, by the name added, each with the name taken away. The rules
/// are tried in order: the same decision, the same accepted text, and for
/// a tool's step the same `created`. A rule pairs two files only where
/// each is the other's one match among the files no earlier rule paired;
/// where it finds several, as for two decisions of one batch sharing
/// `created`, it pairs none of them.
fn moved<'d>(
    writer: &Writer,
    taken: &[Moving<'d>],
    added: &[Moving<'d>],
) -> BTreeMap<&'d str, &'d str> {
    let decision = |old: &Decision, new: &Decision| old == new;
    let accepted = |old: &Decision, new: &Decision| {
        Text::accepted(old).is_some_and(|text| Text::accepted(new) == Some(text))
    };
    let created =
        |old: &Decision, new: &Decision| *writer == Writer::Tool && old.created == new.created;
    let rules: [Rule<'_>; 3] = [&decision, &accepted, &created];
    let mut moved: BTreeMap<&'d str, &'d str> = BTreeMap::new();
    for same in rules {
        let taken = unpaired(taken, |name| moved.values().any(|from| *from == name));
        let added = unpaired(added, |name| moved.contains_key(name));
        let pairs = added.iter().filter_map(|&(to, new)| {
            let (from, old) = only(taken.iter().filter(|(_, old)| same(old, new)))?;
            only(added.iter().filter(|(_, other)| same(old, other)))?;
            Some((to, *from))
        });
        let pairs: Vec<(&'d str, &'d str)> = pairs.collect();
        moved.extend(pairs);
    }
    moved
}

/// The files of `files` that hold a decision and that `paired` does not
/// name.
fn unpaired<'d>(
    files: &[Moving<'d>],
    paired: impl Fn(&str) -> bool,
) -> Vec<(&'d str, &'d Decision)> {
    let files = files.iter().filter(|(name, _)| !paired(name));
    files
        .filter_map(|&(name, file)| Some((name, file?)))
        .collect()
}

/// The one item of `items`; `None` where it holds none or several.
fn only<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let one = items.next()?;
    items.next().is_none().then_some(one)
}

/// The name of the decision whose file is `path`, from the graph's root.
pub(super) fn name(path: &str) -> Option<&str> {
    let stem = path
        .strip_prefix(DECISIONS_DIR)?
        .strip_prefix('/')?
        .strip_suffix(".toml")?;
    (!stem.contains('/')).then_some(stem)
}

/// The blobs each of `commits` took away or added where it took a
/// decision file away and added another: those its moves are read from
/// ([`moved`]).
pub(super) fn moving<'l>(
    commits: impl Iterator<Item = &'l LogCommit>,
) -> impl Iterator<Item = &'l Oid> {
    commits.flat_map(|commit| {
        let files = commit
            .files
            .iter()
            .filter(|file| name(&file.path).is_some());
        let files: Vec<&FileBlobs> = files.collect();
        let taken = files.iter().filter(|file| file.after.is_none());
        let added = files.iter().filter(|file| file.before.is_none());
        let taken: Vec<&Oid> = taken.filter_map(|file| file.before.as_ref()).collect();
        let added: Vec<&Oid> = added.filter_map(|file| file.after.as_ref()).collect();
        match taken.is_empty() || added.is_empty() {
            true => Vec::new(),
            false => [taken, added].concat(),
        }
    })
}

/// What each step of a stretch moved ([`moved`]), and the renames their
/// moves chain.
#[derive(Debug, Default)]
pub(super) struct Moves<'d> {
    /// By commit, what it moved, where it moved any.
    commits: BTreeMap<&'d Oid, BTreeMap<&'d str, &'d str>>,
    /// What the step from the branch's commit to the disk moved.
    disk: BTreeMap<&'d str, &'d str>,
    renames: Renames<'d>,
}

impl<'d> Moves<'d> {
    /// What each of `commits`, the oldest first, moved, the files each
    /// took away and added read from `read`, the decisions of the blobs
    /// read.
    pub(super) fn of_commits(
        commits: impl Iterator<Item = &'d LogCommit>,
        read: &'d BTreeMap<Oid, Decision>,
    ) -> Self {
        let mut moves = Self::default();
        for commit in commits {
            let files: Vec<(&str, &FileBlobs)> = commit
                .files
                .iter()
                .filter_map(|file| Some((name(&file.path)?, file)))
                .collect();
            let (mut taken, mut added): (Vec<Moving<'d>>, Vec<Moving<'d>>) = (vec![], vec![]);
            for &(name, file) in &files {
                match (&file.before, &file.after) {
                    (Some(before), None) => taken.push((name, read.get(before))),
                    (None, Some(after)) => added.push((name, read.get(after))),
                    (Some(_), Some(_)) | (None, None) => {}
                }
            }
            let step = moved(&Writer::of(commit), &taken, &added);
            let left = files
                .iter()
                .map(|(name, file)| (*name, file.after.is_some()));
            moves.renames.step(left, &step);
            if !step.is_empty() {
                moves.commits.insert(&commit.id, step);
            }
        }
        moves
    }

    /// The moves, then the step from the branch's commit `head` to `disk`,
    /// the graph on disk, which a hand edit wrote: `unsettled` the files
    /// on disk that differ from `head`, each with its blob there, read from
    /// `read`.
    pub(super) fn with_disk(
        mut self,
        head: &str,
        unsettled: &[&'d FileBlobs],
        read: &'d BTreeMap<Oid, Decision>,
        disk: &'d ProjectState,
    ) -> Self {
        let (mut taken, mut added, mut left) = (Vec::new(), Vec::new(), Vec::new());
        for file in unsettled {
            let Some(name) = name(&file.path) else {
                continue;
            };
            let now = disk.decision_file(name);
            match (&file.before, now) {
                (Some(before), None) => taken.push((name, read.get(before))),
                (None, Some(now)) => added.push((name, Some(now))),
                (Some(_), Some(_)) | (None, None) => {}
            }
            left.push((name, now.is_some()));
        }
        let writer = Writer::Hand {
            parent: head.to_owned(),
        };
        self.disk = moved(&writer, &taken, &added);
        self.renames.step(left.into_iter(), &self.disk);
        self
    }

    /// What the commit `id` moved; `None` where it moved nothing.
    pub(super) fn of_commit(&self, id: &Oid) -> Option<&BTreeMap<&'d str, &'d str>> {
        self.commits.get(id)
    }

    /// What the step to the disk moved.
    pub(super) fn of_disk(&self) -> &BTreeMap<&'d str, &'d str> {
        &self.disk
    }

    /// The renames the moves chain, `before` the side before
    /// ([`Renames::of`]).
    pub(super) fn renamed<T>(self, before: &BTreeMap<String, T>) -> BTreeMap<String, String> {
        self.renames.of(before)
    }
}

/// The renames the steps of a stretch chain, fed the oldest first: where
/// each file a step left came from by moves.
#[derive(Debug, Default)]
struct Renames<'d> {
    /// By each name a step left a file under, the name the first move of
    /// its chain took away, where moves brought it.
    came: BTreeMap<&'d str, &'d str>,
    /// Each name a step changed, and whether the last that did left a
    /// file under it.
    left: BTreeMap<&'d str, bool>,
}

impl<'d> Renames<'d> {
    /// Note a step that changed `files`, each by name with whether it left
    /// one, and `moved`, what it moved ([`moved`]).
    fn step(
        &mut self,
        files: impl Iterator<Item = (&'d str, bool)>,
        moved: &BTreeMap<&'d str, &'d str>,
    ) {
        let carried: Vec<(&'d str, &'d str)> = moved
            .iter()
            .map(|(&to, &from)| (to, self.came.get(from).copied().unwrap_or(from)))
            .collect();
        for (name, left) in files {
            if !left {
                self.came.remove(name);
            }
            self.left.insert(name, left);
        }
        self.came.extend(carried);
    }

    /// By each name the stretch's end holds a file under, the name of
    /// `before`, the side before, that its chain of moves started from:
    /// only where the end holds no file under the name before, and the
    /// side before none under the name after, as git pairs a file deleted
    /// with one added. A name `before` lacks had no file there.
    fn of<T>(self, before: &BTreeMap<String, T>) -> BTreeMap<String, String> {
        let renames = self.came.into_iter().filter(|&(to, from)| {
            let gone = self.left.get(from) == Some(&false);
            to != from && gone && before.contains_key(from) && !before.contains_key(to)
        });
        renames
            .map(|(to, from)| (to.to_owned(), from.to_owned()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::{AcceptedText, Status};
    use crate::store::testing::sample_decision;

    /// A proposal never accepted of the choice `choice`, created at the
    /// second `second` of a minute.
    fn proposal(choice: &str, second: u8) -> Decision {
        let mut decision = sample_decision("project");
        decision.choice = choice.to_owned();
        decision.created = format!("2025-06-01T10:00:{second:02}Z").parse().unwrap();
        decision.status = Status::Proposed {
            accepted_text: None,
        };
        decision
    }

    /// `decision` accepted as the choice `accepted`, kept by a revision.
    fn keeping(mut decision: Decision, accepted: &str) -> Decision {
        decision.status = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: accepted.to_owned(),
                reason: decision.reason.clone(),
                alternatives: Vec::new(),
                via: None,
                proof: None,
            }),
        };
        decision
    }

    fn tool() -> Writer {
        Writer::Tool
    }

    fn hand() -> Writer {
        Writer::Hand {
            parent: "head".to_owned(),
        }
    }

    /// A tool's step pairs a file it added with the one it took away by
    /// the same decision, then by the same accepted text, then by the same
    /// `created`; a decision that matches none of them stays added.
    #[test]
    fn a_tool_s_step_moves_by_decision_then_accepted_text_then_created() {
        let (same, rewritten) = (proposal("same", 1), proposal("rewritten", 2));
        let kept = keeping(proposal("kept", 3), "accepted");
        let created = proposal("created", 2);
        let revised = keeping(proposal("revised", 4), "accepted");
        let other = proposal("other", 5);
        let taken = [
            ("same", Some(&same)),
            ("kept", Some(&kept)),
            ("rewritten", Some(&rewritten)),
        ];
        let added = [
            ("same-new", Some(&same)),
            ("kept-new", Some(&revised)),
            ("rewritten-new", Some(&created)),
            ("recorded", Some(&other)),
        ];

        let moved = moved(&tool(), &taken, &added);

        assert_eq!(
            moved,
            BTreeMap::from([
                ("kept-new", "kept"),
                ("rewritten-new", "rewritten"),
                ("same-new", "same"),
            ])
        );
    }

    /// A hand step moves by the same decision or accepted text alone: a
    /// file written by hand with a `created` it copied moves nothing.
    #[test]
    fn a_hand_step_never_moves_by_created() {
        let (old, new) = (proposal("old", 1), proposal("new", 1));
        let taken = [("old", Some(&old))];

        let copied = moved(&hand(), &taken, &[("new", Some(&new))]);
        let same = moved(&hand(), &taken, &[("renamed", Some(&old))]);

        assert_eq!(copied, BTreeMap::new());
        assert_eq!(same, BTreeMap::from([("renamed", "old")]));
    }

    /// Two decisions of one batch share `created`: where a step rewrote
    /// both and moved both, the rule that matches each to both pairs none,
    /// though a stricter rule still pairs a file that matches one alone.
    #[test]
    fn a_rule_that_matches_several_files_pairs_none_of_them() {
        let (a, b) = (proposal("a", 1), proposal("b", 1));
        let (a_rewritten, b_rewritten) = (proposal("a, rewritten", 1), proposal("b, rewritten", 1));
        let taken = [("a", Some(&a)), ("b", Some(&b))];

        let both = moved(
            &tool(),
            &taken,
            &[("c", Some(&a_rewritten)), ("d", Some(&b_rewritten))],
        );
        let one_kept = moved(
            &tool(),
            &taken,
            &[("c", Some(&a)), ("d", Some(&b_rewritten))],
        );

        assert_eq!(both, BTreeMap::new());
        assert_eq!(one_kept, BTreeMap::from([("c", "a"), ("d", "b")]));
    }

    /// The steps of a stretch chain their moves: a name moved twice is one
    /// rename from the name the side before held; a name moved away and
    /// then recorded anew, or moved from a name the side before lacked,
    /// is none.
    #[test]
    fn moves_chain_into_renames_from_the_side_before() {
        let before: BTreeMap<String, ()> = ["old", "again"].map(|n| (n.to_owned(), ())).into();
        let mut renames = Renames::default();
        renames.step(
            [
                ("old", false),
                ("mid", true),
                ("again", false),
                ("moved", true),
            ]
            .into_iter(),
            &BTreeMap::from([("mid", "old"), ("moved", "again")]),
        );
        renames.step(
            [("mid", false), ("new", true), ("again", true)].into_iter(),
            &BTreeMap::from([("new", "mid")]),
        );
        renames.step(
            [("recorded", false), ("later", true)].into_iter(),
            &BTreeMap::from([("later", "recorded")]),
        );

        let renamed = renames.of(&before);

        assert_eq!(
            renamed,
            BTreeMap::from([("new".to_owned(), "old".to_owned())])
        );
    }
}
