//! What `accept` asks the owner: each decision the call selects that
//! waits for an answer, in the queue's order, with what the owner judges
//! it by; the names it cannot ask, each with why; and the refusal of the
//! whole call while the graph holds an accepted text a hand edit wrote.

use std::collections::BTreeSet;

use crate::sources;
use crate::store::{ProjectState, ProofKind, RemovalKind, Store, TextKey, text_faulty};
use crate::tools::result::ToolError;
use crate::tools::review::{AcceptedItem, accepted_by_hand};
use crate::tools::spec::tool::Outcome;
use crate::tools::status::{QueueItem, ranked};

/// The decisions a call names: by name, or every one an `origin` put in
/// the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Selection {
    Names(Vec<String>),
    Origin(String),
}

/// One decision put to the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Question {
    pub(super) name: String,
    /// The key of the text the question shows, which the write compares.
    pub(super) key: TextKey,
    pub(super) waits: Waits,
    pub(super) asks_first: bool,
    pub(super) choice: String,
    pub(super) alternatives: Vec<String>,
    pub(super) reason: String,
    /// What holds it beyond its text; `None` on trust.
    pub(super) held_by: Option<ProofKind>,
    /// The change that put it in the queue.
    pub(super) origin: Option<String>,
    /// An anchor or its proof's test does not resolve in the calling
    /// tree: it can be rejected, not accepted.
    pub(super) unresolved: bool,
}

/// What of a decision waits for the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Waits {
    /// A decision never accepted.
    Proposal,
    /// A revision of the text the owner accepted, `accepted_choice` its
    /// choice where the revision changes it, `changed` the fields it
    /// changes, by name.
    Revision {
        accepted_choice: Option<String>,
        changed: Vec<String>,
    },
    /// The removal or merge of a decision the owner accepted.
    Removal(RemovalKind),
}

/// A name the call gives that is not asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotAsked {
    /// No decision file has it.
    Unknown,
    /// Accepted, with nothing waiting.
    NotWaiting,
    /// A text of its file breaks its rule, and may hide what it shows.
    TextFault,
    /// Its text is not the one a surface showed, by the key it gave.
    Changed,
}

/// What a selection asks and what it cannot.
#[derive(Debug, Default)]
pub(super) struct Questions {
    pub(super) asked: Vec<Question>,
    pub(super) not_asked: Vec<(String, NotAsked)>,
}

/// The questions `selection` makes of `state`, in the queue's order, with
/// the anchors and tests that do not resolve in the tree at `store`'s code
/// root.
/// Refused while the graph holds an acceptance by hand
/// ([`check_acceptances`]), and for an origin under which nothing waits.
pub(super) fn questions(
    store: &Store,
    state: &ProjectState,
    selection: &Selection,
) -> Outcome<Questions> {
    check_acceptances(store, state)?;
    let origin = match selection {
        Selection::Names(_) => None,
        Selection::Origin(origin) => Some(origin.as_str()),
    };
    let named = named(selection)?;
    let (items, _) = ranked(state, origin);
    let selected = items
        .into_iter()
        .filter(|item| origin.is_some() || named.contains(item.decision.as_str()));
    let mut questions = Questions::default();
    for item in selected {
        match question(state, item) {
            Some(Ok(question)) => questions.asked.push(question),
            Some(Err(not_asked)) => questions.not_asked.push(not_asked),
            None => {}
        }
    }
    match selection {
        Selection::Names(names) => questions.not_waiting(state, names),
        Selection::Origin(origin) if questions.is_empty() => {
            let message = format!("nothing proposed by `{origin}` waits for the owner's answer");
            return Err(ToolError::invalid("origin", message));
        }
        Selection::Origin(_) => {}
    }
    questions.mark_unresolved(store, state);
    Ok(questions)
}

/// Refused while `state`, the graph of `store`, holds an accepted text its
/// history, where `shared`, tells a hand edit wrote: an `accept` commit
/// would seal it, as the stretch `check` judges starts after the last.
pub(super) fn check_acceptances(store: &Store, state: &ProjectState) -> Outcome<()> {
    let by_hand = accepted_by_hand(store, state)?;
    if by_hand.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = by_hand.iter().map(AcceptedItem::line).collect();
    Err(ToolError::accepted_by_hand(&lines))
}

/// The names `selection` gives, none for an origin; refused when one is
/// given twice.
fn named(selection: &Selection) -> Outcome<BTreeSet<&str>> {
    let Selection::Names(names) = selection else {
        return Ok(BTreeSet::new());
    };
    let named: BTreeSet<&str> = names.iter().map(String::as_str).collect();
    if named.len() < names.len() {
        let message = "a decision is named twice: name each once";
        return Err(ToolError::invalid("names", message));
    }
    Ok(named)
}

/// The question the queue's `item` makes of `state`, or the name with why
/// it is not asked; `None` when no file has it.
fn question(state: &ProjectState, item: QueueItem) -> Option<Result<Question, (String, NotAsked)>> {
    let decision = state.decision_file(&item.decision)?;
    if text_faulty(&item.decision, decision) {
        return Some(Err((item.decision, NotAsked::TextFault)));
    }
    let waits = match (item.removal, item.revised) {
        (Some(removal), _) => Waits::Removal(removal.kind),
        (None, true) => Waits::Revision {
            accepted_choice: item.accepted_choice,
            changed: item.changed,
        },
        (None, false) => Waits::Proposal,
    };
    Some(Ok(Question {
        key: state.text_key(&item.decision, decision),
        name: item.decision,
        waits,
        asks_first: item.asks_first,
        choice: item.choice,
        // clone: the question outlives the state it reads.
        alternatives: decision.alternatives.clone(),
        reason: decision.reason.clone(),
        held_by: item.held_by,
        origin: item.origin,
        unresolved: false,
    }))
}

impl Questions {
    /// Whether it neither asks nor refuses a name.
    fn is_empty(&self) -> bool {
        self.asked.is_empty() && self.not_asked.is_empty()
    }

    /// Refused, naming `names` and each name with why, when it asks
    /// nothing and every name it refuses is unknown or waits for nothing,
    /// as a selection by origin under which nothing waits is refused.
    pub(super) fn check_waiting(&self) -> Outcome<()> {
        if !self.asked.is_empty() {
            return Ok(());
        }
        let mut each = Vec::new();
        for (name, why) in &self.not_asked {
            let why = match why {
                NotAsked::Unknown => "no decision has this name",
                NotAsked::NotWaiting => "nothing of it waits for an answer",
                NotAsked::TextFault | NotAsked::Changed => return Ok(()),
            };
            each.push(format!("`{name}`: {why}"));
        }
        let message = format!(
            "nothing named waits for the owner's answer: {}",
            each.join("; ")
        );
        Err(ToolError::invalid("names", message))
    }

    /// Each of `names` neither asked nor refused, refused as waiting for
    /// nothing, or as unknown when no file of `state` has it.
    fn not_waiting(&mut self, state: &ProjectState, names: &[String]) {
        for name in names {
            let asked = self.asked.iter().map(|question| &question.name);
            let not_asked = self.not_asked.iter().map(|(name, _)| name);
            if asked.chain(not_asked).any(|given| given == name) {
                continue;
            }
            let why = match state.decision_file(name) {
                Some(_) => NotAsked::NotWaiting,
                None => NotAsked::Unknown,
            };
            // clone: the refusal names what the call gave.
            self.not_asked.push((name.clone(), why));
        }
    }

    /// Mark each question asked whose anchor or proof's test does not
    /// resolve in the tree at `store`'s code root.
    fn mark_unresolved(&mut self, store: &Store, state: &ProjectState) {
        let asked = self.asked.iter().map(|question| &question.name);
        let decisions = asked.filter_map(|name| Some((name, state.decision_file(name)?)));
        let unresolved = sources::unresolved(store, decisions);
        let unresolved: BTreeSet<String> = unresolved.into_iter().map(str::to_owned).collect();
        for question in &mut self.asked {
            question.unresolved = unresolved.contains(&question.name);
        }
    }
}
