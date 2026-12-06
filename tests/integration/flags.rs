//! The tool twins on the command line speak in their own flags: a refusal
//! names the flag or the argument the command took, never the tool's JSON
//! argument, and `accept` takes its names or `--origin`, one of them.

use serde_json::json;

use crate::golden::assert_golden;
use crate::harness::{McpClient, Project, anchored, git, trurlic, trurlic_ok};

/// A committed project with one accepted decision on `src/lib.rs`.
fn project() -> Project {
    let project = Project::init();
    project.source("src/lib.rs", "pub fn f() {}\n");
    anchored(&project, "on-lib", &["src/lib.rs"], "accepted");
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "work"],
    );
    project
}

/// Each refusal of a twin, the flag or argument its line names, and
/// what it must not name: the tool's spelling of the same argument.
const REFUSALS: &[(&[&str], &str, &str)] = &[
    (&["brief", "src\\lib.rs"], "`src\\lib.rs`", "files[0]"),
    (&["brief"], "`<FILES>`", "`files`"),
    (
        &["brief", "--component", "nope"],
        "`--component`",
        "`component`",
    ),
    (
        &["brief", "src", "--from-position", "9"],
        "`--from-position`",
        "from_position",
    ),
    (
        &["status", "--section", "decision"],
        "`--section decision`",
        "section:",
    ),
    // A value spelled as an argument's name stays the value.
    (
        &["status", "--section", "decision", "--name", "section"],
        "`section`",
        "`--section`",
    ),
    (
        &["review", "--range", "HEAD..HEAD..HEAD"],
        "`--range`",
        "`range`",
    ),
    (&["review", "--section", "hunks"], "`--path`", "`path`"),
    (&["review", "--since", "HEAD"], "`--since`", "`since`"),
    (&["map", "--frame", "src"], "`--frame`", "`file`"),
    (&["map", "nowhere"], "`<NODE>`", "`node`"),
    (&["map", "--search", ""], "`--search`", "`query`"),
    (
        &["check", "--decision", "nope"],
        "`--decision`",
        "`decision`",
    ),
    (&["accept", "nope"], "`<NAMES>`", "`names`"),
    (&["accept", "on-lib", "on-lib"], "`<NAMES>`", "`names`"),
    (&["accept", "--origin", "nothing"], "`--origin`", "`origin`"),
    // A revision that names no commit is a value, whatever flag shares its
    // name.
    (
        &["review", "--range", "origin..HEAD"],
        "`--range`: `origin`",
        "`--origin`",
    ),
    (
        &["review", "--range", "HEAD..staged"],
        "`--range`: `staged`",
        "`--staged`",
    ),
    (
        &["review", "--range", "base..HEAD"],
        "`--range`: `base`",
        "`--base`",
    ),
    // A value typed equal to the name of the argument at fault leaves the
    // line led by that argument.
    (
        &["map", "--decisions", "node"],
        "`<NODE>`: `node`",
        "error: `node`",
    ),
    (
        &["review", "--section", "hunks", "path"],
        "`--path` names",
        "error: `path`",
    ),
    (&["status", "--from", "x"], "`--from` reads on", "`from`"),
];

/// Each refusal's line names the command's flag, not the tool's argument,
/// and every line is pinned.
#[test]
fn a_twin_s_refusal_names_its_flag() {
    let project = project();
    let mut pinned = String::new();

    for &(args, flag, tool) in REFUSALS {
        let output = trurlic(project.path()).args(args).output().unwrap();

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(flag), "{args:?}: {stderr}");
        assert!(!stderr.contains(tool), "{args:?}: {stderr}");
        pinned.push_str(&format!("$ trurlic {}\n{stderr}", args.join(" ")));
    }
    assert_golden("flags.txt", &pinned);
}

/// `trurlic accept` with neither names nor `--origin` is a usage error
/// that names both.
#[test]
fn accept_without_names_or_origin_names_both() {
    let project = project();

    let output = trurlic(project.path()).arg("accept").output().unwrap();

    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("<NAMES|--origin <ORIGIN>>"), "{stderr}");
}

/// Names under which nothing waits are refused as an origin under which
/// nothing waits is, by the tool on every surface.
#[test]
fn names_under_which_nothing_waits_are_refused_as_an_origin_is() {
    let project = project();
    let (mut client, _) = McpClient::connect(&project);

    for arguments in [
        json!({ "names": ["nope", "on-lib"] }),
        json!({ "origin": "x" }),
    ] {
        let refusal = client.call_tool_refusal("accept", arguments.clone());

        assert_eq!(refusal["kind"], "invalid_argument", "{arguments}");
    }
}

/// Arguments that hold neither selector of `accept` are refused naming no
/// field, where the field was named `""`.
#[test]
fn arguments_with_neither_selector_are_refused_naming_no_field() {
    let project = project();
    let (mut client, _) = McpClient::connect(&project);

    let refusal = client.call_tool_refusal("accept", json!({}));

    assert_eq!(refusal.get("field"), None, "{refusal}");
    let message = refusal["message"].as_str().unwrap();
    assert!(message.starts_with("the arguments must hold"), "{message}");
}

/// JSON is the one form of `brief`, `map` and `check --decision`, printed
/// with `--json` or without it.
#[test]
fn json_is_the_default_of_brief_map_and_check_decision() {
    let project = project();

    for args in [
        &["brief", "src/lib.rs"][..],
        &["map"],
        &["check", "--decision", "on-lib"],
    ] {
        let with = trurlic_ok(project.path(), &[args, &["--json"]].concat());

        assert_eq!(trurlic_ok(project.path(), args), with, "{args:?}");
    }
}
