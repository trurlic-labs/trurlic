//! A file's text by a window of its lines: the spec, the arguments and
//! what a window shows. No MCP client lists it; the UI's server answers
//! it.
//!
//! The file is one `sources::served_bytes` gives: in a place the walk of
//! the code tree reaches, of a kind it takes or named by an anchor. Its
//! lines are those a line count counts, each without its line break and a
//! carriage return before it, and bytes that are not UTF-8 read as U+FFFD.
//! A window lists them from a position while they fit the result budget;
//! one that leaves lines after it out names in `next` where the next
//! starts. A line that passes a window alone is the one line of its
//! window, its end cut at a character's boundary, and `cut_bytes` says how
//! many bytes it left out.

use serde_json::Value;

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::sources;
use crate::store::{ProjectState, Store};
use crate::tools::paging::position;
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{Position, Text};
use crate::tools::spec::output::{Count, Str, Texts};
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields, Output, Shown, to_value};
use crate::tools::truncate::json_len;

pub(crate) static TEXT: ToolSpec<TextArgs, TextWindow> = ToolSpec {
    name: "text",
    title: "A file's text",
    description: "The lines of one file of the code tree, a window at a time.",
    destructive: Destructive::No,
    access: Access::Read(text),
};

/// How an address spells a file.
const FILE: &str = "file:";

/// The arguments of `text`.
#[derive(Debug)]
pub(crate) struct TextArgs {
    file: String,
    from_position: Option<usize>,
}

impl Args for TextArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        Self {
            file: fields.required(
                "file",
                "The address of a file: `file:<path>`, the path from the code root, as a \
                 level gives it or an anchor names it.",
                &Text {
                    max_bytes: MAX_TOOL_RESULT_BYTES,
                },
            ),
            from_position: fields.optional(
                "from_position",
                "The position of the first line to list, 0 for the file's first: a \
                 previous window's `next`.",
                &Position,
            ),
        }
    }
}

/// What `text` answers: a window of one file's lines.
pub(crate) struct TextWindow {
    file: String,
    line_count: usize,
    first_line: usize,
    lines: Vec<String>,
    /// The bytes left out of the end of the window's one line, which
    /// passes a window alone.
    cut_bytes: Option<usize>,
    /// The lines after the window.
    omitted: usize,
    /// The position of the first line after the window.
    next: Option<usize>,
}

/// The window of the file `arguments.file` names that starts at
/// `arguments.from_position`.
fn text(store: &Store, state: &ProjectState, arguments: TextArgs) -> Outcome<TextWindow> {
    let TextArgs {
        file,
        from_position,
    } = arguments;
    let refused = |why: &dyn std::fmt::Display| {
        ToolError::invalid("file", format!("`{file}` {why}: its text is not given"))
    };
    let Some(path) = file.strip_prefix(FILE) else {
        return Err(refused(&format_args!(
            "is no file's address, `{FILE}<path>`"
        )));
    };
    let anchored = state.decisions.values().flat_map(|decision| {
        let anchors = decision.anchors.iter();
        anchors.map(|anchor| anchor.file())
    });
    let bytes = sources::served_bytes(store, anchored, path).map_err(|why| refused(&why))?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    window(file, &lines, from_position)
}

/// The window of `lines`, the file at the address `file`, from the
/// position `from`.
fn window(file: String, lines: &[&str], from: Option<usize>) -> Outcome<TextWindow> {
    let start = position(from, lines.len())?;
    let mut window = TextWindow {
        file,
        line_count: lines.len(),
        first_line: start + 1,
        lines: Vec::new(),
        cut_bytes: Some(usize::MAX),
        omitted: usize::MAX,
        next: Some(usize::MAX),
    };
    let mut room = MAX_TOOL_RESULT_BYTES.saturating_sub(json_len(&to_value(&window)));
    window.cut_bytes = None;
    for &line in lines.iter().skip(start) {
        let bytes = listed_bytes(line);
        if bytes <= room {
            room -= bytes;
            window.lines.push(line.to_owned());
            continue;
        }
        if window.lines.is_empty() {
            let kept = prefix_within(line, room);
            window.cut_bytes = Some(line.len() - kept.len());
            window.lines.push(kept.to_owned());
        }
        break;
    }
    let after = start + window.lines.len();
    window.omitted = lines.len() - after;
    window.next = (window.omitted > 0).then_some(after);
    Ok(window)
}

/// The bytes `line` takes in a window's list: its JSON and a comma.
fn listed_bytes(line: &str) -> usize {
    json_len(&Value::from(line)) + 1
}

/// A prefix of `line`, ending at a character's boundary, that a window's
/// list holds within `room` bytes. A byte of a prefix takes one to
/// [`MAX_ESCAPED_BYTES`] bytes of its JSON, so a try that is over cuts a
/// sixth of the excess at least, never more than it must, and the first
/// try keeps the share of `room` that a prefix of `room` bytes takes.
fn prefix_within(line: &str, room: usize) -> &str {
    let first = line.len().min(room);
    let first_bytes = line.get(..first).map_or(1, listed_bytes);
    let mut keep = first.saturating_mul(room) / first_bytes.max(1);
    loop {
        while !line.is_char_boundary(keep) {
            keep -= 1;
        }
        let prefix = line.get(..keep).unwrap_or_default();
        let over = listed_bytes(prefix).saturating_sub(room);
        if over == 0 || keep == 0 {
            return prefix;
        }
        keep = keep.saturating_sub(over.div_ceil(MAX_ESCAPED_BYTES));
    }
}

/// The most bytes of JSON one byte of a string takes: a control character
/// written `\u00XX`.
const MAX_ESCAPED_BYTES: usize = 6;

impl Output for TextWindow {
    fn declare(fields: &mut Shown<'_, Self>) {
        let file = "The file's address, as the call gave it.";
        fields.required("file", file, &Str, |window| &window.file);
        let line_count = "The file's lines: its line breaks, and one more when its last line \
                          has none.";
        fields.required("line_count", line_count, &Count, |window| {
            &window.line_count
        });
        let first_line = "The number of the first line listed, counted from 1: the lines \
                          before it are the window's left out before it.";
        fields.required("first_line", first_line, &Count, |window| {
            &window.first_line
        });
        let lines = "The lines from `first_line` on, in order, each without its line break \
                     and a carriage return before it; a byte that is not UTF-8 reads as \
                     U+FFFD. A line that passes a window alone is its window's one line, its \
                     end cut at a character's boundary.";
        fields.required("lines", lines, &Texts, |window| &window.lines);
        let cut_bytes = "Present when the window's one line passes a window alone: the bytes \
                         of its end left out.";
        fields.optional("cut_bytes", cut_bytes, &Count, |window| {
            window.cut_bytes.as_ref()
        });
        let omitted = "The lines after the window, when it leaves any out.";
        fields.optional("omitted", omitted, &Count, |window| {
            (window.omitted > 0).then_some(&window.omitted)
        });
        let next = "The position of the first line after the window: `from_position` lists \
                    from it.";
        fields.optional("next", next, &Count, |window| window.next.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::result::ToolResult;

    fn numbered(count: usize, width: usize) -> Vec<String> {
        (0..count).map(|at| format!("{at:0width$}")).collect()
    }

    /// Windows from `next` to `next` list every line once, in order, and
    /// each fits the result budget.
    #[test]
    fn windows_from_next_to_next_list_every_line_once_within_the_budget() {
        let text = numbered(5_000, 40);
        let lines: Vec<&str> = text.iter().map(String::as_str).collect();
        let mut listed = Vec::new();
        let mut from = None;
        loop {
            let window = window("file:a.rs".into(), &lines, from).unwrap();
            assert_eq!(window.first_line, listed.len() + 1);
            assert!(json_len(&to_value(&window)) <= MAX_TOOL_RESULT_BYTES);
            listed.extend(window.lines);
            match window.next {
                Some(next) => from = Some(next),
                None => break,
            }
        }
        assert_eq!(listed, text);
    }

    /// A line past a window alone, of one-byte or of escaped and
    /// multi-byte characters, is given as its prefix through the result's
    /// fitting, which cuts nothing more; the window states the bytes cut
    /// and the next one starts after it.
    #[test]
    fn a_line_past_a_window_alone_is_its_prefix_through_the_fitting_and_the_next_starts_after_it() {
        for unit in ["x", "\u{e9}", "\"", "\u{1}"] {
            let long = unit.repeat(4 * 1024 * 1024 / unit.len());
            let lines = [long.as_str(), "after"];

            let window = window("file:a.rs".into(), &lines, None).unwrap();
            let fitted = ToolResult::structured(to_value(&window));

            let (text, _) = fitted.into_parts();
            let sent: Value = serde_json::from_str(&text).unwrap();
            assert!(sent.get("truncated").is_none(), "{unit:?}");
            let kept = sent["lines"][0].as_str().unwrap();
            assert!(!kept.is_empty() && long.starts_with(kept), "{unit:?}");
            assert_eq!(sent["cut_bytes"], long.len() - kept.len(), "{unit:?}");
            assert_eq!([&sent["next"], &sent["omitted"]], [1, 1], "{unit:?}");
        }
    }

    #[test]
    fn a_position_past_the_last_line_is_refused_naming_from_position() {
        let refused = window("file:a.rs".into(), &["one"], Some(1)).err().unwrap();

        let payload = serde_json::to_value(&refused).unwrap();
        assert_eq!(payload["field"], "from_position");
    }
}
