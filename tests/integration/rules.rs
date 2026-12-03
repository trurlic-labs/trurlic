//! The rules decisions hold, as `check` and `status --section rules`
//! report them over a crate whose `a` and `c` name `b`, with a Python
//! script beside it: what each rule finds, its severity by which rule of
//! which decision it is, the exit status, and the section's pages. Text
//! and JSON are pinned in goldens.

use std::collections::BTreeSet;
use std::process::Output;

use serde_json::Value;

use crate::golden::assert_golden;
use crate::harness::{Project, decision, git};

/// The crate: `src/a.rs` names `b` at line 1, `src/c.rs` at line 2, and
/// `scripts/tool.py` is of a language whose imports the index does not
/// read.
fn sources(project: &Project) {
    project.source("Cargo.toml", "[package]\nname = \"p\"\n");
    project.source("src/lib.rs", "mod a;\nmod b;\nmod c;\n");
    project.source("src/a.rs", "use crate::b::f;\n");
    project.source("src/b.rs", "pub fn f() {}\n");
    project.source("src/c.rs", "pub fn g() {\n    crate::b::f();\n}\n");
    project.source("scripts/tool.py", "import os\n");
}

/// Write decision `name`, `status`, holding the rule `rule` (the table's
/// fields), with `extra` lines after it.
fn ruled(project: &Project, name: &str, status: &str, rule: &str, extra: &str) {
    let lines = format!(
        "anchors = [{{ file = \"src/lib.rs\" }}]\nproof = {{ rule = {{ {rule} }} }}\n{extra}"
    );
    let text = decision("project", &format!("Rule {name}"), &lines)
        .replace("status = \"accepted\"", &format!("status = \"{status}\""));
    project.write(&format!("decisions/{name}.toml"), &text);
}

/// The crate with one decision of each kind of finding: a rule that
/// holds, a broken one on an accepted and on a proposed decision, an
/// undecided one on an accepted and on a proposed decision, one both
/// broken and undecided, an unknown entry on an accepted and on a
/// proposed decision, and a revision whose accepted rule is broken and
/// whose own names an unknown node.
fn every_finding() -> Project {
    let project = Project::init();
    project.name("rules");
    sources(&project);
    let unknown = r#"nodes = ["src/a.rs"], names_only = ["src/b.rs", "src/gone"]"#;
    for (name, status, rule) in [
        ("held", "accepted", HELD),
        ("broken", "accepted", r#"nodes = ["src/c.rs"]"#),
        ("planned", "proposed", NAMES_B),
        ("undecided", "accepted", SCRIPTS),
        ("undecided-planned", "proposed", SCRIPTS),
        ("mixed", "accepted", r#"nodes = ["scripts", "src/a.rs"]"#),
        ("unknown", "accepted", r#"nodes = ["src/gone.rs"]"#),
        ("unknown-proposed", "proposed", unknown),
    ] {
        ruled(&project, name, status, rule, "");
    }
    let accepted = "\n[accepted_text]\nchoice = \"Rule revised, as the owner accepted it\"\n\
                    reason = \"Recorded so the test has a decision to read\"\n\
                    proof = { rule = { nodes = [\"src/a.rs\", \"src/c.rs\"] } }\n";
    let own = r#"nodes = ["src/a.rs", "src/c.rs"], names_only = ["src/b.rs", "src/nowhere"]"#;
    ruled(&project, "revised", "proposed", own, accepted);
    committed(&project);
    project
}

/// A rule over a directory of a language whose imports the index does not
/// read: undecided.
const SCRIPTS: &str = r#"nodes = ["scripts"]"#;

/// Put `project`'s graph in canonical form and commit everything, so its
/// placement holds.
fn committed(project: &Project) {
    project.run_ok(&["fmt"]);
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "rules"],
    );
}

/// A rule `src/a.rs` holds: it may name `b`.
const HELD: &str = r#"nodes = ["src/a.rs"], names_only = ["src/b.rs"]"#;

/// A rule `src/a.rs` breaks at line 1: it may name nothing.
const NAMES_B: &str = r#"nodes = ["src/a.rs"]"#;

/// The crate with one decision, `status`, holding `rule`.
fn one_rule(status: &str, rule: &str) -> Project {
    let project = Project::init();
    sources(&project);
    ruled(&project, "only", status, rule, "");
    committed(&project);
    project
}

fn run(project: &Project, args: &[&str]) -> Output {
    project.command().args(args).output().unwrap()
}

/// The exit status, stdout and stderr of `trurlic <args>` in `project`.
fn rendered(project: &Project, args: &[&str]) -> String {
    let output = run(project, args);
    format!(
        "exit status: {:?}\n--- stdout\n{}--- stderr\n{}",
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap()
    )
}

/// The JSON `trurlic <args>` prints in `project`.
fn json(project: &Project, args: &[&str]) -> Value {
    let output = run(project, args);
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn a_rule_that_holds_prints_nothing_and_passes_check() {
    let project = one_rule("accepted", HELD);

    let output = run(&project, &["check"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}

#[test]
fn a_broken_rule_of_a_decision_never_accepted_is_a_note_and_passes_check() {
    let project = one_rule("proposed", NAMES_B);

    let output = run(&project, &["check"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "  note: rule of `only` is broken: `src/a.rs:1` names `src/b.rs`, outside what \
         `src/a.rs` may name\n"
    );
}

/// The broken and unknown findings of the rule governing a decision ever
/// accepted fail `check`, each an error naming its file, line and node or
/// its entry; an undecided one warns; a revision's own rule and a
/// decision never accepted give notes. The JSON counts them apart.
#[test]
fn check_reports_every_finding_of_the_rules_by_severity() {
    let project = every_finding();

    assert_golden("check_rules.txt", &rendered(&project, &["check"]));
    let json = json(&project, &["check", "--json"]);
    let counts = &json["counts"];
    let failing = [
        &json["exit_code"],
        &counts["errors"],
        &counts["broken_errors"],
        &counts["unknown_node_errors"],
    ];
    assert_eq!(failing, [1, 5, 4, 1]);
    let rendered = serde_json::to_string_pretty(&json).unwrap() + "\n";
    assert_golden("check_rules.json", &rendered);
}

#[test]
fn status_lists_each_decision_that_holds_a_rule_with_what_its_rules_find() {
    let project = every_finding();

    let args = ["status", "--section", "rules"];
    assert_golden("status_rules.txt", &rendered(&project, &args));
    let json = json(&project, &[&args[..], &["--json"]].concat());
    let rendered = serde_json::to_string_pretty(&json).unwrap() + "\n";
    assert_golden("status_rules.json", &rendered);
}

/// An entry naming a directory that holds no file of the walk is no node
/// of the code tree, whatever a decision anchors there: another
/// decision's anchor on it does not silence the accepted rule's error.
#[test]
fn an_anchor_on_an_empty_directory_does_not_make_it_a_node_a_rule_can_name() {
    let project = Project::init();
    sources(&project);
    std::fs::create_dir(project.path().join("emptydir")).unwrap();
    let rule = r#"nodes = ["src/a.rs"], names_only = ["src/b.rs", "emptydir"]"#;
    ruled(&project, "only", "accepted", rule, "");
    let plan = decision("project", "Plan", "anchors = [{ file = \"emptydir\" }]\n");
    project.write(
        "decisions/plan.toml",
        &plan.replace("\"accepted\"", "\"proposed\""),
    );
    committed(&project);

    let output = run(&project, &["check"]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    let error = "  error: rule of `only` names `emptydir`, which is no node of the code tree\n";
    assert!(stderr.starts_with(error), "{stderr}");
}

/// Sixty decisions, each holding a rule its module breaks at twelve
/// lines, pass one page: a walk from `next` to `next` lists each once, in
/// order, every page within the budget, each item listing ten offences and
/// counting the rest.
#[test]
fn the_rules_section_pages_to_completion_with_each_decision_once() {
    let project = Project::init();
    let modules: Vec<String> = (0..12).map(|n| format!("m{n:02}")).collect();
    let declared: String = modules.iter().map(|m| format!("mod {m};\n")).collect();
    project.source("Cargo.toml", "[package]\nname = \"p\"\n");
    project.source("src/lib.rs", &format!("mod a;\n{declared}"));
    let names: String = modules
        .iter()
        .map(|m| format!("use crate::{m}::f;\n"))
        .collect();
    project.source("src/a.rs", &names);
    for module in &modules {
        project.source(&format!("src/{module}.rs"), "pub fn f() {}\n");
    }
    let decisions: Vec<String> = (0..60)
        .map(|n| format!("a-rule-of-module-a-{n:02}"))
        .collect();
    for name in &decisions {
        ruled(&project, name, "accepted", NAMES_B, "");
    }
    committed(&project);

    let mut listed = Vec::new();
    let mut from: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut args = vec!["status", "--section", "rules", "--json"];
        if let Some(from) = &from {
            args.extend(["--from", from]);
        }
        let output = run(&project, &args);
        assert!(output.stdout.len() <= 24 * 1024, "{}", output.stdout.len());
        let page: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(page.get("truncated"), None);
        for item in page["rules"]["items"].as_array().unwrap() {
            let governing = &item["governing"];
            assert_eq!(governing["offences"].as_array().unwrap().len(), 10);
            assert_eq!(governing["omitted"], 2);
            listed.push(item["decision"].as_str().unwrap().to_owned());
        }
        pages += 1;
        match page["counts"]["rules"]["next"].as_str() {
            Some(next) => from = Some(next.to_owned()),
            None => break,
        }
    }

    assert!(pages > 1, "{pages}");
    assert_eq!(listed, decisions);
}

/// Each process builds its own code tree on its own threads; what `check`
/// and the rules section print is the same bytes in each.
#[test]
fn what_the_rules_find_prints_the_same_bytes_in_every_process() {
    let project = every_finding();

    for args in [
        &["check"][..],
        &["check", "--json"],
        &["status", "--section", "rules"],
        &["status", "--section", "rules", "--json"],
    ] {
        let runs: BTreeSet<String> = (0..3).map(|_| rendered(&project, args)).collect();

        assert_eq!(runs.len(), 1, "{args:?}: {runs:?}");
    }
}
