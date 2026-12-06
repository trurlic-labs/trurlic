//! The asking and the one write: each form put to the owner in turn, no
//! lock held, then every answer given written by the store's one write
//! of answers, each with the key of the text the owner was shown.
//!
//! A declined form leaves its items waiting and the next form is asked.
//! A cancelled one, or a line to the owner that fails, ends the asking:
//! the answers given before stand and are written as one commit, and
//! every item not answered is listed. A preferred alternative is written
//! nowhere: it comes back with the prompt that has an agent revise the
//! decision to it.

use std::collections::{BTreeSet, VecDeque};

use crate::store::{Answer, Answered, Effect, Store, Unanswered, Verdict};
use crate::tools::result::ToolError;
use crate::tools::spec::tool::Outcome;

use super::form::{FormAnswer, Pending, single};
use super::owner::{Owner, Reply, Unasked, Via};
use super::question::{NotAsked, Question, check_acceptances};
use super::result::{Accepted, AnsweredItem, Done, Preferred, Refused, RefusedKind};

/// What the owner answered over the forms of one call.
#[derive(Debug, Default)]
pub(super) struct Gathered {
    /// Each question answered, by place, with the verdict.
    pub(super) verdicts: Vec<(usize, Verdict)>,
    /// Each question an alternative of which the owner prefers: its place
    /// and the alternative's.
    pub(super) preferred: Vec<(usize, usize)>,
    /// The questions left waiting, by place.
    unanswered: Vec<usize>,
    /// Why the asking ended before every form was answered.
    stopped: Option<String>,
}

/// Put `forms`, which ask `questions`, to `owner` in turn. Refused when
/// the owner cannot be asked the first.
pub(super) fn gather(
    questions: &[Question],
    mut forms: VecDeque<Pending>,
    owner: &mut dyn Owner,
) -> Outcome<Gathered> {
    let mut gathered = Gathered::default();
    let mut asked = false;
    while let Some(pending) = forms.pop_front() {
        let reply = match owner.ask(&pending.form) {
            Ok(reply) => reply,
            Err(Unasked::NoForm(why)) if !asked => return Err(ToolError::cannot_ask(&why)),
            Err(Unasked::NoForm(why) | Unasked::Lost(why)) => {
                gathered.stop(why, pending, forms);
                break;
            }
        };
        asked = true;
        let answer = match reply {
            Reply::Chose(place) => pending.form.choices.get(place).map(|choice| choice.answer),
            Reply::Declined => {
                gathered.unanswered.extend(&pending.items);
                continue;
            }
            Reply::Cancelled => {
                gathered.stop("the owner stopped the asking".into(), pending, forms);
                break;
            }
        };
        let Some(answer) = answer else {
            let why = "the owner's answer is no choice the form offers".to_owned();
            gathered.stop(why, pending, forms);
            break;
        };
        gathered.take(answer, &pending.items, questions, &mut forms);
    }
    Ok(gathered)
}

impl Gathered {
    /// `answer`, given to the form that asks `items` of `questions`: a
    /// verdict or a preference for each, or each put next to the owner in
    /// a form of its own, ahead of `forms`.
    fn take(
        &mut self,
        answer: FormAnswer,
        items: &[usize],
        questions: &[Question],
        forms: &mut VecDeque<Pending>,
    ) {
        let items = items.iter().copied();
        match answer {
            FormAnswer::Accept | FormAnswer::AcceptAll => {
                self.verdicts
                    .extend(items.map(|item| (item, Verdict::Accept)));
            }
            FormAnswer::Reject | FormAnswer::RejectAll => {
                self.verdicts
                    .extend(items.map(|item| (item, Verdict::Reject)));
            }
            FormAnswer::Prefer(alternative) => {
                self.preferred.extend(items.map(|item| (item, alternative)));
            }
            FormAnswer::Each => {
                let each = items
                    .rev()
                    .filter_map(|item| Some((item, questions.get(item)?)));
                for (item, question) in each {
                    forms.push_front(single(item, question));
                }
            }
        }
    }

    /// End the asking at `pending` for `why`: its items and those of
    /// every form after it wait.
    fn stop(&mut self, why: String, pending: Pending, rest: VecDeque<Pending>) {
        self.unanswered.extend(pending.items);
        self.unanswered
            .extend(rest.into_iter().flat_map(|form| form.items));
        self.stopped = Some(why);
    }
}

/// Write what `gathered` holds of `questions` through `owner`'s surface,
/// in one commit, and say what became of each answer, with the names the
/// call gave that were `not_asked`.
pub(super) fn written(
    store: &Store,
    questions: &[Question],
    not_asked: Vec<(String, NotAsked)>,
    gathered: Gathered,
    via: Via,
) -> Outcome<Accepted> {
    let answered: Vec<(&Question, Verdict)> = gathered
        .verdicts
        .iter()
        .filter_map(|&(item, verdict)| Some((questions.get(item)?, verdict)))
        .collect();
    let effects = write(store, questions, &answered, via)?;
    let mut result = Accepted {
        dropped_edges: effects.dropped_edges,
        stopped: gathered.stopped,
        ..Accepted::default()
    };
    let refused = not_asked.into_iter();
    result.refused = refused
        .map(|(name, why)| Refused::of(name, RefusedKind::from(why)))
        .collect();
    for ((question, _), effect) in answered.into_iter().zip(effects.effects) {
        result.record(question, effect);
    }
    let preferred = gathered
        .preferred
        .iter()
        .filter_map(|&(item, alternative)| {
            let question = questions.get(item)?;
            let text = question.alternatives.get(alternative)?;
            Some(Preferred::of(question, alternative, text))
        });
    result.preferred = preferred.collect();
    let unanswered = gathered
        .unanswered
        .iter()
        .filter_map(|&item| questions.get(item));
    // clone: the result names each decision left waiting.
    result.unanswered = unanswered.map(|question| question.name.clone()).collect();
    Ok(result)
}

/// `answered`, of `questions`, written by the store's one write of
/// answers with the key each question was shown, those with an anchor or
/// a proof's test that does not resolve named; no write for none. Refused, under the lock,
/// while the graph holds an acceptance by hand ([`check_acceptances`]).
fn write(
    store: &Store,
    questions: &[Question],
    answered: &[(&Question, Verdict)],
    via: Via,
) -> Outcome<Answered> {
    if answered.is_empty() {
        return Ok(Answered::default());
    }
    let answers: Vec<Answer> = answered
        .iter()
        .map(|&(question, verdict)| Answer {
            // clone: the store takes each answer whole.
            name: question.name.clone(),
            key: question.key,
            verdict,
        })
        .collect();
    let unresolved: BTreeSet<&str> = questions
        .iter()
        .filter(|question| question.unresolved)
        .map(|question| question.name.as_str())
        .collect();
    let mut writer = store.begin_write()?;
    // A hand edit made while the owner answered is judged again here.
    check_acceptances(store, writer.state())?;
    Ok(writer.answer(&answers, via.accepted_via(), &unresolved)?)
}

impl Accepted {
    /// The answer to `question`, whose write had `effect`, in the result:
    /// written, with whether it is accepted on trust or kept with its
    /// removal's effects standing, or refused.
    fn record(&mut self, question: &Question, effect: Effect) {
        // clone: the result names each decision it answered.
        let name = question.name.clone();
        let done = match effect {
            Effect::Accepted => Done::Accepted,
            Effect::Removed => Done::Removed,
            Effect::Restored => Done::Restored,
            Effect::Confirmed => Done::Confirmed,
            Effect::Kept { effects_stand } => {
                if effects_stand {
                    self.effects_stand.push(name.clone());
                }
                Done::Kept
            }
            Effect::Unanswered(why) => {
                self.refused.push(Refused::unanswered(name, &why));
                return;
            }
        };
        if done == Done::Accepted && question.held_by.is_none() {
            self.on_trust.push(name.clone());
        }
        self.answered.push(AnsweredItem {
            decision: name,
            outcome: done,
        });
    }
}

impl From<NotAsked> for RefusedKind {
    fn from(why: NotAsked) -> Self {
        match why {
            NotAsked::Unknown => Self::Unknown,
            NotAsked::NotWaiting => Self::NotWaiting,
            NotAsked::TextFault => Self::TextFault,
            NotAsked::Changed => Self::Changed,
        }
    }
}

impl Refused {
    /// The answer to `decision` the write refused, for `why`.
    fn unanswered(decision: String, why: &Unanswered) -> Self {
        match why {
            Unanswered::Gone => Self::of(decision, RefusedKind::Gone),
            Unanswered::Changed => Self::of(decision, RefusedKind::Changed),
            Unanswered::NotWaiting => Self::of(decision, RefusedKind::NotWaiting),
            Unanswered::Unresolved => Self::of(decision, RefusedKind::Unresolved),
            Unanswered::Breaks(rule) => Self {
                decision,
                kind: RefusedKind::Rule,
                message: format!("its answer would break `{}`: {rule}", rule.as_str()),
            },
        }
    }
}
