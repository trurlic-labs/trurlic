//! `[ownership]` of `project.toml` as a type: the components whose
//! decisions the owner answers before an agent builds on them. Whether
//! one decision asks first is read through `ProjectState::asks_first`
//! alone.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::schema::PROJECT_COMPONENT;

/// The owner's table. The default, an absent table or one without
/// `ask_first`, lists [`PROJECT_COMPONENT`] alone, the project-wide rules.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Ownership {
    /// Components by name, [`PROJECT_COMPONENT`] for the project-wide
    /// decisions. A set: a name given twice is one, the order is the
    /// canonical form's, and an empty set means that nothing asks first.
    /// A name that is neither is a validation issue, not a load fault.
    pub(crate) ask_first: BTreeSet<String>,
}

impl Default for Ownership {
    fn default() -> Self {
        Self {
            ask_first: BTreeSet::from([PROJECT_COMPONENT.to_owned()]),
        }
    }
}

impl Ownership {
    /// Whether the table is the default, so the canonical form leaves it
    /// out.
    #[must_use]
    pub(in crate::store) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use crate::store::model::Project;

    const PROJECT: &str = "format_version = \"0.6.0\"\nname = \"x\"\nplacement = \"tracked\"\n";

    fn ask_first(table: &str) -> Vec<String> {
        let project: Project = toml::from_str(&format!("{PROJECT}{table}")).unwrap();
        project.ownership.ask_first.into_iter().collect()
    }

    #[test]
    fn a_project_without_the_key_lists_the_project_alone() {
        assert_eq!(ask_first(""), ["project"]);
        assert_eq!(ask_first("[ownership]\n"), ["project"]);
    }
}
