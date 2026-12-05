//! The forms `accept` puts to the owner, in no surface's words: a message
//! and a choice of answers, one of them recommended. A surface renders a
//! form as it can and returns the place of the choice taken.
//!
//! The order: each decision that asks the owner first is asked alone,
//! first, then each revision and each removal alone, in the queue's
//! order. The rest, proposals that ask no one first, are asked one by one
//! when the call names them, and together when it names their `origin`:
//! consecutive whole items in one form while its text fits
//! [`MAX_FORM_BYTES`], one answer for all of them, or each asked alone.
//!
//! Every form fits [`MAX_FORM_BYTES`] by construction: a decision is asked
//! only when each text of its file keeps its rule (`question.rs`), so its
//! name, origin, choices and alternatives are within their limits; a form
//! alone cuts the reason to [`MAX_FORM_REASON_BYTES`] and offers at most
//! [`MAX_FORM_ALTERNATIVES`] alternatives, saying how many more the file
//! holds; a form of several grows by whole items while it fits.

use std::collections::VecDeque;
use std::fmt::Write;

use crate::budget::MAX_FORM_BYTES;
use crate::store::{ProofKind, RemovalKind};

use super::question::{Question, Waits};

/// The bytes of a reason a form shows; the rest is the file's.
const MAX_FORM_REASON_BYTES: usize = 600;

/// The alternatives a form offers to prefer, each numbered by a digit; the
/// rest are the file's, counted. Nine at their limit keep a form alone
/// within [`MAX_FORM_BYTES`].
const MAX_FORM_ALTERNATIVES: usize = 9;

/// A form put to the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Form {
    pub(crate) message: String,
    pub(crate) choices: Vec<Choice>,
    /// The choice the form recommends, its default; none where accepting
    /// is not offered.
    pub(crate) recommended: Option<usize>,
}

/// One answer a form offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Choice {
    pub(crate) title: String,
    pub(crate) answer: FormAnswer,
}

/// What a choice answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormAnswer {
    /// Accept the proposed text, or confirm the removal.
    Accept,
    /// Reject the proposed text, or keep the decision whose removal waits.
    Reject,
    /// Prefer the alternative at this place: written nowhere, returned.
    Prefer(usize),
    AcceptAll,
    RejectAll,
    /// Ask each item of the form alone.
    Each,
}

impl Choice {
    /// The value a surface sends for this choice, spelled once here.
    pub(crate) fn value(&self) -> String {
        match self.answer {
            FormAnswer::Accept => "accept".into(),
            FormAnswer::Reject => "reject".into(),
            FormAnswer::Prefer(index) => format!("option-{}", index + 1),
            FormAnswer::AcceptAll => "accept-all".into(),
            FormAnswer::RejectAll => "reject-all".into(),
            FormAnswer::Each => "each".into(),
        }
    }
}

impl Form {
    /// The bytes of its text, the measure [`MAX_FORM_BYTES`] bounds.
    pub(crate) fn bytes(&self) -> usize {
        let choices = self.choices.iter();
        let each = choices.map(|choice| choice.title.len() + choice.value().len());
        self.message.len() + each.sum::<usize>()
    }
}

/// A form still to ask, and the questions it answers, by place.
#[derive(Debug)]
pub(super) struct Pending {
    pub(super) form: Form,
    pub(super) items: Vec<usize>,
}

/// The forms that ask `questions`, in the order the module states; the
/// proposals that ask no one first together when `together`.
pub(super) fn forms(questions: &[Question], together: bool) -> VecDeque<Pending> {
    let alone = |question: &Question| {
        !together || question.asks_first || !matches!(question.waits, Waits::Proposal)
    };
    let (first, rest): (Vec<_>, Vec<_>) = questions
        .iter()
        .enumerate()
        .partition(|(_, question)| alone(question));
    let mut forms: VecDeque<Pending> = first
        .into_iter()
        .map(|(index, question)| single(index, question))
        .collect();
    let mut chunk: Vec<(usize, &Question)> = Vec::new();
    for item in rest {
        chunk.push(item);
        if chunk.len() > 1 && batch(&chunk).bytes() > MAX_FORM_BYTES {
            chunk.pop();
            forms.push_back(grouped(std::mem::take(&mut chunk)));
            chunk.push(item);
        }
    }
    if !chunk.is_empty() {
        forms.push_back(grouped(chunk));
    }
    forms
}

/// The form of `items`, each a question and its place: one alone, or
/// several together.
fn grouped(items: Vec<(usize, &Question)>) -> Pending {
    match items.as_slice() {
        &[(index, question)] => single(index, question),
        _ => Pending {
            form: batch(&items),
            items: items.into_iter().map(|(index, _)| index).collect(),
        },
    }
}

/// The form that asks `question`, at `index` of the call's questions,
/// alone.
pub(super) fn single(index: usize, question: &Question) -> Pending {
    Pending {
        form: match &question.waits {
            Waits::Removal(kind) => removal(question, kind),
            Waits::Proposal | Waits::Revision { .. } => proposal(question),
        },
        items: vec![index],
    }
}

/// A proposal or a revision: its text, accepted as proposed, an
/// alternative preferred, or rejected.
fn proposal(question: &Question) -> Form {
    let mut choices = Vec::new();
    let recommended = match question.unresolved {
        true => None,
        false => {
            choices.push(Choice {
                title: format!("Accept: {}", question.choice),
                answer: FormAnswer::Accept,
            });
            Some(0)
        }
    };
    let offered = question.alternatives.iter().take(MAX_FORM_ALTERNATIVES);
    for (index, alternative) in offered.enumerate() {
        choices.push(Choice {
            title: format!("Prefer: {alternative}"),
            answer: FormAnswer::Prefer(index),
        });
    }
    let reject = match question.waits {
        Waits::Revision { .. } => "Reject: return to the accepted text",
        Waits::Proposal | Waits::Removal(_) => "Reject: remove the decision",
    };
    choices.push(Choice {
        title: reject.into(),
        answer: FormAnswer::Reject,
    });
    Form {
        message: proposal_message(question),
        choices,
        recommended,
    }
}

/// The message of a proposal's or a revision's form: what it is, its
/// text, of a revision the accepted choice where it changes it and the
/// fields it changes, why it cannot be accepted while unresolved, and how many
/// alternatives its file holds past those offered.
fn proposal_message(question: &Question) -> String {
    let mut message = format!("`{}`", question.name);
    match &question.waits {
        Waits::Revision { .. } => message.push_str(" revises a decision you accepted"),
        Waits::Proposal | Waits::Removal(_) => message.push_str(" is proposed"),
    }
    describe(&mut message, question);
    let _ = write!(message, "\nChoice: {}", question.choice);
    if let Waits::Revision {
        accepted_choice,
        changed,
    } = &question.waits
    {
        revision_lines(&mut message, accepted_choice.as_deref(), changed);
    }
    let _ = write!(message, "\nWhy: {}", cut_reason(&question.reason));
    if question.unresolved {
        message.push_str(
            "\nUnresolved: an anchor or its proof's test does not resolve in this tree, so \
             it can be rejected, or answered once it resolves, not accepted.",
        );
    }
    let more = question
        .alternatives
        .len()
        .saturating_sub(MAX_FORM_ALTERNATIVES);
    if more > 0 {
        let _ = write!(
            message,
            "\nThe first {MAX_FORM_ALTERNATIVES} alternatives are offered; {more} more are in its \
             file."
        );
    }
    message
}

/// The lines of a revision's form, after its choice: `accepted_choice`, the
/// choice the owner accepted where the revision changes it, then the
/// fields it `changed` of the accepted text.
fn revision_lines(message: &mut String, accepted_choice: Option<&str>, changed: &[String]) {
    if let Some(accepted_choice) = accepted_choice {
        let _ = write!(
            message,
            "\nAccepted choice, which this revises: {accepted_choice}"
        );
    }
    if !changed.is_empty() {
        let _ = write!(message, "\nRevised: {}", changed.join(", "));
    }
}

/// A removal or merge that waits: confirmed, or the decision kept.
fn removal(question: &Question, kind: &RemovalKind) -> Form {
    let what = match kind {
        RemovalKind::Merge { into } => format!("is to be merged into `{into}`"),
        RemovalKind::Remove {
            repoint_to: Some(heir),
        } => format!("is to be removed, its dependents pointed at `{heir}`"),
        RemovalKind::Remove { repoint_to: None } => "is to be removed".to_owned(),
    };
    let mut message = format!("`{}` {what}", question.name);
    describe(&mut message, question);
    let _ = write!(message, "\nChoice: {}", question.choice);
    let confirm = match kind {
        RemovalKind::Merge { into } => format!("Confirm: merge it into `{into}`"),
        RemovalKind::Remove { .. } => "Confirm: remove it".to_owned(),
    };
    Form {
        message,
        choices: vec![
            Choice {
                title: confirm,
                answer: FormAnswer::Accept,
            },
            Choice {
                title: "Keep it".into(),
                answer: FormAnswer::Reject,
            },
        ],
        recommended: Some(0),
    }
}

/// The proposals of `items`, which ask no one first, as one form: a line
/// each, answered for all or each alone.
fn batch(items: &[(usize, &Question)]) -> Form {
    let count = items.len();
    let mut message = format!("{count} proposed decisions, none of which asks the owner first");
    if let Some(origin) = items.first().and_then(|(_, first)| first.origin.as_deref()) {
        let _ = write!(message, ", proposed by `{origin}`");
    }
    message.push(':');
    for (place, (_, question)) in items.iter().enumerate() {
        let unresolved = match question.unresolved {
            true => ", unresolved: not accepted until it resolves",
            false => "",
        };
        let _ = write!(
            message,
            "\n{}. `{}` [{}{unresolved}]: {}",
            place + 1,
            question.name,
            held(question.held_by),
            question.choice
        );
    }
    Form {
        message,
        choices: vec![
            Choice {
                title: format!("Accept all {count}"),
                answer: FormAnswer::AcceptAll,
            },
            Choice {
                title: format!("Reject all {count}: remove them"),
                answer: FormAnswer::RejectAll,
            },
            Choice {
                title: "Answer each".into(),
                answer: FormAnswer::Each,
            },
        ],
        recommended: Some(0),
    }
}

/// The marks of a question asked alone, after its first words: who
/// proposed it, whether it asks first, what holds it.
fn describe(message: &mut String, question: &Question) {
    if let Some(origin) = &question.origin {
        let _ = write!(message, ", proposed by `{origin}`");
    }
    message.push('.');
    if question.asks_first {
        message.push_str(" It asks the owner first.");
    }
    let _ = write!(message, " {}.", capitalized(held(question.held_by)));
}

/// What holds a decision, as a form marks it.
fn held(held_by: Option<ProofKind>) -> &'static str {
    match held_by {
        Some(ProofKind::Rule) => "held by a rule",
        Some(ProofKind::Test) => "held by a test",
        None => "on trust",
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// `reason` within [`MAX_FORM_REASON_BYTES`], cut at a character boundary
/// and marked.
fn cut_reason(reason: &str) -> String {
    if reason.len() <= MAX_FORM_REASON_BYTES {
        return reason.to_owned();
    }
    let mut keep = MAX_FORM_REASON_BYTES;
    while !reason.is_char_boundary(keep) {
        keep -= 1;
    }
    format!("{}...", reason.get(..keep).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::limits::{
        MAX_ALTERNATIVE_BYTES, MAX_CHOICE_BYTES, MAX_NAME_BYTES, MAX_NODE_FILE_BYTES,
        MAX_ORIGIN_BYTES, MAX_TEXT_FIELD_BYTES,
    };
    use crate::store::testing::{empty_state, sample_decision};

    /// `bytes` of a text a form shows, of a character that takes two.
    fn text(bytes: usize) -> String {
        "\u{e9}".repeat(bytes / 2)
    }

    /// A question at every limit a decision asked keeps, its name `n`
    /// padded to its limit, waiting as `waits`, with `alternatives`
    /// alternatives at their limit.
    fn worst(n: usize, waits: Waits, alternatives: usize) -> Question {
        Question {
            name: format!("{n:0>MAX_NAME_BYTES$}"),
            key: empty_state().text_key("a", &sample_decision("auth")),
            waits,
            asks_first: true,
            choice: text(MAX_CHOICE_BYTES),
            alternatives: vec![text(MAX_ALTERNATIVE_BYTES); alternatives],
            reason: text(MAX_TEXT_FIELD_BYTES),
            held_by: Some(ProofKind::Test),
            origin: Some(text(MAX_ORIGIN_BYTES)),
            unresolved: false,
        }
    }

    /// A form alone, with the most alternatives at their limit a node file
    /// holds, for a revision and a merge of the longest names: within the
    /// bound, offering the first alternatives and counting the rest.
    #[test]
    fn a_form_alone_at_every_limit_fits_its_bound_and_counts_the_alternatives_it_leaves() {
        let most = MAX_NODE_FILE_BYTES / MAX_ALTERNATIVE_BYTES;
        let revision = Waits::Revision {
            accepted_choice: Some(text(MAX_CHOICE_BYTES)),
            changed: ["choice", "reason", "alternatives", "proof"]
                .map(str::to_owned)
                .into(),
        };
        let into = format!("{:0>MAX_NAME_BYTES$}", 1);
        let merge = Waits::Removal(RemovalKind::Merge { into });

        let revised = single(0, &worst(0, revision, most)).form;
        let merged = single(0, &worst(0, merge, most)).form;

        assert!(revised.bytes() <= MAX_FORM_BYTES, "{}", revised.bytes());
        assert!(merged.bytes() <= MAX_FORM_BYTES, "{}", merged.bytes());
        let prefers = revised
            .choices
            .iter()
            .filter(|choice| matches!(choice.answer, FormAnswer::Prefer(_)));
        assert_eq!(prefers.count(), MAX_FORM_ALTERNATIVES);
        let more = format!("{} more are in its file", most - MAX_FORM_ALTERNATIVES);
        assert!(revised.message.contains(&more), "{}", revised.message);
    }

    /// Proposals at every limit, enough to need several forms: each form
    /// within the bound, every proposal in one of them, in order.
    #[test]
    fn worst_case_proposals_past_one_form_are_cut_into_forms_each_within_the_bound() {
        let questions: Vec<Question> = (0..200)
            .map(|n| {
                let mut question = worst(n, Waits::Proposal, 1);
                question.asks_first = false;
                question
            })
            .collect();

        let forms = forms(&questions, true);

        assert!(forms.len() > 2, "{}", forms.len());
        for pending in &forms {
            let bytes = pending.form.bytes();
            assert!(bytes <= MAX_FORM_BYTES, "{bytes}");
        }
        let items: Vec<usize> = forms
            .iter()
            .flat_map(|pending| pending.items.clone())
            .collect();
        assert_eq!(items, (0..200).collect::<Vec<_>>());
    }
}
