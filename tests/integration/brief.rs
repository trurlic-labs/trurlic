//! `brief` through the binary: both selectors at both depths against their
//! goldens, the CLI twin printing what the MCP call returns, and a path
//! that is on no disk getting the decisions of its directories.

use serde_json::{Value, json};

use crate::golden::assert_golden;
use crate::harness::{McpClient, Project, git, trurlic_ok};

/// The file of the decision `name` of `component`, `status`, with the
/// lines after its keys.
fn decision(name: &str, component: &str, status: &str, extra: &str) -> String {
    format!(
        "component = \"{component}\"\nchoice = \"The choice of {name}\"\n\
         reason = \"Why {name} holds\"\nalternatives = [\"Nothing: rejected\"]\n\
         status = \"{status}\"\norigin = \"the change of {name}\"\n\
         created = \"2026-01-01T00:00:00Z\"\n{extra}"
    )
}

/// The text the owner accepted beside a proposed revision.
const ACCEPTED: &str = "[accepted_text]\nchoice = \"The accepted choice\"\n\
                        reason = \"Why the owner accepted it\"\n\
                        alternatives = [\"Nothing: rejected\"]\n";

/// A graph whose decisions are each reached from `src/store/load.rs` by
/// one rule of the order or carry one label: `rule` and `pending` ask
/// first, `pending` with a revision the owner has not answered; `symbol`,
/// which a rule holds, asks first too and reaches a symbol of the file;
/// `file`, which a test not yet written holds, reaches the file,
/// proposed, `dir` its directory, a revision of an accepted decision;
/// `elsewhere` reaches another file.
fn project() -> Project {
    let project = Project::init();
    project.write("components/store.toml", "description = \"The store\"\n");
    let decisions = [
        (
            "rule",
            "project",
            "accepted",
            "anchors = [{ file = \"src\" }]\n",
        ),
        (
            "pending",
            "project",
            "proposed",
            &format!("anchors = [{{ file = \"src/store\" }}]\n{ACCEPTED}"),
        ),
        (
            "symbol",
            "store",
            "accepted",
            "anchors = [{ file = \"src/store/load.rs\", symbol = \"load\" }]\n\
             proof = { rule = { nodes = [\"src/store\"], names_only = [\"src/lib.rs\"] } }\n",
        ),
        (
            "file",
            "store",
            "proposed",
            "anchors = [{ file = \"src/store/load.rs\" }]\n\
             proof = { test = { file = \"tests/load.rs\", symbol = \"loads\" } }\n",
        ),
        (
            "dir",
            "store",
            "proposed",
            &format!("anchors = [{{ file = \"src/store\" }}]\n{ACCEPTED}"),
        ),
        (
            "elsewhere",
            "store",
            "accepted",
            "anchors = [{ file = \"src/mcp/mod.rs\" }]\n",
        ),
    ];
    for (name, component, status, extra) in decisions {
        let text = decision(name, component, status, extra);
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    project
}

/// What `trurlic brief --json` prints for `args`, read back.
fn brief(project: &Project, args: &[&str]) -> Value {
    let text = trurlic_ok(project.path(), &[&["brief", "--json"], args].concat());
    serde_json::from_str(&text).unwrap()
}

/// The names a brief lists, in its order.
fn names(page: &Value) -> Vec<&str> {
    let decisions = page["decisions"].as_array().unwrap();
    decisions
        .iter()
        .map(|decision| decision["decision"].as_str().unwrap())
        .collect()
}

#[test]
fn a_brief_of_files_and_of_a_component_at_both_depths_matches_golden() {
    let project = project();
    let briefs = [
        brief(&project, &["src/store/load.rs"]),
        brief(&project, &["src/store/load.rs", "--depth", "full"]),
        brief(&project, &["--component", "store"]),
        brief(&project, &["--component", "project", "--depth", "full"]),
    ];

    assert_eq!(
        names(&briefs[0]),
        ["symbol", "pending", "rule", "file", "dir"]
    );
    assert_eq!(names(&briefs[2]), ["symbol", "dir", "elsewhere", "file"]);
    let rendered = serde_json::to_string_pretty(&briefs).unwrap() + "\n";
    assert_golden("brief.json", &rendered);
}

/// The CLI twin prints the text the MCP call returns.
#[test]
fn the_cli_twin_prints_what_the_tool_returns() {
    let project = project();
    let (mut client, _) = McpClient::connect(&project);

    let arguments = json!({ "files": ["src/store/load.rs"], "depth": "full" });
    let text = client.call_tool_text("brief", arguments);
    let printed = trurlic_ok(
        project.path(),
        &["brief", "--json", "src/store/load.rs", "--depth", "full"],
    );

    assert_eq!(printed.trim_end(), text);
}

/// The twin reads a path from the working directory, and an absolute one
/// under the code root from the root, as git reads a path: from
/// `src/store`, `load.rs`, `../store/load.rs` and the absolute path are
/// each a brief of `src/store/load.rs`.
#[test]
fn the_twin_reads_a_path_from_the_working_directory() {
    let project = project();
    project.source("src/store/load.rs", "pub fn load() {}\n");
    let expected = brief(&project, &["src/store/load.rs"]);
    let absolute = project.path().join("src/store/load.rs");
    let subdirectory = project.path().join("src/store");

    for path in ["load.rs", "../store/load.rs", absolute.to_str().unwrap()] {
        let printed = trurlic_ok(&subdirectory, &["brief", "--json", path]);

        let page: Value = serde_json::from_str(&printed).unwrap();
        assert_eq!(page, expected, "{path}");
    }
}

/// The tool, which has no working directory, reads an absolute path under
/// the code root as the path below the root.
#[test]
fn the_tool_reads_an_absolute_path_under_the_code_root_from_the_root() {
    let project = project();
    let (mut client, _) = McpClient::connect(&project);
    let absolute = project.path().join("src/store/load.rs");

    let text = client.call_tool_text("brief", json!({ "files": [absolute] }));

    let page: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(page, brief(&project, &["src/store/load.rs"]));
}

/// A path outside the code root is refused, naming the root.
#[test]
fn a_path_outside_the_code_root_is_refused_naming_the_root() {
    let project = project();

    let refused = project.run_refused(&["brief", "--json", "../elsewhere.rs"]);

    assert!(refused.contains("outside the code root"), "{refused}");
}

/// A file not yet written, in a directory not yet made, gets the
/// decisions anchored at the directories above it.
#[test]
fn a_path_on_no_disk_gets_the_decisions_of_its_directories() {
    let project = project();
    let path = "src/store/new/file.rs";
    assert!(!project.path().join("src/store").exists());

    let page = brief(&project, &[path]);

    assert_eq!(names(&page), ["pending", "rule", "dir"]);
    let reached: Vec<&Value> = page["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|decision| &decision["matched"]["path"])
        .collect();
    assert_eq!(reached, [path, path, path]);
}

/// Under a code root whose path is not UTF-8 the twin reads a path from
/// the working directory as under any other root.
#[cfg(unix)]
#[test]
fn the_twin_reads_a_path_under_a_code_root_not_in_utf_8() {
    use std::os::unix::ffi::OsStrExt;

    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join(std::ffi::OsStr::from_bytes(b"nu\xff8"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/a.rs"), "").unwrap();
    git(&root, &["init", "--quiet", "--initial-branch=main"]);
    trurlic_ok(&root, &["init", "--placement", "tracked"]);
    let text = decision(
        "on-a",
        "project",
        "accepted",
        "anchors = [{ file = \"src/a.rs\" }]\n",
    );
    std::fs::write(root.join(".trurlic/decisions/on-a.toml"), text).unwrap();

    for (dir, path) in [(root.clone(), "src/a.rs"), (root.join("src"), "a.rs")] {
        let printed = trurlic_ok(&dir, &["brief", path]);

        let page: Value = serde_json::from_str(&printed).unwrap();
        assert_eq!(names(&page), ["on-a"], "{path}");
    }
}

/// A path not in UTF-8, which no anchor holds, is refused naming it.
#[cfg(unix)]
#[test]
fn a_path_not_in_utf_8_is_refused_naming_it() {
    use std::os::unix::ffi::OsStrExt;

    let project = project();
    let path = std::ffi::OsStr::from_bytes(b"src/\xff.rs");

    let output = project.command().arg("brief").arg(path).output().unwrap();

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("`src/\u{fffd}.rs` names a path not in UTF-8"),
        "{stderr}"
    );
}
