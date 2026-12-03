//! The likely duplicates of a decision: its nearest decisions in a graph,
//! at the threshold of `lint::duplicates` or above, as `apply` lists them
//! for each decision whose choice or reason a batch wrote and `status`
//! for one decision.

use crate::lint::duplicates::Similarity;
use crate::store::ProjectState;
use crate::tools::spec::output::{Items, Nested, Str};
use crate::tools::spec::{Output, Shown};

/// The likely duplicates listed per decision, best first.
pub(crate) const NEAREST: usize = 3;

/// A decision the batch wrote the text of, and its likely duplicates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Duplicates {
    /// Its name after the batch.
    pub(crate) decision: String,
    /// At most [`NEAREST`], best first.
    pub(crate) nearest: Vec<Nearest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Nearest {
    pub(crate) decision: String,
    /// The cosine to six decimals.
    pub(crate) score: String,
}

impl Output for Duplicates {
    fn declare(fields: &mut Shown<'_, Self>) {
        let decision = "The decision the batch recorded or whose choice or reason it revised, \
                        by its name after the batch.";
        fields.required("decision", decision, &Str, |warned| &warned.decision);
        let nearest = Items {
            item: Nested::<Nearest>::new(),
        };
        let about = "Its likely duplicates, best first, at most three.";
        fields.required("nearest", about, &nearest, |warned| &warned.nearest);
    }
}

impl Output for Nearest {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The other decision.", &Str, |nearest| {
            &nearest.decision
        });
        let score = "The TF-IDF cosine of the two choices and reasons, to six decimals.";
        fields.required("score", score, &Str, |nearest| &nearest.score);
    }
}

/// The likely duplicates of each of `names` in `state`, in their order:
/// at most [`NEAREST`] each, best first, then by name. One-sided: they are
/// the decision's own nearest, whichever decisions name it among theirs.
pub(crate) fn nearest(state: &ProjectState, names: &[&str]) -> Vec<Vec<Nearest>> {
    let found = Similarity::of(&state.decisions).nearest(names, NEAREST);
    found
        .into_iter()
        .map(|neighbours| {
            neighbours
                .into_iter()
                .map(|neighbour| Nearest {
                    decision: neighbour.name.to_owned(),
                    score: neighbour.score.to_string(),
                })
                .collect()
        })
        .collect()
}
