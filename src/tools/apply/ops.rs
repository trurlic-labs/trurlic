//! The ops of a batch as `apply` declares them: the tag that names each
//! op, its fields with their limits, and the shapes of an anchor, a proof
//! and a repair, which the parse turns into the store's ops.

use std::collections::BTreeMap;

use crate::store::limits::{
    MAX_ALTERNATIVE_BYTES, MAX_ANCHOR_PATH_BYTES, MAX_ANCHOR_SYMBOL_BYTES, MAX_BATCH_OPS,
    MAX_CHOICE_BYTES, MAX_LIST_ITEMS, MAX_NAME_BYTES, MAX_RULE_ENTRIES, MAX_TEXT_FIELD_BYTES,
};
use crate::store::{
    AddComponent, AnchorInput, Field, ListEdit, Merge, MergeExpects, Op, OpKind, ProofInput,
    Record, Remove, RemoveComponent, RemoveProof, Rename, Repair, RepairAnchors, Revise,
    ReviseComponent, RuleInput, TestInput,
};
use crate::tools::spec::kinds::{Bool, List, Object, Text, Union, Variant};
use crate::tools::spec::{Args, Fields, Kind};

/// The ops of a batch, each named by its `op` tag.
pub(super) static OPS: List<Union<Op>> = List {
    item: Union {
        tag: "op",
        variants: &VARIANTS,
    },
    min_items: 0,
    max_items: MAX_BATCH_OPS,
};

const NAME: Text = Text {
    max_bytes: MAX_NAME_BYTES,
};
const NAMES: List<Text> = List {
    item: NAME,
    min_items: 0,
    max_items: MAX_LIST_ITEMS,
};
const CHOICE: Text = Text {
    max_bytes: MAX_CHOICE_BYTES,
};
const PROSE: Text = Text {
    max_bytes: MAX_TEXT_FIELD_BYTES,
};
const ALTERNATIVES: List<Text> = List {
    item: Text {
        max_bytes: MAX_ALTERNATIVE_BYTES,
    },
    min_items: 0,
    max_items: MAX_LIST_ITEMS,
};
const ANCHORS: List<Object<AnchorInput>> = List {
    item: Object::new(),
    min_items: 0,
    max_items: MAX_LIST_ITEMS,
};
const PROOF: Object<ProofInput> = Object::new();
const ENTRY: Text = Text {
    max_bytes: MAX_ANCHOR_PATH_BYTES,
};

static VARIANTS: [Variant<Op>; 11] = [
    variant(OpKind::Record, record),
    variant(OpKind::Revise, revise),
    variant(OpKind::RemoveProof, |fields| {
        Op::RemoveProof(RemoveProof {
            name: fields.required(Field::Name.as_str(), "The decision.", &NAME),
        })
    }),
    variant(OpKind::Rename, |fields| Op::Rename(rename(fields))),
    variant(OpKind::Merge, merge),
    variant(OpKind::Remove, remove),
    variant(OpKind::AddComponent, add_component),
    variant(OpKind::ReviseComponent, revise_component),
    variant(OpKind::RenameComponent, |fields| {
        Op::RenameComponent(rename(fields))
    }),
    variant(OpKind::RemoveComponent, |fields| {
        Op::RemoveComponent(RemoveComponent {
            name: fields.required(Field::Name.as_str(), "The component.", &NAME),
        })
    }),
    variant(OpKind::RepairAnchors, repair_anchors),
];

const fn variant(kind: OpKind, declare: fn(&mut Fields<'_, '_>) -> Op) -> Variant<Op> {
    Variant {
        name: kind.as_str(),
        declare,
    }
}

fn record(fields: &mut Fields<'_, '_>) -> Op {
    Op::Record(Record {
        name: fields.required(
            Field::Name.as_str(),
            "The new decision's name, its file stem: kebab-case, unique across nodes.",
            &NAME,
        ),
        component: fields.required(
            Field::Component.as_str(),
            "Its component, or `project` for a rule that holds everywhere.",
            &NAME,
        ),
        choice: fields.required(Field::Choice.as_str(), "The rule, one line.", &CHOICE),
        reason: fields.required(Field::Reason.as_str(), "Why it holds.", &PROSE),
        alternatives: list(
            fields,
            Field::Alternatives,
            "Give at least one rejected option, one line each.",
            &ALTERNATIVES,
        ),
        anchors: list(
            fields,
            Field::Anchors,
            "Give at least one anchor where the decision applies.",
            &ANCHORS,
        ),
        depends_on: list(fields, Field::DependsOn, "Decisions it depends on.", &NAMES),
        proof: fields.optional(
            Field::Proof.as_str(),
            "What holds it beyond its text. A decision a rule holds asks the owner first.",
            &PROOF,
        ),
    })
}

fn revise(fields: &mut Fields<'_, '_>) -> Op {
    Op::Revise(Revise {
        name: fields.required(Field::Name.as_str(), "The decision.", &NAME),
        component: fields.optional(Field::Component.as_str(), "Its new component.", &NAME),
        choice: fields.optional(Field::Choice.as_str(), "The new rule, one line.", &CHOICE),
        reason: fields.optional(Field::Reason.as_str(), "The new reason.", &PROSE),
        alternatives: edit(fields, Field::Alternatives, &ALTERNATIVES),
        anchors: edit(fields, Field::Anchors, &ANCHORS),
        depends_on: edit(fields, Field::DependsOn, &NAMES),
        proof: fields.optional(
            Field::Proof.as_str(),
            "Its new proof, replacing the one it holds.",
            &PROOF,
        ),
        expects: fields.optional(Field::Expects.as_str(), EXPECTS, &CHOICE),
    })
}

/// What `expects` holds and what it refuses.
const EXPECTS: &str = "Its `choice` as you read it in `brief` or its file, on a proposed \
                       revision the proposed one, not `accepted_choice`: the op is refused as \
                       `changed_since_read`, naming the change that last wrote its text, when \
                       the decision held another choice as the batch began.";

fn rename(fields: &mut Fields<'_, '_>) -> Rename {
    Rename {
        name: fields.required(Field::Name.as_str(), "The node.", &NAME),
        to: fields.required(Field::To.as_str(), "Its new name.", &NAME),
    }
}

fn merge(fields: &mut Fields<'_, '_>) -> Op {
    Op::Merge(Merge {
        survivor: fields.required(Field::Survivor.as_str(), "The decision kept.", &NAME),
        absorbed: fields.required(
            Field::Absorbed.as_str(),
            "The decision folded into it and removed.",
            &NAME,
        ),
        expects: fields.optional(
            Field::Expects.as_str(),
            "The `choice` of each as you read it in `brief` or its file, on a proposed \
             revision the proposed one: the op is refused as `changed_since_read`, naming the \
             change that last wrote the text, when either held another choice as the batch \
             began.",
            &Object::<MergeExpects>::new(),
        ),
    })
}

/// A merge's `expects` as a batch writes it.
impl Args for MergeExpects {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        Self {
            survivor: fields.required(Field::Survivor.as_str(), "The survivor's choice.", &CHOICE),
            absorbed: fields.required(
                Field::Absorbed.as_str(),
                "The absorbed decision's choice.",
                &CHOICE,
            ),
        }
    }
}

fn remove(fields: &mut Fields<'_, '_>) -> Op {
    Op::Remove(Remove {
        name: fields.required(Field::Name.as_str(), "The decision.", &NAME),
        repoint_to: fields.optional(
            Field::RepointTo.as_str(),
            "The decision each edge to the removed one points at instead.",
            &NAME,
        ),
        expects: fields.optional(Field::Expects.as_str(), EXPECTS, &CHOICE),
    })
}

fn add_component(fields: &mut Fields<'_, '_>) -> Op {
    Op::AddComponent(AddComponent {
        name: fields.required(
            Field::Name.as_str(),
            "The new component's name, its file stem.",
            &NAME,
        ),
        description: fields.required(Field::Description.as_str(), "What it is.", &PROSE),
    })
}

fn revise_component(fields: &mut Fields<'_, '_>) -> Op {
    Op::ReviseComponent(ReviseComponent {
        name: fields.required(Field::Name.as_str(), "The component.", &NAME),
        description: fields.required(Field::Description.as_str(), "Its new description.", &PROSE),
    })
}

const REPAIRS: List<Object<Repair>> = List {
    item: Object::new(),
    min_items: 0,
    max_items: MAX_LIST_ITEMS,
};

/// The repairs given, or, when none are, every repair the tree shows,
/// which `tool::prepare` fills in.
fn repair_anchors(fields: &mut Fields<'_, '_>) -> Op {
    let about = "Each stale anchor to replace, in its decision; absent, every repair \
                 `trurlic check` shows, in each decision ever accepted that holds the stale \
                 anchor when the op runs.";
    match fields.optional(Field::Repairs.as_str(), about, &REPAIRS) {
        Some(repairs) => Op::RepairAnchors(RepairAnchors::Listed(repairs)),
        None => Op::RepairAnchors(RepairAnchors::Every(BTreeMap::new())),
    }
}

/// A repair as a batch writes it.
impl Args for Repair {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let anchor = Object::<AnchorInput>::new();
        Self {
            decision: fields.required("decision", "The decision that holds the anchor.", &NAME),
            from: fields.required("from", "The stale anchor it holds.", &anchor),
            to: fields.required(
                "to",
                "The anchor it holds instead; when it holds this one already, the stale \
                 one is dropped.",
                &anchor,
            ),
        }
    }
}

/// An optional list field, empty when absent.
fn list<K: Kind>(
    fields: &mut Fields<'_, '_>,
    field: Field,
    description: &'static str,
    kind: &List<K>,
) -> Vec<K::Out> {
    fields
        .optional(field.as_str(), description, kind)
        .unwrap_or_default()
}

/// A list field and its `add_` and `remove_` fields.
fn edit<K: Kind>(fields: &mut Fields<'_, '_>, field: Field, kind: &List<K>) -> ListEdit<K::Out> {
    let Some((add, remove)) = field.by_element() else {
        return ListEdit::keep();
    };
    ListEdit {
        whole: fields.optional(field.as_str(), "The whole list, replacing it.", kind),
        add: fields.optional(add.as_str(), "Elements to add.", kind),
        remove: fields.optional(
            remove.as_str(),
            "Elements to remove; each must be in the list.",
            kind,
        ),
    }
}

/// A proof as a batch writes it: its one form, a rule.
impl Args for ProofInput {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let about = "A rule over the code tree's edges: the non-test code of each node of \
                     `nodes`, judged alone, names outside itself only nodes at or under an \
                     entry of `names_only`.";
        let rule = fields.optional("rule", about, &Object::<RuleInput>::new());
        let about = "A test of the project that holds the choice, named as an anchor names a \
                     definition, its symbol required. Trurlic never runs it: it judges the \
                     symbol as an anchor, and that it names a test.";
        let test = fields.optional("test", about, &Object::<TestInput>::new());
        fields.one_of(&["rule", "test"]);
        match (rule, test) {
            (_, Some(test)) => Self::Test(test),
            // The schema walk reads neither; a parse with neither is
            // refused by `one_of`.
            (rule, None) => Self::Rule(rule.unwrap_or_default()),
        }
    }
}

/// A test as a batch names it: an anchor whose symbol is required.
impl Args for TestInput {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        Self {
            file: fields.required(
                "file",
                "The test's file, relative to the project root, `/`-separated.",
                &Text {
                    max_bytes: MAX_ANCHOR_PATH_BYTES,
                },
            ),
            symbol: fields.required(
                "symbol",
                "The test's `::`-separated path in its file.",
                &Text {
                    max_bytes: MAX_ANCHOR_SYMBOL_BYTES,
                },
            ),
        }
    }
}

/// A rule as a batch writes it, each entry a node's path from the code
/// root, which the store holds to an anchor's grammar.
impl Args for RuleInput {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let entries = |min_items| List {
            item: ENTRY,
            min_items,
            max_items: MAX_RULE_ENTRIES,
        };
        let nodes = "The nodes judged, each its path from the code root as `map` spells it \
                     (`src/store`, `src/lib.rs`): a directory holds its subtree and the module \
                     file that claims it.";
        let names_only = "The nodes they may name besides themselves, spelled alike.";
        let ordered = "Whether `nodes` is in order, each node allowed the nodes before it; \
                       else they allow each other nothing.";
        Self {
            nodes: fields.required("nodes", nodes, &entries(1)),
            names_only: fields
                .optional("names_only", names_only, &entries(0))
                .unwrap_or_default(),
            ordered: fields
                .optional("ordered", ordered, &Bool)
                .unwrap_or_default(),
        }
    }
}

/// An anchor as a batch writes it.
impl Args for AnchorInput {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        Self {
            file: fields.required(
                "file",
                "A file or directory, relative to the project root, `/`-separated.",
                &Text {
                    max_bytes: MAX_ANCHOR_PATH_BYTES,
                },
            ),
            symbol: fields.optional(
                "symbol",
                "A symbol in the file, its `::`-separated path.",
                &Text {
                    max_bytes: MAX_ANCHOR_SYMBOL_BYTES,
                },
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::tools::spec::At;

    fn ops(arguments: &Value) -> Vec<Op> {
        OPS.parse(&arguments["ops"], At::Root).unwrap()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|&item| item.to_owned()).collect()
    }

    /// Each op's every field reaches the store's op under its own name.
    #[test]
    fn each_op_parses_into_the_store_op_it_names() {
        let anchor = |file: &str| AnchorInput {
            file: file.into(),
            symbol: None,
        };
        let parsed = ops(&json!({ "ops": [
            {
                "op": "record", "name": "a", "component": "c", "choice": "C", "reason": "R",
                "alternatives": ["x"], "anchors": [{ "file": "f" }],
                "depends_on": ["d"],
                "proof": { "rule": { "nodes": ["n"], "names_only": ["o"], "ordered": true } },
            },
            {
                "op": "revise", "name": "a", "component": "c", "choice": "C", "reason": "R",
                "alternatives": ["x"], "remove_anchors": [{ "file": "f" }],
                "add_depends_on": ["d"], "remove_depends_on": ["e"],
                "proof": { "rule": { "nodes": ["n"] } }, "expects": "B",
            },
            { "op": "remove_proof", "name": "a" },
            { "op": "rename", "name": "a", "to": "b" },
            {
                "op": "merge", "survivor": "a", "absorbed": "b",
                "expects": { "survivor": "A", "absorbed": "B" },
            },
            { "op": "remove", "name": "a", "repoint_to": "b", "expects": "A" },
            { "op": "add_component", "name": "c", "description": "D" },
            { "op": "revise_component", "name": "c", "description": "E" },
            { "op": "rename_component", "name": "c", "to": "e" },
            { "op": "remove_component", "name": "c" },
        ]}));
        assert_eq!(
            parsed,
            [
                Op::Record(Record {
                    name: "a".into(),
                    component: "c".into(),
                    choice: "C".into(),
                    reason: "R".into(),
                    alternatives: strings(&["x"]),
                    anchors: vec![anchor("f")],
                    depends_on: strings(&["d"]),
                    proof: Some(ProofInput::Rule(RuleInput {
                        nodes: strings(&["n"]),
                        names_only: strings(&["o"]),
                        ordered: true,
                    })),
                }),
                Op::Revise(Revise {
                    name: "a".into(),
                    component: Some("c".into()),
                    choice: Some("C".into()),
                    reason: Some("R".into()),
                    alternatives: ListEdit {
                        whole: Some(strings(&["x"])),
                        ..ListEdit::keep()
                    },
                    anchors: ListEdit {
                        remove: Some(vec![anchor("f")]),
                        ..ListEdit::keep()
                    },
                    depends_on: ListEdit {
                        add: Some(strings(&["d"])),
                        remove: Some(strings(&["e"])),
                        ..ListEdit::keep()
                    },
                    proof: Some(ProofInput::Rule(RuleInput {
                        nodes: strings(&["n"]),
                        ..RuleInput::default()
                    })),
                    expects: Some("B".into()),
                }),
                Op::RemoveProof(RemoveProof { name: "a".into() }),
                Op::Rename(Rename {
                    name: "a".into(),
                    to: "b".into()
                }),
                Op::Merge(Merge {
                    survivor: "a".into(),
                    absorbed: "b".into(),
                    expects: Some(MergeExpects {
                        survivor: "A".into(),
                        absorbed: "B".into(),
                    }),
                }),
                Op::Remove(Remove {
                    name: "a".into(),
                    repoint_to: Some("b".into()),
                    expects: Some("A".into()),
                }),
                Op::AddComponent(AddComponent {
                    name: "c".into(),
                    description: "D".into(),
                }),
                Op::ReviseComponent(ReviseComponent {
                    name: "c".into(),
                    description: "E".into(),
                }),
                Op::RenameComponent(Rename {
                    name: "c".into(),
                    to: "e".into()
                }),
                Op::RemoveComponent(RemoveComponent { name: "c".into() }),
            ]
        );
    }
}
