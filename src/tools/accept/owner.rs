//! The owner as a surface reaches them: the one seam through which a tool
//! puts a form to the owner and learns how the answer is recorded. Each
//! surface that can ask implements it, the MCP server over an elicitation
//! form and the terminal command over its lines; the tool names neither.
//! The page asks nothing: it sends the answers the owner marked there, and
//! [`Via`] alone names it.

use crate::store::AcceptedVia;

use super::form::Form;

/// The owner, as one surface reaches them.
pub(crate) trait Owner {
    /// How an answer given through this surface is recorded.
    fn via(&self) -> Via;

    /// Put `form` to the owner and wait for what they chose.
    fn ask(&mut self, form: &Form) -> Result<Reply, Unasked>;
}

/// The surface an answer came through, as `accepted_via` records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Via {
    /// A form in the agent's session.
    Elicitation,
    /// `trurlic accept` on a terminal.
    Terminal,
    /// The page `trurlic ui` serves, which sends the answers the owner
    /// marked there.
    Ui,
}

impl Via {
    pub(super) const fn accepted_via(self) -> AcceptedVia {
        match self {
            Self::Elicitation => AcceptedVia::Elicitation,
            Self::Terminal => AcceptedVia::Cli,
            Self::Ui => AcceptedVia::Ui,
        }
    }
}

/// What the owner did with a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reply {
    /// The choice at this place of the form's choices.
    Chose(usize),
    /// Closed the form unanswered: its items wait, and the next form is
    /// asked.
    Declined,
    /// Stopped the asking: the answers given before stand, and no form
    /// after this one is asked.
    Cancelled,
}

/// Why a form could not be put to the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unasked {
    /// The surface has no way to ask, as the text says: before any form,
    /// the call is refused.
    NoForm(String),
    /// The line to the owner failed or gave an answer the form does not
    /// offer, as the text says: the asking stops as a cancel stops it.
    Lost(String),
}
