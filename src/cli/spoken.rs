//! A tool's refusal as its twin on the command line words it: each
//! argument of the tool the message names spelled as the command takes it,
//! so a line names `--from-position` where the tool's names
//! `from_position`. The tool's JSON, which `--json` prints, is the call's
//! and keeps the tool's spelling.

use clap::{Arg, ArgMatches, Command};

use crate::tools::ToolError;

/// `refusal`'s message with each span in backticks that names an argument
/// of `command` spelled as `command` takes it: `name` as `--name`, or as
/// `<NAME>` for a positional argument; `name[N]` as the N-th value
/// `given` holds of it, from 0; `name: "value"` as `--name value`. A span
/// that is a value `given` holds is a value, never an argument's name.
/// Where the message does not name the argument at fault, the refusal's
/// field, it leads with that argument. A refusal that names no argument at
/// fault, of the store or of the code, is as the tool words it: its
/// backticks quote what the store and git spell.
pub(super) fn spoken(refusal: &ToolError, command: &Command, given: &ArgMatches) -> String {
    let message = refusal.to_string();
    let Some(field) = refusal.field() else {
        return message;
    };
    let speaker = Speaker { command, given };
    let mut words = String::new();
    let mut names_field = false;
    let mut rest = message.as_str();
    while let Some((before, quoted)) = rest.split_once('`') {
        let Some((span, after)) = quoted.split_once('`') else {
            break;
        };
        let spelled = speaker.spelling(span);
        let id = span.split_once(": ").map_or(span, |(id, _)| id);
        names_field |= spelled.is_some() && id == field;
        words.push_str(before);
        words.push('`');
        words.push_str(spelled.as_deref().unwrap_or(span));
        words.push('`');
        rest = after;
    }
    words.push_str(rest);
    match speaker.spelling(field).filter(|_| !names_field) {
        Some(field) => format!("`{field}`: {words}"),
        None => words,
    }
}

/// A command as the line that ran it gave it.
struct Speaker<'c> {
    command: &'c Command,
    given: &'c ArgMatches,
}

impl Speaker<'_> {
    /// `span` as the command spells it, `None` where it names no argument
    /// of the command.
    fn spelling(&self, span: &str) -> Option<String> {
        if let Some((id, index)) = indexed(span) {
            self.arg(id)?;
            let value = self.values(id).nth(index)?;
            return Some(value.to_string_lossy().into_owned());
        }
        if let Some((id, value)) = span.split_once(": ") {
            let value = value.trim_matches('"');
            return Some(format!("{} {value}", written(self.arg(id)?)));
        }
        let is_value = self.command.get_arguments().any(|arg| {
            let mut values = self.values(arg.get_id().as_str());
            values.any(|value| value == span)
        });
        if is_value {
            return None;
        }
        self.arg(span).map(written)
    }

    fn arg(&self, id: &str) -> Option<&Arg> {
        self.command.get_arguments().find(|arg| arg.get_id() == id)
    }

    /// The values the line gave the argument `id`, none where it gave it
    /// none or the command has no such argument.
    fn values(&self, id: &str) -> impl Iterator<Item = &std::ffi::OsStr> {
        self.given
            .try_get_raw(id)
            .ok()
            .flatten()
            .into_iter()
            .flatten()
    }
}

/// `name[N]`, the N-th item of a list argument, as its name and N.
fn indexed(span: &str) -> Option<(&str, usize)> {
    let (id, index) = span.strip_suffix(']')?.split_once('[')?;
    Some((id, index.parse().ok()?))
}

/// `arg` as the line writes it: `--long`, or `<ID>` for a positional
/// argument, as clap's usage shows it.
fn written(arg: &Arg) -> String {
    match arg.get_long() {
        Some(long) => format!("--{long}"),
        None => format!("<{}>", arg.get_id().as_str().to_uppercase()),
    }
}
