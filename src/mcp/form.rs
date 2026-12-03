//! The owner as an MCP client reaches them: a tool's form sent as
//! `elicitation/create` in form mode and the client's answer read back.
//!
//! A form is one string property, `answer`, whose values are the form's
//! choices, each titled, the recommended one its default: under
//! 2025-11-25 a titled single-select (`oneOf` of `const` and `title`),
//! under 2025-06-18 `enum` with `enumNames`, which has no default. The
//! answer is `accept` with one of those values, `decline` or `cancel`.

use serde_json::{Map, Value, json};

use crate::tools::{Form, Owner, Reply, Unasked, Via};

use super::peer::{Peer, PeerError, ServerMethod};
use super::server::Revision;

/// The owner reached through the client of one tool call.
pub(super) struct Elicitation<'p, 'a> {
    pub(super) peer: &'p mut Peer<'a>,
    pub(super) revision: Revision,
}

impl Owner for Elicitation<'_, '_> {
    fn via(&self) -> Via {
        Via::Elicitation
    }

    fn ask(&mut self, form: &Form) -> Result<Reply, Unasked> {
        let params = request(form, self.revision);
        match self.peer.request(ServerMethod::CreateElicitation, &params) {
            Ok(answer) => read(form, &answer),
            Err(PeerError::Unsupported { .. }) => Err(Unasked::NoForm(
                "the client declared no form elicitation in `initialize`".into(),
            )),
            Err(PeerError::Cancelled) => Ok(Reply::Cancelled),
            Err(e) => Err(Unasked::Lost(e.to_string())),
        }
    }
}

/// The params of the `elicitation/create` request that puts `form`,
/// under `revision`.
pub(super) fn request(form: &Form, revision: Revision) -> Value {
    let values: Vec<String> = form.choices.iter().map(|choice| choice.value()).collect();
    let mut answer = Map::new();
    answer.insert("type".into(), "string".into());
    answer.insert("title".into(), "Answer".into());
    match revision {
        Revision::Current => {
            let titled = form.choices.iter().zip(&values);
            let one_of: Vec<Value> = titled
                .map(|(choice, value)| json!({ "const": value, "title": choice.title }))
                .collect();
            answer.insert("oneOf".into(), one_of.into());
            if let Some(default) = form.recommended.and_then(|place| values.get(place)) {
                answer.insert("default".into(), default.as_str().into());
            }
        }
        Revision::Previous => {
            let titles: Vec<&str> = form.choices.iter().map(|c| c.title.as_str()).collect();
            answer.insert("enum".into(), values.into());
            answer.insert("enumNames".into(), titles.into());
        }
    }
    let mut params = json!({
        "message": form.message,
        "requestedSchema": {
            "type": "object",
            "properties": { "answer": answer },
            "required": ["answer"],
        },
    });
    if let (Revision::Current, Some(params)) = (revision, params.as_object_mut()) {
        params.insert("mode".into(), "form".into());
    }
    params
}

/// The owner's reply in the client's `answer` to `form`.
fn read(form: &Form, answer: &Value) -> Result<Reply, Unasked> {
    match answer.get("action").and_then(Value::as_str) {
        Some("accept") => {
            let value = answer
                .get("content")
                .and_then(|content| content.get("answer"))
                .and_then(Value::as_str);
            let place = value.and_then(|value| {
                let values = form.choices.iter().map(|choice| choice.value());
                values.into_iter().position(|offered| offered == value)
            });
            place.map(Reply::Chose).ok_or_else(|| {
                Unasked::Lost(format!(
                    "the client accepted the form with {}, which it does not offer",
                    value.map_or_else(|| "no `answer`".to_owned(), |value| format!("`{value}`"))
                ))
            })
        }
        Some("decline") => Ok(Reply::Declined),
        Some("cancel") => Ok(Reply::Cancelled),
        _ => Err(Unasked::Lost(format!(
            "the client answered the form with no action it defines: {answer}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Choice, FormAnswer};

    fn form() -> Form {
        let choice = |title: &str, answer| Choice {
            title: title.into(),
            answer,
        };
        Form {
            message: "`d` is proposed.".into(),
            choices: vec![
                choice("Accept: D", FormAnswer::Accept),
                choice("Prefer: E", FormAnswer::Prefer(0)),
                choice("Reject: remove the decision", FormAnswer::Reject),
            ],
            recommended: Some(0),
        }
    }

    /// Each revision gets the single-select it defines, a flat object of
    /// one string property: titled `oneOf` with a default and `mode` under
    /// 2025-11-25, `enum` and `enumNames` under 2025-06-18.
    #[test]
    fn a_form_is_one_single_select_in_the_shape_of_the_revision() {
        let values = json!(["accept", "option-1", "reject"]);
        let titles = json!(["Accept: D", "Prefer: E", "Reject: remove the decision"]);

        let current = request(&form(), Revision::Current);
        let previous = request(&form(), Revision::Previous);

        let answer = &current["requestedSchema"]["properties"]["answer"];
        assert_eq!(current["mode"], "form");
        assert_eq!(current["requestedSchema"]["required"], json!(["answer"]));
        let one_of = answer["oneOf"].as_array().unwrap();
        let consts: Vec<&Value> = one_of.iter().map(|each| &each["const"]).collect();
        let named: Vec<&Value> = one_of.iter().map(|each| &each["title"]).collect();
        assert_eq!(
            (json!(consts), json!(named)),
            (values.clone(), titles.clone())
        );
        assert_eq!(answer["default"], "accept");
        let answer = &previous["requestedSchema"]["properties"]["answer"];
        assert_eq!(previous.get("mode"), None);
        assert_eq!((&answer["enum"], &answer["enumNames"]), (&values, &titles));
        assert_eq!(answer.get("oneOf"), None);
    }

    /// An accept names its choice by value; decline and cancel are read as
    /// such; a value the form does not offer loses the line to the owner.
    #[test]
    fn the_client_s_answer_is_read_as_the_owner_s_reply() {
        let answered = |answer: Value| read(&form(), &answer);

        let picked = json!({ "action": "accept", "content": { "answer": "option-1" } });
        assert_eq!(answered(picked), Ok(Reply::Chose(1)));
        assert_eq!(
            answered(json!({ "action": "decline" })),
            Ok(Reply::Declined)
        );
        assert_eq!(
            answered(json!({ "action": "cancel" })),
            Ok(Reply::Cancelled)
        );
        let foreign = json!({ "action": "accept", "content": { "answer": "maybe" } });
        assert!(matches!(answered(foreign), Err(Unasked::Lost(_))));
    }
}
