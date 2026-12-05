//! `accept` on its two surfaces that ask the owner: a form an MCP client
//! fills in (elicitation), and `trurlic accept` on a terminal, which a
//! pseudo-terminal opened by `script` stands in for.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

use crate::harness::{McpClient, Project, accept_through_form, graph_log, record};

/// `names` recorded in `auth` under the origin `change`.
fn proposed(project: &Project, names: &[String]) {
    let mut ops = vec![json!({ "op": "add_component", "name": "auth", "description": "Sign-in" })];
    ops.extend(
        names
            .iter()
            .map(|name| record(name, "auth", "A local choice")),
    );
    let applied = project.apply(&json!({ "origin": "change", "ops": ops }), &[]);
    assert!(applied.status.success(), "{applied:?}");
}

fn names(count: usize) -> Vec<String> {
    (1..=count).map(|n| format!("local-{n:02}")).collect()
}

/// A client that declares form elicitation is sent the form, and the
/// owner's accept is written as accepted through it.
#[test]
fn an_eliciting_client_puts_the_form_and_the_answer_accepts() {
    let project = Project::shared();
    proposed(&project, &names(1));
    let (mut client, _) = McpClient::connect_declaring(&project, &[], json!({ "elicitation": {} }));

    let call = client.next_id();
    client.send(&json!({
        "jsonrpc": "2.0", "id": call, "method": "tools/call",
        "params": { "name": "accept", "arguments": { "names": ["local-01"] } },
    }));
    let request = client.receive();
    assert_eq!(request["method"], "elicitation/create", "{request}");
    let message = request["params"]["message"].as_str().unwrap();
    assert!(message.starts_with("`local-01` is proposed"), "{message}");
    let answer = &request["params"]["requestedSchema"]["properties"]["answer"];
    assert_eq!(answer["default"], "accept", "{request}");
    client.send(&json!({
        "jsonrpc": "2.0", "id": request["id"],
        "result": { "action": "accept", "content": { "answer": "accept" } },
    }));

    let response = client.receive();
    assert_eq!(response["id"], call, "{response}");
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    let result: Value = serde_json::from_str(text).unwrap();
    let accepted = json!([{ "decision": "local-01", "outcome": "accepted" }]);
    assert_eq!(result["answered"], accepted, "{result}");
    let file = project.read("decisions/local-01.toml");
    assert!(file.contains("accepted_via = \"elicitation\""), "{file}");
}

/// A client that declares no elicitation gets a refusal that names the
/// terminal command, and nothing is written.
#[test]
fn a_client_without_elicitation_is_refused_and_told_of_trurlic_accept() {
    let project = Project::shared();
    proposed(&project, &names(1));
    let before = project.graph_files();
    let (mut client, _) = McpClient::connect(&project);

    let refusal = client.call_tool_refusal("accept", json!({ "names": ["local-01"] }));

    assert_eq!(refusal["kind"], "cannot_ask", "{refusal}");
    let message = refusal["message"].as_str().unwrap();
    assert!(message.contains("`trurlic accept`"), "{message}");
    assert_eq!(project.graph_files(), before);
}

/// With no terminal on stdin and stdout, `trurlic accept` asks nothing
/// and is refused: an agent's shell cannot answer for the owner.
#[test]
fn without_a_terminal_trurlic_accept_is_refused_and_writes_nothing() {
    let project = Project::shared();
    proposed(&project, &names(1));
    let before = project.graph_files();

    let refused = project.run_refused(&["accept", "--origin", "change"]);

    assert!(refused.contains("not both a terminal"), "{refused}");
    assert_eq!(project.graph_files(), before);
}

/// Thirty local proposals of one origin, put on a terminal as one form
/// that marks each held by nothing, accepted by one answer in one commit.
#[cfg(unix)]
#[test]
fn thirty_local_proposals_are_accepted_by_one_answer_on_a_terminal() {
    let project = Project::shared();
    proposed(&project, &names(30));
    let before = graph_log(&project.graph()).len();

    let output = on_a_terminal(&project, "accept --origin change", b"1\n");

    let shown = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{shown}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(shown.contains("30 proposed decisions"), "{shown}");
    let marked = shown.lines().filter(|line| line.contains("[on trust]"));
    assert_eq!(marked.count(), 30, "{shown}");
    assert!(shown.contains("1) Accept all 30 (recommended)"), "{shown}");
    for name in names(30) {
        let file = project.read(&format!("decisions/{name}.toml"));
        assert!(file.contains("accepted_via = \"cli\""), "{name}: {file}");
    }
    assert_eq!(graph_log(&project.graph()).len(), before + 1);
}

/// A revision whose proof names the test that replaced the one its
/// accepted proof names fails `check` on the accepted proof until the
/// owner accepts it: the accept writes it, and `check` passes.
#[test]
fn a_revision_that_replaces_a_proof_whose_test_is_gone_is_accepted_and_check_passes() {
    let project = Project::shared();
    let proof = |symbol: &str| json!({ "test": { "file": "tests/t.rs", "symbol": symbol } });
    project.source("tests/t.rs", "#[test]\nfn proves() {}\n");
    let mut op = record("proved", "project", "A proved choice");
    op["proof"] = proof("proves");
    let applied = project.apply(&json!({ "origin": "change", "ops": [op] }), &[]);
    assert!(applied.status.success(), "{applied:?}");
    accept_through_form(&project, &["proved"]);
    project.source("tests/t.rs", "#[test]\nfn replaced() {}\n");
    let revise = json!({ "op": "revise", "name": "proved", "proof": proof("replaced") });
    let applied = project.apply(&json!({ "origin": "test replaced", "ops": [revise] }), &[]);
    assert!(applied.status.success(), "{applied:?}");
    let stale = project.run_refused(&["check"]);
    assert!(
        stale.contains("proof `tests/t.rs::proves` of `proved` is stale"),
        "{stale}"
    );

    accept_through_form(&project, &["proved"]);

    let file = project.read("decisions/proved.toml");
    assert!(file.contains("status = \"accepted\""), "{file}");
    project.run_ok(&["check"]);
}

/// `trurlic <args>` in `project` on a pseudo-terminal that `script`
/// opens, `input` typed at it.
#[cfg(unix)]
fn on_a_terminal(project: &Project, args: &str, input: &[u8]) -> Output {
    let command = format!("{} {args}", env!("CARGO_BIN_EXE_trurlic"));
    let mut script = Command::new("script")
        .args(["-qec", &command, "/dev/null"])
        .current_dir(project.path())
        .env_remove("TRURLIC_FAILPOINT")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    script.stdin.take().unwrap().write_all(input).unwrap();
    script.wait_with_output().unwrap()
}
