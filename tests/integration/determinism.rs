//! A read tool answers with the same bytes in every process. Each process
//! has its own thread pool, scheduling and allocator state, so an answer
//! that depended on the order the parallel load met the files would show
//! up as two answers.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::harness::{McpClient, Project, decision};

/// The hub whose decisions depend on every other component's.
const HUB: &str = "auth";
const OTHERS: [&str; 6] = ["audit", "billing", "gateway", "mail", "search", "storage"];

/// Two decisions per component, both anchored in the component's source
/// file, the second depending on the first, and the hub's second on the
/// first of every other component, so a brief of several files spans
/// several components. The first also anchors `sign`,
/// a method named alone, which ten files define, a weak anchor; the
/// second, proposed, also
/// anchors a function its file does not define yet, an unresolved anchor.
fn build_graph(project: &Project) {
    for n in 0..3 {
        project.source(&format!("src/extra{n}.rs"), "pub fn sign() {}\n");
    }
    for component in std::iter::once(&HUB).chain(&OTHERS) {
        project.write(
            &format!("components/{component}.toml"),
            "description = \"\"\n",
        );
    }
    for component in std::iter::once(&HUB).chain(&OTHERS) {
        let signer = "pub struct Signer;\nimpl Signer { pub fn sign(&self) {} }\n";
        project.source(&format!("src/{component}.rs"), signer);
        let anchor = format!(
            "anchors = [{{ file = \"src/{component}.rs\" }}, \
             {{ file = \"src/{component}.rs\", symbol = \"sign\" }}]\n"
        );
        project.write(
            &format!("decisions/{component}-sign.toml"),
            &decision(
                component,
                &format!("{component}: sign every request"),
                &anchor,
            ),
        );
        let unresolved = format!(
            "anchors = [{{ file = \"src/{component}.rs\" }}, \
             {{ file = \"src/{component}.rs\", symbol = \"retry\" }}]\n"
        );
        let mut depends_on = vec![format!("\"{component}-sign\"")];
        if *component == HUB {
            depends_on.extend(OTHERS.iter().map(|other| format!("\"{other}-sign\"")));
        }
        let extra = format!(
            "{unresolved}depends_on = [{}]\nstatus = \"proposed\"\n",
            depends_on.join(", ")
        );
        let retry = decision(
            component,
            &format!("{component}: retry with backoff"),
            &extra,
        )
        .replace("status = \"accepted\"\n", "");
        project.write(&format!("decisions/{component}-retry.toml"), &retry);
    }
    project.write(
        "decisions/rule.toml",
        &decision("project", "Every call is bounded", ""),
    );
}

/// One call per read tool and argument shape that reaches a different
/// assembly path.
fn read_calls() -> Vec<(&'static str, Value)> {
    vec![
        ("brief", json!({ "component": HUB })),
        ("brief", json!({ "component": HUB, "depth": "full" })),
        ("brief", json!({ "component": "project" })),
        (
            "brief",
            json!({ "files": ["src/mail.rs", "src/auth.rs", "src/audit.rs"], "depth": "full" }),
        ),
        ("status", json!({})),
        ("status", json!({ "section": "anchors" })),
        (
            "status",
            json!({ "section": "components", "origin": "first change" }),
        ),
        // Every decision shares its reason, so many pairs tie on their
        // score and are ordered by name.
        ("status", json!({ "section": "lint" })),
        ("review", json!({})),
        ("review", json!({ "staged": true })),
    ]
}

fn read_only_tools(client: &mut McpClient) -> BTreeSet<String> {
    client.request("tools/list", json!({}))["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|tool| tool["annotations"]["readOnlyHint"] == true)
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn read_tools_answer_the_same_bytes_in_two_servers() {
    let project = Project::init();
    build_graph(&project);
    project.run_ok(&["check"]);
    let (mut first, _) = McpClient::connect(&project);
    let (mut second, _) = McpClient::connect(&project);

    let calls = read_calls();
    let called: BTreeSet<String> = calls.iter().map(|(tool, _)| (*tool).to_owned()).collect();
    assert_eq!(called, read_only_tools(&mut second), "read tools called");

    for (tool, arguments) in calls {
        let one = first.call_tool_text(tool, arguments.clone());
        let two = second.call_tool_text(tool, arguments.clone());
        assert!(
            one == two,
            "{tool} {arguments} differs between processes\nfirst: {one}\nsecond: {two}"
        );
    }
    let anchors = first.call_tool_text("status", json!({ "section": "anchors" }));
    assert!(anchors.contains("\"weak\":7"), "{anchors}");
}
