//! One thing wrong with a loaded graph: its kind, its subject and the file
//! at fault, in the order every report gives them. [`introduced`] is the
//! rule every write commits under: a write may keep an issue the graph
//! already had, never add one.

use std::collections::{BTreeMap, BTreeSet};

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
    /// A pending removal's edge on a ring of waiting removals that leads
    /// back to its decision, one issue for each edge of the ring.
    RemovalCycle,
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
    /// A proposed revision whose text, its proof included, is the accepted
    /// text it keeps, which a write accepts again instead.
    UnchangedRevision,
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
    pub(crate) const ALL: [Self; 21] = [
        Self::NameInvalid,
        Self::NameReserved,
        Self::NameShared,
        Self::ComponentMissing,
        Self::DependencyMissing,
        Self::RemovalTargetMissing,
        Self::AskFirstMissing,
        Self::SelfEdge,
        Self::DependsOnCycle,
        Self::RemovalCycle,
        Self::InvalidChoice,
        Self::InvalidReason,
        Self::InvalidAlternative,
        Self::InvalidOrigin,
        Self::InvalidDescription,
        Self::UnchangedRevision,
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
            Self::RemovalCycle => "removal_cycle",
            Self::InvalidChoice => "invalid_choice",
            Self::InvalidReason => "invalid_reason",
            Self::InvalidAlternative => "invalid_alternative",
            Self::InvalidOrigin => "invalid_origin",
            Self::InvalidDescription => "invalid_description",
            Self::UnchangedRevision => "unchanged_revision",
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
            | IssueKind::InvalidDescription
            | IssueKind::UnchangedRevision => subject == name,
            IssueKind::DependencyMissing
            | IssueKind::RemovalTargetMissing
            | IssueKind::RemovalCycle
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
            | IssueKind::InvalidDescription
            | IssueKind::UnchangedRevision => carried_name(subject, carried).to_owned(),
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
            // Each end waits for a removal, and every op that names such a
            // decision is refused: no write carries either.
            IssueKind::RemovalCycle => subject.to_owned(),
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
    use crate::store::testing::{depends_on_state, empty_state, sample_decision};

    /// The kind and subject of each of `issues`.
    fn subjects(issues: &[Issue]) -> Vec<(IssueKind, &str)> {
        issues
            .iter()
            .map(|issue| (issue.kind, issue.subject.as_str()))
            .collect()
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
        let new = introduced(after.validate(), &before.validate(), &BTreeMap::new());
        assert_eq!(subjects(&new), [(IssueKind::DependsOnCycle, "c, d")]);
    }

    #[test]
    fn a_cycle_that_gains_a_member_is_introduced() {
        let before = depends_on_state(&[("a", "b"), ("b", "a")]);
        let after = depends_on_state(&[("a", "b"), ("b", "a"), ("b", "c"), ("c", "a")]);
        let new = introduced(after.validate(), &before.validate(), &BTreeMap::new());
        assert_eq!(subjects(&new), [(IssueKind::DependsOnCycle, "a, b, c")]);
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
