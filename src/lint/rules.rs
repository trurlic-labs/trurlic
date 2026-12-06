//! The rules over the edges of the code tree that decisions hold, each
//! judged once in a code tree the shell built, by one judge that reads its
//! names once for them all: which rule of a decision
//! governs, what each finds and how `check` reports it.
//!
//! The rule that governs a decision is [`Decision::proofs`]'s, where the
//! proof that governs is a rule; a revision of an accepted decision that
//! proposes another rule has that one judged apart. A test as a proof is
//! no rule: it is judged as an anchor is (`anchors`). What the governing rule of a decision ever accepted finds binds:
//! a name that breaks it and an entry that holds no file the walk takes
//! are errors, its undecided names a warning. Everything a rule of a decision never
//! accepted finds, and everything a revision's rule finds, is a note.

use crate::code::{Judge, RuleEntries};
use crate::store::{Decision, EdgeRule, Proof};

use super::Severity;
use super::anchors::Decisions;

/// The rules a decision holds, each judged.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DecisionRules<'s> {
    pub(crate) decision: &'s str,
    /// The judgment of the rule that governs the decision.
    pub(crate) governing: Option<RuleJudgment>,
    /// The judgment of the rule a revision of an accepted decision
    /// proposes, where it is not the governing one.
    pub(crate) revision: Option<RuleJudgment>,
}

/// What a rule finds in the code tree.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RuleJudgment {
    /// Whether what it finds fails `check`: it governs a decision ever
    /// accepted.
    binds: bool,
    /// Each name that breaks it, sorted by judged node, file, line and
    /// node named; each entry that holds no file the walk took, sorted;
    /// then each name it cannot judge, sorted by judged node, file, line
    /// and name.
    pub(crate) findings: Vec<RuleFinding>,
}

/// One finding of a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RuleFinding {
    Broken(Breach),
    /// An entry of the rule that holds no file the walk took.
    UnresolvedEntry(String),
    /// A name under its judged nodes it cannot judge.
    Undecided(Undecided),
}

/// A name the code of a judged node writes of a node the rule does not
/// allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Breach {
    /// The address of the judged node.
    pub(crate) node: String,
    /// The path of the file that writes the name.
    pub(crate) file: String,
    pub(crate) line: usize,
    /// The address of the node it names.
    pub(crate) named: String,
}

/// A name the code of a judged node writes that the rule cannot judge,
/// or a file of it whose names are unknown whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Undecided {
    /// The address of the judged node.
    pub(crate) node: String,
    /// The path of the file that writes it.
    pub(crate) file: String,
    /// The name and its line; `None` for a file whose names are unknown
    /// whole.
    pub(crate) written: Option<Written>,
    /// Why, by the cause's name: `unknown_name`, `refused_file`,
    /// `unread_language` or `unknown_crate`.
    pub(crate) cause: &'static str,
}

/// A name as its file spells it, and the line that writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    pub(crate) line: usize,
    pub(crate) name: String,
}

/// What a rule's judgment comes to: the kind of its first finding, in the
/// order of [`RuleResult::ALL`], `Held` where it finds nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuleResult {
    Broken,
    UnresolvedEntry,
    Undecided,
    Held,
}

impl RuleResult {
    /// Each result, in the order a judgment's findings come.
    pub(crate) const ALL: [Self; 4] = [
        Self::Broken,
        Self::UnresolvedEntry,
        Self::Undecided,
        Self::Held,
    ];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Broken => "broken",
            Self::UnresolvedEntry => "unresolved_entry",
            Self::Undecided => "undecided",
            Self::Held => "held",
        }
    }
}

impl RuleFinding {
    /// The result a judgment whose first finding it is comes to, as a
    /// result's field lists it.
    pub(crate) const fn result(&self) -> &'static RuleResult {
        match self {
            Self::Broken(_) => &RuleResult::Broken,
            Self::UnresolvedEntry(_) => &RuleResult::UnresolvedEntry,
            Self::Undecided(_) => &RuleResult::Undecided,
        }
    }
}

impl RuleJudgment {
    pub(crate) fn result(&self) -> RuleResult {
        let first = self.findings.first();
        first.map_or(RuleResult::Held, |finding| *finding.result())
    }

    /// The severity of what it comes to, its first finding's, which is
    /// the gravest of its findings; `None` where it holds.
    pub(crate) fn result_severity(&self) -> Option<Severity> {
        let first = self.findings.first();
        first.map(|finding| severity(self.binds, finding))
    }

    /// Whether it makes its decision broken: a name breaks it, and the
    /// severity table makes that an error, which `check` fails on, as it
    /// does where the rule binds. The one test of broken every result
    /// reads.
    pub(crate) fn breaks(&self) -> bool {
        self.result() == RuleResult::Broken && self.result_severity() == Some(Severity::Error)
    }

    /// How many of its entries hold no file the walk took.
    pub(crate) fn unresolved_entries(&self) -> usize {
        let unresolved = self.findings.iter().filter(|finding| match finding {
            RuleFinding::UnresolvedEntry(_) => true,
            RuleFinding::Broken(_) | RuleFinding::Undecided(_) => false,
        });
        unresolved.count()
    }

    /// Each finding, in order, with the severity `check` gives it.
    pub(crate) fn into_reported(self) -> impl Iterator<Item = (RuleFinding, Severity)> {
        let binds = self.binds;
        let findings = self.findings.into_iter();
        findings.map(move |finding| {
            let severity = severity(binds, &finding);
            (finding, severity)
        })
    }
}

/// How `check` reports `finding` of a rule that governs a decision ever
/// accepted when `binds`, else of any other rule.
const fn severity(binds: bool, finding: &RuleFinding) -> Severity {
    match (binds, finding) {
        (true, RuleFinding::Broken(_) | RuleFinding::UnresolvedEntry(_)) => Severity::Error,
        (true, RuleFinding::Undecided(_)) => Severity::Warning,
        (false, _) => Severity::Note,
    }
}

/// The rules of `decisions` judged by `judge`, each once, by decision in
/// the order given; a decision that holds no rule is left out.
pub(crate) fn judged<'s>(
    decisions: &Decisions<'s>,
    judge: &mut Judge<'_, '_>,
) -> Vec<DecisionRules<'s>> {
    let ruled = decisions
        .iter()
        .filter(|(_, decision)| holds_rule(decision));
    let judged = ruled.map(|&(name, decision)| {
        let proofs = decision.proofs();
        let binds = binds(decision);
        DecisionRules {
            decision: name,
            governing: proofs
                .governing
                .and_then(Proof::rule)
                .map(|rule| judgment(judge, rule, binds)),
            revision: proofs
                .proposed
                .and_then(Proof::rule)
                .map(|rule| judgment(judge, rule, false)),
        }
    });
    judged.collect()
}

/// The governing rule of each of `decisions` that binds, judged by
/// `judge`, by decision in the order given: what `check` fails or warns
/// on, no other rule judged.
pub(crate) fn binding<'s>(
    decisions: &Decisions<'s>,
    judge: &mut Judge<'_, '_>,
) -> Vec<(&'s str, RuleJudgment)> {
    let governing = decisions.iter().filter(|(_, decision)| binds(decision));
    let governing = governing.filter_map(|&(name, decision)| {
        let rule = decision.proofs().governing?.rule()?;
        Some((name, judgment(judge, rule, true)))
    });
    governing.collect()
}

/// Whether what the rule that governs `decision` finds binds: the owner
/// ever accepted it.
pub(crate) fn binds(decision: &Decision) -> bool {
    decision.status.ever_accepted()
}

/// Whether `decision` holds a rule to judge, governing or proposed.
pub(crate) fn holds_rule(decision: &Decision) -> bool {
    decision.proofs().held().any(|proof| proof.rule().is_some())
}

/// What `rule` finds in the tree of `judge`; `binds` when it governs a
/// decision ever accepted.
fn judgment(judge: &mut Judge<'_, '_>, rule: &EdgeRule, binds: bool) -> RuleJudgment {
    let nodes: Vec<&str> = rule.nodes().collect();
    let names_only: Vec<&str> = rule.names_only().collect();
    let judged = judge.judge(&RuleEntries {
        nodes: &nodes,
        names_only: &names_only,
        ordered: rule.is_ordered(),
    });
    let broken = judged.broken.iter().map(|offence| {
        RuleFinding::Broken(Breach {
            node: offence.node.to_owned(),
            file: offence.file.to_owned(),
            line: offence.line,
            named: offence.named.to_owned(),
        })
    });
    let unresolved = judged.unresolved_entries.iter();
    let unresolved = unresolved.map(|&entry| RuleFinding::UnresolvedEntry(entry.to_owned()));
    let undecided = judged.undecided.into_iter().map(|undecided| {
        RuleFinding::Undecided(Undecided {
            node: undecided.node.to_owned(),
            file: undecided.file.to_owned(),
            written: undecided.written.map(|written| Written {
                line: written.line,
                name: written.name,
            }),
            cause: undecided.cause.as_str(),
        })
    });
    RuleJudgment {
        binds,
        findings: broken.chain(unresolved).chain(undecided).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::CodeTree;
    use crate::code::testing::facts;
    use crate::store::testing::{rule, sample_decision};
    use crate::store::{AcceptedText, Status};

    /// A crate whose `a` names `b`, and whose `b` names nothing.
    const FILES: [(&str, &str); 4] = [
        ("Cargo.toml", "[package]\nname = \"p\"\n"),
        ("src/lib.rs", "mod a;\nmod b;\n"),
        ("src/a.rs", "use crate::b::f;\n"),
        ("src/b.rs", "pub fn f() {}\n"),
    ];

    /// Each finding of `judgment` as its severity and result.
    fn reported(judgment: Option<RuleJudgment>) -> Vec<(Severity, RuleResult)> {
        let findings = judgment.into_iter().flat_map(RuleJudgment::into_reported);
        let findings = findings.map(|(finding, severity)| (severity, *finding.result()));
        findings.collect()
    }

    /// The governing rule of a decision ever accepted binds, so a revision
    /// keeps the accepted rule's errors while its own rule, judged apart,
    /// gives notes; everything a decision never accepted finds is a note.
    #[test]
    fn only_the_governing_rule_of_a_decision_ever_accepted_fails_check() {
        let facts = facts(&FILES, &[]);
        let tree = CodeTree::of(&facts, []);
        let strict = rule(&["src/a.rs", "src/nowhere"], &[]);
        let loose = rule(&["src/a.rs"], &["src/b.rs"]);
        let mut revised = sample_decision("project");
        revised.proof = Some(loose);
        revised.status = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: revised.choice.clone(),
                reason: revised.reason.clone(),
                alternatives: revised.alternatives.clone(),
                via: None,
                proof: Some(strict.clone()),
            }),
        };
        let mut fresh = sample_decision("project");
        fresh.proof = Some(strict);
        fresh.status = Status::Proposed {
            accepted_text: None,
        };

        let judged = judged(
            &[("fresh", &fresh), ("revised", &revised)],
            &mut Judge::of(&tree),
        );

        let error = |result| (Severity::Error, result);
        let note = |result| (Severity::Note, result);
        let Ok([fresh, revised]) = <[DecisionRules<'_>; 2]>::try_from(judged) else {
            panic!("two decisions hold a rule");
        };
        assert_eq!(
            revised.revision.as_ref().map(RuleJudgment::result),
            Some(RuleResult::Held)
        );
        assert_eq!(
            reported(revised.governing),
            [
                error(RuleResult::Broken),
                error(RuleResult::UnresolvedEntry)
            ]
        );
        assert_eq!(fresh.revision, None);
        assert_eq!(
            reported(fresh.governing),
            [note(RuleResult::Broken), note(RuleResult::UnresolvedEntry)]
        );
    }
}
