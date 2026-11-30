//! The message of a write's history commit: the tool that wrote as its
//! subject, and the `Origin:` trailer the caller passed. The journal
//! carries it, so the opener that finishes a stopped write commits with the
//! caller's trailer.

use serde::{Deserialize, Serialize};

use crate::store::model::{TextField, fault};
use crate::{Error, Result};

/// The writes that commit to the graph's history, named by its subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Tool {
    Init,
    Fmt,
    Migrate,
    Apply,
}

impl Tool {
    #[must_use]
    const fn as_str(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Fmt => "fmt",
            Self::Migrate => "migrate",
            Self::Apply => "apply",
        }
    }
}

/// The message of a write's history commit: the tool as its subject, and
/// the `Origin:` trailer the caller passed, one line. The journal carries
/// it, checked again when it is read back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "MessageFields")]
pub(in crate::store) struct CommitMessage {
    tool: Tool,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageFields {
    tool: Tool,
    origin: Option<String>,
}

impl TryFrom<MessageFields> for CommitMessage {
    type Error = Error;

    fn try_from(fields: MessageFields) -> Result<Self> {
        Self::new(fields.tool, fields.origin)
    }
}

impl CommitMessage {
    /// Fails when the origin breaks the one-line rule of
    /// `store::model::text`: a line break in it would forge a trailer.
    pub(in crate::store) fn new(tool: Tool, origin: Option<String>) -> Result<Self> {
        if let Some(fault) = origin
            .as_deref()
            .and_then(|text| fault(TextField::Origin, text))
        {
            return Err(Error::OriginText { fault });
        }
        Ok(Self { tool, origin })
    }

    /// The message of a write that carries no trailer, such as a command's.
    #[must_use]
    pub(in crate::store) const fn of(tool: Tool) -> Self {
        Self { tool, origin: None }
    }

    /// The commit message: the subject, then the trailer when the write
    /// has one, as a paragraph of its own.
    #[must_use]
    pub(super) fn render(&self) -> String {
        let subject = self.tool.as_str();
        match &self.origin {
            Some(origin) => format!("{subject}\n\nOrigin: {origin}\n"),
            None => format!("{subject}\n"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::TextFault;

    #[test]
    fn a_message_names_the_tool_and_carries_the_origin_it_has() {
        let traced = CommitMessage::new(Tool::Fmt, Some("plan row".into()));
        assert_eq!(traced.unwrap().render(), "fmt\n\nOrigin: plan row\n");
        assert_eq!(CommitMessage::of(Tool::Init).render(), "init\n");
    }

    #[test]
    fn an_origin_that_is_not_one_plain_line_is_refused() {
        for (origin, refused) in [
            ("a\nOrigin: forged", TextFault::LineBreak { at: 1 }),
            (" ", TextFault::Blank),
        ] {
            let err = CommitMessage::new(Tool::Fmt, Some(origin.to_owned())).unwrap_err();
            assert!(
                matches!(&err, Error::OriginText { fault } if *fault == refused),
                "{err:?}"
            );
        }
        let long = "o".repeat(201);
        assert!(CommitMessage::new(Tool::Fmt, Some(long)).is_err());
    }

    #[test]
    fn a_message_reads_back_from_the_journal_and_is_checked_again() {
        let message = CommitMessage::new(Tool::Fmt, Some("row".into())).unwrap();
        let text = toml::to_string(&message).unwrap();
        assert_eq!(toml::from_str::<CommitMessage>(&text).unwrap(), message);
        let bare = toml::to_string(&CommitMessage::of(Tool::Init)).unwrap();
        assert_eq!(bare, "tool = \"init\"\n");

        let forged = "tool = \"fmt\"\norigin = \"a\\nOrigin: b\"\n";
        assert!(toml::from_str::<CommitMessage>(forged).is_err());
    }
}
