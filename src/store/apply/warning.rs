//! What a batch that went through reports beside its ops: the matches of
//! the `warn` patterns, each naming the argument it is about as a refusal
//! does and the pattern by its index, whose message the result carries
//! once; and an op that leaves its decision anchored at a symbol with no
//! proof, under `[quality] expect_proof`, once, before its matches. An op
//! lists at most [`MAX_WARNINGS_PER_OP`] and counts the rest, and so does
//! the batch's `origin`, so a full batch's result fits its budget whatever
//! its warnings.

use std::collections::BTreeSet;

use super::refusal::argument_path;
use crate::store::model::limits::MAX_WARNINGS_PER_OP;
use crate::store::quality::{Bar, Hit};

/// A warning of an applied batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Warning {
    /// The index of the op it is about; `None` for the batch's `origin`.
    pub(crate) op: Option<usize>,
    /// The argument path, as a refusal's: `ops[2].reason`, `origin`.
    pub(crate) field: String,
    pub(crate) kind: WarningKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WarningKind {
    /// A `warn` pattern of `[quality]` matched.
    Pattern(WarnMatch),
    /// `[quality] expect_proof`: the op leaves its decision anchored at a
    /// symbol, with no proof.
    ExpectProof,
}

/// Where a `warn` pattern matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WarnMatch {
    /// The index of the pattern in `[quality] patterns`.
    pub(crate) pattern: usize,
    /// The byte offset of the match in the argument's text.
    pub(crate) at: usize,
}

/// A [`WarningKind`] without its data, as a result names its rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WarningName {
    Pattern,
    ExpectProof,
}

impl WarningName {
    pub(crate) const ALL: [Self; 2] = [Self::Pattern, Self::ExpectProof];

    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Pattern => "pattern",
            Self::ExpectProof => "expect_proof",
        }
    }
}

impl WarningKind {
    #[must_use]
    pub(crate) const fn name(&self) -> &'static WarningName {
        match self {
            Self::Pattern(_) => &WarningName::Pattern,
            Self::ExpectProof => &WarningName::ExpectProof,
        }
    }

    /// The match, of a pattern's warning.
    #[must_use]
    pub(crate) const fn matched(&self) -> Option<&WarnMatch> {
        match self {
            Self::Pattern(matched) => Some(matched),
            Self::ExpectProof => None,
        }
    }
}

/// The message of a pattern a listed warning names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PatternNote {
    /// The index of the pattern in `[quality] patterns`.
    pub(crate) index: usize,
    pub(crate) message: String,
}

/// Move the first [`MAX_WARNINGS_PER_OP`] of the warnings of the op at
/// `op` (or of the batch's `origin`, for `None`) to `warnings`: the one of
/// `[quality] expect_proof` when `unproved`, then `hits`, its warn matches
/// in the order of the patterns; the count of the others.
pub(super) fn report(
    op: Option<usize>,
    unproved: bool,
    hits: &mut Vec<(String, Hit)>,
    warnings: &mut Vec<Warning>,
) -> usize {
    let count = hits.len() + usize::from(unproved);
    let proof = unproved.then(|| Warning {
        field: argument_path(op, Some("proof")),
        op,
        kind: WarningKind::ExpectProof,
    });
    let matched = hits.drain(..).map(|(field, hit)| Warning {
        field: argument_path(op, Some(&field)),
        op,
        kind: WarningKind::Pattern(WarnMatch {
            pattern: hit.pattern,
            at: hit.at,
        }),
    });
    warnings.extend(proof.into_iter().chain(matched).take(MAX_WARNINGS_PER_OP));
    count.saturating_sub(MAX_WARNINGS_PER_OP)
}

/// The message of each pattern `warnings` names, by index.
pub(super) fn notes(warnings: &[Warning], bar: &Bar) -> Vec<PatternNote> {
    let matched = warnings.iter().filter_map(|warning| warning.kind.matched());
    let named: BTreeSet<usize> = matched.map(|matched| matched.pattern).collect();
    named
        .into_iter()
        .filter_map(|index| {
            let message = bar.message(index)?.to_owned();
            Some(PatternNote { index, message })
        })
        .collect()
}
