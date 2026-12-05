//! What a loaded graph holds but should not: the relations between its
//! files, the names their stems give, and the text rules of `text.rs`.
//!
//! [`ProjectState::validate`] runs every check and sorts what they find, so
//! the order of the checks never reaches a caller.

use std::fmt;

use super::issue::{Issue, IssueKind, issue, sort};
use super::state::{NodeFile, ProjectState};
use crate::store::model::{Decision, PROJECT_COMPONENT, RemovalKind, Status};
use crate::store::model::{NameFault, name_fault};
use crate::store::model::{TextField, fault};

/// The edge field, as an edge subject names it.
const DEPENDS_ON: &str = "depends_on";

/// Whether the decision `decision`, the file `name`, holds a text that
/// breaks its rule, each an issue `check` reports: its name, a field of its
/// text or of the accepted text a revision keeps, an origin, or the name its
/// removal goes to. Such a text may hold a character that hides or
/// reorders what a surface shows, so no surface puts it to the owner.
#[must_use]
pub(crate) fn text_faulty(name: &str, decision: &Decision) -> bool {
    let mut issues = Vec::new();
    check_text(&mut issues, name, decision);
    let target = decision.removal.as_ref().and_then(|r| r.kind.target());
    !issues.is_empty()
        || name_fault(name).is_some()
        || target.is_some_and(|target| name_fault(target).is_some())
}

impl ProjectState {
    /// Every issue in the graph, sorted by kind, subject and message. Empty
    /// when the graph is valid.
    #[must_use]
    pub fn validate(&self) -> Vec<Issue> {
        let mut issues = Vec::new();
        self.check_names(&mut issues);
        self.check_components(&mut issues);
        self.check_decisions(&mut issues);
        self.check_ownership(&mut issues);
        self.check_cycles(&mut issues);
        sort(&mut issues);
        issues
    }

    /// Stems that are no name, the reserved name, and a stem two kinds share.
    fn check_names(&self, issues: &mut Vec<Issue>) {
        let components = self
            .components
            .keys()
            .map(|name| (name, component_file as FileOf));
        let decisions = self
            .decision_files()
            .map(|(name, _)| (name, decision_file as FileOf));
        for (name, file) in components.chain(decisions) {
            if let Some(fault) = name_fault(name) {
                let kind = match fault {
                    NameFault::NotKebab | NameFault::TooLong { .. } => IssueKind::NameInvalid,
                    NameFault::Reserved => IssueKind::NameReserved,
                };
                let message = format!("{}: the name `{name}` {fault}", file(name));
                issues.push(issue(kind, name, message));
            }
        }
        for name in self.components.keys() {
            if self.decision_file(name).is_some() {
                issues.push(issue(
                    IssueKind::NameShared,
                    name,
                    format!(
                        "{} and {} share the name `{name}`; a name is unique across node kinds",
                        component_file(name),
                        decision_file(name)
                    ),
                ));
            }
        }
    }

    /// Each component's description meets `store::model::text`.
    fn check_components(&self, issues: &mut Vec<Issue>) {
        for (name, component) in &self.components {
            if let Some(fault) = fault(TextField::Description, &component.description) {
                issues.push(issue(
                    IssueKind::InvalidDescription,
                    name,
                    format!("{}: `description` {fault}", component_file(name)),
                ));
            }
        }
    }

    /// Each decision's component exists, each `depends_on` and the
    /// decision a pending removal names is a decision that governs, not its
    /// own, a proposed revision is no longer its accepted text, and every
    /// text it holds meets `store::model::text`; a removed decision's file
    /// is held to them as well, so the owner can keep it.
    fn check_decisions(&self, issues: &mut Vec<Issue>) {
        for (name, decision) in self.decision_files() {
            let component = &decision.component;
            if component != PROJECT_COMPONENT && !self.components.contains_key(component) {
                issues.push(issue(
                    IssueKind::ComponentMissing,
                    name,
                    format!(
                        "{}: component `{component}` does not exist",
                        decision_file(name)
                    ),
                ));
            }
            for target in &decision.depends_on {
                self.check_edge(issues, name, target, DEPENDS_ON);
            }
            if let Some(removal) = &decision.removal
                && let Some(target) = removal.kind.target()
            {
                let key = match removal.kind {
                    RemovalKind::Merge { .. } => "removal.merge_into",
                    RemovalKind::Remove { .. } => "removal.repoint_to",
                };
                self.check_edge(issues, name, target, key);
            }
            if decision.accepted_again().is_some() {
                issues.push(issue(
                    IssueKind::UnchangedRevision,
                    name,
                    format!(
                        "{}: its proposed text is the `accepted_text` it keeps, which no write \
                         leaves proposed; revise its text, or the owner accepts it again",
                        decision_file(name)
                    ),
                ));
            }
            check_text(issues, name, decision);
        }
    }

    /// The edge `from -> to` of the key `key` names a decision that
    /// governs, not `from`; a removal's, also none whose waiting removals
    /// lead back to `from`: the owner could confirm no member of that ring,
    /// as a confirmation refuses a target whose removal waits.
    fn check_edge(&self, issues: &mut Vec<Issue>, from: &str, to: &str, key: &str) {
        let file = decision_file(from);
        let subject = format!("{from} -> {to} ({key})");
        let missing = match key {
            DEPENDS_ON => IssueKind::DependencyMissing,
            _ => IssueKind::RemovalTargetMissing,
        };
        if from == to {
            issues.push(issue(
                IssueKind::SelfEdge,
                &subject,
                format!("{file}: `{key}` names the node itself"),
            ));
        } else if self.removed.contains_key(to) {
            issues.push(issue(
                missing,
                &subject,
                format!("{file}: `{key}` names `{to}`, whose removal waits for the owner"),
            ));
        } else if !self.decisions.contains_key(to) {
            issues.push(issue(
                missing,
                &subject,
                format!("{file}: `{key}` names `{to}`, which is no decision"),
            ));
        } else if missing == IssueKind::RemovalTargetMissing && self.is_in_removal_ring(from) {
            issues.push(issue(
                IssueKind::RemovalCycle,
                &subject,
                format!(
                    "{file}: `{key}` names `{to}`, whose waiting removal leads back to `{from}`; \
                     the owner can confirm no removal of the ring until one is kept"
                ),
            ));
        }
    }

    /// Whether the waiting removal of the governing decision `name` leads
    /// back to it through the waiting removals of the governing decisions
    /// it reaches. Each decision has one target at most, so the walk is one
    /// path: a ring through `name` returns to it within as many steps as
    /// there are decisions, and a path that ends, or runs into a ring
    /// without `name`, does not.
    fn is_in_removal_ring(&self, name: &str) -> bool {
        let mut at = self.removal_target(name);
        for _ in 0..self.decisions.len() {
            match at {
                Some(target) if target == name => return true,
                Some(target) => at = self.removal_target(target),
                None => return false,
            }
        }
        false
    }

    /// The decision the waiting removal of the governing decision `name`
    /// goes to; `None` where it waits for none or goes to none.
    fn removal_target(&self, name: &str) -> Option<&str> {
        let removal = self.decisions.get(name)?.removal.as_ref()?;
        removal.kind.target()
    }

    /// Each name `[ownership] ask_first` lists is `project` or a
    /// component. No text rule binds a name apart: any other text, a
    /// hidden character or a line break included, names no component.
    fn check_ownership(&self, issues: &mut Vec<Issue>) {
        let listed = &self.project.ownership.ask_first;
        let missing = listed
            .iter()
            .filter(|name| *name != PROJECT_COMPONENT && !self.components.contains_key(*name));
        for name in missing {
            issues.push(issue(
                IssueKind::AskFirstMissing,
                name,
                format!(
                    "{}: `[ownership] ask_first` names `{name}`, which is neither \
                     `{PROJECT_COMPONENT}` nor a component",
                    NodeFile::Project
                ),
            ));
        }
    }

    fn check_cycles(&self, issues: &mut Vec<Issue>) {
        for members in self.depends_on_cycles() {
            let listed: Vec<String> = members.iter().map(|name| format!("`{name}`")).collect();
            issues.push(issue(
                IssueKind::DependsOnCycle,
                &members.join(", "),
                format!("depends_on cycle among {}", listed.join(", ")),
            ));
        }
    }
}

/// Every text of the decision `name` against the rules of `store::model::text`:
/// its choice, reason, alternatives and origin, and the accepted
/// text a proposed revision keeps.
fn check_text(issues: &mut Vec<Issue>, name: &str, decision: &Decision) {
    let file = decision_file(name);
    let mut check = |field: TextField, key: &dyn fmt::Display, text: &str| {
        if let (Some(kind), Some(fault)) = (issue_kind(field), fault(field, text)) {
            issues.push(issue(kind, name, format!("{file}: `{key}` {fault}")));
        }
    };
    let alternatives = &decision.alternatives;
    check_prose(
        &mut check,
        "",
        &decision.choice,
        &decision.reason,
        alternatives,
    );
    if let Some(origin) = &decision.origin {
        check(TextField::Origin, &"origin", origin);
    }
    if let Some(origin) = decision.removal.as_ref().and_then(|r| r.origin.as_ref()) {
        check(TextField::Origin, &"removal.origin", origin);
    }
    if let Status::Proposed {
        accepted_text: Some(accepted),
    } = &decision.status
    {
        let (choice, reason) = (&accepted.choice, &accepted.reason);
        check_prose(
            &mut check,
            "accepted_text.",
            choice,
            reason,
            &accepted.alternatives,
        );
    }
}

/// A choice, a reason and alternatives, each key after `prefix`.
fn check_prose(
    check: &mut impl FnMut(TextField, &dyn fmt::Display, &str),
    prefix: &str,
    choice: &str,
    reason: &str,
    alternatives: &[String],
) {
    check(TextField::Choice, &format_args!("{prefix}choice"), choice);
    check(TextField::Reason, &format_args!("{prefix}reason"), reason);
    for (index, alternative) in alternatives.iter().enumerate() {
        let key = &format_args!("{prefix}alternatives[{index}]");
        check(TextField::Alternative, key, alternative);
    }
}

/// The issue a graph text that breaks the rule of `field` is; `None` for
/// a `[quality]` message, which a load refuses with `project.toml`.
const fn issue_kind(field: TextField) -> Option<IssueKind> {
    match field {
        TextField::Choice => Some(IssueKind::InvalidChoice),
        TextField::Reason => Some(IssueKind::InvalidReason),
        TextField::Alternative => Some(IssueKind::InvalidAlternative),
        TextField::Origin => Some(IssueKind::InvalidOrigin),
        TextField::Description => Some(IssueKind::InvalidDescription),
        TextField::Message => None,
    }
}

/// The file of a node of one kind, by its name; built only for a message.
type FileOf = fn(&str) -> NodeFile;

fn component_file(name: &str) -> NodeFile {
    NodeFile::Component(name.to_owned())
}

fn decision_file(name: &str) -> NodeFile {
    NodeFile::Decision(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::{depends_on_state, empty_state, sample_component, sample_decision};

    fn kinds(state: &ProjectState) -> Vec<(IssueKind, String)> {
        state
            .validate()
            .into_iter()
            .map(|issue| (issue.kind, issue.subject))
            .collect()
    }

    fn with_component(state: &mut ProjectState, name: &str) {
        state.components.insert(name.into(), sample_component());
    }

    #[test]
    fn a_graph_whose_edges_all_land_is_valid() {
        let mut state = depends_on_state(&[("a", "b"), ("b", "c")]);
        with_component(&mut state, "auth");
        state.decisions.insert("d".into(), sample_decision("auth"));
        assert_eq!(state.validate(), []);
    }

    #[test]
    fn each_edge_to_no_node_is_one_issue_naming_its_file() {
        let mut state = depends_on_state(&[("a", "gone")]);
        state.decisions.remove("gone");
        state
            .decisions
            .insert("d".into(), sample_decision("missing"));

        let issues = state.validate();

        assert_eq!(
            kinds(&state),
            [
                (IssueKind::ComponentMissing, "d".to_owned()),
                (
                    IssueKind::DependencyMissing,
                    "a -> gone (depends_on)".to_owned()
                ),
            ]
        );
        assert_eq!(
            issues[0].message,
            "decisions/d.toml: component `missing` does not exist"
        );
        assert_eq!(
            issues[1].message,
            "decisions/a.toml: `depends_on` names `gone`, which is no decision"
        );
    }

    /// An edge to a decision whose removal stopped it governing dangles,
    /// naming why; a removal's own target is held as an edge of its key.
    #[test]
    fn an_edge_to_a_removed_decision_and_a_removal_s_missing_target_dangle() {
        let mut state = depends_on_state(&[("a", "b")]);
        let mut b = state.decisions.remove("b").unwrap();
        b.removal = Some(crate::store::model::Removal {
            origin: None,
            stopped: true,
            kind: RemovalKind::Remove {
                repoint_to: Some("gone".into()),
            },
        });
        state.removed.insert("b".into(), b);

        let issues = state.validate();

        assert_eq!(
            kinds(&state),
            [
                (
                    IssueKind::DependencyMissing,
                    "a -> b (depends_on)".to_owned()
                ),
                (
                    IssueKind::RemovalTargetMissing,
                    "b -> gone (removal.repoint_to)".to_owned()
                ),
            ]
        );
        assert_eq!(
            issues[0].message,
            "decisions/a.toml: `depends_on` names `b`, whose removal waits for the owner"
        );
    }

    /// A graph of decisions that govern, each `(name, target)` waiting to
    /// merge into its target, or, for a name that starts with `r`, to be
    /// removed with its edges pointed at it.
    fn waiting(removals: &[(&str, &str)]) -> ProjectState {
        let mut state = empty_state();
        for &(name, target) in removals {
            let kind = match name.starts_with('r') {
                true => RemovalKind::Remove {
                    repoint_to: Some(target.into()),
                },
                false => RemovalKind::Merge {
                    into: target.into(),
                },
            };
            let mut decision = sample_decision(PROJECT_COMPONENT);
            decision.removal = Some(crate::store::model::Removal {
                origin: None,
                stopped: false,
                kind,
            });
            state.decisions.insert(name.into(), decision);
        }
        for &(_, target) in removals {
            state
                .decisions
                .entry(target.into())
                .or_insert_with(|| sample_decision(PROJECT_COMPONENT));
        }
        state
    }

    /// Each of `edges` as the kind and subject of a ring's edge's issue.
    fn ring(edges: &[&str]) -> Vec<(IssueKind, String)> {
        let edge = |subject: &&str| (IssueKind::RemovalCycle, (*subject).to_owned());
        edges.iter().map(edge).collect()
    }

    /// Two decisions that govern, each waiting to merge into the other:
    /// the owner's confirmation of either refuses its target's waiting
    /// removal, so each edge is one of a ring.
    #[test]
    fn two_decisions_each_waiting_to_merge_into_the_other_are_a_ring() {
        let state = waiting(&[("a", "b"), ("b", "a")]);

        let issues = state.validate();

        assert_eq!(
            kinds(&state),
            ring(&["a -> b (removal.merge_into)", "b -> a (removal.merge_into)"])
        );
        assert_eq!(
            issues[0].message,
            "decisions/a.toml: `removal.merge_into` names `b`, whose waiting removal leads back \
             to `a`; the owner can confirm no removal of the ring until one is kept"
        );
    }

    /// A ring of three, merges and a remove alike, is one issue on each of
    /// its edges.
    #[test]
    fn a_ring_of_three_waiting_removals_is_an_issue_on_each_edge() {
        let state = waiting(&[("a", "b"), ("b", "rc"), ("rc", "a")]);

        assert_eq!(
            kinds(&state),
            ring(&[
                "a -> b (removal.merge_into)",
                "b -> rc (removal.merge_into)",
                "rc -> a (removal.repoint_to)",
            ])
        );
    }

    /// A decision whose waiting removal runs into a ring it is not on is
    /// no member: the ring's edges are the issues, its own edge none.
    #[test]
    fn a_chain_into_a_ring_reports_the_ring_alone() {
        let state = waiting(&[("d", "a"), ("a", "b"), ("b", "a")]);

        assert_eq!(
            kinds(&state),
            ring(&["a -> b (removal.merge_into)", "b -> a (removal.merge_into)"])
        );
    }

    /// A chain that ends at a decision that waits for no removal is valid:
    /// the owner confirms it from its far end.
    #[test]
    fn a_chain_of_waiting_removals_that_ends_is_valid() {
        let state = waiting(&[("a", "b"), ("b", "rc"), ("rc", "d")]);

        assert_eq!(state.validate(), []);
    }

    /// A revision whose text, its proof included, is the accepted text it
    /// keeps: a write back to that text accepts the decision again.
    #[test]
    fn a_revision_that_holds_its_accepted_text_is_an_issue() {
        let mut state = empty_state();
        let mut decision = sample_decision(PROJECT_COMPONENT);
        decision.proof = Some(crate::store::testing::test_proof("tests/a.rs", "holds"));
        decision.status = Status::Proposed {
            accepted_text: Some(crate::store::model::AcceptedText {
                choice: decision.choice.clone(),
                reason: decision.reason.clone(),
                alternatives: decision.alternatives.clone(),
                via: None,
                proof: decision.proof.clone(),
            }),
        };
        state.decisions.insert("a".into(), decision);

        assert_eq!(
            kinds(&state),
            [(IssueKind::UnchangedRevision, "a".to_owned())]
        );
    }

    /// The proof is text of the decision: a revision of it alone is one.
    #[test]
    fn a_revision_of_its_proof_alone_is_no_issue() {
        let mut state = empty_state();
        let mut decision = sample_decision(PROJECT_COMPONENT);
        decision.status = Status::Proposed {
            accepted_text: Some(crate::store::model::AcceptedText {
                choice: decision.choice.clone(),
                reason: decision.reason.clone(),
                alternatives: decision.alternatives.clone(),
                via: None,
                proof: Some(crate::store::testing::test_proof("tests/a.rs", "holds")),
            }),
        };
        state.decisions.insert("a".into(), decision);

        assert_eq!(state.validate(), []);
    }

    #[test]
    fn a_dependency_on_a_component_dangles() {
        let mut state = depends_on_state(&[("a", "b")]);
        with_component(&mut state, "auth");
        state
            .decisions
            .get_mut("a")
            .unwrap()
            .depends_on
            .insert("auth".into());
        assert_eq!(
            kinds(&state),
            [(
                IssueKind::DependencyMissing,
                "a -> auth (depends_on)".to_owned()
            )]
        );
    }

    #[test]
    fn a_self_edge_is_reported_and_not_as_missing() {
        let state = depends_on_state(&[("a", "a")]);
        assert_eq!(
            kinds(&state),
            [(IssueKind::SelfEdge, "a -> a (depends_on)".to_owned())]
        );
    }

    #[test]
    fn a_name_two_kinds_share_is_one_issue() {
        let mut state = empty_state();
        with_component(&mut state, "auth");
        state
            .decisions
            .insert("auth".into(), sample_decision("auth"));
        let issues = state.validate();
        assert_eq!(kinds(&state), [(IssueKind::NameShared, "auth".to_owned())]);
        assert!(
            issues[0]
                .message
                .contains("components/auth.toml and decisions/auth.toml")
        );
    }

    #[test]
    fn invalid_and_reserved_names_are_reported_per_file() {
        let mut state = empty_state();
        with_component(&mut state, "Bad_Name");
        with_component(&mut state, PROJECT_COMPONENT);
        state
            .decisions
            .insert("Also Bad".into(), sample_decision("project"));
        assert_eq!(
            kinds(&state),
            [
                (IssueKind::NameInvalid, "Also Bad".to_owned()),
                (IssueKind::NameInvalid, "Bad_Name".to_owned()),
                (IssueKind::NameReserved, PROJECT_COMPONENT.to_owned()),
            ]
        );
    }

    /// `project` and a component are names `ask_first` may list; any other,
    /// a decision's name included, is one issue naming `project.toml`.
    #[test]
    fn a_name_ask_first_lists_that_is_no_component_is_one_issue() {
        let mut state = empty_state();
        with_component(&mut state, "auth");
        state
            .decisions
            .insert("gone".into(), sample_decision("auth"));
        state.project.ownership.ask_first = ["auth", "gone", "project", "two\nlines"]
            .map(String::from)
            .into();

        let issues = state.validate();

        assert_eq!(
            kinds(&state),
            [
                (IssueKind::AskFirstMissing, "gone".to_owned()),
                (IssueKind::AskFirstMissing, "two\nlines".to_owned()),
            ]
        );
        assert_eq!(
            issues[0].message,
            "project.toml: `[ownership] ask_first` names `gone`, which is neither `project` nor \
             a component"
        );
    }

    /// Every text a node file holds is held to `store::model::text`: the
    /// choice, the reason, each alternative, the origin, the accepted text
    /// a revision keeps and a component's description, each fault naming
    /// its key.
    #[test]
    fn every_text_of_a_node_file_is_checked_and_named_by_its_key() {
        use crate::store::model::{AcceptedText, Status};

        let mut state = empty_state();
        let mut decision = sample_decision("project");
        decision.status = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: "\u{202E}gnis".into(),
                reason: decision.reason.clone(),
                alternatives: vec!["".into()],
                via: None,
                proof: None,
            }),
        };
        decision.choice = "Two\nlines".into();
        decision.reason = "short".into();
        decision.alternatives = vec!["Fine".into(), " ".into(), "Two\nlines".into()];
        decision.origin = Some("row\nOrigin: forged".into());
        state.decisions.insert("d".into(), decision);
        let mut component = sample_component();
        component.description = "Hidden \u{2066}text".into();
        state.components.insert("c".into(), component);
        // On many lines and with a tab, a description is plain prose.
        let mut plain = sample_component();
        plain.description = "\nTwo lines\n\tand a tab".into();
        state.components.insert("plain".into(), plain);

        let messages: Vec<(IssueKind, String)> = state
            .validate()
            .into_iter()
            .map(|issue| (issue.kind, issue.message))
            .collect();

        let file = "decisions/d.toml";
        assert_eq!(
            messages,
            [
                (
                    IssueKind::InvalidChoice,
                    format!(
                        "{file}: `accepted_text.choice` contains bidirectional control U+202E \
                         at byte 0"
                    )
                ),
                (
                    IssueKind::InvalidChoice,
                    format!("{file}: `choice` must be a single line, but breaks at byte 3")
                ),
                (
                    IssueKind::InvalidReason,
                    format!(
                        "{file}: `reason` must hold at least 10 bytes of reasoning, not \
                         counting the whitespace around it (5 given)"
                    )
                ),
                (
                    IssueKind::InvalidAlternative,
                    format!("{file}: `accepted_text.alternatives[0]` is blank")
                ),
                (
                    IssueKind::InvalidAlternative,
                    format!("{file}: `alternatives[1]` is blank")
                ),
                (
                    IssueKind::InvalidAlternative,
                    format!(
                        "{file}: `alternatives[2]` must be a single line, but breaks at byte 3"
                    )
                ),
                (
                    IssueKind::InvalidOrigin,
                    format!("{file}: `origin` must be a single line, but breaks at byte 3")
                ),
                (
                    IssueKind::InvalidDescription,
                    "components/c.toml: `description` contains bidirectional control U+2066 \
                     at byte 7"
                        .to_owned()
                ),
            ]
        );
    }

    fn cycle(members: &[&str]) -> Issue {
        let listed: Vec<String> = members.iter().map(|name| format!("`{name}`")).collect();
        Issue {
            kind: IssueKind::DependsOnCycle,
            subject: members.join(", "),
            message: format!("depends_on cycle among {}", listed.join(", ")),
        }
    }

    /// The search starts at `a`, which sorts first, and walks the tail
    /// `a -> b` into the cycle; `z` leads into the tail. A search that
    /// returns at the first cycle it meets leaves `a` marked as on its
    /// path, and reports `z -> a` as a cycle.
    #[test]
    fn a_cycle_with_a_tail_is_one_issue_naming_exactly_its_members() {
        let edges = [
            ("a", "b"),
            ("b", "c"),
            ("c", "d"),
            ("d", "e"),
            ("e", "c"),
            ("z", "a"),
        ];
        let state = depends_on_state(&edges);
        assert_eq!(state.validate(), [cycle(&["c", "d", "e"])]);
    }

    #[test]
    fn issues_are_sorted_whatever_the_input_order() {
        let mut edges = vec![
            ("a", "b"),
            ("b", "a"),
            ("x", "y"),
            ("y", "x"),
            ("m", "m"),
            ("n", "n"),
        ];
        let forward = depends_on_state(&edges).validate();
        edges.reverse();
        let backward = depends_on_state(&edges).validate();

        assert_eq!(forward, backward);
        let found: Vec<IssueKind> = forward.iter().map(|i| i.kind).collect();
        assert_eq!(
            found,
            [
                IssueKind::SelfEdge,
                IssueKind::SelfEdge,
                IssueKind::DependsOnCycle,
                IssueKind::DependsOnCycle,
            ]
        );
    }
}
