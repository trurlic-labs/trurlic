//! A decision's proof: what holds it beyond its text, a closed set of
//! forms, a rule over the edges of the code tree or a named test of the
//! project. A proof is text of the decision, so a proposed revision keeps
//! the one the owner accepted beside its own; which of the two binds is
//! [`Decision::proofs`](super::Decision::proofs)'s alone.

use std::collections::BTreeSet;
use std::fmt;

use serde::Deserialize;

use super::anchor::{Anchor, AnchorFault, Test};
use super::limits::MAX_RULE_ENTRIES;
use super::path::{PathFault, path_fault};

/// What holds a decision beyond its text, as `proof = {rule = {..}}` or
/// `proof = {test = {..}}` states it. A value is valid by construction:
/// the read and `apply` build it through one parse.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "ProofInput")]
pub(crate) enum Proof {
    Rule(EdgeRule),
    /// A test of the project, named as an anchor names a definition, its
    /// symbol present. Trurlic never runs it; the project's CI does.
    Test(Test),
}

impl Proof {
    #[must_use]
    pub(crate) const fn kind(&self) -> ProofKind {
        match self {
            Self::Rule(_) => ProofKind::Rule,
            Self::Test(_) => ProofKind::Test,
        }
    }

    /// The rule it is, if it is one.
    #[must_use]
    pub(crate) const fn rule(&self) -> Option<&EdgeRule> {
        match self {
            Self::Rule(rule) => Some(rule),
            Self::Test(_) => None,
        }
    }

    /// The test it names, if it is one.
    #[must_use]
    pub(crate) const fn test(&self) -> Option<&Test> {
        match self {
            Self::Test(test) => Some(test),
            Self::Rule(_) => None,
        }
    }
}

/// A [`Proof`] without its fields: the key that names its form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProofKind {
    Rule,
    Test,
}

impl ProofKind {
    pub(crate) const ALL: [Self; 2] = [Self::Rule, Self::Test];

    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Test => "test",
        }
    }
}

/// A rule over the edges of the code tree: the non-test code of each node
/// of `nodes`, judged on its own, names outside itself only nodes at or
/// under an entry of `names_only`. Each entry is a node's path from the
/// code root in an anchor's grammar. `nodes` is never empty and holds no
/// entry twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EdgeRule {
    /// Sorted, or in the stated order when `ordered`.
    nodes: Vec<String>,
    names_only: BTreeSet<String>,
    ordered: bool,
}

impl EdgeRule {
    /// The judged nodes, sorted, or in the stated order when
    /// [`Self::is_ordered`].
    pub(crate) fn nodes(&self) -> impl ExactSizeIterator<Item = &str> {
        self.nodes.iter().map(String::as_str)
    }

    /// The nodes the judged ones may name besides themselves, sorted.
    pub(crate) fn names_only(&self) -> impl ExactSizeIterator<Item = &str> {
        self.names_only.iter().map(String::as_str)
    }

    /// Whether `nodes` is a list in its stated order, each node allowed the
    /// nodes before it; else a set whose nodes allow each other nothing.
    #[must_use]
    pub(crate) const fn is_ordered(&self) -> bool {
        self.ordered
    }
}

/// A proof as a decision file or an `apply` batch states it, its entries
/// unchecked.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProofInput {
    Rule(RuleInput),
    Test(TestInput),
}

/// A rule as a decision file or an `apply` batch states it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RuleInput {
    pub(crate) nodes: Vec<String>,
    #[serde(default)]
    pub(crate) names_only: Vec<String>,
    #[serde(default)]
    pub(crate) ordered: bool,
}

/// A test as a decision file or an `apply` batch names it: an anchor
/// whose symbol is required.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TestInput {
    pub(crate) file: String,
    pub(crate) symbol: String,
}

impl TryFrom<ProofInput> for Proof {
    type Error = ProofFault;

    /// A test is refused as its anchor is ([`Anchor::new`]).
    fn try_from(input: ProofInput) -> Result<Self, ProofFault> {
        match input {
            ProofInput::Rule(rule) => EdgeRule::try_from(rule).map(Self::Rule),
            ProofInput::Test(test) => Anchor::new(test.file, Some(test.symbol))
                .map_err(ProofFault::Test)
                .and_then(Test::of)
                .map(Self::Test),
        }
    }
}

impl TryFrom<RuleInput> for EdgeRule {
    type Error = ProofFault;

    /// Refused at the first fault, `nodes` before `names_only`: no node, a
    /// list over [`MAX_RULE_ENTRIES`], an entry out of the path grammar, a
    /// node an ordered list states twice. A set keeps an entry given twice
    /// once.
    fn try_from(input: RuleInput) -> Result<Self, ProofFault> {
        if input.nodes.is_empty() {
            return Err(ProofFault::NoNodes);
        }
        let mut nodes = entries(RuleList::Nodes, input.nodes)?;
        if input.ordered {
            let mut seen = BTreeSet::new();
            if let Some(index) = nodes.iter().position(|node| !seen.insert(node)) {
                return Err(ProofFault::Repeated { index });
            }
        } else {
            nodes.sort_unstable();
            nodes.dedup();
        }
        let names_only = entries(RuleList::NamesOnly, input.names_only)?;
        Ok(Self {
            nodes,
            names_only: names_only.into_iter().collect(),
            ordered: input.ordered,
        })
    }
}

/// `given`, the entries of `list`, each in the path grammar.
fn entries(list: RuleList, given: Vec<String>) -> Result<Vec<String>, ProofFault> {
    if given.len() > MAX_RULE_ENTRIES {
        return Err(ProofFault::TooMany {
            list,
            entries: given.len(),
        });
    }
    let fault = given.iter().enumerate().find_map(|(index, entry)| {
        let fault = path_fault(entry)?;
        Some(ProofFault::Entry { list, index, fault })
    });
    fault.map_or(Ok(given), Err)
}

/// A list of a rule, by its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuleList {
    Nodes,
    NamesOnly,
}

impl RuleList {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Nodes => "nodes",
            Self::NamesOnly => "names_only",
        }
    }
}

/// Why a proof is refused, at its first fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProofFault {
    /// `nodes` is empty: the rule judges nothing.
    NoNodes,
    TooMany {
        list: RuleList,
        entries: usize,
    },
    /// An entry out of the path grammar, at its index in `list`.
    Entry {
        list: RuleList,
        index: usize,
        fault: PathFault,
    },
    /// An entry an ordered `nodes` states twice, at its second index.
    Repeated {
        index: usize,
    },
    /// A test whose `file` or `symbol` no anchor may hold.
    Test(AnchorFault),
    /// A test named by a file alone: a test is a definition.
    NoSymbol,
}

impl fmt::Display for ProofFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoNodes => f.write_str("`rule.nodes` is empty: a rule judges one node at least"),
            Self::TooMany { list, entries } => write!(
                f,
                "`rule.{}` holds {entries} entries, over the {MAX_RULE_ENTRIES} a list of a \
                 rule may",
                list.as_str()
            ),
            Self::Entry { list, index, fault } => {
                write!(f, "`rule.{}[{index}]` {fault}", list.as_str())
            }
            Self::Repeated { index } => write!(
                f,
                "`rule.nodes[{index}]` repeats an earlier entry: an ordered list states each \
                 node once"
            ),
            Self::Test(fault) => write!(f, "`test` is named as an anchor is, and {fault}"),
            Self::NoSymbol => {
                f.write_str("`test` names a file and no symbol: a test is a definition in it")
            }
        }
    }
}

/// The proofs a decision holds, as [`Decision::proofs`](super::Decision::proofs) tells
/// them apart.
#[derive(Clone, Copy)]
pub(crate) struct Proofs<'d> {
    /// The proof the decision binds by: on a proposed revision the one the
    /// owner accepted, else its own.
    pub(crate) governing: Option<&'d Proof>,
    /// On a proposed revision alone: its own proof where it differs from
    /// the accepted one, which binds once the owner accepts it.
    pub(crate) proposed: Option<&'d Proof>,
}

impl<'d> Proofs<'d> {
    /// Each proof the decision holds, the governing one first.
    pub(crate) fn held(self) -> impl Iterator<Item = &'d Proof> {
        self.governing.into_iter().chain(self.proposed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::rule_input;

    fn rule(nodes: &[&str], names_only: &[&str], ordered: bool) -> Result<EdgeRule, ProofFault> {
        EdgeRule::try_from(RuleInput {
            ordered,
            ..rule_input(nodes, names_only)
        })
    }

    fn read(table: &str) -> Result<Proof, toml::de::Error> {
        #[derive(Deserialize)]
        struct File {
            proof: Proof,
        }
        toml::from_str::<File>(table).map(|file| file.proof)
    }

    #[test]
    fn each_form_reads_from_its_table_and_a_key_or_a_form_it_does_not_know_is_refused() {
        let read_rule = read("proof = { rule = { nodes = [\"src/b\", \"src/a\"] } }").unwrap();
        assert_eq!(
            read_rule,
            Proof::Rule(rule(&["src/a", "src/b"], &[], false).unwrap())
        );
        let read_test = read("proof = { test = { file = \"tests/a.rs\", symbol = \"opens\" } }");
        let test = Anchor::new("tests/a.rs".into(), Some("opens".into())).unwrap();
        assert_eq!(read_test.unwrap(), Proof::Test(Test::of(test).unwrap()));

        for (table, fault) in [
            (
                "proof = { rule = { nodes = [\"src/a\"], tags = [] } }",
                "unknown field `tags`",
            ),
            (
                "proof = { test = { file = \"tests/a.rs\" } }",
                "missing field `symbol`",
            ),
            (
                "proof = { test = { file = \"a.rs\", symbol = \"f\", line = 3 } }",
                "unknown field `line`",
            ),
            (
                "proof = { claim = { file = \"tests/a.rs\" } }",
                "unknown variant `claim`",
            ),
            (
                "proof = { rule = { nodes = [\"src/a\"] }, test = {} }",
                "wanted exactly 1 element",
            ),
            ("proof = {}", "wanted exactly 1 element"),
        ] {
            let refused = read(table).unwrap_err();
            assert!(refused.message().starts_with(fault), "{table}: {refused}");
        }
    }

    #[test]
    fn a_set_is_sorted_once_and_an_ordered_list_keeps_its_order() {
        let set = rule(&["src/b", "src/a", "src/b"], &["src/d", "src/c"], false).unwrap();
        let ordered = rule(&["src/b", "src/a"], &[], true).unwrap();

        assert_eq!(set.nodes().collect::<Vec<_>>(), ["src/a", "src/b"]);
        assert_eq!(set.names_only().collect::<Vec<_>>(), ["src/c", "src/d"]);
        assert!(!set.is_ordered());
        assert_eq!(ordered.nodes().collect::<Vec<_>>(), ["src/b", "src/a"]);
        assert!(ordered.is_ordered());
    }

    #[test]
    fn a_rule_out_of_its_grammar_is_refused_at_its_first_fault() {
        let many: Vec<String> = (0..=MAX_RULE_ENTRIES).map(|n| format!("src/{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let cases = [
            (rule(&[], &[".."], false), ProofFault::NoNodes),
            (
                rule(&["src/a", "src/b", "src/a"], &[], true),
                ProofFault::Repeated { index: 2 },
            ),
            (
                rule(&["src/a", "."], &["../b"], false),
                ProofFault::Entry {
                    list: RuleList::Nodes,
                    index: 1,
                    fault: PathFault::Unnormalized,
                },
            ),
            (
                rule(&["src/a"], &["src", "../b"], false),
                ProofFault::Entry {
                    list: RuleList::NamesOnly,
                    index: 1,
                    fault: PathFault::Traversal,
                },
            ),
            (
                rule(&["src/a"], &many, false),
                ProofFault::TooMany {
                    list: RuleList::NamesOnly,
                    entries: MAX_RULE_ENTRIES + 1,
                },
            ),
        ];
        for (refused, fault) in cases {
            assert_eq!(refused, Err(fault));
        }
    }

    #[test]
    fn a_test_is_refused_as_its_anchor_would_be() {
        let test = |file: &str, symbol: &str| {
            Proof::try_from(ProofInput::Test(TestInput {
                file: file.into(),
                symbol: symbol.into(),
            }))
        };

        assert_eq!(
            test("../tests/a.rs", "opens"),
            Err(ProofFault::Test(AnchorFault::Path(PathFault::Traversal)))
        );
        assert_eq!(
            test("tests/a.rs", " "),
            Err(ProofFault::Test(AnchorFault::EmptySymbol))
        );
    }
}
