//! What the rules that bind find, as `map` shows it on a level and on a
//! decision of a list. It holds the decisions they break, each name that
//! breaks one, the entries that hold no file the walk takes, and the
//! judged nodes they leave undecided. A rule binds when it governs a
//! decision ever accepted ([`rules::binding`]), and what it finds is then
//! what `check` fails or warns on; every other rule is left to `status`.
//!
//! The rules are judged once a call, in the code tree the call reads, as
//! `check` and `status` judge them. The judge knows only the nodes the
//! walk took a file at or under, so a tree with anchored paths, or with
//! the files the walk reaches and does not take, judges as the walk's
//! alone does. None is judged when no rule binds.

use std::collections::{BTreeMap, BTreeSet};

use crate::code::{CodeTree, Judge};
use crate::lint::rules::{self, Breach, RuleFinding, RuleJudgment};
use crate::store::{Decision, ProjectState};

/// What the rules that bind find in the code tree of a call.
#[derive(Debug, Default)]
pub(crate) struct Ruled<'s> {
    /// The decisions broken, by name.
    broken: BTreeSet<&'s str>,
    /// How many entries of each decision's rule hold no file the walk
    /// takes, by name, those of a rule whose entries all hold one left out.
    unresolved_entries: BTreeMap<&'s str, usize>,
    /// Each name that breaks a rule that binds, with the decisions whose
    /// rules it breaks.
    forbidden: BTreeMap<Forbidden, BTreeSet<&'s str>>,
    /// The addresses of the judged nodes a rule that binds leaves
    /// undecided.
    undecided: BTreeSet<String>,
}

/// A name that breaks a rule that binds: the file and line that write it,
/// and the address of the node it names. One name breaks every rule that
/// forbids it at once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Forbidden {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) named: String,
}

impl<'s> Ruled<'s> {
    /// What the rules of `state`'s decisions that bind find in `tree`.
    pub(crate) fn of(tree: &CodeTree<'_>, state: &'s ProjectState) -> Self {
        let decisions: Vec<(&'s str, &'s Decision)> = state
            .decisions
            .iter()
            .map(|(name, decision)| (name.as_str(), decision))
            .collect();
        let mut ruled = Self::default();
        for (decision, judgment) in rules::binding(&decisions, &mut Judge::of(tree)) {
            ruled.add(decision, judgment);
        }
        ruled
    }

    /// Add what `judgment`, of the rule that binds `decision`, finds.
    fn add(&mut self, decision: &'s str, judgment: RuleJudgment) {
        if judgment.breaks() {
            self.broken.insert(decision);
        }
        for finding in judgment.findings {
            match finding {
                RuleFinding::Broken(Breach {
                    file, line, named, ..
                }) => {
                    let name = Forbidden { file, line, named };
                    self.forbidden.entry(name).or_default().insert(decision);
                }
                RuleFinding::UnresolvedEntry(_) => {
                    *self.unresolved_entries.entry(decision).or_default() += 1;
                }
                RuleFinding::Undecided(undecided) => {
                    self.undecided.insert(undecided.node);
                }
            }
        }
    }

    /// Whether the decision named `name` is broken.
    pub(crate) fn is_broken(&self, name: &str) -> bool {
        self.broken.contains(name)
    }

    /// How many entries of the rule that binds the decision named `name`
    /// hold no file the walk takes.
    pub(crate) fn unresolved_entries(&self, name: &str) -> usize {
        self.unresolved_entries
            .get(name)
            .copied()
            .unwrap_or_default()
    }

    /// Each name that breaks a rule that binds, sorted, with the decisions
    /// whose rules it breaks, by name.
    pub(crate) fn forbidden(&self) -> impl Iterator<Item = (&Forbidden, &BTreeSet<&'s str>)> {
        self.forbidden.iter()
    }

    /// The addresses of the judged nodes a rule that binds leaves
    /// undecided, sorted.
    pub(crate) fn undecided(&self) -> impl Iterator<Item = &str> {
        self.undecided.iter().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::testing::facts;
    use crate::store::testing::{empty_state, rule, sample_decision};
    use crate::store::{AcceptedText, Proof, Status};

    /// A crate whose `a` names `b` and whose `b` names nothing, beside a
    /// script of a language whose imports the index does not read.
    const FILES: [(&str, &str); 5] = [
        ("Cargo.toml", "[package]\nname = \"p\"\n"),
        ("src/lib.rs", "mod a;\nmod b;\n"),
        ("src/a.rs", "use crate::b::f;\n"),
        ("src/b.rs", "pub fn f() {}\n"),
        ("scripts/tool.py", "import os\n"),
    ];

    /// A graph of one decision, `status`, holding `proof`.
    fn state(status: Status, proof: Proof) -> ProjectState {
        let mut decision = sample_decision("project");
        decision.status = status;
        decision.proof = Some(proof);
        let mut state = empty_state();
        state.decisions.insert("d".to_owned(), decision);
        state
    }

    fn accepted() -> Status {
        Status::Accepted { via: None }
    }

    #[test]
    fn a_broken_rule_of_a_decision_never_accepted_breaks_nothing() {
        let facts = facts(&FILES, &[]);
        let proposed = Status::Proposed {
            accepted_text: None,
        };
        let state = state(proposed, rule(&["src/a.rs"], &[]));

        let ruled = Ruled::of(&CodeTree::of(&facts, []), &state);

        assert!(!ruled.is_broken("d"));
        assert_eq!(ruled.forbidden().count(), 0);
    }

    #[test]
    fn a_revision_is_broken_by_the_rule_the_owner_accepted_not_by_its_own() {
        let facts = facts(&FILES, &[]);
        let mut decision = sample_decision("project");
        let accepted_text = AcceptedText {
            choice: decision.choice.clone(),
            reason: decision.reason.clone(),
            alternatives: decision.alternatives.clone(),
            via: None,
            proof: Some(rule(&["src/a.rs"], &[])),
        };
        decision.status = Status::Proposed {
            accepted_text: Some(accepted_text),
        };
        decision.proof = Some(rule(&["src/a.rs"], &["src/b.rs"]));
        let mut state = empty_state();
        state.decisions.insert("d".to_owned(), decision);

        let ruled = Ruled::of(&CodeTree::of(&facts, []), &state);

        let forbidden: Vec<(&Forbidden, Vec<&str>)> = ruled
            .forbidden()
            .map(|(name, decisions)| (name, decisions.iter().copied().collect()))
            .collect();
        let named = Forbidden {
            file: "src/a.rs".to_owned(),
            line: 1,
            named: "src/b.rs".to_owned(),
        };
        assert_eq!(forbidden, [(&named, vec!["d"])]);
    }

    #[test]
    fn of_a_rule_over_several_nodes_only_those_whose_own_code_is_undecided_are() {
        let facts = facts(&FILES, &[]);
        let state = state(accepted(), rule(&["scripts", "src/a.rs"], &["src/b.rs"]));

        let ruled = Ruled::of(&CodeTree::of(&facts, []), &state);

        assert_eq!(ruled.undecided().collect::<Vec<_>>(), ["scripts"]);
    }

    #[test]
    fn an_entry_only_an_anchor_names_does_not_resolve_in_the_tree_map_reads() {
        let facts = facts(&FILES, &[]);
        let state = state(accepted(), rule(&["src/a.rs", "src/gone"], &["src/b.rs"]));

        let ruled = Ruled::of(&CodeTree::of(&facts, ["src/gone"]), &state);

        assert_eq!(ruled.unresolved_entries("d"), 1);
    }
}
