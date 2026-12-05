//! One item of `trurlic review`'s text: its lines, each path and text of
//! the graph or of the change shown through [`v`].

use crate::Result;
use crate::console::out;
use crate::store::StatusName;
use crate::tools::{
    AcceptedItem, AnchorItem, DependentItem, FileItem, HunkItem, RevisionItem, TouchItem,
    TouchedItem, UncoveredItem,
};

use super::{count, left_out, left_out_words, short, v};

/// One decision near the change: its name, marks and choice.
pub(super) fn nearby_item(item: &TouchedItem) -> Result<()> {
    let (decision, choice) = (v(&item.decision), v(&item.choice));
    out!("  {decision} ({}): {choice}", marks(item))
}

/// One decision that depends on a touched one, and how far.
pub(super) fn dependent(item: &DependentItem) -> Result<()> {
    let hops = count(item.hops, "edge");
    let (decision, on) = (v(&item.decision), v(&item.on));
    out!("  {decision} ({hops} from {on}): {}", v(&item.choice))
}

/// One hunk of the side after, with its lines no decision covers, or why
/// the coverage leaves its file out, where none of them is judged.
pub(super) fn hunk(item: &HunkItem) -> Result<()> {
    let (start, lines) = (item.start, item.count);
    if let Some(left_out) = item.left_out {
        return out!("  +{start},{lines} ({})", left_out_words(left_out));
    }
    let uncovered = item.uncovered.iter().map(|run| run.count).sum::<usize>();
    let runs = left_out(item.omitted, "run");
    out!("  +{start},{lines} ({uncovered} uncovered{runs})")
}

/// One changed path and how it changed.
pub(super) fn file(item: &FileItem) -> Result<()> {
    let graph = if item.graph { ", of the graph" } else { "" };
    match item.unread {
        true => out!(
            "  {} under {}/, named in bytes that are not UTF-8{graph}",
            item.edit,
            v(&item.path)
        ),
        false => out!("  {} {}{graph}", item.edit, v(&item.path)),
    }
}

/// One decision the change touched: its name and marks, each anchor
/// touched and how, its choice and what it rejected.
pub(super) fn decision(item: &TouchedItem) -> Result<()> {
    out!("\n{} ({})", v(&item.decision), marks(item))?;
    for touch in &item.touches {
        let test = if touch.proof { "its proof's test " } else { "" };
        out!(
            "  touched: {test}`{}`, {}",
            v(&touch.anchor),
            v(&how(touch))
        )?;
    }
    let choice = v(&item.choice);
    match (&item.accepted_choice, item.asks_first) {
        (Some(accepted), true) => {
            out!("  standing choice: {}", v(accepted))?;
            out!("  proposed choice: {choice}")?;
        }
        (Some(accepted), false) => {
            out!("  choice: {choice}")?;
            out!("  replaces the accepted choice: {}", v(accepted))?;
        }
        (None, _) => out!("  choice: {choice}")?,
    }
    for alternative in &item.alternatives {
        out!("  rejected: {}", v(alternative))?;
    }
    match item.omitted {
        0 => Ok(()),
        omitted => out!(
            "  {omitted} of its touches and alternatives left out to fit the page: trurlic \
             review --json --full lists them"
        ),
    }
}

/// One accepted decision changed: what the owner accepted, the choice that
/// replaces it where a revision changes the choice, the fields a revision
/// changes, and the command that restores it.
pub(super) fn accepted_change(item: &AcceptedItem) -> Result<()> {
    let origin = origin(item.origin.as_deref());
    let into = item
        .into
        .as_deref()
        .map_or_else(String::new, |into| format!(" into {}", v(into)));
    let change = item.change.replace('_', " ");
    out!("  {change} {}{into}{origin}", v(&item.decision))?;
    out!("    accepted: {}", v(&item.accepted_choice))?;
    if let Some(choice) = &item.choice {
        out!("    proposed: {}", v(choice))?;
    }
    if !item.changed.is_empty() {
        out!("    changed: {}", item.changed.join("; "))?;
    }
    if let Some(commit) = &item.commit {
        out!("    held by commit {}", v(short(commit)))?;
    }
    match (&item.restore, item.answer) {
        (Some(restore), Some(answer)) => out!("    restore: {}, answering {answer}", v(restore)),
        (Some(restore), None) => out!("    restore: {}", v(restore)),
        (None, _) => Ok(()),
    }
}

pub(super) fn anchor<S>(item: &AnchorItem<S>) -> Result<()> {
    let finding = &item.finding;
    out!(
        "  {} `{}`: {} ({})",
        v(&item.decision),
        v(&item.anchor),
        finding.kind.as_str(),
        v(&finding.cause)
    )?;
    match &finding.repair {
        Some(repair) => out!("    repair: `{}`", v(repair)),
        None => Ok(()),
    }
}

pub(super) fn revision(item: &RevisionItem) -> Result<()> {
    let origin = origin(item.origin.as_deref());
    let choice = v(item.choice.as_deref().unwrap_or(""));
    let decision = v(&item.decision);
    match item.kind {
        "merged" => out!(
            "  merged{}: {decision} into {}{origin}: {choice}",
            removal(item),
            v(item.merged_into.as_deref().unwrap_or(""))
        )?,
        "removed" => out!("  removed{}: {decision}{origin}: {choice}", removal(item))?,
        "revised" => revised(item, &format!("{decision}"), &origin)?,
        kind => out!("  {kind}: {decision}{origin}: {choice}")?,
    }
    Ok(())
}

/// One changed file's definitions under no decision, and its changed lines
/// outside every definition; or why the index holds none of it.
pub(super) fn uncovered(file: &UncoveredItem) -> Result<()> {
    let added = if file.added { " (added)" } else { "" };
    if let Some(cause) = &file.unindexed {
        return out!("  {}{added}: unindexed, it {cause}", v(&file.path));
    }
    out!("  {}{added}", v(&file.path))?;
    for definition in &file.definitions {
        let written = if definition.written { ", written" } else { "" };
        let (kind, name) = (definition.kind, v(&definition.name));
        let (first, last) = (definition.first_line, definition.last_line);
        out!("    {kind} {name} ({first}-{last}{written})")?;
    }
    if file.omitted > 0 {
        let omitted = count(file.omitted, "definition");
        out!("    and {omitted} left out to fit the page")?;
    }
    match file.outside_lines {
        0 => Ok(()),
        lines => out!("    {} outside every definition", count(lines, "line")),
    }
}

/// The marks of a decision: its status, a revision, the origin of a
/// proposed decision, what holds it or that nothing does, a removal that
/// waits for the owner, and whether it asks the owner first.
fn marks(item: &TouchedItem) -> String {
    let mut marks = match (item.status, item.revised) {
        (StatusName::Accepted, _) => "accepted".to_owned(),
        (StatusName::Proposed, true) => "proposed revision".to_owned(),
        (StatusName::Proposed, false) => "proposed".to_owned(),
    };
    if let Some(origin) = &item.origin {
        marks.push_str(&format!(", origin \"{}\"", v(origin)));
    }
    match item.held_by {
        Some(held_by) => marks.push_str(&format!(", held by a {}", held_by.as_str())),
        None => marks.push_str(", on trust"),
    }
    if item.removal {
        marks.push_str(", removal proposed");
    }
    if item.asks_first {
        marks.push_str("; asks the owner first");
    }
    marks
}

/// How the change touched an anchor, in words.
fn how(touch: &TouchItem) -> String {
    let replaced = (&touch.was, &touch.now);
    match (touch.how, &touch.cause, replaced, touch.paths) {
        ("code_changed", ..) => "its code changed".to_owned(),
        ("code_added", ..) => "its definition was added".to_owned(),
        ("code_removed", ..) => "its definition was removed".to_owned(),
        ("code_replaced", _, (Some(was), Some(now)), _) => {
            format!("its symbol named `{}` and now names `{}`", v(was), v(now))
        }
        ("unjudged", Some(cause), ..) => {
            format!("its file changed and its code cannot be judged: {cause}")
        }
        ("file_added", ..) => "the file was added".to_owned(),
        ("file_deleted", ..) => "the file was deleted".to_owned(),
        ("under_directory", .., Some(paths)) => {
            format!("{} under it", count(paths, "changed path"))
        }
        _ => "the file changed".to_owned(),
    }
}

/// ` (origin "...")` where an item carries one.
fn origin(origin: Option<&str>) -> String {
    origin.map_or_else(String::new, |origin| format!(" (origin \"{}\")", v(origin)))
}

/// One decision revised: its renaming, its choice before and after, and
/// each list the revision changed.
fn revised(item: &RevisionItem, decision: &str, origin: &str) -> Result<()> {
    let renamed = item
        .renamed_from
        .as_deref()
        .map_or_else(String::new, |from| format!(", renamed from {}", v(from)));
    out!("  revised: {decision}{renamed}{origin}")?;
    if let Some(before) = &item.choice_before {
        out!("    choice was: {}", v(before))?;
        out!(
            "    choice now: {}",
            v(item.choice.as_deref().unwrap_or(""))
        )?;
    }
    let lists = [
        ("changed", &item.changed),
        ("alternatives added", &item.alternatives_added),
        ("alternatives removed", &item.alternatives_removed),
        ("anchors added", &item.anchors_added),
        ("anchors removed", &item.anchors_removed),
        ("edges added", &item.depends_on_added),
        ("edges removed", &item.depends_on_removed),
    ];
    for (name, list) in lists.into_iter().filter(|(_, list)| !list.is_empty()) {
        out!("    {name}: {}", v(&list.join("; ")))?;
    }
    match item.omitted {
        0 => Ok(()),
        omitted => out!("    {} left out to fit the page", count(omitted, "entry")),
    }
}

/// Where a removed or merged decision is, in words.
fn removal(item: &RevisionItem) -> &'static str {
    match item.removal {
        Some("waits") => " (waiting for the owner)",
        Some("confirmed") => " (confirmed by the owner)",
        Some(_) | None => "",
    }
}
