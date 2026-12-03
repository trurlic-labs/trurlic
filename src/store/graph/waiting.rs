//! What of a decision waits for the owner's answer. No key of a decision
//! states it; [`waits`] is the one place it is judged, and the queue, the
//! commit gate, `accept` and a review's accepted changes read it through
//! [`ProjectState::waiting`]. A [`Label`] states the facts of the file
//! instead, a revision under a removal and its text's origin among them,
//! and its removal is the one this judges.
//!
//! [`Label`]: super::Label

use super::state::ProjectState;
use crate::store::model::{AcceptedText, Decision, Removal, Status};

/// A decision that waits for the owner's answer: what the answer is about,
/// the change that put it there and whether it asks the owner first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Waiting<'s> {
    pub(crate) waits: Waits<'s>,
    /// The change that put it in the queue: the one that proposed its
    /// removal where one waits, else the one that last wrote its text.
    pub(crate) origin: Option<&'s str>,
    /// [`ProjectState::asks_first`] of the decision.
    pub(crate) asks_first: bool,
}

/// What of a decision the owner's answer is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Waits<'s> {
    /// A decision never accepted.
    Proposal,
    /// A revision of the text the owner accepted, which it keeps.
    Revision(&'s AcceptedText),
    /// The removal or merge of a decision the owner accepted; a revision
    /// of it waits behind the removal, which the answer is about.
    Removal(&'s Removal),
}

impl ProjectState {
    /// What of `decision` waits for the owner's answer; `None` when it is
    /// accepted with nothing waiting.
    #[must_use]
    pub(crate) fn waiting<'s>(&self, decision: &'s Decision) -> Option<Waiting<'s>> {
        let (waits, origin) = waits(decision)?;
        Some(Waiting {
            waits,
            origin,
            asks_first: self.asks_first(decision),
        })
    }
}

/// What of `decision` waits for the owner's answer and the change that put
/// it there: a `[removal]` under its own origin, whatever the status, else
/// a proposed decision's text under the decision's; `None` when it is
/// accepted with nothing waiting.
pub(super) fn waits(decision: &Decision) -> Option<(Waits<'_>, Option<&str>)> {
    match (&decision.removal, &decision.status) {
        (Some(removal), _) => Some((Waits::Removal(removal), removal.origin.as_deref())),
        (None, Status::Accepted { .. }) => None,
        (None, Status::Proposed { accepted_text }) => {
            let waits = accepted_text
                .as_ref()
                .map_or(Waits::Proposal, Waits::Revision);
            Some((waits, decision.origin.as_deref()))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::store::graph::Label;
    use crate::store::model::{AcceptedText, Decision, Removal, RemovalKind, Status, StatusName};
    use crate::store::testing::{empty_state, sample_decision};

    use super::Waits;

    fn text() -> AcceptedText {
        AcceptedText {
            choice: "accepted".to_owned(),
            reason: "why".to_owned(),
            alternatives: Vec::new(),
            via: None,
            proof: None,
        }
    }

    fn removal() -> Removal {
        Removal {
            origin: Some("removed".to_owned()),
            stopped: false,
            kind: RemovalKind::Remove { repoint_to: None },
        }
    }

    /// A decision of each status, each written under the origin `written`,
    /// without a removal and with one.
    fn each_decision() -> Vec<Decision> {
        let statuses = [
            Status::Accepted { via: None },
            Status::Proposed {
                accepted_text: None,
            },
            Status::Proposed {
                accepted_text: Some(text()),
            },
        ];
        let mut decisions = Vec::new();
        for status in statuses {
            let mut decision = sample_decision("store");
            decision.origin = Some("written".to_owned());
            decision.status = status;
            let mut with_removal = decision.clone();
            with_removal.removal = Some(removal());
            decisions.extend([decision, with_removal]);
        }
        decisions
    }

    /// Each status with and without a removal: an accepted decision waits
    /// for nothing, a proposal and a revision under their own origin, and a
    /// removal under the removal's, over a revision too.
    #[test]
    fn what_waits_is_the_removal_else_the_proposed_text_and_nothing_once_accepted() {
        let state = empty_state();
        let (text, removal) = (text(), removal());
        let removed = Some((Waits::Removal(&removal), Some("removed")));
        let expected = [
            None,
            removed,
            Some((Waits::Proposal, Some("written"))),
            removed,
            Some((Waits::Revision(&text), Some("written"))),
            removed,
        ];

        for (decision, expected) in each_decision().iter().zip(expected) {
            let waiting = state.waiting(decision);

            assert_eq!(
                waiting.map(|w| (w.waits, w.origin)),
                expected,
                "{decision:?}"
            );
        }
    }

    /// A label's facts of the file give what waits as the queue reads it:
    /// the removal it shows under the removal's origin, else a proposed
    /// text under the origin it shows, a revision where it shows one; so a
    /// brief or a decision's page that shows a revision under a removal
    /// cannot disagree with the queue that asks the removal.
    #[test]
    fn a_label_s_facts_of_the_file_give_what_waits_and_its_origin() {
        let state = empty_state();
        for decision in each_decision() {
            let label = Label::of(&decision, state.asks_first(&decision));
            let given = match (label.removal, label.status, &decision.status) {
                (Some(removal), ..) => Some((Waits::Removal(removal), removal.origin.as_deref())),
                (None, StatusName::Accepted, _) => None,
                (None, StatusName::Proposed, Status::Proposed { accepted_text })
                    if label.revised =>
                {
                    let text = accepted_text.as_ref();
                    text.map(|text| (Waits::Revision(text), label.origin))
                }
                (None, StatusName::Proposed, _) => Some((Waits::Proposal, label.origin)),
            };

            let waiting = state.waiting(&decision);

            assert_eq!(waiting.map(|w| (w.waits, w.origin)), given, "{decision:?}");
            assert_eq!(label.revised, decision.status.is_revision(), "{decision:?}");
        }
    }
}
