//! What the rules the decisions hold find, as `check` lists it: one item a
//! finding, an offending name, an entry that holds no file the walk takes
//! or a name the rule cannot judge, by decision and by which of its rules
//! found it, the finding one object under `finding` with its severity, as
//! an anchor's is. `status` lists the same findings grouped by decision,
//! the offence and the undecided name of one shape in both.

use std::fmt;

use crate::lint::Severity;
use crate::lint::rules::{Breach, DecisionRules, RuleFinding, RuleResult, Undecided};
use crate::tools::spec::output::{Nested, Str, Tag};
use crate::tools::spec::{Output, Shown};
use crate::tools::status::SEVERITY;

/// A finding of a rule a decision holds.
pub(super) struct RuleItem {
    pub(super) decision: String,
    pub(super) rule: RuleOf,
    pub(super) finding: FoundItem,
}

/// Which rule of a decision found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RuleOf {
    /// The rule that governs the decision.
    Governing,
    /// The rule a revision of an accepted decision proposes.
    Revised,
}

/// A finding with the severity `check` gives it.
pub(super) struct FoundItem {
    pub(super) found: RuleFinding,
    pub(super) severity: Severity,
}

/// The items of what the rules of a decision find, the governing rule's
/// first.
pub(super) fn rule_items(rules: DecisionRules<'_>) -> impl Iterator<Item = RuleItem> {
    let decision = rules.decision;
    let judged = [
        (RuleOf::Governing, rules.governing),
        (RuleOf::Revised, rules.revision),
    ];
    let judged = judged
        .into_iter()
        .filter_map(|(rule, judgment)| Some((rule, judgment?)));
    judged.flat_map(move |(rule, judgment)| {
        judgment
            .into_reported()
            .map(move |(found, severity)| RuleItem {
                decision: decision.to_owned(),
                rule,
                finding: FoundItem { found, severity },
            })
    })
}

impl RuleOf {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Governing => "governing",
            Self::Revised => "revised",
        }
    }
}

impl fmt::Display for RuleItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rule = match self.rule {
            RuleOf::Governing => "rule",
            RuleOf::Revised => "revised rule",
        };
        let decision = &self.decision;
        match &self.finding.found {
            RuleFinding::Broken(breach) => write!(
                f,
                "{rule} of `{decision}` is broken: `{}:{}` names `{}`, outside what `{}` may name",
                breach.file, breach.line, breach.named, breach.node
            ),
            RuleFinding::UnresolvedEntry(entry) => write!(
                f,
                "{rule} of `{decision}` names `{entry}`, which holds no file the walk takes"
            ),
            RuleFinding::Undecided(undecided) => {
                let (file, cause) = (&undecided.file, undecided.cause);
                match &undecided.written {
                    Some(written) => write!(
                        f,
                        "{rule} of `{decision}` is undecided: what `{file}:{}` names by `{}` \
                         is unknown, `{cause}`",
                        written.line, written.name
                    ),
                    None => write!(
                        f,
                        "{rule} of `{decision}` is undecided: what `{file}` names is unknown, \
                         `{cause}`"
                    ),
                }
            }
        }
    }
}

const RULE_OF: Tag<RuleOf> = Tag {
    all: &[RuleOf::Governing, RuleOf::Revised],
    name: RuleOf::as_str,
};

/// The results a finding has: each but `held`, in their one order.
const FOUND: Tag<RuleResult> = Tag {
    all: &[
        RuleResult::Broken,
        RuleResult::UnresolvedEntry,
        RuleResult::Undecided,
    ],
    name: RuleResult::as_str,
};

impl Output for RuleItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The decision.", &Str, |item| &item.decision);
        let rule = "`governing`, the rule that governs the decision: its own, or on a revision \
                    of an accepted decision the accepted one; `revised`, the rule such a \
                    revision proposes, where it is another.";
        fields.required("rule", rule, &RULE_OF, |item| &item.rule);
        let finding = "What the rule finds.";
        let kind = Nested::<FoundItem>::new();
        fields.required("finding", finding, &kind, |item| &item.finding);
    }
}

impl Output for FoundItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let kind = "`broken`: a name the code of a judged node writes outside what the rule \
                    allows, in `offence`; `unresolved_entry`: an entry that holds no file the \
                    walk takes, in `entry`; `undecided`: a name the rule cannot judge, or a \
                    file whose names are all so, in `undecided`.";
        fields.required("kind", kind, &FOUND, |item| item.found.result());
        let severity = "`error` for `broken` and `unresolved_entry`, `warning` for `undecided`, \
                        of the rule that governs a decision ever accepted; else `note`.";
        fields.required("severity", severity, &SEVERITY, |item| &item.severity);
        let offence = "The offending name, on `broken`.";
        let kind = Nested::<Breach>::new();
        fields.optional("offence", offence, &kind, |item| match &item.found {
            RuleFinding::Broken(breach) => Some(breach),
            RuleFinding::UnresolvedEntry(_) | RuleFinding::Undecided(_) => None,
        });
        let entry = "The entry, on `unresolved_entry`.";
        fields.optional("entry", entry, &Str, |item| match &item.found {
            RuleFinding::UnresolvedEntry(entry) => Some(entry),
            RuleFinding::Broken(_) | RuleFinding::Undecided(_) => None,
        });
        let undecided = "The name the rule cannot judge, on `undecided`.";
        let kind = Nested::<Undecided>::new();
        fields.optional("undecided", undecided, &kind, |item| match &item.found {
            RuleFinding::Undecided(undecided) => Some(undecided),
            RuleFinding::Broken(_) | RuleFinding::UnresolvedEntry(_) => None,
        });
        fields.one_of(&["offence", "entry", "undecided"]);
    }
}
