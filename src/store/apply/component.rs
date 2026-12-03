//! The component ops: add, revise, rename and remove. A rename carries
//! its decisions and its place in `[ownership] ask_first`; a remove is
//! refused while a decision belongs to it or the list holds it, which
//! only the owner's hand edit of `project.toml` changes.

use super::applied::Done;
use super::check::{Fault, new_name};
use super::edit::Edit;
use super::ops::{AddComponent, Field, OpKind, RemoveComponent, Rename, ReviseComponent};
use super::refusal::{NodeKind, Rule};
use crate::store::model::Component;
use crate::store::model::{TextField, fault};

pub(super) fn add(edit: &mut Edit<'_>, op: AddComponent) -> Result<Done, Fault> {
    new_name(edit, &op.name, Field::Name)?;
    description(&op.description)?;
    let component = Component {
        description: op.description,
    };
    // clone: the graph keys the node by its name, and the result names it.
    edit.put_component(op.name.clone(), component);
    Ok(Done::of(OpKind::AddComponent, op.name))
}

pub(super) fn revise(edit: &mut Edit<'_>, op: ReviseComponent) -> Result<Done, Fault> {
    let before = existing(edit, &op.name, Field::Name)?;
    if before.description == op.description {
        return Err(Fault::op(Rule::NoChange));
    }
    description(&op.description)?;
    let after = Component {
        description: op.description,
    };
    // clone: the graph keys the node by its name, and the result names it.
    edit.put_component(op.name.clone(), after);
    Ok(Done {
        changed: vec![Field::Description],
        ..Done::of(OpKind::ReviseComponent, op.name)
    })
}

pub(super) fn rename(edit: &mut Edit<'_>, op: Rename) -> Result<Done, Fault> {
    existing(edit, &op.name, Field::Name)?;
    if op.to == op.name {
        return Err(Fault::op(Rule::NoChange));
    }
    new_name(edit, &op.to, Field::To)?;
    if let Some(component) = edit.take_component(&op.name) {
        // clone: the graph keys the node by its name, and the result names it.
        edit.put_component(op.to.clone(), component);
    }
    edit.carry(&op.name, &op.to);
    if edit.state().project.ownership.ask_first.contains(&op.name) {
        let ask_first = &mut edit.ownership_mut().ask_first;
        ask_first.remove(&op.name);
        // clone: the list and the graph each own the new name.
        ask_first.insert(op.to.clone());
    }
    let decisions = decisions_of(edit, &op.name);
    for name in &decisions {
        if let Some(decision) = edit.decision_mut(name) {
            // clone: each decision of the component owns its name.
            decision.component.clone_from(&op.to);
        }
    }
    Ok(Done {
        to: Some(op.to),
        rewrote: decisions.len(),
        ..Done::of(OpKind::RenameComponent, op.name)
    })
}

pub(super) fn remove(edit: &mut Edit<'_>, op: RemoveComponent) -> Result<Done, Fault> {
    existing(edit, &op.name, Field::Name)?;
    if edit.state().project.ownership.ask_first.contains(&op.name) {
        return Err(Fault::op(Rule::AsksFirst));
    }
    let decisions = decisions_of(edit, &op.name);
    if !decisions.is_empty() {
        return Err(Fault::op(Rule::InUse { decisions }));
    }
    edit.take_component(&op.name);
    edit.end(&op.name);
    Ok(Done::of(OpKind::RemoveComponent, op.name))
}

/// A description meets `store::model::text`.
fn description(text: &str) -> Result<(), Fault> {
    match fault(TextField::Description, text) {
        Some(fault) => Err(Fault::at(
            Field::Description,
            Rule::Text {
                field: TextField::Description,
                fault,
            },
        )),
        None => Ok(()),
    }
}

/// The component `name`, given as `field`, as the graph holds it now.
fn existing<'e>(edit: &'e Edit<'_>, name: &str, field: Field) -> Result<&'e Component, Fault> {
    edit.state().components.get(name).ok_or_else(|| {
        Fault::at(
            field,
            Rule::NotFound {
                name: name.to_owned(),
                kind: NodeKind::Component,
            },
        )
    })
}

/// The decision files of the component `name`, governing or removed, by
/// name: a removed one keeps its component for the owner to keep it.
fn decisions_of(edit: &Edit<'_>, name: &str) -> Vec<String> {
    edit.state()
        .decision_files()
        .filter(|(_, decision)| decision.component == name)
        .map(|(decision, _)| decision.to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::store::Field;
    use crate::store::apply::*;
    use crate::store::graph::NodeFile;
    use crate::store::testing::{
        apply, ask_first, graph, named, refused, rename, sample_component,
    };

    #[test]
    fn a_component_rename_carries_its_decisions() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());

        let applied = apply(
            &store,
            vec![Op::RenameComponent(rename("auth", "identity"))],
        )
        .unwrap();

        assert_eq!(applied.ops[0].rewrote, 2);
        let state = store.load_state().unwrap();
        assert_eq!(state.validate(), []);
        assert_eq!(state.decisions_of("identity").len(), 2);
        assert!(!store.component_path("auth").exists());
    }

    #[test]
    fn a_component_in_use_is_not_removed() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let remove = |name: &str| vec![Op::RemoveComponent(RemoveComponent { name: name.into() })];

        let refusal = refused(&store, remove("auth"));
        assert_eq!(
            refusal.rule,
            Rule::InUse {
                decisions: vec!["rotate".into(), "sign".into()]
            }
        );
        apply(&store, remove("billing")).unwrap();
        assert!(!store.component_path("billing").exists());
    }

    /// The list and the component's files land in one commit: no write
    /// leaves `ask_first` naming a component that is gone.
    #[test]
    fn a_rename_of_a_listed_component_rewrites_ask_first_in_the_same_commit() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        ask_first(&store, &["auth", "project"]);

        let applied = apply(
            &store,
            vec![Op::RenameComponent(rename("auth", "identity"))],
        )
        .unwrap();

        assert_eq!((applied.written, applied.removed), (4, 1));
        let state = store.load_state().unwrap();
        let listed: Vec<&str> = state
            .project
            .ownership
            .ask_first
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(listed, ["identity", "project"]);
        assert_eq!(state.validate(), []);
        assert_eq!(state.non_canonical, []);
    }

    /// A rename away and back leaves the list as it was, so a hand edit of
    /// `project.toml` keeps its bytes and stays listed as non-canonical.
    #[test]
    fn a_rename_away_and_back_leaves_project_toml_as_it_was() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        ask_first(&store, &["auth"]);
        let hand_edit = fs::read_to_string(store.project_path())
            .unwrap()
            .replace(" = ", "=");
        fs::write(store.project_path(), &hand_edit).unwrap();

        apply(
            &store,
            vec![
                Op::RenameComponent(rename("auth", "identity")),
                Op::RenameComponent(rename("identity", "auth")),
            ],
        )
        .unwrap();

        assert_eq!(fs::read_to_string(store.project_path()).unwrap(), hand_edit);
        let state = store.load_state().unwrap();
        assert_eq!(state.non_canonical, [NodeFile::Project]);
    }

    /// Only the owner's hand edit takes a component out of the list, so the
    /// refusal names the key, even for a component no decision belongs to.
    #[test]
    fn a_listed_component_is_not_removed_and_the_refusal_names_the_key() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        ask_first(&store, &["billing"]);
        let remove = vec![Op::RemoveComponent(RemoveComponent {
            name: "billing".into(),
        })];

        let refusal = refused(&store, remove);

        assert_eq!(
            named(&refusal),
            (
                "component_asks_first",
                "ops[0]".to_owned(),
                "ops[0] (remove_component `billing`): `[ownership] ask_first` in project.toml \
                 lists it; only the owner takes it out of the list, by hand"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_component_revise_writes_its_description_and_refuses_no_change() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let revise = |description: &str| {
            vec![Op::ReviseComponent(ReviseComponent {
                name: "auth".into(),
                description: description.into(),
            })]
        };

        let refusal = refused(&store, revise(&sample_component().description));
        assert_eq!(
            (refusal.rule.as_str(), refusal.path().as_str()),
            ("no_change", "ops[0]")
        );
        let applied = apply(&store, revise("Sign-in")).unwrap();
        assert_eq!(applied.ops[0].changed, [Field::Description]);
        let state = store.load_state().unwrap();
        assert_eq!(state.components["auth"].description, "Sign-in");
    }

    /// A component's description is held to the text rule where an op gives
    /// it; a blank one is plain prose.
    #[test]
    fn a_description_with_a_hidden_character_is_refused_naming_it() {
        let tmp = TempDir::new().unwrap();
        let store = graph(tmp.path());
        let add = |description: &str| {
            Op::AddComponent(AddComponent {
                name: "ledger".into(),
                description: description.into(),
            })
        };

        let refusal = refused(&store, vec![add("Books \u{202E}skoob")]);

        assert_eq!(named(&refusal).1, "ops[0].description", "{refusal}");
        assert_eq!(refusal.rule.as_str(), "invalid_text");
        apply(&store, vec![add("")]).unwrap();
    }
}
