//! Command output: on a stdout nobody reads, and of texts and paths that
//! hold what a terminal would obey.

use std::io;

use crate::harness::{Project, git};

/// `println!` panicked when stdout was closed, as when the reader of a pipe
/// exits early; the command now fails with the I/O error.
#[test]
fn a_closed_stdout_fails_the_command_without_a_panic() {
    let project = Project::init();
    let (reader, writer) = io::pipe().unwrap();
    drop(reader);

    let output = project
        .command()
        .arg("status")
        .stdout(writer)
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.starts_with("error: cannot write to stdout: Broken pipe"),
        "{stderr}"
    );
}

/// An escape sequence that sets the terminal's title and clears it, and a
/// right-to-left override, as a TOML string spells them.
const HOSTILE: &str = "\\u001B]0;owned\\u0007\\u001B[2J\\u202E";

/// The same as the bytes a file name holds.
const HOSTILE_NAME: &str = "\u{1b}]0;owned\u{7}\u{1b}[2J\u{202e}";

/// Each character of [`HOSTILE`] a terminal obeys, found in `text`.
fn raw(text: &str) -> Vec<char> {
    let hostile = ['\u{1b}', '\u{7}', '\u{202e}'];
    hostile.into_iter().filter(|c| text.contains(*c)).collect()
}

/// A project whose decisions hold [`HOSTILE`] in every text, an accepted
/// one with a removal waiting and a proposed one, and whose change holds a
/// file named with it.
fn hostile() -> Project {
    let project = Project::init();
    let text = format!(
        "component = \"project\"\nchoice = \"Choice {HOSTILE} here\"\n\
         reason = \"Reason {HOSTILE} here\"\nalternatives = [\"Alt {HOSTILE}: rejected\"]\n\
         status = \"accepted\"\norigin = \"origin {HOSTILE}\"\n\
         created = \"2026-01-01T00:00:00Z\"\n\
         anchors = [{{ file = \"src/lib.rs\" }}, {{ file = \"src/gone.rs\" }}]\n"
    );
    let removal = format!("{text}\n[removal]\norigin = \"Removal {HOSTILE}\"\n");
    project.write("decisions/hostile.toml", &removal);
    let proposed = text.replace("\"accepted\"", "\"proposed\"");
    project.write("decisions/proposed.toml", &proposed);
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "hostile"],
    );
    project.source("src/lib.rs", "pub fn changed() {}\n");
    project.source(&format!("src/x{HOSTILE_NAME}.rs"), "pub fn h() {}\n");
    project
}

/// Every text twin shows a character of a graph's text or of a path that
/// a terminal would obey as its code point, on stdout and on stderr; a
/// load that fails on a node file holding one raw shows it so too.
#[cfg(unix)]
#[test]
fn no_text_twin_prints_a_character_a_terminal_obeys() {
    let project = hostile();
    let twins: &[&[&str]] = &[
        &["status"],
        &["status", "--section", "issues"],
        &["status", "--section", "history"],
        &["status", "--section", "lint"],
        &["status", "--section", "anchors"],
        &["status", "--section", "queue"],
        &["status", "--section", "rules"],
        &["status", "--section", "decision", "--name", "hostile"],
        &["status", "--section", "decision", "--name", "proposed"],
        &["check"],
        &["review"],
        &["review", "--section", "files"],
        &["review", "--section", "coverage"],
        &["review", "--section", "interdiff"],
        &["review", "--section", "accepted_changes"],
        &["fmt"],
    ];
    let mut printed = Vec::new();
    for twin in twins {
        let output = project.command().args(*twin).output().unwrap();
        printed.push((twin.join(" "), output));
    }
    let raw_text = format!("component = \"project\"\nchoice = \"{HOSTILE_NAME}\"\n");
    project.write("decisions/raw.toml", &raw_text);
    let output = project.command().arg("status").output().unwrap();
    printed.push(("status of a raw file".to_owned(), output));

    for (twin, output) in &printed {
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        assert_eq!(raw(&out), [], "{twin}:\n{out}");
        assert_eq!(raw(&err), [], "{twin}:\n{err}");
    }
    let (_, status) = &printed[0];
    assert!(status.status.success());
}
