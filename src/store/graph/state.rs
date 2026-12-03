//! The graph as one load read it: [`ProjectState`], the node maps keyed by
//! file stem with no edge index beside them, its decisions parted into the
//! ones that govern and the ones removed pending the owner's answer, and
//! [`NodeFile`], the name of one of its files.

use std::collections::BTreeMap;
use std::fmt;

use crate::store::model::{
    COMPONENTS_DIR, Component, DECISIONS_DIR, Decision, PROJECT_FILE, Project,
};

/// The graph as its files hold it, keyed by file stem (`"auth"`,
/// `"error-strategy"`). Each edge is a field of the node it leaves; no edge
/// index is kept beside the node maps. A decision file is in `decisions`
/// or in `removed`, as [`ProjectState::governs`] places it, never in both.
#[derive(Debug, Clone)]
pub struct ProjectState {
    pub(crate) project: Project,
    pub components: BTreeMap<String, Component>,
    /// The decisions that govern: every decision but those in `removed`.
    pub decisions: BTreeMap<String, Decision>,
    /// The decisions whose removal waits for the owner and stopped them
    /// governing when it was made, as `[removal] stopped` states: each
    /// file keeps the text it had until the owner answers. No reader of
    /// `decisions` sees one.
    pub(crate) removed: BTreeMap<String, Decision>,
    /// The files whose bytes are not the canonical form of what they hold,
    /// sorted: hand edits that `trurlic fmt` rewrites.
    pub(crate) non_canonical: Vec<NodeFile>,
}

impl ProjectState {
    /// The graph of `project` with `decisions`, every decision file the
    /// load read, each placed where [`Self::governs`] says.
    pub(crate) fn new(
        project: Project,
        components: BTreeMap<String, Component>,
        decisions: BTreeMap<String, Decision>,
        non_canonical: Vec<NodeFile>,
    ) -> Self {
        let mut state = Self {
            project,
            components,
            decisions: BTreeMap::new(),
            removed: BTreeMap::new(),
            non_canonical,
        };
        for (name, decision) in decisions {
            state.place(name, decision);
        }
        state
    }

    /// Whether `decision` governs: it waits for no removal, or its removal
    /// did not stop it (`[removal] stopped`). The file alone says it: an
    /// edit of `[ownership] ask_first` moves no pending removal.
    #[must_use]
    pub(crate) fn governs(decision: &Decision) -> bool {
        decision
            .removal
            .as_ref()
            .is_none_or(|removal| !removal.stopped)
    }

    /// Put `decision`, named `name`, in the map [`Self::governs`] says,
    /// out of the other one.
    pub(crate) fn place(&mut self, name: String, decision: Decision) {
        self.take(&name);
        let map = match Self::governs(&decision) {
            true => &mut self.decisions,
            false => &mut self.removed,
        };
        map.insert(name, decision);
    }

    /// The decision of the file `name`, from either map.
    pub(crate) fn take(&mut self, name: &str) -> Option<Decision> {
        self.decisions
            .remove(name)
            .or_else(|| self.removed.remove(name))
    }

    /// The decision of the file `name`, governing or removed.
    #[must_use]
    pub(crate) fn decision_file(&self, name: &str) -> Option<&Decision> {
        self.decisions.get(name).or_else(|| self.removed.get(name))
    }

    /// The decision of the file `name`, governing or removed, to change.
    pub(crate) fn decision_file_mut(&mut self, name: &str) -> Option<&mut Decision> {
        match self.decisions.get_mut(name) {
            Some(decision) => Some(decision),
            None => self.removed.get_mut(name),
        }
    }

    /// Every decision file, governing or removed, by name.
    pub(crate) fn decision_files(&self) -> impl Iterator<Item = (&String, &Decision)> {
        let mut files: Vec<(&String, &Decision)> =
            self.decisions.iter().chain(&self.removed).collect();
        files.sort_unstable_by_key(|(name, _)| *name);
        files.into_iter()
    }

    /// The path under `.trurlic/` of every file of the graph,
    /// `project.toml` first, then the components and the decisions by name.
    pub(super) fn files(&self) -> Vec<String> {
        let components = self.components.keys().map(|name| {
            NodePath {
                dir: COMPONENTS_DIR,
                name,
            }
            .to_string()
        });
        let decisions = self.decision_files().map(|(name, _)| {
            NodePath {
                dir: DECISIONS_DIR,
                name,
            }
            .to_string()
        });
        std::iter::once(PROJECT_FILE.to_owned())
            .chain(components)
            .chain(decisions)
            .collect()
    }
}

/// A file of the graph, as a path under `.trurlic/` names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum NodeFile {
    Project,
    Component(String),
    Decision(String),
}

impl fmt::Display for NodeFile {
    /// The path under `.trurlic/`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (dir, name) = match self {
            Self::Project => return f.write_str(PROJECT_FILE),
            Self::Component(name) => (COMPONENTS_DIR, name),
            Self::Decision(name) => (DECISIONS_DIR, name),
        };
        NodePath { dir, name }.fmt(f)
    }
}

/// The path under `.trurlic/` of the node `name` of the kind `dir` holds.
struct NodePath<'a> {
    dir: &'static str,
    name: &'a str,
}

impl fmt::Display for NodePath<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}.toml", self.dir, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_file_displays_as_its_path_under_the_store() {
        assert_eq!(NodeFile::Project.to_string(), "project.toml");
        assert_eq!(
            NodeFile::Component("auth".into()).to_string(),
            "components/auth.toml"
        );
        assert_eq!(
            NodeFile::Decision("use-jwt".into()).to_string(),
            "decisions/use-jwt.toml"
        );
    }
}
