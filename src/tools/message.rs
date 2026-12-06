//! A refusal's message as parts: its text, and each argument of the call
//! it names, which every surface spells as it takes that argument. The
//! tool's own spelling, `files[0]` and `section: "decision"`, is what its
//! JSON carries; a command line spells the same parts in its flags. No
//! surface reads an argument back out of text, so a value a message
//! quotes stays the value whatever argument shares its name.

use std::fmt;

use serde::{Serialize, Serializer};

/// An argument of a call by its place in the call's arguments: `files`,
/// `files[0]`, `ops[2].name`. A place in a batch the store refuses is held
/// whole as the store names it, `ops[3].add_anchors[0]`, as its name: no
/// command line takes a batch's places as arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Argument(Vec<Step>);

/// A step down a call's arguments: its first, the argument's name, is a
/// key.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Key(String),
    Item(usize),
}

impl Argument {
    /// The item at `index` of this list argument.
    pub(crate) fn item(mut self, index: usize) -> Self {
        self.0.push(Step::Item(index));
        self
    }

    /// The value at `key` of this object argument.
    pub(crate) fn key(mut self, key: &str) -> Self {
        self.0.push(Step::Key(key.to_owned()));
        self
    }

    /// The argument's name, and the item's index where it is an item of
    /// a list argument: what a command line takes as an argument. `None`
    /// for a key below an argument, or below an item.
    pub(crate) fn top_level(&self) -> Option<(&str, Option<usize>)> {
        match self.0.as_slice() {
            [Step::Key(name)] => Some((name, None)),
            [Step::Key(name), Step::Item(index)] => Some((name, Some(*index))),
            // A key below the name, or a step below an item: a place
            // inside an object.
            _ => None,
        }
    }
}

impl From<&str> for Argument {
    fn from(name: &str) -> Self {
        Self::from(name.to_owned())
    }
}

impl From<String> for Argument {
    fn from(name: String) -> Self {
        Self(vec![Step::Key(name)])
    }
}

/// The tool's spelling: `ops[2].name`.
impl fmt::Display for Argument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (place, step) in self.0.iter().enumerate() {
            match step {
                Step::Key(key) if place == 0 => f.write_str(key)?,
                Step::Key(key) => write!(f, ".{key}")?,
                Step::Item(index) => write!(f, "[{index}]")?,
            }
        }
        Ok(())
    }
}

impl Serialize for Argument {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// A refusal's message: text, and the arguments it names in backticks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Message(Vec<Piece>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Text(String),
    /// An argument by name.
    Argument(Argument),
    /// An argument given a value, `section: "decision"`.
    Given(Argument, &'static str),
}

impl Message {
    /// This message, then `text`.
    pub(crate) fn text(mut self, text: &str) -> Self {
        self.0.push(Piece::Text(text.to_owned()));
        self
    }

    /// This message, then `argument` by name.
    pub(crate) fn argument(mut self, argument: impl Into<Argument>) -> Self {
        self.0.push(Piece::Argument(argument.into()));
        self
    }

    /// This message, then the argument `name` given `value`.
    pub(crate) fn given(mut self, name: &str, value: &'static str) -> Self {
        self.0.push(Piece::Given(Argument::from(name), value));
        self
    }

    /// Whether the message names `argument`, by name or with a value.
    pub(crate) fn names(&self, argument: &Argument) -> bool {
        self.0.iter().any(|piece| match piece {
            Piece::Argument(named) | Piece::Given(named, _) => named == argument,
            Piece::Text(_) => false,
        })
    }

    /// The message with each argument it names in backticks, spelled as
    /// `spell` spells it from the argument and the value it is given, or
    /// in the tool's spelling where `spell` gives `None`.
    pub(crate) fn spelled(
        &self,
        spell: impl Fn(&Argument, Option<&str>) -> Option<String>,
    ) -> String {
        let mut words = String::new();
        for piece in &self.0 {
            let (argument, value) = match piece {
                Piece::Text(text) => {
                    words.push_str(text);
                    continue;
                }
                Piece::Argument(argument) => (argument, None),
                Piece::Given(argument, value) => (argument, Some(*value)),
            };
            let spelled = spell(argument, value).unwrap_or_else(|| match value {
                Some(value) => format!("{argument}: \"{value}\""),
                None => argument.to_string(),
            });
            words.push('`');
            words.push_str(&spelled);
            words.push('`');
        }
        words
    }
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self::default().text(text)
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self(vec![Piece::Text(text)])
    }
}

/// The tool's spelling: `` `section: "decision"` shows the decision `name`
/// names``.
impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.spelled(|_, _| None))
    }
}

impl Serialize for Message {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> Message {
        Message::default()
            .argument(Argument::from("files").item(1))
            .text(" or ")
            .given("section", "hunks")
            .text(" names `section`")
    }

    /// The tool spells an argument by its place and a value in quotes,
    /// each in backticks, and leaves the text as it is.
    #[test]
    fn the_tool_spells_an_argument_by_its_place_and_its_value_in_quotes() {
        assert_eq!(
            message().to_string(),
            "`files[1]` or `section: \"hunks\"` names `section`"
        );
    }

    /// A surface spells each argument the message names, and never a text
    /// that holds an argument's name.
    #[test]
    fn a_surface_spells_the_arguments_named_and_no_text() {
        let spelled = message().spelled(|argument, value| match argument.top_level() {
            Some((name, Some(index))) => Some(format!("{name} #{index}")),
            Some((name, None)) => Some(format!("--{name} {}", value.unwrap_or_default())),
            None => None,
        });

        assert_eq!(spelled, "`files #1` or `--section hunks` names `section`");
    }

    /// A key below an argument, or below an item of it, is no argument a
    /// command line takes.
    #[test]
    fn a_place_inside_an_object_is_not_top_level() {
        let answers = || Argument::from("answers");

        assert_eq!(answers().item(2).top_level(), Some(("answers", Some(2))));
        assert_eq!(answers().item(2).key("key").top_level(), None);
        assert_eq!(answers().key("key").top_level(), None);
        assert_eq!(answers().item(2).key("key").to_string(), "answers[2].key");
    }
}
