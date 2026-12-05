//! What a change did to the decisions themselves: each decision it
//! added, removed, merged into another or revised, compared field by field
//! between the two sides of the graph, and each with the origin the side
//! after records for it, by which a report groups them.
//!
//! The side after records an origin for what wrote one: a removal's own
//! `origin`, and a decision's where the change added it or changed its
//! text, its proof included, as every write of text sets it. A deleted file
//! and a revision of name, anchors, edges, component or status alone record
//! none: the `origin` the decision holds then names whatever change last
//! wrote its text.
//!
//! A decision whose file the change gave a `[removal]` is removed, its
//! removal waiting for the owner; one whose file the change deleted is
//! removed too, the owner's confirmation where its removal waited before
//! or an `accept` deleted it. A decision removed whose every anchor
//! another decision the change revised or added gained, or whose removal
//! names it, is merged into that one; one whose file git paired with a
//! file of another name is renamed, its fields compared across the two
//! names. A revision that changes nothing a reader judges (its `created`,
//! its `origin`, its file's layout) is no item. A file on the side before
//! that is no decision is listed as unread.

use std::collections::{BTreeMap, BTreeSet};

use crate::store::{
    AcceptedText, Anchor, Decision, ProjectState, Proof, RemovalKind, Status, StatusName,
};

/// The decisions a change changed, as the side before holds them, and
/// which names it changed on the side after.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GraphSides {
    /// By name, the decision its file held before the change; `None` where
    /// that file is no decision. A name absent had no file.
    pub(crate) before: BTreeMap<String, Option<Decision>>,
    /// By name, the decision of each file of the side after, where that
    /// side is not the graph loaded: a shared graph's decisions at the last
    /// commit of an origin. A name absent holds no decision there.
    pub(crate) after: Option<BTreeMap<String, Decision>>,
    /// The names whose file the change wrote or deleted on the side after.
    pub(crate) changed: BTreeSet<String>,
    /// The name each renamed file took, to the name it had.
    pub(crate) renamed: BTreeMap<String, String>,
    /// The revision that holds the side before of each name in `before`.
    pub(crate) holders: BTreeMap<String, String>,
    /// The names whose file an `accept` of the change deleted.
    pub(crate) confirmed: BTreeSet<String>,
    /// Where a shared graph's history tells who wrote each file, the names
    /// whose file an `accept` of the change wrote or deleted: an accepted
    /// text of any other name that the side before did not hold, a hand
    /// edit wrote. `None` where the sides cannot tell an `accept` from a
    /// hand edit, as the project's diff cannot.
    pub(crate) answered: Option<BTreeSet<String>>,
}

impl GraphSides {
    /// Whether the sides hold the writes of one origin alone: a shared
    /// graph's commits of that origin, the side after at its last.
    pub(crate) fn is_of_one_origin(&self) -> bool {
        self.after.is_some()
    }

    /// The decision of the file `name` on the side after, governing or
    /// removed, where the change wrote it: from `after`, or from `state`,
    /// the graph loaded.
    pub(super) fn now<'s>(&'s self, state: &'s ProjectState, name: &str) -> Option<&'s Decision> {
        if !self.changed.contains(name) {
            return None;
        }
        match &self.after {
            Some(after) => after.get(name),
            None => state.decision_file(name),
        }
    }
}

/// One decision the change changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Revision<'s> {
    pub(crate) name: &'s str,
    /// The origin the side after records for it; `None` where it records
    /// none.
    pub(crate) origin: Option<&'s str>,
    pub(crate) kind: RevisionKind<'s>,
}

/// What the change did to one decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RevisionKind<'s> {
    Added {
        choice: &'s str,
    },
    Removed {
        choice: &'s str,
        accepted: bool,
        gone: Gone,
    },
    /// Removed into another decision: the one its removal names, or one of
    /// the change that gained its anchors.
    Merged {
        into: &'s str,
        choice: &'s str,
        accepted: bool,
        gone: Gone,
    },
    /// Revised in place, or under another name where `from` names the one
    /// its file had.
    Revised {
        from: Option<&'s str>,
        fields: Fields<'s>,
    },
    /// Its file before the change is no decision.
    Unread,
}

/// Where a removed decision is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gone {
    /// Its file holds it, its removal waiting for the owner.
    Waits,
    /// Its file is deleted, the owner's answer to a removal that waited.
    Confirmed,
    /// Its file is deleted with no removal waiting before.
    Deleted,
}

/// The fields a revision changed, each `[before, after]` or what it added
/// and removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Fields<'s> {
    pub(crate) choice: Option<[&'s str; 2]>,
    pub(crate) reason: bool,
    pub(crate) alternatives: Delta<&'s str>,
    pub(crate) proof: bool,
    pub(crate) component: Option<[&'s str; 2]>,
    pub(crate) anchors: Delta<String>,
    pub(crate) depends_on: Delta<&'s str>,
    pub(crate) status: Option<[StatusName; 2]>,
}

/// What a list gained and lost, each in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Delta<T> {
    pub(crate) added: Vec<T>,
    pub(crate) removed: Vec<T>,
}

impl<T> Default for Delta<T> {
    fn default() -> Self {
        Self {
            added: Vec::new(),
            removed: Vec::new(),
        }
    }
}

impl<T> Delta<T> {
    fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }
}

impl<'s> Fields<'s> {
    /// The fields the text of `decision`, a revision, changes of
    /// `accepted`, the text the owner accepted that it keeps: what the
    /// owner's answer takes or rejects.
    pub(crate) fn revised(accepted: &'s AcceptedText, decision: &'s Decision) -> Self {
        text_fields(Text::kept(accepted), Text::of(decision))
    }

    /// The name of each field it changed, as a decision file keys it, in
    /// the order of its fields.
    pub(crate) fn names(&self) -> Vec<&'static str> {
        let changed = [
            ("choice", self.choice.is_some()),
            ("reason", self.reason),
            ("alternatives", !self.alternatives.is_empty()),
            ("proof", self.proof),
            ("component", self.component.is_some()),
            ("anchors", !self.anchors.is_empty()),
            ("depends_on", !self.depends_on.is_empty()),
            ("status", self.status.is_some()),
        ];
        let changed = changed.into_iter().filter(|(_, changed)| *changed);
        changed.map(|(name, _)| name).collect()
    }

    /// Whether it changed the text, the fields whose write sets `origin`.
    fn changes_text(&self) -> bool {
        self.choice.is_some() || self.reason || !self.alternatives.is_empty() || self.proof
    }

    fn is_empty(&self) -> bool {
        self.choice.is_none()
            && !self.reason
            && self.alternatives.is_empty()
            && !self.proof
            && self.component.is_none()
            && self.anchors.is_empty()
            && self.depends_on.is_empty()
            && self.status.is_none()
    }
}

/// What the change `sides` made of the decisions, `state` the graph of
/// the side after, grouped by `origin`, those under none first, then by
/// name.
pub(crate) fn interdiff<'s>(sides: &'s GraphSides, state: &'s ProjectState) -> Vec<Revision<'s>> {
    let renamed_from: BTreeSet<&str> = sides.renamed.values().map(String::as_str).collect();
    let names: BTreeSet<&'s str> = sides
        .before
        .keys()
        .chain(&sides.changed)
        .map(String::as_str)
        .collect();
    let mut revisions: Vec<Revision<'s>> = names
        .into_iter()
        .filter_map(|name| {
            let (origin, kind) = revision(name, sides, state, &renamed_from)?;
            Some(Revision { name, origin, kind })
        })
        .collect();
    revisions.sort_by(|a, b| (a.origin, a.name).cmp(&(b.origin, b.name)));
    revisions
}

/// What the change `sides` made of the decision `name`, with the origin
/// the side after records for it; `None` where it made nothing of it, or
/// where `name` is one of `renamed_from`, listed under the name it now has.
fn revision<'s>(
    name: &'s str,
    sides: &'s GraphSides,
    state: &'s ProjectState,
    renamed_from: &BTreeSet<&str>,
) -> Option<(Option<&'s str>, RevisionKind<'s>)> {
    let from = sides.renamed.get(name).map(String::as_str);
    let before = sides.before.get(from.unwrap_or(name));
    let revision = match (before, sides.now(state, name)) {
        // The name a file was renamed from is listed under its new one.
        (_, None) if renamed_from.contains(name) && sides.changed.contains(name) => return None,
        (Some(None), _) => (None, RevisionKind::Unread),
        (None, None) => return None,
        (None, Some(new)) => (
            new.origin.as_deref(),
            RevisionKind::Added {
                choice: &new.choice,
            },
        ),
        (Some(Some(old)), None) => {
            let gone = match old.removal.is_some() || sides.confirmed.contains(name) {
                true => Gone::Confirmed,
                false => Gone::Deleted,
            };
            let into = match &old.removal {
                Some(removal) => removal_into(&removal.kind),
                None => merged_into(name, old, sides, state),
            };
            (None, removed(old, into, gone))
        }
        (Some(Some(old)), Some(new)) if old.removal.is_none() && new.removal.is_some() => {
            let into = new.removal.as_ref().and_then(|r| removal_into(&r.kind));
            let origin = new.removal.as_ref().and_then(|r| r.origin.as_deref());
            (origin, removed(old, into, Gone::Waits))
        }
        (Some(Some(old)), Some(new)) => {
            let fields = fields(old, new);
            if fields.is_empty() && from.is_none() {
                return None;
            }
            let origin = new.origin.as_deref().filter(|_| fields.changes_text());
            (origin, RevisionKind::Revised { from, fields })
        }
    };
    Some(revision)
}

/// `old`, removed into `into` where it is merged, as `gone` says.
fn removed<'s>(old: &'s Decision, into: Option<&'s str>, gone: Gone) -> RevisionKind<'s> {
    let accepted = old.status.ever_accepted();
    match into {
        Some(into) => RevisionKind::Merged {
            into,
            choice: &old.choice,
            accepted,
            gone,
        },
        None => RevisionKind::Removed {
            choice: &old.choice,
            accepted,
            gone,
        },
    }
}

/// The decision a removal merges into; `None` for a removal that merges
/// none.
fn removal_into(kind: &RemovalKind) -> Option<&str> {
    match kind {
        RemovalKind::Merge { into } => Some(into),
        RemovalKind::Remove { .. } => None,
    }
}

/// The names the change added, each a decision no file held before.
pub(crate) fn recorded<'s>(revisions: &[Revision<'s>]) -> BTreeSet<&'s str> {
    let added = revisions
        .iter()
        .filter(|r| matches!(r.kind, RevisionKind::Added { .. }));
    added.map(|revision| revision.name).collect()
}

/// The decision of the change that gained every anchor of `old`, named
/// `name` and removed, the first by name; `None` where `old` has none or
/// no such decision is.
fn merged_into<'s>(
    name: &str,
    old: &Decision,
    sides: &'s GraphSides,
    state: &'s ProjectState,
) -> Option<&'s str> {
    if old.anchors.is_empty() {
        return None;
    }
    let gained = |survivor: &str, decision: &Decision| {
        let had = match sides.before.get(survivor) {
            Some(Some(before)) => old.anchors.is_subset(&before.anchors),
            Some(None) | None => false,
        };
        !had && old.anchors.is_subset(&decision.anchors)
    };
    let survivors = sides
        .changed
        .iter()
        .filter(|survivor| survivor.as_str() != name);
    let mut survivors =
        survivors.filter_map(|survivor| Some((survivor, sides.now(state, survivor)?)));
    survivors
        .find(|(survivor, decision)| gained(survivor, decision))
        .map(|(survivor, _)| survivor.as_str())
}

/// The text of a decision the owner accepts: what an `accept` takes of a
/// proposal and a revision keeps of the accepted decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Text<'s> {
    pub(super) choice: &'s str,
    reason: &'s str,
    alternatives: &'s [String],
    proof: Option<&'s Proof>,
}

impl<'s> Text<'s> {
    /// The text `decision` holds.
    fn of(decision: &'s Decision) -> Self {
        Self {
            choice: &decision.choice,
            reason: &decision.reason,
            alternatives: &decision.alternatives,
            proof: decision.proof.as_ref(),
        }
    }

    /// The text `accepted`, kept by a revision, holds.
    fn kept(accepted: &'s AcceptedText) -> Self {
        Self {
            choice: &accepted.choice,
            reason: &accepted.reason,
            alternatives: &accepted.alternatives,
            proof: accepted.proof.as_ref(),
        }
    }

    /// The text `decision` holds as accepted: its own where it is
    /// accepted, the one a revision keeps; `None` for a proposal never
    /// accepted.
    pub(super) fn accepted(decision: &'s Decision) -> Option<Self> {
        match &decision.status {
            Status::Accepted { .. } => Some(Self::of(decision)),
            Status::Proposed {
                accepted_text: Some(text),
            } => Some(Self::kept(text)),
            Status::Proposed {
                accepted_text: None,
            } => None,
        }
    }
}

/// The fields of the text `new` changed of `old`, the others unchanged:
/// the one comparison of two texts that a revision of the change and a
/// revision of an accepted text are both read by.
fn text_fields<'s>(old: Text<'s>, new: Text<'s>) -> Fields<'s> {
    Fields {
        choice: (old.choice != new.choice).then_some([old.choice, new.choice]),
        reason: old.reason != new.reason,
        alternatives: delta(
            old.alternatives.iter().map(String::as_str),
            new.alternatives.iter().map(String::as_str),
        ),
        proof: old.proof != new.proof,
        ..Fields::default()
    }
}

/// The fields `new` changed of `old`.
fn fields<'s>(old: &'s Decision, new: &'s Decision) -> Fields<'s> {
    let changed = |a: &'s str, b: &'s str| (a != b).then_some([a, b]);
    let (old_status, new_status) = (old.status.kind(), new.status.kind());
    Fields {
        component: changed(&old.component, &new.component),
        anchors: delta(
            old.anchors.iter().map(Anchor::to_string),
            new.anchors.iter().map(Anchor::to_string),
        ),
        depends_on: delta(
            old.depends_on.iter().map(String::as_str),
            new.depends_on.iter().map(String::as_str),
        ),
        status: (old_status != new_status).then_some([old_status, new_status]),
        ..text_fields(Text::of(old), Text::of(new))
    }
}

/// What `new` holds that `old` does not, and the reverse, each in its own
/// order.
fn delta<T: Ord + Clone>(old: impl Iterator<Item = T>, new: impl Iterator<Item = T>) -> Delta<T> {
    let (old, new): (Vec<T>, Vec<T>) = (old.collect(), new.collect());
    let (in_old, in_new): (BTreeSet<&T>, BTreeSet<&T>) =
        (old.iter().collect(), new.iter().collect());
    Delta {
        added: new
            .iter()
            .filter(|t| !in_old.contains(t))
            .cloned()
            .collect(),
        removed: old
            .iter()
            .filter(|t| !in_new.contains(t))
            .cloned()
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Removal;
    use crate::store::testing::{empty_state, sample_decision};

    fn decision(choice: &str, anchors: &[&str], origin: Option<&str>) -> Decision {
        let mut decision = sample_decision("store");
        decision.choice = choice.to_owned();
        decision.origin = origin.map(str::to_owned);
        decision.status = Status::Proposed {
            accepted_text: None,
        };
        decision.anchors = anchors
            .iter()
            .map(|file| Anchor::new((*file).into(), None).unwrap())
            .collect();
        decision
    }

    fn accepted(choice: &str, anchors: &[&str]) -> Decision {
        let mut decision = decision(choice, anchors, None);
        decision.status = Status::Accepted { via: None };
        decision
    }

    /// `decision` with a removal waiting under origin `c`, into `into`.
    fn waiting(mut decision: Decision, into: Option<&str>, stopped: bool) -> Decision {
        decision.removal = Some(Removal {
            origin: Some("c".to_owned()),
            stopped,
            kind: match into {
                Some(into) => RemovalKind::Merge { into: into.into() },
                None => RemovalKind::Remove { repoint_to: None },
            },
        });
        decision
    }

    /// Each kind of change to a decision is one item, grouped by origin: an
    /// added one, a revised one with the fields it changed, one deleted,
    /// one merged into a decision that gained its anchors, one renamed,
    /// one whose old file is no decision, two whose removal the change
    /// proposed, governing and not, and one whose waiting removal the
    /// owner confirmed; a revision of its `created` alone is none.
    #[test]
    fn each_change_to_a_decision_is_one_item_grouped_by_origin() {
        let mut touched_created = decision("same", &[], Some("b"));
        let before = BTreeMap::from([
            (
                "revised".to_owned(),
                Some(decision("old", &["src/a.rs"], Some("b"))),
            ),
            ("gone".to_owned(), Some(decision("gone", &[], None))),
            ("merged".to_owned(), Some(accepted("merged", &["src/m.rs"]))),
            (
                "survivor".to_owned(),
                Some(decision("s", &["src/s.rs"], None)),
            ),
            ("old-name".to_owned(), Some(decision("r", &[], None))),
            ("broken".to_owned(), None),
            ("dated".to_owned(), Some(touched_created.clone())),
            ("waits".to_owned(), Some(accepted("w", &[]))),
            ("stopped".to_owned(), Some(accepted("st", &[]))),
            (
                "confirmed".to_owned(),
                Some(waiting(accepted("c", &[]), None, true)),
            ),
        ]);
        touched_created.created = crate::store::Timestamp::now().unwrap();
        let mut state = empty_state();
        let after = [
            ("revised", decision("new", &["src/b.rs"], Some("b"))),
            ("survivor", decision("s", &["src/m.rs", "src/s.rs"], None)),
            ("added", decision("added", &[], Some("a"))),
            ("new-name", decision("r", &[], None)),
            ("broken", decision("fixed", &[], None)),
            ("dated", touched_created),
            (
                "waits",
                waiting(accepted("w", &[]), Some("survivor"), false),
            ),
            ("stopped", waiting(accepted("st", &[]), None, true)),
        ];
        for (name, decision) in after {
            state.place(name.to_owned(), decision);
        }
        let names = [
            "revised",
            "gone",
            "merged",
            "survivor",
            "added",
            "old-name",
            "new-name",
            "broken",
            "dated",
            "waits",
            "stopped",
            "confirmed",
        ];
        let sides = GraphSides {
            before,
            changed: names.iter().map(|n| (*n).to_owned()).collect(),
            renamed: BTreeMap::from([("new-name".to_owned(), "old-name".to_owned())]),
            ..GraphSides::default()
        };

        let found = interdiff(&sides, &state);

        let listed: Vec<(Option<&str>, &str)> = found.iter().map(|r| (r.origin, r.name)).collect();
        assert_eq!(
            listed,
            [
                (None, "broken"),
                (None, "confirmed"),
                (None, "gone"),
                (None, "merged"),
                (None, "new-name"),
                (None, "survivor"),
                (Some("a"), "added"),
                (Some("b"), "revised"),
                (Some("c"), "stopped"),
                (Some("c"), "waits"),
            ]
        );
        let kind = |name: &str| &found.iter().find(|r| r.name == name).unwrap().kind;
        assert_eq!(*kind("broken"), RevisionKind::Unread);
        let removed = |choice, accepted, gone| RevisionKind::Removed {
            choice,
            accepted,
            gone,
        };
        assert_eq!(*kind("gone"), removed("gone", false, Gone::Deleted));
        assert_eq!(*kind("stopped"), removed("st", true, Gone::Waits));
        assert_eq!(*kind("confirmed"), removed("c", true, Gone::Confirmed));
        let merged = |choice, gone| RevisionKind::Merged {
            into: "survivor",
            choice,
            accepted: true,
            gone,
        };
        assert_eq!(*kind("merged"), merged("merged", Gone::Deleted));
        assert_eq!(*kind("waits"), merged("w", Gone::Waits));
        assert_eq!(
            *kind("new-name"),
            RevisionKind::Revised {
                from: Some("old-name"),
                fields: Fields::default()
            }
        );
        let RevisionKind::Revised { from: None, fields } = kind("revised") else {
            panic!("{:?}", kind("revised"));
        };
        assert_eq!(fields.choice, Some(["old", "new"]));
        assert_eq!(fields.anchors.added, ["src/b.rs"]);
        assert_eq!(fields.anchors.removed, ["src/a.rs"]);
        assert!(!fields.reason && !fields.proof && fields.status.is_none());
        assert_eq!(recorded(&found), BTreeSet::from(["added"]));
    }

    /// A revision names the origin its side after records: that of a text
    /// the change wrote, never the one a deleted file or a revision of
    /// anchors alone leaves from an earlier text.
    #[test]
    fn a_revision_names_only_the_origin_its_side_after_records() {
        let before = BTreeMap::from([
            (
                "rewritten".to_owned(),
                Some(decision("old", &[], Some("earlier"))),
            ),
            (
                "reanchored".to_owned(),
                Some(decision("same", &[], Some("earlier"))),
            ),
            (
                "deleted".to_owned(),
                Some(decision("gone", &[], Some("earlier"))),
            ),
        ]);
        let mut state = empty_state();
        state.place("rewritten".to_owned(), decision("new", &[], Some("later")));
        let reanchored = decision("same", &["src/a.rs"], Some("earlier"));
        state.place("reanchored".to_owned(), reanchored);
        let sides = GraphSides {
            before,
            changed: ["rewritten", "reanchored", "deleted"]
                .map(str::to_owned)
                .into(),
            ..GraphSides::default()
        };

        let found = interdiff(&sides, &state);

        let origins: Vec<(&str, Option<&str>)> = found.iter().map(|r| (r.name, r.origin)).collect();
        assert_eq!(
            origins,
            [
                ("deleted", None),
                ("reanchored", None),
                ("rewritten", Some("later"))
            ]
        );
    }

    /// A revision of the reason alone, read against the text the owner
    /// accepted, changes no choice and is named by that field alone.
    #[test]
    fn a_revision_of_the_reason_alone_names_the_reason_and_no_choice() {
        let revision = decision("same", &[], None);
        let accepted = AcceptedText {
            choice: "same".to_owned(),
            reason: "The reason the owner accepted".to_owned(),
            alternatives: Vec::new(),
            via: None,
            proof: None,
        };

        let fields = Fields::revised(&accepted, &revision);

        assert_eq!(fields.choice, None);
        assert_eq!(fields.names(), ["reason"]);
    }

    /// Where the side after is not the graph loaded, its decisions are
    /// read from it, and a file deleted by an `accept` is the owner's
    /// confirmation.
    #[test]
    fn a_side_after_of_its_own_and_an_accept_s_deletion_are_read() {
        let mut state = empty_state();
        state.place("edited".to_owned(), decision("on disk", &[], None));
        let sides = GraphSides {
            before: BTreeMap::from([
                ("edited".to_owned(), Some(decision("old", &[], None))),
                ("answered".to_owned(), Some(accepted("a", &[]))),
            ]),
            after: Some(BTreeMap::from([(
                "edited".to_owned(),
                decision("at the origin's last commit", &[], None),
            )])),
            changed: ["edited", "answered"].map(str::to_owned).into(),
            confirmed: BTreeSet::from(["answered".to_owned()]),
            ..GraphSides::default()
        };

        let found = interdiff(&sides, &state);

        let RevisionKind::Revised { fields, .. } = &found[1].kind else {
            panic!("{found:?}");
        };
        assert_eq!(fields.choice, Some(["old", "at the origin's last commit"]));
        assert_eq!(
            found[0].kind,
            RevisionKind::Removed {
                choice: "a",
                accepted: true,
                gone: Gone::Confirmed
            }
        );
    }
}
