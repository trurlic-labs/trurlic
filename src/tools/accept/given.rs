//! Answers a surface gives as data: each decision by name, with the key of
//! the text the surface showed and what the owner chose there. A surface
//! that shows the owner every question itself, the page among them, sends
//! them here: nothing is asked, and the answers end in the same write as
//! every answer, each refused by name where its key is not of its text
//! now. This is the one place answers enter as data, and no tool lists it.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Map, Value};

use crate::discovery::discover;
use crate::store::limits::MAX_LISTED_NAME_BYTES;
use crate::store::{TextKey, Verdict};
use crate::tools::message::Argument;
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{Choice, List, Object, Position, Text};
use crate::tools::spec::tool::{Outcome, parsed};
use crate::tools::spec::{Args, Fields};

use super::answer::{Gathered, written};
use super::owner::Via;
use super::question::{NotAsked, Questions, Selection, Waits, questions};
use super::result::Accepted;

/// The most answers one call gives: a long queue answered at once, under
/// the bound of the body that carries them.
const MAX_GIVEN_ANSWERS: usize = 200;

/// The digits of a key, as the queue and the decision section give it.
const KEY_DIGITS: usize = 32;

/// The arguments of the answers a surface gives.
#[derive(Debug)]
pub(crate) struct GivenArgs {
    answers: Vec<GivenAnswer>,
}

/// One answer as given.
#[derive(Debug)]
struct GivenAnswer {
    name: String,
    key: String,
    answer: Mark,
    option: Option<usize>,
}

/// What the owner chose of a decision.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Mark {
    /// The schema walk's value; a parse takes the one given.
    #[default]
    Accept,
    Reject,
    Prefer,
}

const MARKS: [(&str, Mark); 3] = [
    ("accept", Mark::Accept),
    ("reject", Mark::Reject),
    ("prefer", Mark::Prefer),
];

impl Args for GivenArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let answers = List {
            item: Object::<GivenAnswer>::new(),
            min_items: 1,
            max_items: MAX_GIVEN_ANSWERS,
        };
        let answers = fields.required(
            "answers",
            "The owner's answers, a decision named once.",
            &answers,
        );
        Self { answers }
    }
}

impl Args for GivenAnswer {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let name = fields.required(
            "name",
            "The decision.",
            &Text {
                max_bytes: MAX_LISTED_NAME_BYTES,
            },
        );
        let key = fields.required(
            "key",
            "The key of the text the owner was shown, as `status` gave it: an answer whose key \
             is not of its decision's text as it reads now is refused by name (`changed`).",
            &Text {
                max_bytes: KEY_DIGITS,
            },
        );
        let answer = fields.required(
            "answer",
            "`accept`, which on a removal confirms it; `reject`, which keeps a removal, \
             restores a revision's accepted text and removes a proposal; `prefer`, the \
             alternative `option`, written nowhere and returned in `preferred` with a prompt.",
            &Choice { values: &MARKS },
        );
        let option = fields.optional(
            "option",
            "With `prefer` alone: the alternative preferred, counted from 1 in the order of \
             the decision's alternatives.",
            &Position,
        );
        Self {
            name,
            key,
            answer,
            option,
        }
    }
}

/// An answer read: its key parsed, and a preference with its alternative
/// counted from 0.
struct Read {
    name: String,
    key: TextKey,
    answer: Answered,
}

#[derive(Clone, Copy)]
enum Answered {
    Verdict(Verdict),
    Prefer(usize),
}

/// Write the answers `arguments` give to the decisions of the store found
/// from `cwd`, as given through `via`. Refused whole when an answer is
/// malformed: a key that is no key, a preference without its option, on a
/// removal, whatever its key, or with an option the decision does not
/// have, an option on another answer, a decision named twice.
pub(crate) fn given(cwd: &Path, arguments: &Map<String, Value>, via: Via) -> Outcome<Accepted> {
    let store = discover(cwd)?;
    let read = read(parsed::<GivenArgs>(arguments)?)?;
    let distinct: BTreeSet<&str> = read.iter().map(|answer| answer.name.as_str()).collect();
    if distinct.len() < read.len() {
        let message = "a decision is answered twice: answer each once";
        return Err(ToolError::invalid("answers", message));
    }
    // clone: the selection owns the names the answers keep.
    let names = read.iter().map(|answer| answer.name.clone());
    let state = store.load_state()?;
    let mut asked = questions(&store, &state, &Selection::Names(names.collect()))?;
    drop(state);
    let mut gathered = Gathered::default();
    for answer in read {
        taken(answer, &mut asked, &mut gathered)?;
    }
    written(&store, &asked.asked, asked.not_asked, gathered, via)
}

/// `answer` among what `gathered` writes, by the place of its question in
/// `asked`: a verdict with the key the owner was shown, which the write
/// compares, or an alternative preferred, refused by name where its key is
/// not of the text now. Nothing for a name not asked, which `asked` says
/// why of; refused whole for a preference on a removal, whatever its key,
/// or of an alternative the decision does not have.
fn taken(answer: Read, asked: &mut Questions, gathered: &mut Gathered) -> Outcome<()> {
    let mut found = asked.asked.iter_mut().enumerate();
    let Some((place, question)) = found.find(|(_, question)| question.name == answer.name) else {
        return Ok(());
    };
    match answer.answer {
        Answered::Verdict(verdict) => {
            question.key = answer.key;
            gathered.verdicts.push((place, verdict));
        }
        Answered::Prefer(_) if matches!(question.waits, Waits::Removal(_)) => {
            let message = format!("`{}` is a removal: it is confirmed or kept", answer.name);
            return Err(ToolError::invalid("answers", message));
        }
        Answered::Prefer(_) if question.key != answer.key => {
            asked.not_asked.push((answer.name, NotAsked::Changed));
        }
        Answered::Prefer(alternative) if alternative < question.alternatives.len() => {
            gathered.preferred.push((place, alternative));
        }
        Answered::Prefer(alternative) => {
            let message = format!(
                "`{}` has no alternative {}: it has {}",
                answer.name,
                alternative + 1,
                question.alternatives.len()
            );
            return Err(ToolError::invalid("answers", message));
        }
    }
    Ok(())
}

/// The answers `arguments` give, each read.
fn read(arguments: GivenArgs) -> Outcome<Vec<Read>> {
    let each = arguments.answers.into_iter().enumerate();
    each.map(|(at, given)| {
        let field = |key: &str| Argument::from("answers").item(at).key(key);
        let key = TextKey::parse(&given.key).ok_or_else(|| {
            let message = format!("`{}` is no key: 32 lowercase hexadecimal digits", given.key);
            ToolError::invalid(field("key"), message)
        })?;
        let answer = match (given.answer, given.option) {
            (Mark::Accept, None) => Answered::Verdict(Verdict::Accept),
            (Mark::Reject, None) => Answered::Verdict(Verdict::Reject),
            (Mark::Prefer, Some(option)) if option > 0 => Answered::Prefer(option - 1),
            (Mark::Prefer, _) => {
                let message = "`prefer` takes the `option` preferred, from 1";
                return Err(ToolError::invalid(field("option"), message));
            }
            (Mark::Accept | Mark::Reject, Some(_)) => {
                let message = "`option` goes with `prefer` alone";
                return Err(ToolError::invalid(field("option"), message));
            }
        };
        Ok(Read {
            name: given.name,
            key,
            answer,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::TempDir;

    use super::super::result::{Done, RefusedKind};
    use super::*;
    use crate::store::testing::shared_store;
    use crate::store::{AcceptedVia, ProjectState, Status, Store};
    use crate::tools::APPLY;

    /// A shared graph in a temporary project whose code is `src/lib.rs`
    /// declaring `mod a;` and `src/a.rs`, with the component `auth`.
    fn project() -> (TempDir, Store) {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join("src")).unwrap();
        fs::write(tmp.path().join("src/lib.rs"), "mod a;\n").unwrap();
        fs::write(tmp.path().join("src/a.rs"), "pub fn f() {}\n").unwrap();
        let store = shared_store(tmp.path());
        let add = json!({ "op": "add_component", "name": "auth", "description": "Sign-in" });
        apply(&tmp, vec![add]);
        (tmp, store)
    }

    fn apply(tmp: &TempDir, ops: Vec<Value>) {
        let batch = json!({ "ops": ops });
        APPLY.run(tmp.path(), batch.as_object().unwrap()).unwrap();
    }

    /// A `record` of `name` in `auth` with one alternative and an anchor
    /// on `src/a.rs`.
    fn record(name: &str) -> Value {
        json!({
            "op": "record", "name": name, "component": "auth",
            "choice": format!("Sign-in keeps {name} as it is"),
            "reason": "Recorded by a test batch", "alternatives": ["No rule: rejected"],
            "anchors": [{ "file": "src/a.rs" }],
        })
    }

    fn state(store: &Store) -> ProjectState {
        store.load_state().unwrap()
    }

    fn proposed(store: &Store, name: &str) -> bool {
        matches!(state(store).decisions[name].status, Status::Proposed { .. })
    }

    /// The key of `name`'s text as `status` gives it.
    fn key(store: &Store, name: &str) -> String {
        let state = state(store);
        state.text_key(name, &state.decisions[name]).to_string()
    }

    fn given_answers(tmp: &TempDir, answers: Value) -> Outcome<Accepted> {
        let arguments = json!({ "answers": answers });
        given(tmp.path(), arguments.as_object().unwrap(), Via::Ui)
    }

    /// An accept and a reject given by key are written in one commit, the
    /// accept recorded as given through the page; a preference is written
    /// nowhere and returned with its prompt.
    #[test]
    fn answers_given_by_key_are_one_write_and_a_preference_is_returned_as_a_prompt() {
        let (tmp, store) = project();
        apply(
            &tmp,
            vec![record("kept"), record("dropped"), record("liked")],
        );
        let answers = json!([
            { "name": "kept", "key": key(&store, "kept"), "answer": "accept" },
            { "name": "dropped", "key": key(&store, "dropped"), "answer": "reject" },
            { "name": "liked", "key": key(&store, "liked"), "answer": "prefer", "option": 1 },
        ]);

        let result = given_answers(&tmp, answers).unwrap();

        let mut done: Vec<(&str, Done)> = result
            .answered
            .iter()
            .map(|item| (item.decision.as_str(), item.outcome))
            .collect();
        done.sort_by_key(|&(name, _)| name);
        assert_eq!(done, [("dropped", Done::Removed), ("kept", Done::Accepted)]);
        let state = state(&store);
        let via = Some(AcceptedVia::Ui);
        assert_eq!(state.decisions["kept"].status, Status::Accepted { via });
        assert!(!state.decisions.contains_key("dropped"));
        assert!(proposed(&store, "liked"));
        assert_eq!(result.preferred.len(), 1);
        assert!(result.preferred[0].prompt.contains("option 1 of `liked`"));
    }

    /// The key the page read refuses an answer, a preference among them,
    /// once the text changed; the other answers are written.
    #[test]
    fn an_answer_whose_text_changed_since_it_was_shown_is_refused_as_changed() {
        let (tmp, store) = project();
        apply(
            &tmp,
            vec![record("moved"), record("liked"), record("still")],
        );
        let (moved, liked) = (key(&store, "moved"), key(&store, "liked"));
        let revise = |name: &str| json!({ "op": "revise", "name": name, "reason": "Recorded by a test batch, again" });
        apply(&tmp, vec![revise("moved"), revise("liked")]);
        let answers = json!([
            { "name": "moved", "key": moved, "answer": "accept" },
            { "name": "liked", "key": liked, "answer": "prefer", "option": 1 },
            { "name": "still", "key": key(&store, "still"), "answer": "accept" },
        ]);

        let result = given_answers(&tmp, answers).unwrap();

        let mut refused: Vec<(&str, RefusedKind)> = result
            .refused
            .iter()
            .map(|item| (item.decision.as_str(), item.kind))
            .collect();
        refused.sort_by_key(|&(name, _)| name);
        assert_eq!(
            refused,
            [
                ("liked", RefusedKind::Changed),
                ("moved", RefusedKind::Changed)
            ]
        );
        assert!(result.preferred.is_empty());
        assert_eq!(result.answered.len(), 1);
        assert!(proposed(&store, "moved"));
    }

    /// A key that is another decision's is refused as `changed` too, with
    /// words true of it: the text is not the one the answer was given to,
    /// with no claim that it changed.
    #[test]
    fn an_answer_with_another_decision_s_key_is_refused_in_words_true_of_it() {
        let (tmp, store) = project();
        apply(&tmp, vec![record("one"), record("two")]);
        let answers = json!([{ "name": "one", "key": key(&store, "two"), "answer": "accept" }]);

        let result = given_answers(&tmp, answers).unwrap();

        let [refused] = result.refused.as_slice() else {
            panic!("{:?}", result.refused);
        };
        assert_eq!(refused.kind, RefusedKind::Changed);
        assert!(
            refused.message.starts_with("its text is not the one"),
            "{}",
            refused.message
        );
        assert!(proposed(&store, "one"));
    }

    /// A preference on a removal refuses the call whole whatever its key,
    /// a stale one included: a removal has no alternative to prefer.
    #[test]
    fn a_preference_on_a_removal_refuses_the_call_whatever_its_key() {
        let (tmp, store) = project();
        apply(&tmp, vec![record("held"), record("other")]);
        let accept = json!([{ "name": "held", "key": key(&store, "held"), "answer": "accept" }]);
        given_answers(&tmp, accept).unwrap();
        apply(&tmp, vec![json!({ "op": "remove", "name": "held" })]);
        let removal = state(&store).decision_file("held").unwrap().clone();
        let fresh = state(&store).text_key("held", &removal).to_string();

        let other = key(&store, "other");
        for held in [fresh, "0".repeat(32)] {
            let answers = json!([
                { "name": "held", "key": held, "answer": "prefer", "option": 1 },
                { "name": "other", "key": other, "answer": "accept" },
            ]);
            let refused = given_answers(&tmp, answers).unwrap_err();

            let payload = serde_json::to_value(&refused).unwrap();
            assert_eq!(payload["field"], "answers", "{held}: {payload}");
            assert!(proposed(&store, "other"));
        }
    }

    /// A malformed answer refuses the whole call before anything is
    /// written, naming the argument at fault: no key, a preference with no
    /// option or one out of range, an option on an accept, a decision named
    /// twice, no answer.
    #[test]
    fn a_malformed_answer_refuses_the_call_and_writes_nothing() {
        let (tmp, store) = project();
        apply(&tmp, vec![record("one")]);
        let key = key(&store, "one");
        for (answers, field) in [
            (
                json!([{ "name": "one", "key": "not a key", "answer": "accept" }]),
                "answers[0].key",
            ),
            (
                json!([{ "name": "one", "key": key, "answer": "prefer" }]),
                "answers[0].option",
            ),
            (
                json!([{ "name": "one", "key": key, "answer": "prefer", "option": 0 }]),
                "answers[0].option",
            ),
            (
                json!([{ "name": "one", "key": key, "answer": "prefer", "option": 2 }]),
                "answers",
            ),
            (
                json!([{ "name": "one", "key": key, "answer": "accept", "option": 1 }]),
                "answers[0].option",
            ),
            (
                json!([
                    { "name": "one", "key": key, "answer": "accept" },
                    { "name": "one", "key": key, "answer": "reject" },
                ]),
                "answers",
            ),
            (json!([]), "answers"),
        ] {
            let refused = given_answers(&tmp, answers.clone()).unwrap_err();

            let payload = serde_json::to_value(&refused).unwrap();
            assert_eq!(payload["field"], field, "{answers}: {payload}");
            assert!(proposed(&store, "one"));
        }
    }
}
