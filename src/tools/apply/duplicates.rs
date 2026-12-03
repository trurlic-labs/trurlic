//! The likely duplicates `apply` warns of: for each decision whose choice
//! or reason the batch wrote, its nearest decisions in the graph the batch
//! left, at the threshold of `lint::duplicates` or above. A warning, never
//! a refusal: the batch is written, and its lock released, before they
//! are looked for.

use crate::lint::duplicates::Similarity;
use crate::store::{Done, Field, OpKind, ProjectState};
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

/// The likely duplicates of each decision whose text `ops` wrote, in
/// `state`, the graph they left, in the order of the ops.
pub(super) fn warned(ops: &[Done], state: &ProjectState) -> Vec<Duplicates> {
    let written = text_written(ops);
    if written.is_empty() {
        return Vec::new();
    }
    let names: Vec<&str> = written.iter().map(String::as_str).collect();
    names
        .iter()
        .zip(nearest(state, &names))
        .filter(|(_, nearest)| !nearest.is_empty())
        .map(|(decision, nearest)| Duplicates {
            decision: (*decision).to_owned(),
            nearest,
        })
        .collect()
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

/// The decisions whose choice or reason `ops` wrote, by their names after
/// the batch, in the order of the ops that first wrote them: a rename
/// carries one, and a remove, or a merge that absorbs it, drops it.
fn text_written(ops: &[Done]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let text = |field: &Field| matches!(field, Field::Choice | Field::Reason);
    for done in ops {
        let name = &done.name;
        match done.op {
            OpKind::Record => names.push(name.to_owned()),
            OpKind::Revise if done.changed.iter().any(text) && !names.contains(name) => {
                names.push(name.to_owned());
            }
            OpKind::Rename => {
                let to = done.to.as_ref();
                if let (Some(held), Some(to)) = (names.iter_mut().find(|held| *held == name), to) {
                    to.clone_into(held);
                }
            }
            OpKind::Merge => names.retain(|held| Some(held) != done.absorbed.as_ref()),
            OpKind::Remove => names.retain(|held| held != name),
            // A revise of other fields, a removal of a proof, a repair and
            // every component op leave each choice, reason and name as they
            // were.
            OpKind::Revise
            | OpKind::RemoveProof
            | OpKind::RepairAnchors
            | OpKind::AddComponent
            | OpKind::ReviseComponent
            | OpKind::RenameComponent
            | OpKind::RemoveComponent => {}
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(op: OpKind, name: &str) -> Done {
        Done {
            op,
            name: name.into(),
            to: None,
            absorbed: None,
            repoint_to: None,
            changed: Vec::new(),
            status: None,
            removal: None,
            rewrote: 0,
            more_warnings: 0,
        }
    }

    fn revise(name: &str, changed: &[Field]) -> Done {
        Done {
            changed: changed.to_vec(),
            ..done(OpKind::Revise, name)
        }
    }

    /// A record and a revise of the choice or the reason write a text; a
    /// revise of anything else does not; a rename carries the name and a
    /// remove or an absorbing merge drops it.
    #[test]
    fn the_texts_written_follow_the_batch_to_its_last_names() {
        let ops = [
            done(OpKind::Record, "new"),
            revise("old", &[Field::Anchors, Field::DependsOn]),
            revise("reworded", &[Field::Reason]),
            revise("new", &[Field::Choice]),
            Done {
                to: Some("renamed".into()),
                ..done(OpKind::Rename, "new")
            },
            done(OpKind::Record, "gone"),
            done(OpKind::Remove, "gone"),
            revise("folded", &[Field::Choice]),
            Done {
                absorbed: Some("folded".into()),
                ..done(OpKind::Merge, "reworded")
            },
            done(OpKind::RenameComponent, "renamed"),
        ];

        assert_eq!(text_written(&ops), ["renamed", "reworded"]);
    }
}
