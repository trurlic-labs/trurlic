//! The `apply` tool: its spec, its arguments, and the handler that reads
//! what the write needs holding no lock, then hands the batch to the
//! store's one write.

use std::collections::BTreeSet;

use crate::failpoint::{self, Site};
use crate::sources::{self, Seen};
use crate::store::limits::MAX_ORIGIN_BYTES;
use crate::store::{Anchor, Batch, Op, PreparedBar, RepairAnchors, Store, Writer};
use crate::tools::spec::kinds::Text;
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields};

use super::collisions;
use super::ops::OPS;
use super::repairs::{self, Unrepaired};
use super::result::{self, Answer};

pub(crate) static APPLY: ToolSpec<ApplyArgs, Answer> = ToolSpec {
    name: "apply",
    title: "Apply",
    description: DESCRIPTION,
    destructive: Destructive::Yes,
    access: Access::Write {
        read: prepare,
        write: apply,
    },
};

const DESCRIPTION: &str = "The one write: a batch of ops committed together, or refused whole. Ops apply in order: a \
component before its decisions, a decision before its dependents. A refusal names the first \
`op` at fault, its `field` and the `rule`.\n\
Ops (`op` tag): record a decision (always `proposed`, with `origin`); revise any field, a \
list whole or by `add_*`/`remove_*` (never both for one list); remove_proof; rename \
(rewrites every edge to it); merge `absorbed` into `survivor` (its edges and anchors join, \
its text dropped; refused if a proof would be); remove (refused while decisions depend on \
it, unless `repoint_to` names their heir); add_component, revise_component (its \
description), rename_component (rewrites its decisions and `ask_first`), remove_component \
(refused while a decision or `ask_first` names it); repair_anchors (the `repairs` given, or \
each `trurlic check` shows that the bar admits, in every decision ever accepted holding the \
stale anchor; listed with those left).\n\
Refused too: a revise that changes nothing, an edge to a missing node or itself, a \
depends_on cycle, a revise, merge or remove whose `expects` is not the choice held as the \
batch began (`changed_since_read`). A revise of the text (choice, reason, alternatives, proof) or a \
remove_proof takes the batch's `origin`, or none, and of an accepted decision proposes the \
new text, keeping the accepted one (its proof governing) until the owner answers; revising \
back accepts it. A repair leaves the status alone.\n\
A proof is a rule over the code tree's edges, which makes a decision ask the owner first, or a \
test, `{test: {file, symbol}}`, judged as an anchor and never run. What a rule reads and \
misses is in `status`'s description.\n\
Quality: each field an op changes meets the built-in bar (a one-line choice of at most 200 \
bytes, a real reason, an alternative and an anchor at least, no hidden character), then \
`[quality]`; a `warn` pattern only warns. The result names each op's node and changed fields, \
never texts, and its `collisions`.";

/// The arguments of `apply`: what a batch file holds too, each op with no
/// `repairs` given the map the tree shows before the write, the code each
/// of those repairs named then, the stale anchors that read left without a
/// repair, and the bar compiled before the write.
#[derive(Debug)]
pub(crate) struct ApplyArgs {
    ops: Vec<Op>,
    origin: Option<String>,
    seen: Seen,
    unrepaired: Unrepaired,
    bar: PreparedBar,
}

impl Args for ApplyArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        Self {
            ops: fields.required("ops", "The changes, applied in order.", &OPS),
            origin: fields.optional(
                "origin",
                "The change the batch belongs to, named as the owner would name it (`export \
                 to csv`), the same for every batch of that change: the owner's queue groups \
                 the proposals by it. Set on each decision the batch records or whose choice, \
                 reason, alternatives or proof it changes, and named in the graph's history.",
                &Text {
                    max_bytes: MAX_ORIGIN_BYTES,
                },
            ),
            seen: Seen::default(),
            unrepaired: Unrepaired::new(),
            bar: PreparedBar::default(),
        }
    }
}

/// Read and compile, holding no lock, what the write needs: the bar of the
/// project's `[quality]`, and the repairs an op with no `repairs` writes,
/// the tree walk and git run before the write lock is taken.
fn prepare(store: &Store, mut arguments: ApplyArgs) -> Outcome<ApplyArgs> {
    arguments.bar = store.prepare_bar()?;
    (arguments.seen, arguments.unrepaired) = repairs::fill(store, &mut arguments.ops)?;
    failpoint::hit(Site::RepairsRead);
    Ok(arguments)
}

fn apply(mut writer: Writer<'_>, arguments: ApplyArgs) -> Outcome<Answer> {
    let ApplyArgs {
        mut ops,
        origin,
        seen,
        mut unrepaired,
        bar,
    } = arguments;
    // The tree may have changed since the repairs were read: each one is
    // held again under the lock to the code it named then.
    for op in &mut ops {
        if let Op::RepairAnchors(RepairAnchors::Every(map)) = op {
            unrepaired.extend(sources::still_holding(writer.store(), map, &seen));
        }
    }
    let batch = Batch { ops, origin };
    let applied = writer.apply(batch, &bar)?;
    let left = repairs::left(writer.state(), unrepaired, &applied.left);
    // clone: git is asked of the anchors once the lock is released.
    let root = writer.store().code_root().to_path_buf();
    // The collisions read the graph the write left, the lock released.
    let state = writer.into_state();
    let anchors = applied.given.anchors.values().flatten();
    let files: BTreeSet<&str> = anchors
        .chain(applied.given.tests.values())
        .map(Anchor::file)
        .collect();
    let ignored = sources::ignored_paths(&root, &files);
    let found = collisions::found(&applied.ops, &applied.given, &state, &ignored);
    Ok(result::fit(applied, found, left))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::store::limits::MAX_BATCH_OPS;
    use crate::tools::spec::{At, parse};

    #[test]
    fn a_batch_over_its_limit_is_refused_by_the_spec() {
        let one = json!({ "op": "remove", "name": "a" });
        let too_many = json!({ "ops": vec![one; MAX_BATCH_OPS + 1] });
        let refused = parse::<ApplyArgs>(too_many.as_object().unwrap(), At::Root).unwrap_err();
        assert_eq!(refused.field.unwrap().to_string(), "ops");
    }
}
