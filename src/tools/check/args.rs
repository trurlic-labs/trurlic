//! The arguments of `check --json`, of the whole verdict and of one
//! decision, read by a spec as a tool's are, so the flags `trurlic check`
//! takes and the query the UI's server reads are one parse, and the
//! result's input schema is the spec's.

use crate::store::limits::MAX_LISTED_NAME_BYTES;
use crate::tools::spec::kinds::{Position, Text};
use crate::tools::spec::{Args, Fields};

/// The arguments of `check --json`: where its page starts.
#[derive(Debug)]
pub(crate) struct CheckArgs {
    pub(crate) from_position: Option<usize>,
}

impl Args for CheckArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        Self {
            from_position: fields.optional(
                "from_position",
                "The position of the first item to list: a previous page's `next`.",
                &Position,
            ),
        }
    }
}

/// The arguments of `check --json --decision`: the decision whose anchor
/// findings to give.
#[derive(Debug)]
pub(crate) struct DecisionArgs {
    pub(crate) decision: String,
}

impl Args for DecisionArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        Self {
            decision: fields.required(
                "decision",
                "The decision whose anchor findings to give, by name.",
                &Text {
                    max_bytes: MAX_LISTED_NAME_BYTES,
                },
            ),
        }
    }
}
