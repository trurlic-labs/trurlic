//! The arguments of `check --json`, read by a spec as a tool's are, so
//! the flag `trurlic check` takes and the query the UI's server reads
//! are one parse, and the result's input schema is the spec's.

use crate::tools::spec::kinds::Position;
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
