//! What a change did to the decisions the owner accepted: each revision,
//! removal and merge of a decision file the change wrote that waits for
//! the owner, the file keeping the accepted text, and each accepted
//! decision whose file the change deleted with no removal waiting, whose
//! text only a commit still holds. What waits from before the change is
//! the queue's, not the change's.

use crate::store::{Decision, ProjectState, RemovalKind, Status, Waits};

use super::interdiff::{Gone, GraphSides, Revision, RevisionKind};

/// One change of a decision the owner accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AcceptedChange<'s> {
    pub(crate) name: &'s str,
    /// The `origin` of the change: a removal's own, else the decision's;
    /// `None` for a deleted file.
    pub(crate) origin: Option<&'s str>,
    /// The choice the owner accepted.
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
}

/// The changes of accepted decisions the change `sides` made: what waits
/// in `state`, the graph of the side after, of the files it changed, and
/// what `revisions` says it deleted, by name, those of `origin` alone
/// where it is given.
pub(crate) fn accepted_changes<'s>(
    state: &'s ProjectState,
    sides: &'s GraphSides,
    revisions: &[Revision<'s>],
    origin: Option<&str>,
) -> Vec<AcceptedChange<'s>> {
    let waiting = state
        .decision_files()
        .filter(|(name, _)| sides.changed.contains(*name))
        .filter_map(|(name, decision)| waiting(state, name, decision));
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
    let mut changes: Vec<AcceptedChange<'s>> = waiting
        .chain(deleted)
        .filter(|change| origin.is_none_or(|origin| change.origin == Some(origin)))
        .collect();
    changes.sort_by_key(|change| change.name);
    changes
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
    /// narrows the list.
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
        let sides = GraphSides {
            before: BTreeMap::from([
                ("deleted".to_owned(), Some(accepted("deleted"))),
                ("never".to_owned(), Some(proposed)),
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
        assert_eq!(names, ["merged", "removed"]);
    }
}
