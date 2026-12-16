//! `apply` over MCP and as `trurlic apply`, over the built binary: one
//! batch writes the same bytes through either surface, a batch with one
//! invalid op writes nothing and names that op, and the command reads a
//! file or stdin and prints a line per op or the tool's JSON.

use std::io::Write;
use std::process::Stdio;

use serde_json::{Value, json};

use crate::golden::assert_golden;
use crate::harness::{GraphFiles, McpClient, Project, decision, record};

/// Every op kind, each building on the ones before it.
fn every_op() -> Value {
    json!({ "origin": "task 18", "ops": [
        { "op": "add_component", "name": "auth", "description": "Sign-in" },
        { "op": "add_component", "name": "ledger", "description": "Books" },
        { "op": "add_component", "name": "scratch", "description": "" },
        {
            "op": "record", "name": "sign-tokens", "component": "auth",
            "choice": "Sign tokens with Ed25519",
            "reason": "Verification needs no session store",
            "alternatives": ["HMAC: rejected, a shared secret"],
            "anchors": [{ "file": "src/auth.rs", "symbol": "sign" }],
        },
        {
            "op": "record", "name": "rotate-keys", "component": "auth",
            "choice": "Rotate keys weekly", "reason": "A leaked key expires within a week",
            "alternatives": ["Never rotate: rejected, a leak lasts"],
            "depends_on": ["sign-tokens"], "anchors": [{ "file": "src/rotate.rs" }],
        },
        {
            "op": "record", "name": "old-rotation", "component": "auth",
            "choice": "Rotate keys monthly", "reason": "The first plan of the rotation",
            "alternatives": ["Weekly: rejected, too often"],
            "depends_on": ["sign-tokens"], "anchors": [{ "file": "src/keys.rs" }],
        },
        { "op": "revise", "name": "rotate-keys", "add_alternatives": ["Rotate monthly"] },
        { "op": "merge", "survivor": "rotate-keys", "absorbed": "old-rotation" },
        { "op": "rename", "name": "rotate-keys", "to": "rotate-signing-keys" },
        { "op": "revise_component", "name": "auth", "description": "Sign-in and keys" },
        { "op": "rename_component", "name": "ledger", "to": "billing" },
        {
            "op": "record", "name": "temp", "component": "billing",
            "choice": "A placeholder", "reason": "The next op removes it again",
            "alternatives": ["None"], "anchors": [{ "file": "src" }],
        },
        { "op": "remove", "name": "temp" },
        { "op": "remove_component", "name": "scratch" },
    ]})
}

/// The node files of `files` with each `created` instant blanked: the
/// clock's, which two runs cannot share. `project.toml` names the
/// project's directory and no batch writes it.
fn without_instants(files: GraphFiles) -> GraphFiles {
    files
        .into_iter()
        .filter(|(path, _)| path != "project.toml")
        .map(|(path, text)| {
            let lines: Vec<&str> = text
                .lines()
                .map(|line| {
                    if line.starts_with("created = ") {
                        "created = \"\""
                    } else {
                        line
                    }
                })
                .collect();
            (path, lines.join("\n"))
        })
        .collect()
}

#[test]
fn one_batch_writes_the_same_bytes_over_mcp_and_from_a_file() {
    let over_mcp = Project::init();
    let (mut client, _) = McpClient::connect(&over_mcp);
    let mcp_text = client.call_tool_text("apply", every_op());
    let from_file = Project::init();

    let output = from_file.apply(&every_op(), &["--json"]);

    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{mcp_text}\n")
    );
    let written = over_mcp.graph_files();
    assert_eq!(
        without_instants(written.clone()),
        without_instants(from_file.graph_files())
    );
    assert_eq!(
        written.keys().collect::<Vec<_>>(),
        [
            "components/auth.toml",
            "components/billing.toml",
            "decisions/rotate-signing-keys.toml",
            "decisions/sign-tokens.toml",
            "project.toml",
        ]
    );
    let merged = &written["decisions/rotate-signing-keys.toml"];
    assert!(merged.contains("status = \"proposed\""), "{merged}");
    assert!(merged.contains("origin = \"task 18\""), "{merged}");
    assert!(merged.contains("{ file = \"src/keys.rs\" }"), "{merged}");
    from_file.run_ok(&["check"]);
}

/// Fifty records, the thirty-eighth naming a component that does not
/// exist: neither surface writes a file, and both name that op.
#[test]
fn a_fifty_op_batch_with_one_invalid_op_writes_nothing_and_names_it() {
    let ops: Vec<Value> = (0..50)
        .map(|index| {
            let component = if index == 37 { "nowhere" } else { "project" };
            record(
                &format!("rule-{index}"),
                component,
                &format!("Rule {index}"),
            )
        })
        .collect();
    let batch = json!({ "ops": ops });
    let project = Project::init();
    let before = project.graph_files();

    let (mut client, _) = McpClient::connect(&project);
    let refusal = client.call_tool_refusal("apply", batch.clone());
    let output = project.apply(&batch, &[]);

    assert_eq!(project.graph_files(), before);
    assert_eq!(refusal["kind"], "batch_refused", "{refusal}");
    assert_eq!(refusal["rule"], "component_missing");
    assert_eq!(refusal["field"], "ops[37].component");
    assert_eq!(
        refusal["op"],
        json!({ "index": 37, "op": "record", "name": "rule-37" })
    );
    let message = "ops[37] (record `rule-37`), `component`: names `nowhere`, which is no component";
    assert_eq!(refusal["message"], message);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!("error: {message}\n")
    );

    let valid = batch.to_string().replace("nowhere", "project");
    let applied = client.call_tool_text("apply", serde_json::from_str(&valid).unwrap());
    let applied: Value = serde_json::from_str(&applied).unwrap();
    assert_eq!(applied["ops"].as_array().unwrap().len(), 50);
    assert_eq!(applied["written"], 50);
    assert!(applied.get("truncated").is_none());
}

/// The result is `structuredContent` and the same JSON as text.
#[test]
fn a_result_is_structured_content_and_the_same_json_as_text() {
    let project = Project::init();
    let (mut client, _) = McpClient::connect(&project);
    let batch = json!({ "ops": [
        { "op": "add_component", "name": "auth", "description": "Sign-in" },
    ]});

    let result = client.request("tools/call", json!({ "name": "apply", "arguments": batch }));

    let text = result["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(text).unwrap(),
        result["structuredContent"]
    );
    assert_eq!(
        result["structuredContent"],
        json!({ "ops": [{ "op": "add_component", "name": "auth" }], "written": 1, "removed": 0 })
    );
}

#[test]
fn a_batch_from_stdin_prints_a_line_per_op() {
    let project = Project::init();
    let batch = json!({ "ops": [
        { "op": "add_component", "name": "auth", "description": "Sign-in" },
        {
            "op": "record", "name": "sign", "component": "auth",
            "choice": "Sign tokens", "reason": "Verification needs no store",
            "alternatives": ["HMAC"], "anchors": [{ "file": "src/auth.rs" }],
        },
        {
            "op": "revise", "name": "sign", "choice": "Sign every token",
            "add_alternatives": ["Sign none"],
        },
        { "op": "rename", "name": "sign", "to": "sign-tokens" },
    ]});
    let mut child = project
        .command()
        .args(["apply", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(batch.to_string().as_bytes())
        .unwrap();

    let output = child.wait_with_output().unwrap();

    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "added component `auth`\nrecorded `sign`\nrevised `sign`: choice, alternatives\n\
         renamed `sign` to `sign-tokens`\n2 file(s) written, 0 removed\n"
    );
}

/// A file that holds no batch is refused: a file that is not JSON, JSON
/// that is no object, and an object the spec refuses, with `--json`
/// printing the refusal the tool would return.
#[test]
fn a_file_that_holds_no_batch_is_refused() {
    let project = Project::init();
    let file = project.path().join("batch.json");
    for (text, message) in [
        ("{ops", "a batch is JSON: "),
        ("[]", "a batch is a JSON object of `ops` and `origin`"),
        (
            r#"{"ops": [], "extra": 1}"#,
            "`extra` is not declared by this tool",
        ),
    ] {
        std::fs::write(&file, text).unwrap();
        let stderr = project.run_refused(&["apply", file.to_str().unwrap()]);
        assert!(stderr.starts_with(&format!("error: {message}")), "{stderr}");
    }

    let output = project.apply(&json!({ "ops": "none" }), &["--json"]);
    assert_eq!(output.status.code(), Some(1));
    let refusal: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        refusal,
        json!({ "error": {
            "kind": "invalid_argument", "field": "ops", "message": "`ops` must be an array",
        }})
    );
}

/// `status --json` prints what the tool returns; `origin` narrows the
/// counts to the decisions recorded under it.
#[test]
fn status_on_the_command_line_is_the_tool() {
    let project = Project::init();
    let record = |name: &str| record(name, "project", &format!("Rule {name}"));
    project.apply(
        &json!({ "origin": "first change", "ops": [record("a"), record("b")] }),
        &[],
    );
    project.apply(
        &json!({ "origin": "second change", "ops": [record("c")] }),
        &[],
    );
    let (mut client, _) = McpClient::connect(&project);

    for (flags, arguments) in [
        (vec![], json!({})),
        (
            vec!["--origin", "first change", "--section", "components"],
            json!({ "origin": "first change", "section": "components" }),
        ),
    ] {
        let tool = client.call_tool_text("status", arguments);
        let mut args = vec!["status", "--json"];
        args.extend(flags);
        let command = String::from_utf8(project.run_ok(&args).stdout).unwrap();
        assert_eq!(command, format!("{tool}\n"));
    }
    let narrowed = client.call_tool("status", json!({ "origin": "first change" }));
    assert_eq!(narrowed["counts"]["decisions"], 2, "{narrowed}");
    assert_eq!(narrowed["counts"]["proposed"], 2, "{narrowed}");
    assert_eq!(
        narrowed["components"]["items"],
        json!([{ "name": "project", "decisions": 2, "proposed": 2 }])
    );
    let text = String::from_utf8(project.run_ok(&["status"]).stdout).unwrap();
    assert!(
        text.contains(
            "decisions: 3 (3 project-wide, 3 proposed; 0 with a rule, 0 with a named test, \
             3 on trust)\n"
        ),
        "{text}"
    );
}

/// A record of `name` with `choice` and `reason`, at the built-in bar.
fn worded(name: &str, choice: &str, reason: &str) -> Value {
    json!({
        "op": "record", "name": name, "component": "project", "choice": choice,
        "reason": reason, "alternatives": ["No rule: rejected"],
        "anchors": [{ "file": "src/lib.rs" }],
    })
}

/// The batches of the duplicates test, in order: two unrelated decisions;
/// a record that restates the first; a revise of the second's reason that
/// restates it too; a revise of anchors alone.
fn duplicate_batches() -> [Value; 4] {
    let lock = "Every write takes the exclusive lock";
    let why = "Two writers that race on one file lose an update without the lock.";
    [
        json!({ "ops": [
            worded("lock-writes", lock, why),
            worded("retry", "Retry a failed request with backoff", "A blip passes."),
        ]}),
        json!({ "ops": [worded("writes-lock", lock, "Writers race on one file without it.")] }),
        json!({ "ops": [{ "op": "revise", "name": "retry", "choice": lock, "reason": why }] }),
        json!({ "ops": [{ "op": "revise", "name": "retry", "add_anchors": [{ "file": "src/b.rs" }] }] }),
    ]
}

/// A likely duplicate warns and never refuses, alike over both surfaces:
/// on a recorded decision and on one whose text a revise changed, with its
/// nearest best first, and not on a revise of anchors alone. A terminal
/// gets the warning on stderr, and `status` ranks the pairs under `lint`.
#[test]
fn a_likely_duplicate_warns_over_both_surfaces() {
    let over_mcp = Project::init();
    let (mut client, _) = McpClient::connect(&over_mcp);
    let from_file = Project::init();

    let mut answers = Vec::new();
    for batch in duplicate_batches() {
        let text = client.call_tool_text("apply", batch.clone());
        let output = from_file.apply(&batch, &["--json"]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{text}\n")
        );
        answers.push(serde_json::from_str::<Value>(&text).unwrap());
    }

    assert!(answers[0].get("collisions").is_none(), "{}", answers[0]);
    assert_eq!(
        answers[1]["collisions"]["likely_duplicates"],
        json!([{ "decision": "writes-lock", "nearest": [
            { "decision": "lock-writes", "score": "0.815672" },
        ]}])
    );
    assert_eq!(
        answers[2]["collisions"]["likely_duplicates"],
        json!([{ "decision": "retry", "nearest": [
            { "decision": "lock-writes", "score": "1.000000" },
            { "decision": "writes-lock", "score": "0.820476" },
        ]}])
    );
    assert!(answers[3].get("collisions").is_none(), "{}", answers[3]);

    let terminal = Project::init();
    let [first, second, ..] = duplicate_batches();
    terminal.apply(&first, &[]);
    let output = terminal.apply(&second, &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "warning: `writes-lock` shares `src/lib.rs` with `lock-writes`, `retry`\n\
         warning: `writes-lock` is a likely duplicate of `lock-writes` (0.815672)\n"
    );
    let status = from_file.run_ok(&["status", "--section", "lint"]).stdout;
    let status = String::from_utf8(status).unwrap();
    // Their anchors name files alone: three findings of that kind follow.
    assert!(
        status.contains(
            "lint: 6 (3 likely duplicate pair(s), 0 quality finding(s), 3 decision(s) with \
             only file anchors, 0 anchored at a symbol with no proof)\n  likely duplicates (1.000000): `lock-writes` and `retry`\n  \
             likely duplicates (0.820476): `lock-writes` and `writes-lock`\n  \
             likely duplicates (0.820476): `retry` and `writes-lock`\n"
        ),
        "{status}"
    );
}

const LOCAL_TEST: &str = ".claude/skills/auth/tests.rs";

/// Four accepted decisions, each with a reason of its own: `sign-tokens`
/// on `src/auth.rs::sign`, `rotate-keys` on `src/keys.rs`, `log-access` on
/// `src/log.rs` and `expire-sessions` on `src/session.rs`; git ignores
/// `gen/`, which holds `gen/keys.rs`, and `logs/run.log`, all `logs/`
/// holds. A local exclude rule keeps the test out of other checkouts.
fn accepted_four() -> Project {
    let project = Project::init();
    for (name, choice, reason, anchor) in [
        (
            "sign-tokens",
            "Sign tokens with Ed25519",
            "Verification needs no session store",
            "{ file = \"src/auth.rs\", symbol = \"sign\" }",
        ),
        (
            "rotate-keys",
            "Rotate keys weekly",
            "A leaked key expires within a week",
            "{ file = \"src/keys.rs\" }",
        ),
        (
            "log-access",
            "Log each access to a secret",
            "An audit names who read what",
            "{ file = \"src/log.rs\" }",
        ),
        (
            "expire-sessions",
            "Expire idle sessions after an hour",
            "A stolen cookie dies with the idle hour",
            "{ file = \"src/session.rs\" }",
        ),
    ] {
        let text = format!(
            "component = \"project\"\nchoice = \"{choice}\"\nreason = \"{reason}\"\n\
             alternatives = [\"None: rejected\"]\nstatus = \"accepted\"\n\
             created = \"2025-06-01T10:00:00Z\"\nanchors = [{anchor}]\n"
        );
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.source(".gitignore", "gen/\n*.log\n");
    project.source("gen/keys.rs", "");
    project.source("logs/run.log", "");
    project.source(".git/info/exclude", "/.claude/\n");
    project.source(LOCAL_TEST, "#[test] fn rejects_forgery() {}\n");
    project.run_ok(&["fmt"]);
    project
}

/// A batch on [`accepted_four`] that shares a symbol, names a local test
/// and restates `rotate-keys` on a new set of anchors. The other ops
/// revise, remove and merge accepted decisions.
fn colliding() -> Value {
    json!({ "origin": "token checks", "ops": [
        {
            "op": "record", "name": "verify-tokens", "component": "project",
            "choice": "Verify every token before use", "reason": "A forged token is refused early",
            "alternatives": ["Trust the caller: rejected"],
            "proof": { "test": { "file": LOCAL_TEST, "symbol": "rejects_forgery" } },
            "anchors": [
                { "file": "src/auth.rs", "symbol": "sign" },
                { "file": "src/auth.rs", "symbol": "verify" },
            ],
        },
        { "op": "revise", "name": "sign-tokens", "choice": "Sign tokens with Ed448" },
        {
            "op": "record", "name": "rotate-keys-weekly", "component": "project",
            "choice": "Rotate keys weekly", "reason": "A leaked key expires within a week",
            "alternatives": ["Never rotate: rejected"],
            "anchors": [
                { "file": "src/rotate.rs" }, { "file": "gen/keys.rs" }, { "file": "logs" },
            ],
        },
        { "op": "remove", "name": "log-access" },
        { "op": "merge", "survivor": "sign-tokens", "absorbed": "expire-sessions" },
    ]})
}

/// `apply` lists each kind of collision, over MCP as JSON and from a
/// file as warnings on stderr.
#[test]
fn the_collisions_of_a_batch_match_golden_over_both_surfaces() {
    let over_mcp = accepted_four();
    let (mut client, _) = McpClient::connect(&over_mcp);
    let from_file = accepted_four();

    let answer = client.call_tool("apply", colliding());
    let output = from_file.apply(&colliding(), &[]);

    let collisions = &answer["collisions"];
    let kinds = [
        "accepted_changed",
        "shared_anchors",
        "likely_duplicates",
        "ignored_anchors",
    ];
    for kind in kinds {
        assert!(collisions[kind].is_array(), "{kind}: {answer}");
    }
    let rendered = serde_json::to_string_pretty(&answer).unwrap() + "\n";
    assert_golden("apply_collisions.json", &rendered);
    let rendered = format!(
        "exit status: {:?}\n--- stdout\n{}--- stderr\n{}",
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap()
    );
    assert_golden("apply_collisions.txt", &rendered);
}

#[test]
fn a_local_test_warns_once_per_new_reference_and_never_as_a_shared_anchor() {
    let project = accepted_four();
    let (mut client, _) = McpClient::connect(&project);
    let mut apply = |ops| client.call_tool("apply", json!({ "ops": ops }));
    let test = json!({ "file": LOCAL_TEST, "symbol": "rejects_forgery" });
    let warning = |name: &str| {
        json!([{
            "decision": name, "anchor": format!("{LOCAL_TEST}::rejects_forgery"), "path": "file",
        }])
    };
    let mut both = record("both", "project", "Reject forged tokens");
    both["anchors"] = json!([test]);
    both["proof"] = json!({ "test": test });
    let answer = apply(json!([
        both,
        record("guard", "project", "Check credentials before reading"),
        record("fold", "project", "Validate the signature"),
    ]));
    assert_eq!(answer["collisions"]["ignored_anchors"], warning("both"));

    let answer = apply(json!([
        { "op": "revise", "name": "guard", "proof": { "test": test } },
        { "op": "revise", "name": "fold", "proof": { "test": test } },
        { "op": "merge", "survivor": "guard", "absorbed": "fold" },
        { "op": "rename", "name": "guard", "to": "verify" },
    ]));
    assert_eq!(answer["collisions"]["ignored_anchors"], warning("verify"));
    assert!(
        answer["collisions"].get("shared_anchors").is_none(),
        "{answer}"
    );

    let answer = apply(json!([
        { "op": "remove_proof", "name": "verify" },
        { "op": "rename", "name": "verify", "to": "verify-tokens" },
        { "op": "revise", "name": "verify-tokens", "proof": { "test": test } },
    ]));
    assert!(
        answer["collisions"].get("ignored_anchors").is_none(),
        "{answer}"
    );
}

fn input_schema<'a>(listed: &'a Value, name: &str) -> &'a Value {
    let tool = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == name)
        .unwrap();
    &tool["inputSchema"]
}

#[test]
fn apply_schema_prints_the_tool_s_input_schema_without_a_graph() {
    let project = Project::without_store();
    let (mut client, _) = McpClient::connect(&project);
    let listed = client.request("tools/list", json!({}));

    let output = project.run_ok(&["apply", "--schema"]);

    let schema: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(&schema, input_schema(&listed, "apply"));
}

/// `--section` takes exactly the sections the tool's schema lists: each
/// one prints what the call returns, and any other is refused naming them.
#[test]
fn the_section_flag_takes_the_tools_sections() {
    let project = Project::init();
    let (mut client, _) = McpClient::connect(&project);
    let listed = client.request("tools/list", json!({}));
    let schema = input_schema(&listed, "status");
    let sections: Vec<&str> = schema["properties"]["section"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|section| section.as_str().unwrap())
        .collect();

    project.write("decisions/rule.toml", &decision("project", "Rule", ""));
    for &section in &sections {
        // The `decision` section shows the one decision `name` names.
        let (arguments, flags) = match section {
            "decision" => (
                json!({ "section": section, "name": "rule" }),
                vec!["--name", "rule"],
            ),
            _ => (json!({ "section": section }), Vec::new()),
        };
        let tool = client.call_tool_text("status", arguments);
        let output =
            project.run_ok(&[&["status", "--json", "--section", section][..], &flags].concat());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{tool}\n")
        );
    }
    let refused = project
        .command()
        .args(["status", "--section", "everything"])
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    let stderr = String::from_utf8(refused.stderr).unwrap();
    let possible = format!("[possible values: {}]", sections.join(", "));
    assert!(stderr.contains(&possible), "{stderr}");
}

/// `[quality]` of project.toml holds both surfaces alike: a refusal names
/// the rule, the field and the measure; a `warn` pattern writes and warns,
/// in `warnings` over MCP and on stderr for a terminal; `status` counts the
/// rules; a pattern that does not compile fails `check` and every write,
/// while `status`, a read, still answers.
#[test]
fn the_quality_table_holds_both_surfaces_alike() {
    let project = Project::init();
    let header = project.read("project.toml");
    let table = "[quality]\nreason_words = { max = 5 }\nrequire_origin = true\n\n\
                 [[quality.patterns]]\npattern = 'zz'\nfields = [\"choice\"]\nlevel = \"warn\"\n\
                 message = \"No zz.\"\n";
    project.write("project.toml", &format!("{header}\n{table}"));
    let mut long = record("long", "project", "A rule");
    long["reason"] = json!("one two three four five six");
    let long = json!({ "origin": "first change", "ops": [long] });
    let (mut client, _) = McpClient::connect(&project);

    let refusal = client.call_tool_refusal("apply", long.clone());
    let output = project.apply(&long, &[]);

    let message = "ops[0] (record `long`), `reason`: 6 words, over the maximum of 5 \
                   (`[quality] reason_words.max`)";
    assert_eq!(
        (&refusal["rule"], &refusal["field"], &refusal["message"]),
        (
            &json!("reason_words_max"),
            &json!("ops[0].reason"),
            &json!(message)
        )
    );
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!("error: {message}\n")
    );
    let unnamed = client.call_tool_refusal(
        "apply",
        json!({ "ops": [record("plain", "project", "A rule")] }),
    );
    assert_eq!(
        (&unnamed["rule"], &unnamed["field"]),
        (&json!("origin_required"), &json!("origin"))
    );

    let warned = |name: &str| json!({ "origin": "first change", "ops": [record(name, "project", "Rule zz")] });
    let result = client.call_tool("apply", warned("zz-one"));
    assert_eq!(
        (&result["warnings"], &result["patterns"]),
        (
            &json!([{ "field": "ops[0].choice", "rule": "pattern", "pattern": 0, "at": 5 }]),
            &json!([{ "index": 0, "message": "No zz." }])
        )
    );
    let output = project.apply(&warned("zz-two"), &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "warning: record `zz-two`, `ops[0].choice`: matches `[quality] patterns[0]` at \
         byte 5: No zz.\n\
         warning: `zz-two` shares `src/lib.rs` with `zz-one`\n\
         warning: `zz-two` is a likely duplicate of `zz-one` (1.000000)\n"
    );
    let status = String::from_utf8(project.run_ok(&["status"]).stdout).unwrap();
    assert!(
        status
            .contains("quality: 2 limit(s), 0 refusing pattern(s) and 1 warning(s) in [quality]\n"),
        "{status}"
    );

    let broken = table.replace("'zz'", "'(zz'");
    project.write("project.toml", &format!("{header}\n{broken}"));
    let stderr = project.run_refused(&["check"]);
    assert!(
        stderr.contains("project.toml: `[quality] patterns[0].pattern` does not compile"),
        "{stderr}"
    );
    project.run_ok(&["status"]);
    let refusal = client.call_tool_refusal("apply", warned("zz-three"));
    assert_eq!(refusal["kind"], "store_error", "{refusal}");
}

/// A batch whose `[quality]` patterns would read more bytes than one
/// batch may is refused alike over both surfaces, at the op where the sum
/// passes the bound, and writes nothing. Each op adds an alternative to a
/// decision that holds hundreds of them, written by hand, and the most
/// patterns read every alternative of it.
#[test]
fn a_batch_past_the_pattern_work_is_refused_alike_over_both_surfaces() {
    let project = Project::init();
    let header = project.read("project.toml");
    let wide = "\n[[quality.patterns]]\npattern = 'zz'\nfields = [\"alternatives\"]\n\
                level = \"warn\"\nmessage = \"Wide.\"\n";
    project.write(
        "project.toml",
        &format!("{header}\n[quality]\n{}", wide.repeat(32)),
    );
    let alternatives: Vec<String> = (0..900).map(|n| format!("{n:x<1000}")).collect();
    let extra = format!("alternatives = {alternatives:?}\n");
    project.write(
        "decisions/wide.toml",
        &decision("project", "A rule", &extra),
    );
    let ops: Vec<Value> = (0..12)
        .map(|index| json!({ "op": "revise", "name": "wide", "add_alternatives": [format!("Way {index}")] }))
        .collect();
    let batch = json!({ "origin": "first change", "ops": ops });
    let before = project.graph_files();
    let (mut client, _) = McpClient::connect(&project);

    let refusal = client.call_tool_refusal("apply", batch.clone());
    let output = project.apply(&batch, &[]);

    assert_eq!(
        (&refusal["kind"], &refusal["rule"]),
        (&json!("batch_refused"), &json!("pattern_work")),
        "{refusal}"
    );
    let at = refusal["op"]["index"].as_u64().unwrap();
    assert!((1..12).contains(&at), "{refusal}");
    let message = refusal["message"].as_str().unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!("error: {message}\n")
    );
    assert_eq!(project.graph_files(), before);
}

/// Every refusal of a twin is the tool's refusal JSON on stdout under
/// `--json`, a failed discovery's included, as the MCP call answers it.
#[test]
fn a_twin_refuses_a_store_it_cannot_find_as_the_call_does() {
    let batch = json!({ "ops": [{ "op": "remove", "name": "gone" }] });
    /// What makes the project's directory hold no store it can read.
    type Breaks = fn(&Project);
    let cases: &[(&str, Breaks, &str)] = &[
        ("no store", |_| {}, "no_project"),
        #[cfg(unix)]
        (
            "dangling symlink",
            |project| std::os::unix::fs::symlink("gone", project.graph()).unwrap(),
            "store_error",
        ),
        (
            ".trurlic a file",
            |project| std::fs::write(project.graph(), "").unwrap(),
            "store_error",
        ),
        (
            "old format",
            |project| {
                std::fs::create_dir_all(project.graph()).unwrap();
                project.write("project.toml", "version = \"0.3.0\"\nname = \"old\"\n");
            },
            "unsupported_format",
        ),
    ];
    for &(case, make, kind) in cases {
        let project = Project::without_store();
        make(&project);
        let (mut client, _) = McpClient::connect(&project);
        let file = project.path().join("batch.json");
        std::fs::write(&file, batch.to_string()).unwrap();
        for (tool, arguments, args) in [
            ("status", json!({}), vec!["status", "--json"]),
            (
                "apply",
                batch.clone(),
                vec!["apply", file.to_str().unwrap(), "--json"],
            ),
        ] {
            let call = client.call_tool_refusal(tool, arguments);
            let output = project.command().args(&args).output().unwrap();
            assert_eq!(output.status.code(), Some(1), "{case}: {output:?}");
            let refusal: Value = serde_json::from_slice(&output.stdout)
                .unwrap_or_else(|e| panic!("{case}: {tool}: {e}: {output:?}"));
            assert_eq!(refusal, json!({ "error": call }), "{case}: {tool}");
            assert_eq!(refusal["error"]["kind"], kind, "{case}: {tool}");
        }
    }
}

/// A batch file that cannot be read holds no batch: the refusal is the
/// document's, the kind a batch over its size gets.
#[test]
fn a_batch_file_that_cannot_be_read_is_a_bad_document() {
    let project = Project::init();
    for missing in ["absent.json", "."] {
        let output = project
            .command()
            .args(["apply", missing, "--json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let refusal: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(refusal["error"]["kind"], "invalid_argument", "{refusal}");
        let message = refusal["error"]["message"].as_str().unwrap();
        assert!(
            message.starts_with(&format!("{missing}: cannot read the batch")),
            "{message}"
        );
    }
}

/// A record of decision `name` holding `rule`, the proof's `rule` table.
fn ruled_record(name: &str, rule: Value) -> Value {
    let mut op = record(name, "project", &format!("Rule {name}"));
    op["proof"] = json!({ "rule": rule });
    op
}

/// The refusal of a batch of one record holding `rule`, over MCP, and
/// whether the graph is as it was.
fn rule_refusal(rule: Value) -> (Value, bool) {
    let project = Project::init();
    let before = project.graph_files();
    let (mut client, _) = McpClient::connect(&project);
    let batch = json!({ "ops": [ruled_record("r", rule)] });
    let refusal = client.call_tool_refusal("apply", batch);
    (refusal, project.graph_files() == before)
}

/// A rule's list out of the schema's bounds, empty `nodes` or past fifty
/// entries, is refused as an argument at the list, writing nothing.
#[test]
fn a_rule_list_out_of_its_bounds_is_an_invalid_argument() {
    let many: Vec<String> = (0..51).map(|n| format!("src/m{n}.rs")).collect();
    for nodes in [json!([]), json!(many)] {
        let (refusal, unchanged) = rule_refusal(json!({ "nodes": nodes }));

        assert!(unchanged);
        assert_eq!(
            [&refusal["kind"], &refusal["field"]],
            ["invalid_argument", "ops[0].proof.rule.nodes"],
            "{refusal}"
        );
    }
}

/// An entry out of the path grammar, or one an ordered `nodes` states
/// twice, refuses the batch as `invalid_proof`, writing nothing.
#[test]
fn a_rule_entry_out_of_the_path_grammar_or_repeated_in_order_is_an_invalid_proof() {
    let repeated = json!({ "nodes": ["src", "src"], "ordered": true });
    for rule in [json!({ "nodes": ["../src"] }), repeated] {
        let (refusal, unchanged) = rule_refusal(rule);

        assert!(unchanged);
        let fields = [&refusal["kind"], &refusal["rule"], &refusal["field"]];
        assert_eq!(
            fields,
            ["batch_refused", "invalid_proof", "ops[0].proof"],
            "{refusal}"
        );
    }
}

/// `remove_proof` on an accepted decision proposes it again, the accepted
/// proof kept in its accepted text; a merge that would drop the proof
/// governing the absorbed decision is refused as `drops_proof`.
#[test]
fn remove_proof_proposes_an_accepted_decision_again_and_a_merge_cannot_drop_a_proof() {
    let project = Project::init();
    let rule = "\n[proof.rule]\nnodes = [\"src\"]\n";
    let extra = format!("alternatives = [\"None\"]\nanchors = [{{ file = \"src\" }}]\n{rule}");
    project.write("decisions/held.toml", &decision("project", "Held", &extra));
    let plain = json!({ "op": "record", "name": "plain", "component": "project",
        "choice": "Plain", "reason": "A decision no proof holds",
        "alternatives": ["None"], "anchors": [{ "file": "src" }] });
    let (mut client, _) = McpClient::connect(&project);
    client.call_tool("apply", json!({ "origin": "o", "ops": [plain] }));

    let merge = json!({ "op": "merge", "survivor": "plain", "absorbed": "held" });
    let refusal = client.call_tool_refusal("apply", json!({ "ops": [merge] }));
    let removed = json!({ "op": "remove_proof", "name": "held" });
    client.call_tool("apply", json!({ "origin": "o", "ops": [removed] }));

    assert_eq!(
        [&refusal["kind"], &refusal["rule"]],
        ["batch_refused", "drops_proof"]
    );
    let held = project.read("decisions/held.toml");
    assert!(held.contains("status = \"proposed\""), "{held}");
    assert!(
        held.ends_with("\n[accepted_text.proof.rule]\nnodes = [\n    \"src\",\n]\n"),
        "{held}"
    );
}
