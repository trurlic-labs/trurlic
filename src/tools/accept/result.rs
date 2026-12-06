//! What `accept` returns: what became of each answer, the alternatives
//! the owner prefers with the prompt that has an agent revise to each,
//! what still waits, and what was refused, each by name. A result past
//! the budget is cut from the tails of its lists, each cut named.

use crate::tools::spec::output::{Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::{Output, Shown};

use super::question::Question;

/// The result of one call.
#[derive(Debug, Default)]
pub(crate) struct Accepted {
    pub(crate) answered: Vec<AnsweredItem>,
    /// The decisions accepted that nothing but their text holds.
    pub(crate) on_trust: Vec<String>,
    /// The decisions kept whose removal's effects on other decisions
    /// stand.
    pub(crate) effects_stand: Vec<String>,
    pub(crate) dropped_edges: usize,
    pub(crate) preferred: Vec<Preferred>,
    pub(crate) unanswered: Vec<String>,
    pub(crate) refused: Vec<Refused>,
    pub(crate) stopped: Option<String>,
}

/// One answer written.
#[derive(Debug)]
pub(crate) struct AnsweredItem {
    pub(crate) decision: String,
    pub(crate) outcome: Done,
}

/// What an answer wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Done {
    /// A proposal or a revision accepted.
    Accepted,
    /// A proposal rejected: its file deleted.
    Removed,
    /// A revision rejected: the accepted text, proof included, its own
    /// again.
    Restored,
    /// A removal confirmed.
    Confirmed,
    /// A removal rejected: the decision stands.
    Kept,
}

impl Done {
    const ALL: [Self; 5] = [
        Self::Accepted,
        Self::Removed,
        Self::Restored,
        Self::Confirmed,
        Self::Kept,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Removed => "removed",
            Self::Restored => "restored",
            Self::Confirmed => "confirmed",
            Self::Kept => "kept",
        }
    }
}

/// An alternative the owner prefers to a decision's choice.
#[derive(Debug)]
pub(crate) struct Preferred {
    pub(crate) decision: String,
    /// Its place among the decision's alternatives, from 1.
    pub(crate) option: usize,
    pub(crate) text: String,
    pub(crate) prompt: String,
}

impl Preferred {
    /// The alternative at `alternative` of `question`, which reads `text`.
    pub(super) fn of(question: &Question, alternative: usize, text: &str) -> Self {
        let name = &question.name;
        let option = alternative + 1;
        Self {
            // clone: the result names the decision.
            decision: name.clone(),
            option,
            text: text.to_owned(),
            prompt: format!(
                "The owner prefers option {option} of `{name}` to its choice: \"{text}\". \
                 Revise `{name}` through apply so its choice states that option and the \
                 present choice becomes an alternative with why it lost; the owner then \
                 answers `{name}` again."
            ),
        }
    }
}

/// A decision the call named whose answer was not written.
#[derive(Debug)]
pub(crate) struct Refused {
    pub(crate) decision: String,
    pub(crate) kind: RefusedKind,
    pub(crate) message: String,
}

/// Why an answer was not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefusedKind {
    /// No decision has the name.
    Unknown,
    /// Accepted, with nothing waiting.
    NotWaiting,
    /// Gone since it was shown.
    Gone,
    /// Its text is not the one the answer was given to: changed since it
    /// was shown, or the key another decision's.
    Changed,
    /// Accepted while an anchor or its proof's test does not resolve in
    /// the calling tree.
    Unresolved,
    /// A text of its file breaks its rule: it is not shown.
    TextFault,
    /// What the answer does would break a rule of the graph.
    Rule,
}

impl RefusedKind {
    const ALL: [Self; 7] = [
        Self::Unknown,
        Self::NotWaiting,
        Self::Gone,
        Self::Changed,
        Self::Unresolved,
        Self::TextFault,
        Self::Rule,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::NotWaiting => "not_waiting",
            Self::Gone => "gone",
            Self::Changed => "changed",
            Self::Unresolved => "unresolved",
            Self::TextFault => "text_fault",
            Self::Rule => "rule",
        }
    }
}

impl Refused {
    /// `decision`, refused for `kind`, which no rule details.
    pub(super) fn of(decision: String, kind: RefusedKind) -> Self {
        let message = match kind {
            RefusedKind::Unknown => "no decision has this name",
            RefusedKind::NotWaiting => "it is accepted, and nothing of it waits for an answer",
            RefusedKind::Gone => "it was removed after it was shown",
            RefusedKind::Changed => {
                "its text is not the one this answer was given to: answer it again as it reads \
                 now"
            }
            RefusedKind::Unresolved => {
                "an anchor or its proof's test does not resolve in this tree: accept it once it \
                 resolves"
            }
            RefusedKind::TextFault => {
                "a text of its file breaks its rule, so it is not shown: `trurlic check` names \
                 it; answer it once the file is fixed"
            }
            RefusedKind::Rule => "its answer would break a rule of the graph",
        };
        Self {
            decision,
            kind,
            message: message.into(),
        }
    }
}

impl Output for Accepted {
    fn declare(fields: &mut Shown<'_, Self>) {
        written_fields(fields);
        left_fields(fields);
    }
}

/// The fields of what the answers wrote: each answer, and what the write
/// did beyond it.
fn written_fields(fields: &mut Shown<'_, Accepted>) {
    fields.required(
        "answered",
        "Each answer written, in the order asked: `accepted`; `removed`, a proposal \
         rejected and its file deleted; `restored`, a revision rejected and the accepted \
         text, its proof included, its own again; `confirmed`, a removal confirmed; \
         `kept`, a removal rejected.",
        &Items {
            item: Nested::<AnsweredItem>::new(),
        },
        |result| &result.answered,
    );
    fields.required(
        "on_trust",
        "The decisions accepted that no rule and no test holds.",
        &Texts,
        |result| &result.on_trust,
    );
    fields.required(
        "effects_stand",
        "The decisions kept whose removal had stopped them governing at once: what it \
         did to other decisions stands, a merge's survivor keeping the anchors and edges \
         it gained, the dependents of a remove pointing at its heir. Revise them if the \
         owner wants it undone.",
        &Texts,
        |result| &result.effects_stand,
    );
    fields.required(
        "dropped_edges",
        "The `depends_on` edges dropped with the rejected proposals they named.",
        &Count,
        |result| &result.dropped_edges,
    );
}

/// The fields of what the answers left: the alternatives preferred, what
/// still waits, what was refused and why the asking stopped.
fn left_fields(fields: &mut Shown<'_, Accepted>) {
    fields.required(
        "preferred",
        "Each alternative the owner prefers to a decision's choice, written nowhere: \
         `prompt` has an agent revise the decision to it.",
        &Items {
            item: Nested::<Preferred>::new(),
        },
        |result| &result.preferred,
    );
    fields.required(
        "unanswered",
        "The decisions asked but not answered: a form declined, or not asked once the \
         asking stopped. They still wait.",
        &Texts,
        |result| &result.unanswered,
    );
    fields.required(
        "refused",
        "The decisions whose answer was not written, each with why.",
        &Items {
            item: Nested::<Refused>::new(),
        },
        |result| &result.refused,
    );
    fields.optional(
        "stopped",
        "Why the asking ended before every form was answered.",
        &Str,
        |result| result.stopped.as_deref(),
    );
}

impl Output for AnsweredItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The decision.", &Str, |item| &item.decision);
        fields.required(
            "outcome",
            "What the answer wrote.",
            &Tag {
                all: &Done::ALL,
                name: Done::as_str,
            },
            |item| &item.outcome,
        );
    }
}

impl Output for Preferred {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The decision.", &Str, |item| &item.decision);
        fields.required(
            "option",
            "The alternative's place in the decision's `alternatives`, from 1.",
            &Count,
            |item| &item.option,
        );
        fields.required(
            "text",
            "The alternative, as the decision states it.",
            &Str,
            |item| &item.text,
        );
        fields.required(
            "prompt",
            "The text that has an agent revise the decision to it.",
            &Str,
            |item| &item.prompt,
        );
    }
}

impl Output for Refused {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The name given.", &Str, |item| &item.decision);
        fields.required(
            "kind",
            "`unknown`: no decision has the name; `not_waiting`: nothing of it waits; \
             `gone`: removed since it was shown; `changed`: its text is not the one the \
             answer was given to; \
             `unresolved`: an anchor or its proof's test does not resolve in this tree; `text_fault`: a text of its \
             file breaks its rule, which `trurlic check` names, so it is not shown; `rule`: the answer would break a rule of the graph.",
            &Tag {
                all: &RefusedKind::ALL,
                name: RefusedKind::as_str,
            },
            |item| &item.kind,
        );
        fields.required("message", "Why, in words.", &Str, |item| &item.message);
    }
}
