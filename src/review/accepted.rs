//! What a change did to the decisions the owner accepted: each revision,
//! removal and merge of a decision file the change wrote that waits for
//! the owner, the file keeping the accepted text; each accepted decision
//! whose file the change deleted with no removal waiting, whose text only
//! a commit still holds; and each accepted text of the side after that the
//! side before held as no decision's accepted text, under its name or
//! under one whose file the change took away, as a rename carries it.
//! Where a shared graph's history tells an `accept` from a hand edit, such
//! a text is listed only where a hand edit wrote it; the project's diff
//! cannot tell them, so there every one is. What waits from before the
//! change is the queue's, not the change's.

use crate::store::{Decision, ProjectState, Proof, RemovalKind, Status, Waits};

use super::interdiff::{Gone, GraphSides, Revision, RevisionKind};

/// One change of a decision the owner accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AcceptedChange<'s> {
    pub(crate) name: &'s str,
    /// The `origin` of the change: a removal's own, else the decision's;
    /// `None` for a deleted file and an acceptance by hand, which no change
    /// of a tool made.
    pub(crate) origin: Option<&'s str>,
    /// The choice the owner accepted; of an acceptance, the one its file
    /// now holds as accepted.
    pub(crate) accepted_choice: &'s str,
    pub(crate) kind: AcceptedKind<'s>,
}

/// What a change did to an accepted decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AcceptedKind<'s> {
    /// A revision waits; `choice` replaces the accepted one if the owner
    /// takes it.
    Revised { choice: &'s str },
    /// A removal waits; the decision's edges move to `heir` once the owner
    /// confirms it. `stopped`: it governs no more meanwhile.
    Removed {
        heir: Option<&'s str>,
        stopped: bool,
    },
    /// A merge into `into` waits, as a removal does.
    Merged { into: &'s str, stopped: bool },
    /// Its file is deleted with no removal waiting before: by hand, or by
    /// a removal confirmed within the change that the side before did not
    /// yet hold. `holder` is the revision that still holds the file.
    Deleted {
        into: Option<&'s str>,
        holder: Option<&'s str>,
    },
    /// Its accepted text is one the side before did not hold, which an
    /// `accept` of the change or a hand edit wrote: the sides cannot tell
    /// which. `holder` is the revision that holds its file before the
    /// change; `None` where its name had no file there.
    Accepted { holder: Option<&'s str> },
    /// As `Accepted`, where the graph's history tells that no `accept`
    /// wrote it: a hand edit did.
    AcceptedByHand { holder: Option<&'s str> },
}

/// The changes of accepted decisions the change `sides` made: the
/// acceptances of the side after, what waits in `state`, the graph of the
/// side after, of the files it changed, and what `revisions` says it
/// deleted, by name. Where `origin` is given, those of another origin are
/// left out; one that records none is listed under every origin, as a
/// loss or an acceptance hidden by a filter is the worse error.
pub(crate) fn accepted_changes<'s>(
    state: &'s ProjectState,
    sides: &'s GraphSides,
    revisions: &[Revision<'s>],
    origin: Option<&str>,
) -> Vec<AcceptedChange<'s>> {
    // A rename carries an accepted text to a name the side before lacked.
    let gone: Vec<Text<'s>> = sides
        .before
        .iter()
        .filter(|(name, _)| sides.now(state, name).is_none())
        .filter_map(|(_, old)| Text::accepted(old.as_ref()?))
        .collect();
    // In the order of `changed`, by name.
    let acceptances: Vec<AcceptedChange<'s>> = sides
        .changed
        .iter()
        .filter_map(|name| acceptance(state, sides, name, &gone))
        .collect();
    // An acceptance is listed alone: its restore undoes what waits too.
    let accepted = |name: &str| {
        acceptances
            .binary_search_by_key(&name, |change| change.name)
            .is_ok()
    };
    let mut changes: Vec<AcceptedChange<'s>> = state
        .decision_files()
        .filter(|(name, _)| sides.changed.contains(*name) && !accepted(name))
        .filter_map(|(name, decision)| waiting(state, name, decision))
        .collect();
    let deleted = revisions.iter().filter_map(|revision| {
        let (into, accepted) = match revision.kind {
            RevisionKind::Removed {
                accepted,
                gone: Gone::Deleted,
                ..
            } => (None, accepted),
            RevisionKind::Merged {
                into,
                accepted,
                gone: Gone::Deleted,
                ..
            } => (Some(into), accepted),
            RevisionKind::Removed { .. }
            | RevisionKind::Merged { .. }
            | RevisionKind::Added { .. }
            | RevisionKind::Revised { .. }
            | RevisionKind::Unread => return None,
        };
        let old = sides.before.get(revision.name)?.as_ref()?;
        accepted.then(|| AcceptedChange {
            name: revision.name,
            origin: revision.origin,
            accepted_choice: accepted_choice(old),
            kind: AcceptedKind::Deleted {
                into,
                holder: sides.holders.get(revision.name).map(String::as_str),
            },
        })
    });
    changes.extend(deleted.chain(acceptances));
    changes.retain(|change| {
        let own = change.origin;
        origin.is_none_or(|origin| own.is_none_or(|own| own == origin))
    });
    changes.sort_by_key(|change| change.name);
    changes
}

/// The acceptance of the decision `name` the change `sides` made, `state`
/// the graph of the side after: an accepted text there that its side
/// before held as no accepted text, nor a name of `gone` did. `None` where
/// there is none, where its side before is no decision, so no text to
/// judge against, or where an `accept` of the change wrote its file.
fn acceptance<'s>(
    state: &'s ProjectState,
    sides: &'s GraphSides,
    name: &'s str,
    gone: &[Text<'_>],
) -> Option<AcceptedChange<'s>> {
    let decision = sides.now(state, name)?;
    let text = Text::accepted(decision)?;
    let before = match sides.before.get(name) {
        Some(Some(old)) => Text::accepted(old),
        Some(None) => return None,
        None => None,
    };
    if before == Some(text) || gone.contains(&text) {
        return None;
    }
    let holder = sides.holders.get(name).map(String::as_str);
    // A hand edit is no change of a tool: it records no origin.
    let (kind, origin) = match &sides.answered {
        None => (
            AcceptedKind::Accepted { holder },
            decision.origin.as_deref(),
        ),
        Some(answered) if answered.contains(name) => return None,
        Some(_) => (AcceptedKind::AcceptedByHand { holder }, None),
    };
    Some(AcceptedChange {
        name,
        origin,
        accepted_choice: text.choice,
        kind,
    })
}

/// The text of a decision the owner accepts: what an `accept` takes of a
/// proposal and a revision keeps of the accepted decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Text<'s> {
    choice: &'s str,
    reason: &'s str,
    alternatives: &'s [String],
    proof: Option<&'s Proof>,
}

impl<'s> Text<'s> {
    /// The text `decision` holds as accepted: its own where it is
    /// accepted, the one a revision keeps; `None` for a proposal never
    /// accepted.
    fn accepted(decision: &'s Decision) -> Option<Self> {
        match &decision.status {
            Status::Accepted { .. } => Some(Self {
                choice: &decision.choice,
                reason: &decision.reason,
                alternatives: &decision.alternatives,
                proof: decision.proof.as_ref(),
            }),
            Status::Proposed {
                accepted_text: Some(text),
            } => Some(Self {
                choice: &text.choice,
                reason: &text.reason,
                alternatives: &text.alternatives,
                proof: text.proof.as_ref(),
            }),
            Status::Proposed {
                accepted_text: None,
            } => None,
        }
    }
}

/// `decision`, named `name`, where a change of it the owner accepted
/// waits in `state` for the owner.
fn waiting<'s>(
    state: &ProjectState,
    name: &'s str,
    decision: &'s Decision,
) -> Option<AcceptedChange<'s>> {
    let waiting = state.waiting(decision)?;
    let kind = match waiting.waits {
        Waits::Removal(removal) => {
            let stopped = removal.stopped;
            match &removal.kind {
                RemovalKind::Remove { repoint_to } => AcceptedKind::Removed {
                    heir: repoint_to.as_deref(),
                    stopped,
                },
                RemovalKind::Merge { into } => AcceptedKind::Merged { into, stopped },
            }
        }
        Waits::Revision(_) => AcceptedKind::Revised {
            choice: &decision.choice,
        },
        Waits::Proposal => return None,
    };
    Some(AcceptedChange {
        name,
        origin: waiting.origin,
        accepted_choice: accepted_choice(decision),
        kind,
    })
}

/// The choice the owner accepted of `decision`: the text a revision keeps,
/// else its own.
fn accepted_choice(decision: &Decision) -> &str {
    match &decision.status {
        Status::Proposed {
            accepted_text: Some(text),
        } => &text.choice,
        Status::Proposed {
            accepted_text: None,
        }
        | Status::Accepted { .. } => &decision.choice,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::review::interdiff;
    use crate::store::testing::{empty_state, sample_decision};
    use crate::store::{AcceptedText, Removal};

    fn accepted(choice: &str) -> Decision {
        let mut decision = sample_decision("store");
        decision.choice = choice.to_owned();
        decision.status = Status::Accepted { via: None };
        decision
    }

    /// A revision, a removal and a merge the change wrote are each listed
    /// with the accepted text, and one that waited before it is not; an
    /// accepted decision deleted with no removal waiting is listed with the
    /// revision that holds it, and one never accepted is not; an origin
    /// narrows the list to its own and to those that record none, as a
    /// deleted file.
    #[test]
    fn what_waits_and_what_was_deleted_of_accepted_decisions_is_listed() {
        let mut state = empty_state();
        let mut revised = accepted("new");
        revised.origin = Some("o".to_owned());
        revised.status = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: "accepted".to_owned(),
                reason: "why".to_owned(),
                alternatives: Vec::new(),
                via: None,
                proof: None,
            }),
        };
        state.place("revised".to_owned(), revised);
        for (name, kind, stopped) in [
            (
                "removed",
                RemovalKind::Remove {
                    repoint_to: Some("heir".to_owned()),
                },
                true,
            ),
            (
                "merged",
                RemovalKind::Merge {
                    into: "survivor".to_owned(),
                },
                false,
            ),
        ] {
            let mut decision = accepted(name);
            decision.removal = Some(Removal {
                origin: Some("p".to_owned()),
                stopped,
                kind,
            });
            state.place(name.to_owned(), decision);
        }
        state.place("kept".to_owned(), accepted("kept"));
        let mut earlier = accepted("earlier");
        earlier.removal = Some(Removal {
            origin: None,
            stopped: false,
            kind: RemovalKind::Remove { repoint_to: None },
        });
        state.place("earlier".to_owned(), earlier);
        let mut proposed = accepted("p");
        proposed.status = Status::Proposed {
            accepted_text: None,
        };
        let mut was_accepted = accepted("accepted");
        was_accepted.reason = "why".to_owned();
        let sides = GraphSides {
            before: BTreeMap::from([
                ("deleted".to_owned(), Some(accepted("deleted"))),
                ("merged".to_owned(), Some(accepted("merged"))),
                ("never".to_owned(), Some(proposed)),
                ("removed".to_owned(), Some(accepted("removed"))),
                ("revised".to_owned(), Some(was_accepted)),
            ]),
            changed: ["deleted", "merged", "never", "removed", "revised"]
                .map(str::to_owned)
                .into(),
            holders: BTreeMap::from([("deleted".to_owned(), "abc".to_owned())]),
            ..GraphSides::default()
        };
        let revisions = interdiff(&sides, &state);

        let all = accepted_changes(&state, &sides, &revisions, None);

        let kinds: Vec<(&str, &str, &AcceptedKind<'_>)> = all
            .iter()
            .map(|c| (c.name, c.accepted_choice, &c.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                (
                    "deleted",
                    "deleted",
                    &AcceptedKind::Deleted {
                        into: None,
                        holder: Some("abc")
                    }
                ),
                (
                    "merged",
                    "merged",
                    &AcceptedKind::Merged {
                        into: "survivor",
                        stopped: false
                    }
                ),
                (
                    "removed",
                    "removed",
                    &AcceptedKind::Removed {
                        heir: Some("heir"),
                        stopped: true
                    }
                ),
                (
                    "revised",
                    "accepted",
                    &AcceptedKind::Revised { choice: "new" }
                ),
            ]
        );
        let of_p = accepted_changes(&state, &sides, &revisions, Some("p"));
        let names: Vec<&str> = of_p.iter().map(|c| c.name).collect();
        assert_eq!(names, ["deleted", "merged", "removed"]);
    }

    /// A text the owner accepted once, kept by a revision.
    fn kept(choice: &str) -> AcceptedText {
        AcceptedText {
            choice: choice.to_owned(),
            reason: "why".to_owned(),
            alternatives: Vec::new(),
            via: None,
            proof: None,
        }
    }

    /// `decision` revised to `choice`, its accepted text `accepted` kept.
    fn revised_to(mut decision: Decision, accepted: &str, choice: &str) -> Decision {
        decision.choice = choice.to_owned();
        decision.reason = "why".to_owned();
        decision.alternatives = Vec::new();
        decision.status = Status::Proposed {
            accepted_text: Some(kept(accepted)),
        };
        decision
    }

    /// What `accepted_changes` lists of the change `sides` and `state`,
    /// the side after: each name, its accepted choice and its kind.
    fn acceptances<'s>(
        state: &'s ProjectState,
        sides: &'s GraphSides,
    ) -> Vec<(&'s str, &'s str, AcceptedKind<'s>)> {
        let revisions = interdiff(sides, state);
        let all = accepted_changes(state, sides, &revisions, None);
        all.into_iter()
            .map(|change| (change.name, change.accepted_choice, change.kind))
            .collect()
    }

    /// The side before and after of six decisions: a proposal accepted, an
    /// accepted choice rewritten, a new file accepted, a revision undone
    /// to its accepted text, a rename and a file that read as no decision.
    fn six() -> (ProjectState, GraphSides) {
        let mut proposal = accepted("p");
        proposal.status = Status::Proposed {
            accepted_text: None,
        };
        let mut state = empty_state();
        state.place("flipped".to_owned(), accepted("p"));
        state.place("rewritten".to_owned(), accepted("rewritten anew"));
        state.place("written".to_owned(), accepted("w"));
        let mut undone = accepted("u");
        undone.reason = "why".to_owned();
        undone.alternatives = Vec::new();
        state.place("undone".to_owned(), undone);
        state.place("renamed".to_owned(), accepted("r"));
        state.place("unread".to_owned(), accepted("x"));
        let sides = GraphSides {
            before: BTreeMap::from([
                ("flipped".to_owned(), Some(proposal)),
                ("rewritten".to_owned(), Some(accepted("rewritten"))),
                (
                    "undone".to_owned(),
                    Some(revised_to(accepted("u"), "u", "v")),
                ),
                ("old".to_owned(), Some(accepted("r"))),
                ("unread".to_owned(), None),
            ]),
            changed: [
                "flipped",
                "old",
                "renamed",
                "rewritten",
                "undone",
                "unread",
                "written",
            ]
            .map(str::to_owned)
            .into(),
            renamed: BTreeMap::from([("renamed".to_owned(), "old".to_owned())]),
            holders: ["flipped", "old", "rewritten", "undone", "unread"]
                .map(|name| (name.to_owned(), "base".to_owned()))
                .into(),
            ..GraphSides::default()
        };
        (state, sides)
    }

    /// Where the sides cannot tell who wrote a file, each accepted text of
    /// the side after that the side before held as no accepted text is an
    /// acceptance, held by the revision of the side before where it had a
    /// file: not one undone to the accepted text, carried by a rename, or
    /// judged against a file that is no decision.
    #[test]
    fn an_accepted_text_the_side_before_did_not_hold_is_an_acceptance() {
        let (state, sides) = six();

        let found = acceptances(&state, &sides);

        let base = Some("base");
        assert_eq!(
            found,
            [
                ("flipped", "p", AcceptedKind::Accepted { holder: base }),
                (
                    "rewritten",
                    "rewritten anew",
                    AcceptedKind::Accepted { holder: base }
                ),
                ("written", "w", AcceptedKind::Accepted { holder: None }),
            ]
        );
    }

    /// Where a shared graph's history tells who wrote each file, an
    /// acceptance is a hand edit's, which records no origin and so is
    /// listed under any, but of a file an `accept` of the change wrote,
    /// which is no acceptance by hand whatever a hand edit did after.
    #[test]
    fn under_a_history_an_acceptance_no_accept_wrote_is_by_hand() {
        let (state, mut sides) = six();
        sides.answered = Some(["flipped".to_owned()].into());

        let found = acceptances(&state, &sides);

        let revisions = interdiff(&sides, &state);
        let elsewhere = accepted_changes(&state, &sides, &revisions, Some("elsewhere"));
        let names: Vec<(&str, Option<&str>)> =
            elsewhere.iter().map(|c| (c.name, c.origin)).collect();
        assert_eq!(names, [("rewritten", None), ("written", None)]);

        let base = Some("base");
        assert_eq!(
            found,
            [
                (
                    "rewritten",
                    "rewritten anew",
                    AcceptedKind::AcceptedByHand { holder: base }
                ),
                (
                    "written",
                    "w",
                    AcceptedKind::AcceptedByHand { holder: None }
                ),
            ]
        );
    }

    /// A revision whose accepted text the change also rewrote is listed
    /// once, as an acceptance, whose restore undoes the revision too.
    #[test]
    fn a_revision_over_an_accepted_text_rewritten_is_one_acceptance() {
        let mut state = empty_state();
        state.place(
            "both".to_owned(),
            revised_to(accepted("b"), "rewritten", "proposed"),
        );
        let sides = GraphSides {
            before: BTreeMap::from([("both".to_owned(), Some(accepted("b")))]),
            changed: ["both".to_owned()].into(),
            ..GraphSides::default()
        };

        let found = acceptances(&state, &sides);

        let kind = AcceptedKind::Accepted { holder: None };
        assert_eq!(found, [("both", "rewritten", kind)]);
    }
}
