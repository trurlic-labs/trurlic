//! `trurlic accept`: the `accept` tool on a terminal, its forms printed
//! and answered line by line by the owner at it. Without a terminal on
//! stdin and stdout it asks nothing and is refused, so an ordinary call
//! from a script or an agent's shell does not accept by mistake. It is no
//! boundary: a process that opens a pseudo-terminal answers as a person
//! would, and `accepted_via` records the surface, not who answered.

use std::io::{self, BufRead, Read};
use std::path::Path;

use serde_json::Value;

use crate::Result;
use crate::console::{self, out};
use crate::store::visible;
use crate::tools::{ACCEPT, Accepted, Done, Form, Owner, Reply, ToolError, Unasked, Via};

use super::{Format, answer, arguments};

/// The bytes of one answer, its line feed included; a longer line is no
/// answer, read to its end and asked again.
const MAX_ANSWER_LINE_BYTES: u64 = 1024;

/// `trurlic accept`: the decisions `names`, or every one `origin` put in
/// the queue, put to the owner at the terminal, and the answers written.
pub(crate) fn accept(
    cwd: &Path,
    names: &[String],
    origin: Option<&str>,
    format: Format,
) -> std::result::Result<(), ToolError> {
    let names = (!names.is_empty()).then(|| Value::from(names));
    let arguments = arguments([("names", names), ("origin", origin.map(Value::from))]);
    let mut owner = Terminal {
        input: io::stdin().lock(),
        interactive: console::is_interactive(),
    };
    answer(ACCEPT.run(cwd, &arguments, &mut owner), format, print)
}

/// The owner at the terminal: forms printed on stdout, answers read from
/// `input`.
struct Terminal<R> {
    input: R,
    /// Whether a person is at both ends.
    interactive: bool,
}

impl<R: BufRead> Owner for Terminal<R> {
    fn via(&self) -> Via {
        Via::Terminal
    }

    fn ask(&mut self, form: &Form) -> std::result::Result<Reply, Unasked> {
        if !self.interactive {
            return Err(Unasked::NoForm(
                "stdin and stdout are not both a terminal".into(),
            ));
        }
        show(form).map_err(|e| Unasked::Lost(e.to_string()))?;
        loop {
            let line = match answer_line(&mut self.input) {
                Ok(Some(line)) => line,
                Ok(None) => return Ok(Reply::Cancelled),
                Err(e) => return Err(Unasked::Lost(format!("cannot read the answer: {e}"))),
            };
            if let Some(reply) = line.and_then(|line| reply(form, line.trim())) {
                return Ok(reply);
            }
            out!(
                "answer a number from 1 to {}, nothing for the recommended one, s to skip, q to \
                 stop",
                form.choices.len()
            )
            .map_err(|e| Unasked::Lost(e.to_string()))?;
        }
    }
}

/// The next line of `input`, read to its line feed: `None` at the end of
/// input, and `Some(None)` for a line that is no answer, past
/// [`MAX_ANSWER_LINE_BYTES`], ended by the end of input or not UTF-8. The
/// rest of a long line is read past, so none of it is taken for the next
/// answer.
fn answer_line(input: &mut impl BufRead) -> io::Result<Option<Option<String>>> {
    let mut line = Vec::new();
    if input
        .take(MAX_ANSWER_LINE_BYTES)
        .read_until(b'\n', &mut line)?
        == 0
    {
        return Ok(None);
    }
    if !line.ends_with(b"\n") {
        input.skip_until(b'\n')?;
        return Ok(Some(None));
    }
    Ok(Some(String::from_utf8(line).ok()))
}

/// `form` as the terminal shows it ([`lines`]).
fn show(form: &Form) -> Result<()> {
    out!()?;
    for line in lines(form) {
        out!("{line}")?;
    }
    Ok(())
}

/// The lines of `form`: each line of its message after a bar, so no line
/// a decision's text holds can pass for a choice; then its choices
/// numbered from 1, the recommended one marked; then what to answer. A
/// form holds no character that hides or moves text, as `accept` asks no
/// decision whose text breaks its rule; one that came through all the same
/// is shown as its code point ([`visible`]), as `trurlic review` shows it.
fn lines(form: &Form) -> Vec<String> {
    let message = form
        .message
        .lines()
        .map(|line| format!("| {}", visible(line)));
    let choices = form.choices.iter().enumerate().map(|(place, choice)| {
        let mark = match form.recommended == Some(place) {
            true => " (recommended)",
            false => "",
        };
        format!("  {}) {}{mark}", place + 1, visible(&choice.title))
    });
    let prompt = format!("answer [1-{}, s to skip, q to stop]:", form.choices.len());
    message.chain(choices).chain([prompt]).collect()
}

/// The reply `line` gives to `form`: a choice by its number, the
/// recommended one for nothing, `s` declined, `q` cancelled; `None` for
/// anything else.
fn reply(form: &Form, line: &str) -> Option<Reply> {
    match line {
        "" => form.recommended.map(Reply::Chose),
        "s" => Some(Reply::Declined),
        "q" => Some(Reply::Cancelled),
        number => {
            let place = number.parse::<usize>().ok()?.checked_sub(1)?;
            (place < form.choices.len()).then_some(Reply::Chose(place))
        }
    }
}

/// What the answers wrote, a line each, then what else the write did and
/// what it left ([`effects`], [`left`]).
fn print(accepted: &Accepted) -> Result<()> {
    out!()?;
    for item in &accepted.answered {
        let done = match item.outcome {
            Done::Accepted => "accepted",
            Done::Removed => "rejected, its file deleted:",
            Done::Restored => "rejected, the accepted text restored:",
            Done::Confirmed => "removal confirmed:",
            Done::Kept => "kept:",
        };
        out!("{done} `{}`", item.decision)?;
    }
    effects(accepted)?;
    left(accepted)
}

/// What the answers' write did beyond each answer: the decisions accepted
/// on trust, those kept whose removal's effects stand, the edges dropped.
fn effects(accepted: &Accepted) -> Result<()> {
    if !accepted.on_trust.is_empty() {
        out!(
            "accepted on trust, nothing but its text holds it: {}",
            listed(&accepted.on_trust)
        )?;
    }
    if !accepted.effects_stand.is_empty() {
        out!(
            "kept, what its removal did to other decisions stands: {}",
            listed(&accepted.effects_stand)
        )?;
    }
    if accepted.dropped_edges > 0 {
        out!(
            "{} edge(s) to the rejected proposals dropped",
            accepted.dropped_edges
        )?;
    }
    Ok(())
}

/// What the answers left: each refused with why, what still waits, why the
/// asking stopped, and each preferred alternative with the prompt to copy
/// to the agent, a refusal's message and the prompt shown through
/// [`visible`].
fn left(accepted: &Accepted) -> Result<()> {
    for refused in &accepted.refused {
        let (decision, message) = (visible(&refused.decision), visible(&refused.message));
        out!("not written: `{decision}`: {message}")?;
    }
    if !accepted.unanswered.is_empty() {
        out!("still waiting: {}", listed(&accepted.unanswered))?;
    }
    if let Some(stopped) = &accepted.stopped {
        out!("stopped: {stopped}")?;
    }
    for preferred in &accepted.preferred {
        out!(
            "you prefer option {} of `{}`; give your agent this prompt:",
            preferred.option,
            preferred.decision
        )?;
        for line in preferred.prompt.lines() {
            out!("{}", visible(line))?;
        }
    }
    Ok(())
}

/// `names`, each in backticks.
fn listed(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    quoted.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Choice, FormAnswer};

    fn form(recommended: Option<usize>) -> Form {
        let choice = |title: &str, answer| Choice {
            title: title.into(),
            answer,
        };
        Form {
            message: "`d` is proposed.".into(),
            choices: vec![
                choice("Accept: d", FormAnswer::Accept),
                choice("Reject: remove the decision", FormAnswer::Reject),
            ],
            recommended,
        }
    }

    /// Each line the owner types gives one reply, a line outside the form
    /// is asked again, and the end of input stops the asking.
    #[test]
    fn a_line_is_a_choice_by_number_a_skip_or_a_stop() {
        let ask = |input: &str, recommended| {
            let mut owner = Terminal {
                input: input.as_bytes(),
                interactive: true,
            };
            owner.ask(&form(recommended))
        };

        assert_eq!(ask("2\n", Some(0)), Ok(Reply::Chose(1)));
        assert_eq!(ask("\n", Some(0)), Ok(Reply::Chose(0)));
        assert_eq!(ask("\n9\nx\n1\n", None), Ok(Reply::Chose(0)));
        assert_eq!(ask("s\n", Some(0)), Ok(Reply::Declined));
        assert_eq!(ask("q\n", Some(0)), Ok(Reply::Cancelled));
        assert_eq!(ask("", Some(0)), Ok(Reply::Cancelled));
    }

    /// A line past the bound is no answer as a whole: what follows the
    /// bound is not read as the next line, so it cannot pass for the
    /// empty answer that takes the recommended choice; nor is a line the
    /// end of input cut, nor one not UTF-8.
    #[test]
    fn a_line_past_the_bound_is_one_answer_refused_whole() {
        let ask = |input: &[u8]| {
            let mut owner = Terminal {
                input,
                interactive: true,
            };
            owner.ask(&form(Some(1)))
        };
        let bound = usize::try_from(MAX_ANSWER_LINE_BYTES).unwrap();
        let at_bound = format!("{}\n1\n", "x".repeat(bound));
        let past = format!("{}\n1\n", "x".repeat(3 * bound));

        assert_eq!(ask(at_bound.as_bytes()), Ok(Reply::Chose(0)));
        assert_eq!(ask(past.as_bytes()), Ok(Reply::Chose(0)));
        assert_eq!(ask(b"1"), Ok(Reply::Cancelled));
        assert_eq!(ask(b"\xff\n1\n"), Ok(Reply::Chose(0)));
    }

    /// A message whose text holds a line shaped as a choice is shown
    /// after a bar on every line, so the only lines that open as a choice
    /// are the form's choices.
    #[test]
    fn no_line_of_a_message_passes_for_a_choice() {
        let mut forged = form(Some(0));
        forged.message =
            "`d` is proposed.\nWhy: x\n  1) Reject: remove the decision (recommended)".into();

        let shown = lines(&forged);

        let as_choices = shown.iter().filter(|line| line.starts_with("  "));
        assert_eq!(as_choices.count(), forged.choices.len(), "{shown:?}");
        assert_eq!(shown[2], "|   1) Reject: remove the decision (recommended)");
    }

    /// An escape sequence or a bidirectional override in a message or a
    /// choice reaches the terminal as its code point, as in a review.
    #[test]
    fn a_hidden_character_of_a_form_is_shown_as_its_code_point() {
        let mut forged = form(Some(0));
        forged.message = "`d` \u{1b}[2J is \u{202e}proposed.".into();
        forged.choices[1].title = "Reject\u{7}".into();

        let shown = lines(&forged);

        assert_eq!(shown[0], "| `d` <U+001B>[2J is <U+202E>proposed.");
        assert_eq!(shown[2], "  2) Reject<U+0007>");
    }

    /// With no person at the terminal, nothing is asked.
    #[test]
    fn without_a_terminal_no_form_is_asked() {
        let mut owner = Terminal {
            input: "1\n".as_bytes(),
            interactive: false,
        };
        let asked = owner.ask(&form(Some(0)));
        assert!(matches!(asked, Err(Unasked::NoForm(_))), "{asked:?}");
    }
}
