//! `make ci` runs the `make` targets the jobs of `ci.yml` run.
//!
//! Each job of `.github/workflows/ci.yml` has one `run:` step, `make
//! <target>`, and those targets are the prerequisites of the `Makefile`'s
//! one `ci:` line. Both files are read by line, not parsed. A prerequisite
//! or a target that is no plain name, a multi-line `run:`, a line at a
//! job's indent that is no `<id>:` and one indented less fail the test.
//! What an action step (`uses:`) does, a step's `if:` or
//! `continue-on-error:` and the commands of the `ci:` recipe are read by no
//! test: review holds them.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[test]
fn make_ci_runs_the_one_make_target_of_each_ci_job() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let makefile = fs::read_to_string(root.join("Makefile")).unwrap();
    let workflow = fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap();
    assert_eq!(
        ci_prerequisites(&makefile),
        job_targets(&workflow),
        "`make ci`'s prerequisites (left) differ from the targets ci.yml's jobs run (right)"
    );
}

/// The prerequisites of the Makefile's one `ci:` line.
fn ci_prerequisites(makefile: &str) -> BTreeSet<&str> {
    let rules: Vec<&str> = makefile
        .lines()
        .filter_map(|line| line.strip_prefix("ci:"))
        .collect();
    let [prerequisites] = rules[..] else {
        panic!("Makefile: {} `ci:` lines, one expected", rules.len());
    };
    prerequisites
        .split_whitespace()
        .map(|name| {
            target(name)
                .unwrap_or_else(|| panic!("Makefile: `ci:` names `{name}`, no plain target"))
        })
        .collect()
}

/// The target of each job under the workflow's top-level `jobs:`, which runs
/// one `make <target>` and nothing else.
fn job_targets(workflow: &str) -> BTreeSet<&str> {
    let mut lines = workflow
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'));
    assert!(
        lines.any(|line| line == "jobs:"),
        "ci.yml: no top-level `jobs:`"
    );
    let mut jobs: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut first_indent = None;
    for line in lines.take_while(|line| line.starts_with(' ')) {
        let text = line.trim_start();
        let indent = line.len() - text.len();
        let job_indent = *first_indent.get_or_insert(indent);
        if indent == job_indent {
            let id = text
                .strip_suffix(':')
                .unwrap_or_else(|| panic!("ci.yml: `{text}` is no job"));
            jobs.push((id, Vec::new()));
        } else if indent < job_indent {
            panic!("ci.yml: `{text}` is indented less than a job");
        } else if let Some(run) = text.trim_start_matches("- ").strip_prefix("run:") {
            jobs.last_mut().unwrap().1.push(run.trim());
        }
    }
    assert!(!jobs.is_empty(), "ci.yml: `jobs:` holds no job");
    jobs.into_iter()
        .map(|(id, runs)| {
            let [run] = runs[..] else {
                panic!(
                    "ci.yml: job {id} has {} `run:` steps, one expected",
                    runs.len()
                );
            };
            run.strip_prefix("make ")
                .and_then(target)
                .unwrap_or_else(|| panic!("ci.yml: job {id} runs `{run}`, not `make <target>`"))
        })
        .collect()
}

/// `name` if it is a plain target name: letters, digits, `-` and `_`.
fn target(name: &str) -> Option<&str> {
    let plain = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    plain.then_some(name)
}
