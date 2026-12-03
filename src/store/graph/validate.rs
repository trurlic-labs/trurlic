//! What a loaded graph holds but should not: the relations between its
//! files, the names their stems give, and the text rules of `text.rs`.
//!
//! [`ProjectState::validate`] runs every check and sorts what they find, so
//! the order of the checks never reaches a caller. [`introduced`] is the
//! rule every write commits under: a write may keep an issue the graph
//! already had, never add one.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::state::{NodeFile, ProjectState};
use crate::store::model::{Decision, PROJECT_COMPONENT, RemovalKind, Status};
use crate::store::model::{NameFault, name_fault};
use crate::store::model::{TextField, fault};

/// What an [`Issue`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum IssueKind {
    /// A stem that is not kebab-case, or longer than a name may be.
    NameInvalid,
    /// A node named like the project-wide component, which has no file.
    NameReserved,
    /// A component and a decision with one stem.
    NameShared,
    /// A decision whose component does not exist.
    ComponentMissing,
    /// A `depends_on` that names no decision that governs.
    DependencyMissing,
    /// A pending removal's `merge_into` or `repoint_to` that names no
    /// decision that governs.
    RemovalTargetMissing,
    /// A name `[ownership] ask_first` lists that is neither a component
    /// nor `project`.
    AskFirstMissing,
    /// A decision that depends on itself.
    SelfEdge,
    DependsOnCycle,
    /// A choice that breaks a rule of `store::model::text`.
    InvalidChoice,
    /// A reason that breaks a rule of `store::model::text`.
    InvalidReason,
    /// An alternative that breaks a rule of `store::model::text`.
    InvalidAlternative,
    /// A decision's `origin` that breaks a rule of `store::model::text`.
    InvalidOrigin,
    /// A component's description that breaks a rule of `store::model::text`.
    InvalidDescription,
    /// `tracked`, and no work tree holds the graph or git tracks none of
    /// its files.
    TrackedUnversioned,
    /// `tracked`, and an ignore rule keeps some of its files out of git.
    TrackedIgnored,
    /// `shared`, and git tracks some of its files.
    SharedVersioned,
    /// `shared`, and the graph is not the one at the top of the main
    /// worktree, where linked worktrees find it.
    SharedOffMain,
    /// A graph in a worktree beside the main worktree's shared graph.
    SecondGraph,
}

impl IssueKind {
    pub(crate) const ALL: [Self; 19] = [
        Self::NameInvalid,
        Self::NameReserved,
        Self::NameShared,
        Self::ComponentMissing,
        Self::DependencyMissing,
        Self::RemovalTargetMissing,
        Self::AskFirstMissing,
        Self::SelfEdge,
        Self::DependsOnCycle,
        Self::InvalidChoice,
        Self::InvalidReason,
        Self::InvalidAlternative,
        Self::InvalidOrigin,
        Self::InvalidDescription,
        Self::TrackedUnversioned,
        Self::TrackedIgnored,
        Self::SharedVersioned,
        Self::SharedOffMain,
        Self::SecondGraph,
    ];

    /// The kind as reports name it.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::NameInvalid => "name_invalid",
            Self::NameReserved => "name_reserved",
            Self::NameShared => "name_shared",
            Self::ComponentMissing => "component_missing",
            Self::DependencyMissing => "dependency_missing",
            Self::RemovalTargetMissing => "removal_target_missing",
            Self::AskFirstMissing => "ask_first_missing",
            Self::SelfEdge => "self_edge",
            Self::DependsOnCycle => "depends_on_cycle",
            Self::InvalidChoice => "invalid_choice",
            Self::InvalidReason => "invalid_reason",
            Self::InvalidAlternative => "invalid_alternative",
            Self::InvalidOrigin => "invalid_origin",
            Self::InvalidDescription => "invalid_description",
            Self::TrackedUnversioned => "tracked_unversioned",
            Self::TrackedIgnored => "tracked_ignored",
            Self::SharedVersioned => "shared_versioned",
            Self::SharedOffMain => "shared_off_main",
            Self::SecondGraph => "second_graph",
        }
    }
}

/// One thing wrong with a loaded graph, or with where it sits: the
/// placement issues are found from git's answers by
/// [`ProjectState::placement_issues`], every other kind by
/// [`ProjectState::validate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub(crate) kind: IssueKind,
    /// What the issue is about: a node name, an edge as
    /// `from -> to (depends_on)`, or a cycle's members, sorted and
    /// comma-separated. Stable across validations of the same graph, unlike
    /// `message`.
    pub(crate) subject: String,
    /// The file at fault, then what is wrong with it.
    pub(crate) message: String,
}

impl Issue {
    /// Whether the issue is about the node `name`: the node itself, either
    /// end of an edge, or a member of a cycle. Read from the subject, so it
    /// is exact for a kebab-case `name`.
    pub(in crate::store) fn concerns(&self, name: &str) -> bool {
        let subject = self.subject.as_str();
        match self.kind {
            IssueKind::NameInvalid
            | IssueKind::NameReserved
            | IssueKind::NameShared
            | IssueKind::ComponentMissing
            | IssueKind::AskFirstMissing
            | IssueKind::InvalidChoice
            | IssueKind::InvalidReason
            | IssueKind::InvalidAlternative
            | IssueKind::InvalidOrigin
            | IssueKind::InvalidDescription => subject == name,
            IssueKind::DependencyMissing
            | IssueKind::RemovalTargetMissing
            | IssueKind::SelfEdge => {
                let from = subject
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with(" -> "));
                let to = subject
                    .rsplit_once(" (")
                    .is_some_and(|(edge, _)| edge.ends_with(&format!(" -> {name}")));
                from || to
            }
            IssueKind::DependsOnCycle => subject.split(", ").any(|member| member == name),
            // Placement issues are about the graph directory, not a node.
            IssueKind::TrackedUnversioned
            | IssueKind::TrackedIgnored
            | IssueKind::SharedVersioned
            | IssueKind::SharedOffMain
            | IssueKind::SecondGraph => false,
        }
    }

    /// The subject with each node name in `carried` replaced by the name it
    /// maps to, a cycle's members as [`carry_members`] gives them. The
    /// target of a missing edge names no decision, so no node a write
    /// carries, and stays as written; so does a subject that is no edge,
    /// so a write that renames its node is refused.
    fn carried(&self, carried: &BTreeMap<String, String>) -> String {
        let subject = self.subject.as_str();
        match self.kind {
            IssueKind::NameInvalid
            | IssueKind::NameReserved
            | IssueKind::NameShared
            | IssueKind::ComponentMissing
            | IssueKind::InvalidChoice
            | IssueKind::InvalidReason
            | IssueKind::InvalidAlternative
            | IssueKind::InvalidOrigin
            | IssueKind::InvalidDescription => carried_name(subject, carried).to_owned(),
            IssueKind::DependencyMissing | IssueKind::RemovalTargetMissing => {
                match subject.split_once(" -> ") {
                    Some((from, rest)) => format!("{} -> {rest}", carried_name(from, carried)),
                    None => subject.to_owned(),
                }
            }
            IssueKind::SelfEdge => match (subject.split_once(" -> "), subject.rsplit_once(" (")) {
                (Some((node, _)), Some((_, key))) => {
                    let node = carried_name(node, carried);
                    format!("{node} -> {node} ({key}")
                }
                _ => subject.to_owned(),
            },
            IssueKind::DependsOnCycle => carry_members(subject.split(", "), carried).join(", "),
            // A listed name that names no component: no node a write
            // carries, and a component's rename rewrites the list itself.
            IssueKind::AskFirstMissing => subject.to_owned(),
            // About the graph directory, which no write renames.
            IssueKind::TrackedUnversioned
            | IssueKind::TrackedIgnored
            | IssueKind::SharedVersioned
            | IssueKind::SharedOffMain
            | IssueKind::SecondGraph => subject.to_owned(),
        }
    }
}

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
    /// own, and every text it holds meets `store::model::text`; a removed
    /// decision's file is held to them as well, so the owner can keep it.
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
            check_text(issues, name, decision);
        }
    }

    /// The edge `from -> to` of the key `key` names a decision that
    /// governs, not `from`.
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
        }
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

/// The issues of `after` that `before` does not have, matched on kind and
/// subject: a message may change while the issue stays the same.
/// `carried` maps each node a write renamed, or merged into
/// another, to the name it has after the write, so an issue of `before`
/// that the node keeps under its new name is not new.
pub(in crate::store) fn introduced(
    mut after: Vec<Issue>,
    before: &[Issue],
    carried: &BTreeMap<String, String>,
) -> Vec<Issue> {
    let mut known: BTreeMap<IssueKind, BTreeSet<String>> = BTreeMap::new();
    for issue in before {
        let subject = issue.carried(carried);
        known.entry(issue.kind).or_default().insert(subject);
    }
    after.retain(|issue| {
        !known
            .get(&issue.kind)
            .is_some_and(|subjects| subjects.contains(issue.subject.as_str()))
    });
    after
}

/// The members of a cycle under the names `carried` maps them to, sorted
/// and each once: two members merged into one are one. The one reading of
/// a cycle the graph began with under a write's renames and merges, for
/// [`introduced`] and for the cycle rule of each op of `apply`.
pub(in crate::store) fn carry_members<'m>(
    members: impl IntoIterator<Item = &'m str>,
    carried: &'m BTreeMap<String, String>,
) -> Vec<&'m str> {
    let members: BTreeSet<&str> = members
        .into_iter()
        .map(|name| carried_name(name, carried))
        .collect();
    members.into_iter().collect()
}

/// The name `carried` maps `name` to, or `name`.
fn carried_name<'n>(name: &'n str, carried: &'n BTreeMap<String, String>) -> &'n str {
    carried.get(name).map_or(name, String::as_str)
}

/// `issues` in the order every report gives them: by kind, subject and
/// message.
pub(super) fn sort(issues: &mut [Issue]) {
    issues.sort_unstable_by(|a, b| {
        (a.kind, &a.subject, &a.message).cmp(&(b.kind, &b.subject, &b.message))
    });
}

pub(super) fn issue(kind: IssueKind, subject: &str, message: String) -> Issue {
    Issue {
        kind,
        subject: subject.to_owned(),
        message,
    }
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

    #[test]
    fn a_choice_or_reason_that_breaks_a_text_rule_is_reported() {
        let mut state = empty_state();
        let mut decision = sample_decision("project");
        decision.choice = "Two\nlines".into();
        decision.reason = "short".into();
        state.decisions.insert("d".into(), decision);
        let issues = state.validate();
        assert_eq!(
            kinds(&state),
            [
                (IssueKind::InvalidChoice, "d".to_owned()),
                (IssueKind::InvalidReason, "d".to_owned()),
            ]
        );
        assert_eq!(
            issues[0].message,
            "decisions/d.toml: `choice` must be a single line, but breaks at byte 3"
        );
    }

    /// Every text a node file holds is held to `store::model::text`: each
    /// alternative, the origin, the accepted text a revision keeps
    /// and a component's description, each fault naming its key.
    #[test]
    fn every_text_of_a_node_file_is_checked_and_named_by_its_key() {
        use crate::store::model::{AcceptedText, Status};

        let mut state = empty_state();
        let mut decision = sample_decision("project");
        decision.alternatives = vec!["Fine".into(), " ".into(), "Two\nlines".into()];
        decision.origin = Some("row\nOrigin: forged".into());
        decision.status = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: "\u{202E}gnis".into(),
                reason: decision.reason.clone(),
                alternatives: vec!["".into()],
                via: None,
                proof: None,
            }),
        };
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

    #[test]
    fn a_cycle_with_a_tail_is_one_issue_naming_exactly_its_members() {
        let state = depends_on_state(&[("tail", "a"), ("a", "b"), ("b", "c"), ("c", "a")]);
        assert_eq!(state.validate(), [cycle(&["a", "b", "c"])]);
    }

    /// A depth-first search that returns at the first cycle it meets leaves
    /// `r` marked as on its path, and later reports `s` as a cycle.
    #[test]
    fn nodes_upstream_of_a_cycle_raise_no_issue() {
        let state = depends_on_state(&[("r", "a"), ("a", "b"), ("b", "a"), ("s", "r")]);
        assert_eq!(state.validate(), [cycle(&["a", "b"])]);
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

    #[test]
    fn a_self_edge_the_graph_had_is_carried_through_a_rename_of_its_node() {
        let before = depends_on_state(&[("a", "a")]);
        let after = depends_on_state(&[("b", "b")]);
        let carried = BTreeMap::from([("a".to_owned(), "b".to_owned())]);
        assert_eq!(
            introduced(after.validate(), &before.validate(), &carried),
            []
        );
    }

    #[test]
    fn a_cycle_the_graph_had_is_not_introduced() {
        let before = depends_on_state(&[("a", "b"), ("b", "a")]);
        let after = depends_on_state(&[("a", "b"), ("b", "a"), ("c", "a")]);
        assert_eq!(
            introduced(after.validate(), &before.validate(), &BTreeMap::new()),
            []
        );
    }

    #[test]
    fn a_second_cycle_is_introduced() {
        let before = depends_on_state(&[("a", "b"), ("b", "a")]);
        let after = depends_on_state(&[("a", "b"), ("b", "a"), ("c", "d"), ("d", "c")]);
        assert_eq!(
            introduced(after.validate(), &before.validate(), &BTreeMap::new()),
            [cycle(&["c", "d"])]
        );
    }

    #[test]
    fn a_cycle_that_gains_a_member_is_introduced() {
        let before = depends_on_state(&[("a", "b"), ("b", "a")]);
        let after = depends_on_state(&[("a", "b"), ("b", "a"), ("b", "c"), ("c", "a")]);
        assert_eq!(
            introduced(after.validate(), &before.validate(), &BTreeMap::new()),
            [cycle(&["a", "b", "c"])]
        );
    }

    #[test]
    fn an_issue_concerns_its_node_both_ends_of_its_edge_and_its_members() {
        let mut state = depends_on_state(&[("a", "gone"), ("b", "c"), ("c", "b")]);
        state.decisions.remove("gone");
        let issues = state.validate();
        let concerned = |name: &str| -> Vec<IssueKind> {
            issues
                .iter()
                .filter(|issue| issue.concerns(name))
                .map(|issue| issue.kind)
                .collect()
        };
        assert_eq!(concerned("a"), [IssueKind::DependencyMissing]);
        assert_eq!(concerned("gone"), [IssueKind::DependencyMissing]);
        assert_eq!(concerned("b"), [IssueKind::DependsOnCycle]);
        assert_eq!(concerned("go"), []);
    }

    /// The fault's byte offset is in the message, not in the subject.
    #[test]
    fn an_issue_whose_message_changes_is_not_introduced() {
        let with_choice = |choice: &str| {
            let mut state = empty_state();
            let mut decision = sample_decision("project");
            decision.choice = choice.into();
            state.decisions.insert("d".into(), decision);
            state
        };
        let before = with_choice("One\nbreak");
        let after = with_choice("One more\nbreak");
        assert_ne!(before.validate(), after.validate());
        assert_eq!(
            introduced(after.validate(), &before.validate(), &BTreeMap::new()),
            []
        );
    }
}
