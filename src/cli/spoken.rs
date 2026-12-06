//! A tool's refusal as its twin on the command line words it: each
//! argument the refusal's message names spelled as the command takes it,
//! so a line names `--from-position` where the tool's names
//! `from_position`. The tool's JSON, which `--json` prints, is the call's
//! and keeps the tool's spelling.

use clap::{Arg, ArgMatches, Command};

use crate::tools::{Argument, ToolError};

/// `refusal`'s message with each argument it names spelled as `command`
/// takes it ([`Speaker::spelling`]), led by the argument at fault where the
/// message does not name it. An argument `command` does not take keeps
/// the tool's spelling.
pub(super) fn spoken(refusal: &ToolError, command: &Command, given: &ArgMatches) -> String {
    let speaker = Speaker { command, given };
    let message = refusal.message();
    let words = message.spelled(|argument, value| speaker.spelling(argument, value));
    let field = refusal.field().filter(|field| !message.names(field));
    match field.and_then(|field| speaker.spelling(field, None)) {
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
    /// `argument`, given `value` where the message gives it one, as the
    /// line writes it: `--name`, or `<NAME>` for a positional argument;
    /// `--name value`; the N-th item of a list argument as the line typed
    /// it. `None` where the command takes no such argument.
    fn spelling(&self, argument: &Argument, value: Option<&str>) -> Option<String> {
        let (id, item) = argument.top_level()?;
        let arg = self
            .command
            .get_arguments()
            .find(|arg| arg.get_id() == id)?;
        let Some(index) = item else {
            return Some(match value {
                Some(value) => format!("{} {value}", written(arg)),
                None => written(arg),
            });
        };
        let mut values = self.given.try_get_raw(id).ok().flatten()?;
        let typed = values.nth(index)?;
        Some(typed.to_string_lossy().into_owned())
    }
}

/// `arg` as the line writes it: `--long`, or `<ID>` for a positional
/// argument, as clap's usage shows it.
fn written(arg: &Arg) -> String {
    match arg.get_long() {
        Some(long) => format!("--{long}"),
        None => format!("<{}>", arg.get_id().as_str().to_uppercase()),
    }
}
