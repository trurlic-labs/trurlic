//! `[hooks]` of `project.toml` as a type: what the commit gate does with
//! what it finds, the `pre-commit` hook `trurlic install --git-hook`
//! writes.

use serde::Deserialize;

/// The table. The default, an absent table or one without `commit`,
/// reports and refuses no commit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Hooks {
    pub(crate) commit: CommitGate,
}

/// What the commit gate does with a staged commit that `check` would fail
/// on, or that touches a pending change of a decision that asks the owner
/// first. The modes are ordered by strictness, `Report` before `Block`, so
/// the stricter of two is their `max`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CommitGate {
    /// Print what it finds and let the commit through.
    #[default]
    Report,
    /// Print what it finds and refuse the commit.
    Block,
}

impl CommitGate {
    /// The mode `[hooks] commit` states in `project`, the bytes of a
    /// `project.toml` of any format read for that key alone: the default
    /// where it states none. Bytes that are no TOML, or whose `[hooks]` is
    /// no such table, state none either, as no mode is in force where the
    /// gate cannot read one.
    #[must_use]
    pub(crate) fn stated_in(project: &[u8]) -> Self {
        /// `project.toml` with every key but `[hooks]` passed over.
        #[derive(Deserialize)]
        struct Stated {
            #[serde(default)]
            hooks: Hooks,
        }
        toml::from_slice::<Stated>(project)
            .map_or_else(|_| Self::default(), |stated| stated.hooks.commit)
    }

    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Block => "block",
        }
    }
}

impl Hooks {
    /// Whether the table is the default, so the canonical form leaves it
    /// out.
    #[must_use]
    pub(in crate::store) fn is_default(self) -> bool {
        self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::Project;

    const PROJECT: &str = "format_version = \"0.6.0\"\nname = \"x\"\nplacement = \"tracked\"\n";

    fn commit(table: &str) -> CommitGate {
        let project: Project = toml::from_str(&format!("{PROJECT}{table}")).unwrap();
        project.hooks.commit
    }

    #[test]
    fn the_commit_gate_reports_unless_the_table_says_block() {
        assert_eq!(commit(""), CommitGate::Report);
        assert_eq!(commit("\n[hooks]\n"), CommitGate::Report);
        assert_eq!(commit("\n[hooks]\ncommit = \"block\"\n"), CommitGate::Block);
    }

    /// A side of a commit whose `project.toml` the gate cannot read lowers
    /// nothing: the other side's mode judges.
    #[test]
    fn a_project_toml_that_does_not_read_states_no_mode() {
        assert_eq!(CommitGate::stated_in(b"not TOML ["), CommitGate::Report);
        assert_eq!(
            CommitGate::stated_in(b"[hooks]\ncommit = \"never\"\n"),
            CommitGate::Report
        );
    }

    #[test]
    fn the_mode_a_project_toml_states_is_read_past_keys_of_any_format() {
        let project = b"version = \"0.4.0\"\nother = 1\n[hooks]\ncommit = \"block\"\n";

        assert_eq!(CommitGate::stated_in(project), CommitGate::Block);
    }
}
