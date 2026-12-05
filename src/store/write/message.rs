//! The message of a write's history commit: the tool that wrote as its
//! subject, and the `Origin:` trailer the caller passed. The commit is
//! built before the write's commit point, so the opener that finishes a
//! stopped write lands it with the caller's trailer.

use crate::store::model::{TextFault, TextField, fault};

/// The writes that commit to the graph's history, named by its subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    Init,
    Fmt,
    Migrate,
    Apply,
    /// The owner's answers, the one write that accepts a decision.
    Accept,
}

impl Tool {
    /// The tool whose commits bear `subject`; `None` for any other, a
    /// `hand edit` included.
    #[must_use]
    pub(super) fn of_subject(subject: &str) -> Option<Self> {
        let tools = [
            Self::Init,
            Self::Fmt,
            Self::Migrate,
            Self::Apply,
            Self::Accept,
        ];
        tools.into_iter().find(|tool| tool.as_str() == subject)
    }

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
/// the `Origin:` trailer the caller passed, one line.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::store) struct CommitMessage {
    tool: Tool,
    origin: Option<String>,
}

impl CommitMessage {
    /// Fails when the origin breaks the one-line rule of
    /// `store::model::text`: a line break in it would forge a trailer.
    pub(in crate::store) fn new(tool: Tool, origin: Option<String>) -> Result<Self, TextFault> {
        if let Some(fault) = origin
            .as_deref()
            .and_then(|text| fault(TextField::Origin, text))
        {
            return Err(fault);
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
