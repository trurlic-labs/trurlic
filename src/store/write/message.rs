//! The message of a write's history commit: the tool that wrote as its
//! subject, and the `Origin:` trailer the caller passed. The journal
//! carries it, so the opener that finishes a stopped write commits with the
//! caller's trailer.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::store::model::{TextFault, TextField, fault};

/// The writes that commit to the graph's history, named by its subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Tool {
    Init,
    Fmt,
    Migrate,
    Apply,
    /// The owner's answers, the one write that accepts a decision.
    Accept,
}

impl Tool {
    #[must_use]
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Fmt => "fmt",
            Self::Migrate => "migrate",
            Self::Apply => "apply",
            Self::Accept => "accept",
        }
    }
}

/// The message of a write's history commit: the tool as its subject, and
/// the `Origin:` trailer the caller passed, one line. The journal carries
/// it, checked again when it is read back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::store) struct CommitMessage {
    tool: Tool,
    #[serde(
        default,
        deserialize_with = "read_origin",
        skip_serializing_if = "Option::is_none"
    )]
    origin: Option<String>,
}

impl CommitMessage {
    /// Fails when the origin breaks the one-line rule of
    /// `store::model::text`: a line break in it would forge a trailer.
    pub(in crate::store) fn new(tool: Tool, origin: Option<String>) -> Result<Self, TextFault> {
        check_origin(origin.as_deref())?;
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

/// Refused with the first rule of [`TextField::Origin`] that `origin`
/// breaks.
fn check_origin(origin: Option<&str>) -> Result<(), TextFault> {
    match origin.and_then(|text| fault(TextField::Origin, text)) {
        Some(fault) => Err(fault),
        None => Ok(()),
    }
}

/// The journal's origin, checked again as [`CommitMessage::new`] checks it,
/// so the parse error points at the `origin` line.
fn read_origin<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let origin = Option::<String>::deserialize(deserializer)?;
    check_origin(origin.as_deref()).map_err(D::Error::custom)?;
    Ok(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_names_the_tool_and_carries_the_origin_it_has() {
        let traced = CommitMessage::new(Tool::Fmt, Some("plan row".into()));
        assert_eq!(traced.unwrap().render(), "fmt\n\nOrigin: plan row\n");
        assert_eq!(CommitMessage::of(Tool::Init).render(), "init\n");
    }

    #[test]
    fn an_origin_on_two_lines_is_refused() {
        let forged = CommitMessage::new(Tool::Fmt, Some("a\nOrigin: forged".into()));
        assert_eq!(forged, Err(TextFault::LineBreak { at: 1 }));
    }

    #[test]
    fn a_message_reads_back_from_the_journal_and_is_checked_again() {
        let message = CommitMessage::new(Tool::Fmt, Some("row".into())).unwrap();
        let text = toml::to_string(&message).unwrap();
        assert_eq!(toml::from_str::<CommitMessage>(&text).unwrap(), message);
        let bare = toml::to_string(&CommitMessage::of(Tool::Init)).unwrap();
        assert_eq!(bare, "tool = \"init\"\n");

        let forged = "tool = \"fmt\"\norigin = \"a\\nOrigin: b\"\n";
        let err = toml::from_str::<CommitMessage>(forged).unwrap_err();
        let refused = TextFault::LineBreak { at: 1 };
        assert_eq!(err.message(), refused.to_string());
        assert_eq!(err.span().map(|at| &forged[at]), Some("\"a\\nOrigin: b\""));
    }
}
