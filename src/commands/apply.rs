use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use serde_json::{Map, Value};

use crate::Result;
use crate::budget::MAX_REQUEST_BYTES;
use crate::console::{diag, out};
use crate::sources::IgnoredPath;
use crate::store::{Applied, Done, Field, OpKind, Warning};
use crate::tools::{
    APPLY, AcceptedChange, Answer, Change, Collisions, Duplicates, PAIRS_MORE, SharedAnchor, Tool,
    ToolError,
};

use super::{Format, answer};

/// The batch format of this binary, available before `init` and without MCP.
pub(crate) fn apply_schema() -> Result<()> {
    out!("{}", Value::Object(APPLY.input_schema()))
}

/// `trurlic apply <file>`: the `apply` tool on the batch `file` holds, the
/// JSON object the tool takes as its arguments, or on stdin for `-`. It
/// refuses as the tool does, and a batch it writes leaves the bytes the
/// tool's would.
pub(crate) fn apply(cwd: &Path, file: &Path, format: Format) -> std::result::Result<(), ToolError> {
    answer(run(cwd, file), format, print)
}

/// The batch is read before the store is found, as a call's request is,
/// and parsed after it, as a call's arguments are.
fn run(cwd: &Path, file: &Path) -> std::result::Result<Answer, ToolError> {
    let arguments = arguments(&read(file)?)?;
    APPLY.run(cwd, &arguments)
}

/// The arguments `document` holds: a JSON object, as a batch file holds
/// the arguments of `apply`.
fn arguments(document: &[u8]) -> std::result::Result<Map<String, Value>, ToolError> {
    match serde_json::from_slice(document) {
        Ok(Value::Object(arguments)) => Ok(arguments),
        Ok(_) => Err(ToolError::invalid_arguments(
            "a batch is a JSON object of `ops` and `origin`".into(),
        )),
        Err(e) => Err(ToolError::invalid_arguments(format!(
            "a batch is JSON: {e}"
        ))),
    }
}

/// The bytes of `file`, or of stdin for `-`, refused past the size of the
/// request a tool call arrives in. A file that cannot be read holds no batch, as one that is
/// not JSON holds none: the refusal is the batch's, not the store's. A
/// pipe is read as a file is (`trurlic apply <(...)`), so a FIFO is not
/// refused: no lock is held while it is read.
fn read(file: &Path) -> std::result::Result<Vec<u8>, ToolError> {
    let limit = u64::try_from(MAX_REQUEST_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut document = Vec::new();
    let read = if file == Path::new("-") {
        io::stdin().lock().take(limit).read_to_end(&mut document)
    } else {
        File::open(file).and_then(|opened| opened.take(limit).read_to_end(&mut document))
    };
    let shown = if file == Path::new("-") {
        Path::new("stdin")
    } else {
        file
    }
    .display();
    if let Err(e) = read {
        return Err(ToolError::invalid_arguments(format!(
            "{shown}: cannot read the batch: {e}"
        )));
    }
    if document.len() > MAX_REQUEST_BYTES {
        return Err(ToolError::invalid_arguments(format!(
            "{shown}: a batch is at most {MAX_REQUEST_BYTES} bytes"
        )));
    }
    Ok(document)
}

/// One line per op, then each repair and each stale anchor left, then the
/// files; each warning on stderr, with the message of its pattern, then
/// the collisions.
fn print(answer: &Answer) -> Result<()> {
    let applied = &answer.applied;
    for done in &applied.ops {
        out!("{}", line(done))?;
    }
    repairs(answer)?;
    for warning in &applied.warnings {
        diag!("warning: {}", said(applied, warning));
    }
    let unlisted = applied.ops.iter().map(|done| done.more_warnings);
    let unlisted = unlisted.fold(applied.more_origin_warnings, usize::saturating_add);
    if unlisted > 0 {
        diag!("warning: and {unlisted} more, by the same patterns of `[quality]`");
    }
    print_collisions(answer);
    out!(
        "{} file(s) written, {} removed",
        applied.written,
        applied.removed
    )
}

/// Print each collision on stderr, in the result's order, each kind with
/// the count of those not listed.
fn print_collisions(answer: &Answer) {
    let found = &answer.collisions;
    for changed in &found.accepted_changed {
        diag!("warning: {}", accepted(changed));
    }
    if found.more_accepted_changed > 0 {
        diag!(
            "warning: and {} more accepted decision(s) changed: `trurlic status --section queue` \
             lists every revision and removal waiting for the owner",
            found.more_accepted_changed
        );
    }
    for shared in &found.shared_anchors {
        diag!("warning: {}", held(shared));
    }
    if found.more_shared_anchors > 0 {
        diag!(
            "warning: and {} more shared anchor(s): `trurlic brief --json` with the batch's \
             files lists every decision on them",
            found.more_shared_anchors
        );
    }
    for duplicates in &found.likely_duplicates {
        diag!("warning: {}", likely(duplicates));
    }
    if found.more_likely_duplicates > 0 {
        diag!(
            "warning: and {} more decision(s) with likely duplicates: `trurlic status --section \
             lint` ranks the pairs, and {PAIRS_MORE}",
            found.more_likely_duplicates
        );
    }
    print_ignored(found);
}

/// Print each anchor the batch gave on a path git ignores on stderr, with
/// the count of those not listed.
fn print_ignored(found: &Collisions) {
    for ignored in &found.ignored_anchors {
        let (decision, anchor) = (&ignored.decision, &ignored.anchor);
        match ignored.path {
            IgnoredPath::File => diag!(
                "warning: `{decision}` anchors `{anchor}`, on a file git ignores: no clone holds \
                 it, and `check` in another worktree calls it pending while this one holds it"
            ),
            IgnoredPath::Directory => diag!(
                "warning: `{decision}` anchors `{anchor}`, a directory whose files git ignores: \
                 it holds no file the walk reaches, so it resolves in no tree"
            ),
        }
    }
    if found.more_ignored_anchors > 0 {
        diag!(
            "warning: and {} more anchor(s) on paths git ignores",
            found.more_ignored_anchors
        );
    }
}

/// An accepted decision the batch changed as a terminal shows it.
fn accepted(changed: &AcceptedChange) -> String {
    let decision = &changed.decision;
    let waits = match changed.change {
        Change::Revised => "its revised text waits",
        Change::Removed => "its removal waits",
        Change::Merged => "its merge waits",
    };
    format!("`{decision}` was accepted: {waits} for the owner's answer")
}

/// A shared anchor as a terminal shows it.
fn held(shared: &SharedAnchor) -> String {
    let mut others: Vec<String> = shared
        .with
        .iter()
        .map(|other| format!("`{other}`"))
        .collect();
    if shared.more_with > 0 {
        others.push(format!("{} more", shared.more_with));
    }
    format!(
        "`{}` shares `{}` with {}",
        shared.decision,
        shared.anchor,
        others.join(", ")
    )
}

/// A decision's likely duplicates as a terminal shows them.
fn likely(duplicates: &Duplicates) -> String {
    let nearest: Vec<String> = duplicates
        .nearest
        .iter()
        .map(|nearest| format!("`{}` ({})", nearest.decision, nearest.score))
        .collect();
    format!(
        "`{}` is a likely duplicate of {}",
        duplicates.decision,
        nearest.join(", ")
    )
}

/// Each repair written and each stale anchor left, with the counts of
/// those not listed.
fn repairs(answer: &Answer) -> Result<()> {
    for repaired in &answer.repaired {
        let (decision, anchor, repair) = (&repaired.decision, &repaired.anchor, &repaired.repair);
        out!("  repaired `{anchor}` of `{decision}` as `{repair}`")?;
    }
    if answer.more_repaired > 0 {
        out!("  and {} more repaired", answer.more_repaired)?;
    }
    for left in &answer.left {
        let (decision, anchor, cause) = (&left.decision, &left.anchor, &left.cause);
        out!("  left `{anchor}` of `{decision}`: {cause}")?;
    }
    if answer.more_left > 0 {
        out!(
            "  and {} more left: `trurlic check` lists them",
            answer.more_left
        )?;
    }
    Ok(())
}

/// A warning as a terminal shows it: the op, the argument and what the
/// pattern says, or what `expect_proof` asks.
fn said(applied: &Applied, warning: &Warning) -> String {
    let op = warning.op.and_then(|index| applied.ops.get(index));
    let at = op.map_or_else(String::new, |done| {
        format!("{} `{}`, ", done.op.as_str(), done.name)
    });
    let field = &warning.field;
    let Some(matched) = warning.kind.matched() else {
        return format!(
            "{at}`{field}`: `[quality] expect_proof`: it is anchored at a symbol and no proof \
             holds it; name the test or the rule that holds it, or say in its reason why none can"
        );
    };
    let message = applied
        .patterns
        .iter()
        .find(|note| note.index == matched.pattern)
        .map_or("", |note| note.message.as_str());
    format!(
        "{at}`{field}`: matches `[quality] patterns[{}]` at byte {}: {message}",
        matched.pattern, matched.at
    )
}

fn line(done: &Done) -> String {
    let name = &done.name;
    let mut line = match done.op {
        OpKind::Record => format!("recorded `{name}`"),
        OpKind::Revise => format!("revised `{name}`: {}", fields(&done.changed)),
        OpKind::RemoveProof => format!("removed the proof of `{name}`"),
        OpKind::Rename => format!("renamed `{name}` to `{}`", shown(done.to.as_ref())),
        OpKind::Merge => format!("merged `{}` into `{name}`", shown(done.absorbed.as_ref())),
        OpKind::Remove => match &done.repoint_to {
            Some(heir) => format!("removed `{name}`, its dependents now on `{heir}`"),
            None => format!("removed `{name}`"),
        },
        OpKind::AddComponent => format!("added component `{name}`"),
        OpKind::ReviseComponent => {
            format!("revised component `{name}`: {}", fields(&done.changed))
        }
        OpKind::RenameComponent => {
            format!(
                "renamed component `{name}` to `{}`",
                shown(done.to.as_ref())
            )
        }
        OpKind::RemoveComponent => format!("removed component `{name}`"),
        OpKind::RepairAnchors if name.is_empty() => "repaired no anchor".to_owned(),
        OpKind::RepairAnchors => format!("repaired anchors of `{name}`"),
    };
    if let Some(status) = done.status {
        line.push_str(&format!(", now {}", status.as_str()));
    }
    if done.rewrote > 0 {
        line.push_str(&format!(" ({} other file(s) rewritten)", done.rewrote));
    }
    line
}

fn fields(changed: &[Field]) -> String {
    let names: Vec<&str> = changed.iter().map(|field| field.as_str()).collect();
    names.join(", ")
}

fn shown(name: Option<&String>) -> &str {
    name.map_or("", String::as_str)
}
