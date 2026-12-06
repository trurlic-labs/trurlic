//! `trurlic review`: what a change did to the decisions, the working tree,
//! the index or a range against a base, over repositories built here.
//! Which code a change touches is `review`'s unit tests'; these hold what
//! crosses the binary: git's two sides, the files read of each, the
//! report's text, JSON and bound, and the refusals.

use crate::golden::{assert_golden, redacted};
use serde_json::json;

use crate::harness::{
    McpClient, Project, anchored, git, output_within_bound, trurlic, trurlic_ok, trurlic_refused,
};

/// Two functions in a Rust file and two in a Python file.
const RUST: &str = "pub fn load() -> u32 {\n    1\n}\n\npub fn save() -> u32 {\n    2\n}\n";
const PYTHON: &str = "def parse():\n    return 1\n\n\ndef render():\n    return 2\n";

/// A committed project whose graph holds the component `store` and a
/// decision for each of `decisions`, a name, a component, its anchors
/// (`file` or `file::symbol`) and the lines after its status, over
/// [`RUST`] at `src/store.rs` and [`PYTHON`] at `app/view.py`.
fn project(decisions: &[(&str, &str, &[&str], &str)]) -> Project {
    let project = Project::init();
    project.source("src/store.rs", RUST);
    project.source("app/view.py", PYTHON);
    project.write("components/store.toml", "description = \"The store\"\n");
    for &(name, component, anchors, extra) in decisions {
        let anchors: Vec<String> = anchors
            .iter()
            .map(|anchor| match anchor.split_once("::") {
                Some((file, symbol)) => format!("{{ file = \"{file}\", symbol = \"{symbol}\" }}"),
                None => format!("{{ file = \"{anchor}\" }}"),
            })
            .collect();
        let text = format!(
            "component = \"{component}\"\nchoice = \"Choice of {name}\"\n\
             reason = \"Reason of {name}\"\n\
             alternatives = [\"Nothing: rejected\", \"Something else: rejected\"]\n\
             {extra}created = \"2026-01-01T00:00:00Z\"\nanchors = [{}]\n",
            anchors.join(", ")
        );
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    commit(&project);
    project
}

const ACCEPTED: &str = "status = \"accepted\"\n";

fn commit(project: &Project) {
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "work"],
    );
}

/// The names of the decisions a report lists as touched, in its order.
fn listed(report: &str) -> Vec<&str> {
    report
        .split("\n\n")
        .skip(1)
        .filter(|block| block.contains("\n  touched: "))
        .filter_map(|block| block.split(" (").next())
        .collect()
}

/// The names of the decisions a report lists as nearby, in its order.
fn nearby(report: &str) -> Vec<&str> {
    let Some((_, section)) =
        report.split_once("\nnearby, reached by a file or a directory anchor alone:\n")
    else {
        return Vec::new();
    };
    section
        .lines()
        .take_while(|line| line.starts_with("  "))
        .filter_map(|line| line.trim_start().split(" (").next())
        .collect()
}

/// The JSON report of `trurlic review --json` with `args` after.
fn json(project: &Project, args: &[&str]) -> serde_json::Value {
    let args: Vec<&str> = ["review", "--json"].iter().chain(args).copied().collect();
    serde_json::from_str(&trurlic_ok(project.path(), &args)).unwrap()
}

/// A decision on each function of `src/store.rs`.
fn on_both_functions() -> Project {
    project(&[
        ("on-load", "store", &["src/store.rs::load"], ACCEPTED),
        ("on-save", "store", &["src/store.rs::save"], ACCEPTED),
    ])
}

/// A staged edit of `load` and an unstaged one of `save`: the staged
/// review reports the decision on `load` alone, the working tree both.
#[test]
fn the_staged_review_reports_only_what_the_index_changed() {
    let project = on_both_functions();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    git(project.path(), &["add", "src/store.rs"]);
    project.source(
        "src/store.rs",
        &RUST.replace("    1", "    10").replace("    2", "    20"),
    );

    let staged = trurlic_ok(project.path(), &["review", "--staged"]);
    let worked = trurlic_ok(project.path(), &["review"]);

    assert_eq!(listed(&staged), ["on-load"]);
    assert_eq!(listed(&worked), ["on-load", "on-save"]);
}

/// A patch's context set in the environment, which git reads over the
/// options it is run with, changes no review.
#[test]
fn a_patch_context_the_environment_sets_changes_no_review() {
    let project = on_both_functions();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));

    let plain = trurlic_ok(project.path(), &["review"]);
    let output = trurlic(project.path())
        .env("GIT_DIFF_OPTS", "--unified=3")
        .arg("review")
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), plain);
}

/// An index `GIT_INDEX_FILE` names where no file is leaves the work
/// tree's own index to the staged review; one that exists outside the
/// git directory is refused, naming the variable.
#[test]
fn an_index_named_outside_the_git_directory_is_refused() {
    let project = on_both_functions();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    git(project.path(), &["add", "src/store.rs"]);
    let elsewhere = tempfile::TempDir::new().unwrap();
    let foreign = elsewhere.path().join("index");
    std::fs::copy(project.path().join(".git/index"), &foreign).unwrap();
    let missing = project.path().join(".git/no-index");
    let staged = |index: &std::path::Path| {
        trurlic(project.path())
            .env("GIT_INDEX_FILE", index)
            .args(["review", "--staged"])
            .output()
            .unwrap()
    };

    let fallen_back = staged(&missing);
    let refused = staged(&foreign);

    let own = trurlic_ok(project.path(), &["review", "--staged"]);
    assert_eq!(String::from_utf8(fallen_back.stdout).unwrap(), own);
    assert_eq!(refused.status.code(), Some(1));
    let stderr = String::from_utf8(refused.stderr).unwrap();
    assert!(stderr.contains("GIT_INDEX_FILE names"), "{stderr}");
}

/// Inside a `pre-commit` hook the staged review reads the index of the
/// commit being made, which git names in `GIT_INDEX_FILE`: `git commit -a`
/// takes the edit left unstaged, and `git commit <path>` takes that path's
/// disk and leaves out what else is staged. Outside a hook the work
/// tree's own index stands.
#[cfg(unix)]
#[test]
fn inside_a_hook_the_staged_review_reads_the_commit_being_made() {
    use std::os::unix::fs::PermissionsExt;

    let project = project(&[
        ("on-load", "store", &["src/store.rs::load"], ACCEPTED),
        ("on-render", "store", &["app/view.py::render"], ACCEPTED),
    ]);
    let report = project.path().join(".git/report.txt");
    let hook = project.path().join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let script = format!(
        "#!/bin/sh\nexec '{}' review --staged > '{}'\n",
        env!("CARGO_BIN_EXE_trurlic"),
        report.display()
    );
    std::fs::write(&hook, script).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let hooked = || std::fs::read_to_string(&report).unwrap();
    let staged = || trurlic_ok(project.path(), &["review", "--staged"]);

    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    let before_all = staged();
    git(project.path(), &["commit", "--quiet", "-a", "-m", "all"]);
    let all = hooked();
    project.source("app/view.py", &PYTHON.replace("return 2", "return 3"));
    git(project.path(), &["add", "app/view.py"]);
    project.source("src/store.rs", &RUST.replace("    1", "    11"));
    let before_path = staged();
    git(
        project.path(),
        &["commit", "--quiet", "-m", "path", "--", "src/store.rs"],
    );
    let path = hooked();

    assert_eq!(listed(&before_all), Vec::<&str>::new(), "{before_all}");
    assert_eq!(listed(&all), ["on-load"], "{all}");
    assert_eq!(listed(&before_path), ["on-render"], "{before_path}");
    assert_eq!(listed(&path), ["on-load"], "{path}");
}

/// An edit a shell script makes, and a new file no one added under an
/// anchored directory, are reported as any edit is.
#[test]
fn a_script_s_edit_and_a_new_file_under_an_anchored_directory_are_reported() {
    let project = project(&[
        ("on-render", "store", &["app/view.py::render"], ACCEPTED),
        ("on-parse", "store", &["app/view.py::parse"], ACCEPTED),
        ("on-app", "store", &["app"], ACCEPTED),
        ("on-src", "store", &["src"], ACCEPTED),
    ]);
    let script = "printf 'def parse():\\n    return 1\\n\\n\\ndef render():\\n    return 3\\n' \
                  > app/view.py && printf 'x = 1\\n' > app/new.py";
    let ran = std::process::Command::new("sh")
        .args(["-c", script])
        .current_dir(project.path())
        .status()
        .unwrap();
    assert!(ran.success());

    let report = trurlic_ok(project.path(), &["review"]);
    let reported = json(&project, &[]);

    assert_eq!(listed(&report), ["on-render"], "{report}");
    assert_eq!(nearby(&report), ["on-app"], "{report}");
    let touch = &reported["nearby"]["items"][0]["touches"][0];
    assert_eq!(touch["how"], "under_directory", "{reported}");
    assert_eq!(touch["paths"], 2, "{reported}");
}

/// The same change reviewed by two processes prints the same bytes.
#[test]
fn the_report_is_byte_identical_across_processes() {
    let project = on_both_functions();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    project.source("src/extra.rs", "pub fn extra() {}\n");

    let cold = trurlic_ok(project.path(), &["review"]);
    let warm = trurlic_ok(project.path(), &["review"]);

    assert_eq!(cold, warm);
}

/// A moved file is its old path deleted and its new path added: the
/// decisions on the old path are reported, none is silent.
#[test]
fn a_moved_anchored_file_is_reported_on_its_old_path() {
    let project = project(&[
        ("on-file", "store", &["src/store.rs"], ACCEPTED),
        ("on-load", "store", &["src/store.rs::load"], ACCEPTED),
    ]);
    git(project.path(), &["mv", "src/store.rs", "src/kept.rs"]);

    let report = trurlic_ok(project.path(), &["review", "--staged"]);

    assert!(
        report.contains("`src/store.rs::load`, its definition was removed"),
        "{report}"
    );
    assert_eq!(nearby(&report), ["on-file"], "{report}");
}

/// On a branch with no commit every file is added, compared with the
/// empty tree; the graph's own files are left out and counted, and a
/// decision the change records is listed as added, not as touched.
#[test]
fn on_a_branch_with_no_commit_every_file_is_added() {
    let project = Project::init_uncommitted();
    project.source("src/store.rs", RUST);
    project.write(
        "decisions/on-load.toml",
        &crate::harness::decision(
            "project",
            "Load returns one",
            "anchors = [{ file = \"src/store.rs\", symbol = \"load\" }]\n",
        ),
    );
    project.run_ok(&["fmt"]);
    git(project.path(), &["add", "--all"]);

    let report = trurlic_ok(project.path(), &["review", "--staged"]);

    assert!(
        report.starts_with("Review of the staged changes against the empty tree"),
        "{report}"
    );
    assert_eq!(listed(&report), Vec::<&str>::new(), "{report}");
    assert!(
        report.contains("\n  added: on-load: Load returns one\n"),
        "{report}"
    );
}

/// No change, and a change no decision is anchored on, are one line each;
/// a change of the graph alone is no changed path, counted apart.
#[test]
fn no_change_and_no_decision_touched_are_one_line_each() {
    let project = on_both_functions();
    let none = trurlic_ok(project.path(), &["review"]);
    project.source("README.md", "words\n");
    let untouched = trurlic_ok(project.path(), &["review"]);
    std::fs::remove_file(project.path().join("README.md")).unwrap();
    project.write("components/more.toml", "description = \"More\"\n");
    let graph = trurlic_ok(project.path(), &["review"]);

    assert_eq!(
        none,
        "Review of the working tree against HEAD: no change.\n"
    );
    assert_eq!(
        untouched,
        "Review of the working tree against HEAD: 1 changed path, no decision touched.\n"
    );
    assert_eq!(
        graph,
        "Review of the working tree against HEAD: no changed path, no decision touched.\n\
         Besides: 1 file of the graph, which only an anchor that names it reaches.\n"
    );
}

/// Paths given narrow the review to the changes at or under them.
#[test]
fn paths_given_narrow_the_review() {
    let project = on_both_functions();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    project.source("app/view.py", &PYTHON.replace("return 1", "return 0"));

    let narrowed = trurlic_ok(project.path(), &["review", "--", "app"]);

    assert_eq!(
        narrowed,
        "Review of the working tree against HEAD: 1 changed path, no decision touched.\n\
         \n\
         1 of 1 changed definition under no decision; 0 test definitions apart\n  \
         app/view.py\n    \
         function parse (1-2)\n"
    );
}

/// From a subdirectory a path is read from it: `view.py` there narrows
/// the review, and `--path` names the file of the hunks, as
/// `app/view.py` from the root does.
#[test]
fn a_path_from_a_subdirectory_is_read_from_it() {
    let project = on_both_functions();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    project.source("app/view.py", &PYTHON.replace("return 1", "return 0"));
    let subdirectory = project.path().join("app");

    for flags in [&["--"][..], &["--section", "hunks", "--path"]] {
        let args = |path| [&["review"][..], flags, &[path]].concat();
        let (from_root, from_app) = (args("app/view.py"), args("view.py"));
        let expected = trurlic_ok(project.path(), &from_root);

        assert_eq!(trurlic_ok(&subdirectory, &from_app), expected);
    }
}

/// A path outside the code root is refused, naming the path as given
/// and the root.
#[test]
fn a_path_outside_the_code_root_is_refused() {
    let project = on_both_functions();

    let refused = trurlic_refused(project.path(), &["review", "../elsewhere"]);

    assert!(refused.contains("`../elsewhere`"), "{refused}");
    assert!(refused.contains("outside the code root"), "{refused}");
}

/// The hunks of a changed file are given by its path whatever characters
/// it holds, a bidirectional control among them, which no anchor's path
/// may hold: `path` names a file of the change, not an anchor.
#[test]
fn the_hunks_of_a_file_no_anchor_can_name_are_given() {
    let project = project(&[]);
    let file = "app/rtl\u{202e}yp.py";
    project.source(file, PYTHON);
    commit(&project);
    project.source(file, &PYTHON.replace("return 2", "return 3"));

    let hunks = json(&project, &["--section", "hunks", "--path", file]);

    let hunk = &hunks["hunks"]["items"][0];
    assert_eq!(
        (&hunk["start"], &hunk["count"]),
        (&6.into(), &1.into()),
        "{hunks}"
    );
}

/// A project no git work tree holds cannot be reviewed, and says so.
#[test]
fn a_project_outside_git_is_refused() {
    let project = Project::shared();

    let refused = trurlic_refused(project.path(), &["review"]);

    assert!(refused.contains("no git work tree holds"), "{refused}");
}

/// Sixty decisions on `changed` of `src/lib.rs`, each with three long
/// alternatives, committed, and `changed` then added: more decisions
/// touched than the report's budget holds.
fn sixty_touched() -> Project {
    let long = "word ".repeat(45);
    let alternatives = format!("alternatives = [\"{long}\", \"{long}\", \"{long}\"]\n");
    let anchors = "anchors = [{ file = \"src/lib.rs\", symbol = \"changed\" }]\n";
    let extra = format!("{alternatives}{anchors}");
    let project = Project::init();
    for n in 0..60 {
        let text = crate::harness::decision("project", &format!("Rule {n}"), &extra);
        project.write(&format!("decisions/rule-{n:02}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    commit(&project);
    project.source("src/lib.rs", "pub fn changed() {}\n");
    project
}

/// More decisions touched than the report's budget holds are listed while
/// they fit, and the rest counted, with the call that lists them.
#[test]
fn a_report_past_its_budget_counts_the_decisions_it_leaves_out() {
    let project = sixty_touched();

    let report = trurlic_ok(project.path(), &["review"]);

    let shown = listed(&report).len();
    assert!(report.len() <= 24 * 1024, "{}", report.len());
    assert!(shown > 0 && shown < 60, "{shown}");
    let more = format!(
        "  {} more items not shown within the result budget; trurlic review --section touched\n",
        60 - shown
    );
    assert!(report.contains(&more), "{report}");
}

/// The report of a change that touches each kind of anchor, a decision
/// of each label among them, in the order of a brief: a revision of one
/// that asks first shows the accepted choice standing, any other revision
/// the proposed choice binding, one a rule holds says so and asks first,
/// and one a test holds says so alone. A function removed beside a method
/// of its name says what its symbol names now.
#[test]
fn the_report_lists_each_touch_and_label_in_order() {
    let revised = "status = \"proposed\"\norigin = \"rework\"\n";
    let held = format!("{ACCEPTED}proof = {{ rule = {{ nodes = [\"app\"] }} }}\n");
    let tested = format!(
        "{ACCEPTED}proof = {{ test = {{ file = \"tests/load.rs\", symbol = \"loads\" }} }}\n"
    );
    let accepted_text = "[accepted_text]\nchoice = \"The accepted choice\"\n\
                         reason = \"The accepted reason\"\n";
    let project = project(&[
        ("a-rule", "project", &["app"], ACCEPTED),
        ("b-load", "store", &["src/store.rs::load", "src"], &tested),
        ("c-save", "project", &["src/store.rs::save"], revised),
        (
            "d-parse",
            "store",
            &["app/view.py::parse"],
            "status = \"proposed\"\n",
        ),
        ("e-file", "store", &["app/view.py"], &held),
        ("f-gone", "store", &["src/store.rs::gone"], ACCEPTED),
        (
            "g-new",
            "store",
            &["src/new.rs::fresh"],
            "status = \"proposed\"\n",
        ),
        ("h-untouched", "store", &["app/view.py::render"], ACCEPTED),
        ("i-area", "store", &["src/shape.rs::area"], ACCEPTED),
    ]);
    let method =
        "pub struct Square;\nimpl Square {\n    pub fn area() -> u32 {\n        4\n    }\n}\n";
    project.source(
        "src/shape.rs",
        &format!("pub fn area() -> u32 {{\n    1\n}}\n{method}"),
    );
    for revision in ["decisions/c-save.toml", "decisions/d-parse.toml"] {
        project.write(
            revision,
            &format!("{}{accepted_text}", project.read(revision)),
        );
    }
    project.run_ok(&["fmt"]);
    commit(&project);
    project.source(
        "src/store.rs",
        &RUST.replace("    1", "    10").replace("    2", "    20"),
    );
    project.source("app/view.py", &PYTHON.replace("return 1", "return 0"));
    project.source("src/new.rs", "pub fn fresh() {}\n");
    project.source("src/shape.rs", method);

    let report = trurlic_ok(project.path(), &["review"]);

    assert_golden("review.txt", &report);
}

/// A tracked graph's change that fills every section of the report: the
/// code of the decisions on `src/store.rs` and `app/view.py` changed, an
/// uncovered function added, a decision added, one revised and one
/// removed by hand in the work tree, one depending on a touched decision,
/// a stale anchor and a rule its tree cannot decide.
fn every_section() -> Project {
    let held = format!("{ACCEPTED}proof = {{ rule = {{ nodes = [\"app\"] }} }}\n");
    let depends = format!("{ACCEPTED}depends_on = [\"b-load\"]\n");
    let project = project(&[
        ("a-dir", "project", &["app"], ACCEPTED),
        ("b-load", "store", &["src/store.rs::load"], ACCEPTED),
        (
            "c-save",
            "store",
            &["src/store.rs::save"],
            "status = \"proposed\"\n",
        ),
        ("d-depends", "store", &["src/store.rs"], &depends),
        ("e-rule", "store", &["app/view.py"], &held),
        ("f-gone", "store", &["src/store.rs::gone"], ACCEPTED),
        ("g-removed", "store", &["app/view.py::render"], ACCEPTED),
    ]);
    project.source(
        "src/store.rs",
        &RUST.replace("    1", "    10").replace("    2", "    20"),
    );
    project.source("app/view.py", &PYTHON.replace("return 1", "return 0"));
    project.source("src/new.rs", "pub fn fresh() {}\n\npub fn extra() {}\n");
    let revised = project.read("decisions/c-save.toml");
    project.write(
        "decisions/c-save.toml",
        &revised.replace("Choice of c-save", "The revised choice of c-save"),
    );
    std::fs::remove_file(project.node("decisions/g-removed.toml")).unwrap();
    project.write(
        "decisions/h-added.toml",
        &crate::harness::decision(
            "store",
            "Fresh stands alone",
            "anchors = [{ file = \"src/new.rs\", symbol = \"fresh\" }]\n",
        ),
    );
    project.run_ok(&["fmt"]);
    project
}

/// Every section of a tracked graph's change, in the text and in the
/// tool's JSON, matches its golden; a file's hunks are asked by path.
#[test]
fn every_section_of_a_tracked_change_matches_golden() {
    let project = every_section();

    let text = trurlic_ok(project.path(), &["review"]);
    let reported = json(&project, &[]);
    let hunks = json(&project, &["--section", "hunks", "--path", "src/new.rs"]);

    assert_golden("review_tracked.txt", &redacted(&text));
    let pretty = serde_json::to_string_pretty(&reported).unwrap();
    assert_golden("review_tracked.json", &format!("{}\n", redacted(&pretty)));
    let hunk = &hunks["hunks"]["items"][0];
    assert_eq!(
        (&hunk["start"], &hunk["count"]),
        (&1.into(), &3.into()),
        "{hunks}"
    );
}

/// The whole report of `--json --full` holds every item the fitted
/// result counts as cut.
#[test]
fn the_full_report_holds_every_item_the_fitted_one_cuts() {
    let project = sixty_touched();

    let fitted = json(&project, &[]);
    let full = json(&project, &["--full"]);

    let names = |report: &serde_json::Value| -> Vec<String> {
        let items = report["touched"]["items"].as_array().unwrap();
        let names = items.iter().map(|item| item["decision"].as_str().unwrap());
        names.map(str::to_owned).collect()
    };
    let (shown, whole) = (names(&fitted), names(&full));
    let omitted = fitted["touched"]["omitted"].as_u64().unwrap();
    assert_eq!(fitted["touched"]["total"], 60);
    assert_eq!(whole.len(), 60);
    assert_eq!(shown.len() as u64 + omitted, 60);
    assert_eq!(whole[..shown.len()], shown[..]);
    assert!(full["touched"].get("omitted").is_none(), "{full}");
}

/// Under `tracked` the range names the change: a range over the last two
/// of three commits lists the decisions they added alone, and an origin
/// narrows them to those it names.
#[test]
fn a_range_reviews_the_decisions_its_commits_changed_and_an_origin_narrows_them() {
    let project = on_both_functions();
    let record = |name: &str, origin: &str| {
        let text = crate::harness::decision("store", &format!("Choice of {name}"), "");
        let proposed = format!("status = \"proposed\"\norigin = \"{origin}\"\n");
        let text = text.replace("status = \"accepted\"\n", &proposed);
        project.write(&format!("decisions/{name}.toml"), &text);
        project.run_ok(&["fmt"]);
        commit(&project);
    };
    record("first", "one");
    let first = git(project.path(), &["rev-parse", "HEAD"]).stdout;
    record("second", "two");
    record("third", "one");
    let range = format!("{}..HEAD", String::from_utf8(first).unwrap().trim());

    let ranged = json(&project, &["--range", &range]);
    let narrowed = json(&project, &["--range", &range, "--origin", "one"]);

    let changed = |report: &serde_json::Value| -> Vec<String> {
        let items = report["interdiff"]["items"].as_array().unwrap();
        let item = |item: &serde_json::Value| format!("{} {}", item["kind"], item["decision"]);
        items.iter().map(item).collect()
    };
    assert_eq!(ranged["summary"]["compared"], "range");
    let both = ["\"added\" \"second\"", "\"added\" \"third\""];
    let mut listed = changed(&ranged);
    listed.sort();
    assert_eq!(listed, both, "{ranged}");
    assert_eq!(changed(&narrowed), ["\"added\" \"third\""], "{narrowed}");
}

/// Under `tracked` a range is judged by the graph its end holds: a
/// decision recorded after that end, anchored on a definition the end
/// lacks, is no finding of it, and a range whose end holds the decision
/// reports its anchor.
#[test]
fn a_tracked_range_is_judged_by_the_decisions_its_end_holds() {
    let project = on_both_functions();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    commit(&project);
    project.source("src/store.rs", &RUST.replace("    1", "    11"));
    anchored(&project, "on-cache", &["src/store.rs::Cache"], "proposed");
    commit(&project);
    let cached = format!("{}pub struct Cache;\n", RUST.replace("    1", "    11"));
    project.source("src/store.rs", &cached);
    commit(&project);

    let before = json(&project, &["--range", "HEAD~3..HEAD~2"]);
    let holding = json(&project, &["--range", "HEAD~2..HEAD~1"]);

    let found = |report: &serde_json::Value| -> Vec<String> {
        let items = report["anchors"]["items"].as_array().unwrap();
        let decision = |item: &serde_json::Value| item["decision"].as_str().unwrap().to_owned();
        items.iter().map(decision).collect()
    };
    assert_eq!(found(&before), Vec::<String>::new(), "{before}");
    assert_eq!(found(&holding), ["on-cache"], "{holding}");
}

/// The graph files a range's end may hold that do not read as their kind:
/// a decision file, and a `project.toml` of an older format.
const UNREAD_AT_END: [(&str, &str); 2] = [
    ("decisions/on-load.toml", "choice = [unclosed\n"),
    (
        "project.toml",
        "format_version = \"0.5.0\"\nname = \"old\"\n",
    ),
];

/// A project whose commit `HEAD~1` holds `bytes` at the graph's `file`,
/// which do not read as its kind, and changes the code: the end of the
/// range `HEAD~2..HEAD~1`. `HEAD` mends the file and rewrites the accepted
/// choice of `on-load`.
fn unread_at_a_range_s_end((file, bytes): (&str, &str)) -> Project {
    let project = on_both_functions();
    let path = project.node(file);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, bytes).unwrap();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    commit(&project);
    std::fs::write(&path, text).unwrap();
    let decision = project.node("decisions/on-load.toml");
    let rewritten = std::fs::read_to_string(&decision)
        .unwrap()
        .replace("Choice of on-load", "Choice of on-load, rewritten");
    std::fs::write(&decision, rewritten).unwrap();
    commit(&project);
    project
}

/// A range whose end's graph does not read, by a decision file or by its
/// `project.toml`, is judged by the decisions on disk today, which its
/// summary and a line say.
#[test]
fn a_tracked_range_whose_end_s_graph_does_not_read_says_today_s_decisions_judge_it() {
    for unread in UNREAD_AT_END {
        let project = unread_at_a_range_s_end(unread);

        let report = json(&project, &["--range", "HEAD~2..HEAD~1"]);
        let text = trurlic_ok(project.path(), &["review", "--range", "HEAD~2..HEAD~1"]);

        assert_eq!(report["summary"]["decisions_today"], true, "{report}");
        let line = "\nThe decisions on disk today judge it, not those of the range's end.\n";
        assert!(text.contains(line), "{text}");
    }
}

/// A range whose end's graph does not read, by a decision file or by its
/// `project.toml`, compares no side of the graph with today's: it lists no
/// change of a decision, though today's text of one differs from the
/// range's start.
#[test]
fn a_tracked_range_whose_end_s_graph_does_not_read_lists_no_change_of_the_graph() {
    for unread in UNREAD_AT_END {
        let project = unread_at_a_range_s_end(unread);

        let report = json(&project, &["--range", "HEAD~2..HEAD~1"]);

        assert_eq!(report["summary"]["interdiff_read"], false, "{report}");
        assert_eq!(report["accepted_changes"]["total"], 0, "{report}");
        assert_eq!(report["interdiff"]["total"], 0, "{report}");
    }
}

/// No review writes the project's index, though a file whose time moved
/// leaves git's view of it stale; and the work tree's writes no entry of
/// the code index's cache that `check` would not: the side before is read
/// uncached.
#[test]
fn a_review_writes_neither_the_index_nor_a_cache_entry_check_would_not() {
    let project = on_both_functions();
    // A time before any test ran: the file's stat no longer matches the index.
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    for file in ["src/store.rs", ".git/index"] {
        let file = std::fs::File::options()
            .write(true)
            .open(project.path().join(file));
        file.unwrap().set_modified(old).unwrap();
    }
    project.source("app/view.py", &PYTHON.replace("return 1", "return 0"));
    project.run_ok(&["check"]);
    let index = project.path().join(".git/index");
    let symbols = project.path().join(".trurlic/.state/symbols");
    let written = || {
        let entries = std::fs::read_dir(&symbols).unwrap().count();
        let index = (
            std::fs::read(&index).unwrap(),
            std::fs::metadata(&index).unwrap().modified().unwrap(),
        );
        (index, entries)
    };
    let before = written();

    trurlic_ok(project.path(), &["review"]);
    let (index, entries) = written();
    assert!(index == before.0, "the review wrote the index");
    assert_eq!(entries, before.1, "the review wrote the cache");
    for args in [
        &["review", "--staged"][..],
        &["review", "--range", "HEAD..HEAD"],
    ] {
        trurlic_ok(project.path(), args);
        assert!(written().0 == before.0, "{args:?} wrote the index");
    }
}

/// An anchor on a file of the graph is judged as any anchor is, though
/// the graph's files are counted apart and reach no directory anchor.
#[test]
fn an_anchor_on_a_file_of_the_graph_is_judged() {
    let project = project(&[
        (
            "on-bar",
            "store",
            &[".trurlic/project.toml::quality"],
            ACCEPTED,
        ),
        ("on-graph", "store", &[".trurlic"], ACCEPTED),
    ]);
    let toml = project.read("project.toml");
    project.write(
        "project.toml",
        &format!("{toml}\n[quality]\nanchors_max = 9\n"),
    );

    let report = trurlic_ok(project.path(), &["review"]);

    assert_eq!(listed(&report), ["on-bar"]);
    assert!(report.contains("its definition was added"), "{report}");
    assert!(report.contains("Besides: 1 file of the graph"), "{report}");
}

/// A path that is not UTF-8 under an anchored directory touches its
/// decision, and the header says what it is.
#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_touches_the_directories_above_it() {
    use std::os::unix::ffi::OsStrExt;

    let project = project(&[("on-app", "store", &["app"], ACCEPTED)]);
    let name = std::ffi::OsStr::from_bytes(b"app/deep/\xff.py");
    std::fs::create_dir_all(project.path().join("app/deep")).unwrap();
    std::fs::write(project.path().join(name), "x = 1\n").unwrap();

    let report = trurlic_ok(project.path(), &["review"]);

    assert_eq!(nearby(&report), ["on-app"], "{report}");
    assert!(report.starts_with("Review of the working tree against HEAD: 1 changed path, no decision touched.\nOf them: 1 path named in bytes that are not UTF-8"), "{report}");
}

/// A decision that passes the report's budget alone is shown with its
/// texts cut to fit, and the decisions after it still are.
#[test]
fn a_decision_past_the_budget_alone_is_shown_with_its_texts_cut() {
    let long = format!("Rejected {}", "word ".repeat(180).trim_end());
    let alternatives: Vec<String> = (0..60).map(|n| format!("\"{n} {long}\"")).collect();
    let anchors = "anchors = [{ file = \"src/lib.rs\", symbol = \"changed\" }]\n";
    let huge = format!("alternatives = [{}]\n{anchors}", alternatives.join(", "));
    let project = Project::init();
    project.write(
        "decisions/a-huge.toml",
        &crate::harness::decision("project", "Huge", &huge),
    );
    project.write(
        "decisions/b-small.toml",
        &crate::harness::decision("project", "Small", anchors),
    );
    project.run_ok(&["fmt"]);
    commit(&project);
    project.source("src/lib.rs", "pub fn changed() {}\n");

    let report = trurlic_ok(project.path(), &["review"]);

    assert_eq!(listed(&report), ["a-huge", "b-small"], "{report}");
    assert!(report.contains("  choice: Huge\n  rejected: "), "{report}");
    let left_out = "of its touches and alternatives left out to fit the page";
    assert!(report.contains(left_out), "{report}");
    assert!(report.len() <= 24 * 1024);
}

/// An unmerged path cannot be judged in either review, and says so.
#[test]
fn an_unmerged_file_is_reported_unmerged() {
    let project = on_both_functions();
    git(project.path(), &["checkout", "--quiet", "-b", "other"]);
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    commit(&project);
    git(project.path(), &["checkout", "--quiet", "-"]);
    project.source("src/store.rs", &RUST.replace("    1", "    11"));
    commit(&project);
    let merged = crate::harness::isolated_git(project.path())
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t.invalid",
            "merge",
            "--quiet",
            "other",
        ])
        .output()
        .unwrap();
    assert!(!merged.status.success());

    for args in [&["review"][..], &["review", "--staged"]] {
        let report = trurlic_ok(project.path(), args);
        assert_eq!(listed(&report), ["on-load", "on-save"], "{report}");
        assert!(
            report.contains("the index holds its file unmerged"),
            "{report}"
        );
    }
}

/// A file of code past the 1 MiB a Rust file is indexed within, and one
/// of a kind no resolver reads, are each named unindexed with its cause,
/// alike in the text, the JSON and the MCP tool: neither has a line
/// outside every definition, and the hunks of each are unindexed.
#[test]
fn a_file_the_index_holds_none_of_is_named_unindexed_in_every_form() {
    let project = on_both_functions();
    project.source("src/big.rs", &"// filler\n".repeat(110_000));
    project.source("kernels/add.cu", "__global__ void add() {}\n");
    let (mut client, _) = McpClient::connect(&project);

    let text = trurlic_ok(project.path(), &["review"]);
    let reported = json(&project, &[]);
    let tool = client.call_tool("review", json!({}));
    let hunks = trurlic_ok(
        project.path(),
        &["review", "--section", "hunks", "--path", "src/big.rs"],
    );

    let coverage = &reported["coverage"];
    assert_eq!(tool["coverage"], *coverage);
    assert_eq!(
        (&coverage["unindexed"], &coverage["outside"]),
        (&2.into(), &0.into())
    );
    let named: Vec<(&str, &str)> = coverage["files"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            (
                file["path"].as_str().unwrap(),
                file["unindexed"].as_str().unwrap(),
            )
        })
        .collect();
    let refused = "is 1100000 bytes, over the 1048576 its kind is indexed within";
    assert_eq!(
        named,
        [
            ("kernels/add.cu", "is of a kind no resolver reads"),
            ("src/big.rs", refused)
        ]
    );
    assert!(
        text.contains(&format!("  src/big.rs (added): unindexed, it {refused}\n")),
        "{text}"
    );
    assert!(!text.contains("outside every definition"), "{text}");
    assert!(hunks.ends_with("\n  +1,110000 (unindexed)\n"), "{hunks}");
}

/// Files the index holds none of come after the files with uncovered
/// code, so assets that fill a page never push an uncovered definition
/// late in path order off the first.
#[test]
fn an_uncovered_definition_is_on_the_first_page_before_many_unindexed_files() {
    let project = on_both_functions();
    for at in 0..400 {
        project.source(&format!("assets/image-{at:04}.png"), "png");
    }
    project.source("src/store.rs", &format!("{RUST}\npub fn added() {{}}\n"));

    let report = json(&project, &["--section", "coverage"]);

    let files = &report["coverage"]["files"];
    assert!(files["omitted"].as_u64().unwrap() > 0, "{files}");
    assert_eq!(files["items"][0]["path"], "src/store.rs");
    assert_eq!(files["items"][0]["definitions"][0]["name"], "added");
}

/// An anchored file made a symbolic link to a file outside the code root
/// is a link in both reviews: no side reads what it names.
#[cfg(unix)]
#[test]
fn a_file_made_a_link_is_a_link_in_both_reviews() {
    let project = on_both_functions();
    let outside = project.path().parent().unwrap().join(format!(
        "outside-{}.rs",
        project.path().file_name().unwrap().to_string_lossy()
    ));
    std::fs::write(&outside, RUST.replace("    1", "    10")).unwrap();
    let file = project.path().join("src/store.rs");
    std::fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&outside, &file).unwrap();

    let worked = trurlic_ok(project.path(), &["review"]);
    git(project.path(), &["add", "src/store.rs"]);
    let staged = trurlic_ok(project.path(), &["review", "--staged"]);
    std::fs::remove_file(&outside).unwrap();

    for report in [&worked, &staged] {
        assert_eq!(listed(report), ["on-load", "on-save"], "{report}");
        assert!(
            report.contains("its file is a symbolic link on a side"),
            "{report}"
        );
    }
}

/// A project whose code root `sub` holds the git directory of a work tree
/// that `core.worktree` puts one level above it, the temporary directory:
/// the code root is not the top of its work tree, though its `.git` is
/// there. Its graph is tracked, with a decision on `load` of
/// `src/store.rs`, committed.
pub(crate) fn work_tree_above() -> (Project, std::path::PathBuf) {
    let project = Project::without_store();
    let sub = project.path().join("sub");
    std::fs::create_dir_all(sub.join("src")).unwrap();
    std::fs::write(sub.join("src/store.rs"), RUST).unwrap();
    git(&sub, &["init", "--quiet", "--initial-branch=main"]);
    git(&sub, &["config", "core.worktree", "../.."]);
    trurlic_ok(&sub, &["init", "--placement", "tracked"]);
    let text = crate::harness::decision(
        "store",
        "Load returns one",
        "anchors = [{ file = \"src/store.rs\", symbol = \"load\" }]\n",
    );
    std::fs::write(
        sub.join(".trurlic/components/store.toml"),
        "description = \"S\"\n",
    )
    .unwrap();
    std::fs::write(sub.join(".trurlic/decisions/on-load.toml"), text).unwrap();
    trurlic_ok(&sub, &["fmt"]);
    git(&sub, &["add", "--all"]);
    git(&sub, &["commit", "--quiet", "--no-verify", "-m", "work"]);
    (project, sub)
}

/// A code root below the top of a work tree that `core.worktree` moved
/// above its `.git` reads its paths as git places them.
#[test]
fn a_code_root_below_a_moved_work_tree_s_top_is_reviewed() {
    let (_project, sub) = work_tree_above();
    std::fs::write(sub.join("src/store.rs"), RUST.replace("    1", "    10")).unwrap();

    let report = trurlic_ok(&sub, &["review"]);

    assert_eq!(listed(&report), ["on-load"], "{report}");
}

/// A file taken out of the index and kept on disk is judged by the disk:
/// no change while it holds `HEAD`'s bytes, its decisions untouched; the
/// staged review sees it deleted.
#[test]
fn a_file_taken_out_of_the_index_and_kept_is_judged_by_the_disk() {
    let project = project(&[
        ("on-file", "store", &["src/store.rs"], ACCEPTED),
        ("on-load", "store", &["src/store.rs::load"], ACCEPTED),
    ]);
    git(
        project.path(),
        &["rm", "--quiet", "--cached", "src/store.rs"],
    );

    let worked = trurlic_ok(project.path(), &["review"]);
    let staged = trurlic_ok(project.path(), &["review", "--staged"]);

    assert_eq!(
        worked,
        "Review of the working tree against HEAD: no change.\n"
    );
    assert_eq!(listed(&staged), ["on-load"], "{staged}");
    assert_eq!(nearby(&staged), ["on-file"], "{staged}");
    assert!(staged.contains("its definition was removed"), "{staged}");
}

/// A name a quote or a carriage return apart from another's is its own
/// file: staged and changed again, it is a change though its twin holds
/// `HEAD`'s bytes. A name that opens with a quote, restored to `HEAD`'s
/// bytes, is none.
#[cfg(unix)]
#[test]
fn a_name_a_quote_or_a_carriage_return_apart_from_another_is_its_own_file() {
    let project = project(&[("on-src", "store", &["src"], ACCEPTED)]);
    for (file, text) in [
        ("src/c.rs", "x\n"),
        ("src/c.rs\r", "x\n"),
        ("src/a.rs", "y\n"),
        ("src/\"a.rs\"", "y\n"),
        ("\"q.rs", "q\n"),
    ] {
        project.source(file, text);
    }
    commit(&project);
    for (file, text) in [
        ("src/c.rs\r", "other\n"),
        ("src/\"a.rs\"", "other\n"),
        ("\"q.rs", "q\n"),
    ] {
        project.source(file, "staged\n");
        git(project.path(), &["add", "--", file]);
        project.source(file, text);
    }

    let report = trurlic_ok(project.path(), &["review"]);

    assert!(
        report.starts_with("Review of the working tree against HEAD: 2 changed paths, no decision"),
        "{report}"
    );
    assert_eq!(nearby(&report), ["on-src"], "{report}");
}

/// A FIFO put at a path staged with an edit is a change, and the review
/// answers at once: no read waits on it.
#[cfg(unix)]
#[test]
fn a_fifo_at_a_staged_path_is_a_change_answered_at_once() {
    let project = project(&[("on-file", "store", &["src/store.rs"], ACCEPTED)]);
    let file = project.path().join("src/store.rs");
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    git(project.path(), &["add", "src/store.rs"]);
    std::fs::remove_file(&file).unwrap();
    crate::harness::fifo(&file);

    let output = output_within_bound(trurlic(project.path()).arg("review"));

    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert_eq!(nearby(&report), ["on-file"], "{report}");
}

/// Under `core.fileMode=false` a file taken out of the index and kept with
/// `HEAD`'s bytes and an execute bit `HEAD`'s file lacks is no change: git
/// would stage no execute bit.
#[cfg(unix)]
#[test]
fn a_kept_file_whose_executable_bit_git_ignores_is_no_change() {
    use std::os::unix::fs::PermissionsExt;

    let project = project(&[("on-file", "store", &["src/store.rs"], ACCEPTED)]);
    git(project.path(), &["config", "core.fileMode", "false"]);
    let file = project.path().join("src/store.rs");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(
        project.path(),
        &["rm", "--quiet", "--cached", "src/store.rs"],
    );

    let worked = trurlic_ok(project.path(), &["review"]);

    assert_eq!(
        worked,
        "Review of the working tree against HEAD: no change.\n"
    );
}

/// A revision that names no commit is refused as the argument that names
/// it, never as a failure of the store; so are a page's position and a
/// file's path given without the section they belong to.
#[test]
fn an_argument_that_names_nothing_is_refused_as_that_argument() {
    let project = on_both_functions();
    let (mut client, _) = McpClient::connect(&project);
    let cases = [
        (json!({ "base": "nope" }), "base"),
        (json!({ "range": "nope..HEAD" }), "range"),
        (json!({ "range": "HEAD..nope" }), "range"),
        (json!({ "range": "HEAD..HEAD..HEAD" }), "range"),
        (json!({ "from_position": 1 }), "from_position"),
        (json!({ "path": "src/store.rs" }), "path"),
    ];

    for (arguments, field) in cases {
        let refusal = client.call_tool_refusal("review", arguments.clone());
        assert_eq!(refusal["kind"], "invalid_argument", "{arguments} {refusal}");
        assert_eq!(refusal["field"], field, "{arguments} {refusal}");
    }
}

/// `--section files` lists the changed paths, and a path or a text of the
/// graph holding an escape sequence or a bidirectional override reaches
/// the terminal as code points, never raw.
#[cfg(unix)]
#[test]
fn the_text_shows_a_hidden_character_of_a_path_or_a_decision_as_its_code_point() {
    let project = project(&[("on-src", "store", &["src"], ACCEPTED)]);
    let text = project.read("decisions/on-src.toml");
    let choice = "choice = \"Choice of on-src\"";
    project.write(
        "decisions/on-src.toml",
        &text.replace(
            choice,
            "choice = \"Choice \\u202E of \\u001B]0;owned\\u0007 src\"",
        ),
    );
    commit(&project);
    project.source("src/\u{1b}[2Jcleared.rs", "pub fn f() {}\n");

    let files = trurlic_ok(project.path(), &["review", "--section", "files"]);
    let report = trurlic_ok(project.path(), &["review"]);

    assert!(
        files.contains("\n  added src/<U+001B>[2Jcleared.rs\n"),
        "{files}"
    );
    assert!(
        report.contains("Choice <U+202E> of <U+001B>]0;owned<U+0007> src"),
        "{report}"
    );
    for printed in [&files, &report] {
        assert!(
            !printed.contains(['\u{1b}', '\u{202e}', '\u{7}']),
            "{printed:?}"
        );
    }
}

/// A decision file the index stages as bytes that do not read as a
/// decision leaves the graph's change unread, said with the side and the
/// file, and the code is judged all the same: the call succeeds.
#[test]
fn a_staged_graph_file_that_does_not_parse_leaves_the_graph_unread() {
    let project = on_both_functions();
    let path = project.node("decisions/on-load.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, "choice = [unclosed\n").unwrap();
    git(project.path(), &["add", "--all"]);
    std::fs::write(&path, text).unwrap();
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    git(project.path(), &["add", "src/store.rs"]);

    let report = json(&project, &["--staged"]);
    let text = trurlic_ok(project.path(), &["review", "--staged"]);

    let summary = &report["summary"];
    assert_eq!(summary["interdiff_read"], false, "{report}");
    let cause = summary["interdiff_cause"].as_str().unwrap();
    assert!(
        cause.starts_with(
            "the index holds `.trurlic/decisions/on-load.toml`, which does not read as its kind"
        ),
        "{cause}"
    );
    assert!(
        !cause.contains(&*project.path().to_string_lossy()),
        "{cause}"
    );
    assert_eq!(listed(&text), ["on-load"], "{text}");
    assert!(
        text.contains("The graph's changes are not read: the index holds"),
        "{text}"
    );
}

/// The work tree of a linked worktree is reviewed against where its
/// branch forked from the main work tree's `HEAD`, so a commit made on the
/// branch is part of the change.
#[test]
fn a_linked_worktree_is_reviewed_from_where_its_branch_forked() {
    let project = on_both_functions();
    let linked = project.path().join("linked");
    git(
        project.path(),
        &["worktree", "add", "--quiet", "-b", "feature", "linked"],
    );
    std::fs::write(linked.join("src/store.rs"), RUST.replace("    1", "    10")).unwrap();
    git(&linked, &["add", "--all"]);
    git(
        &linked,
        &["commit", "--quiet", "--no-verify", "-m", "on the branch"],
    );

    let report = trurlic_ok(&linked, &["review"]);
    let at_head = trurlic_ok(&linked, &["review", "--base", "HEAD"]);

    assert_eq!(listed(&report), ["on-load"], "{report}");
    assert!(!report.contains("against HEAD"), "{report}");
    assert_eq!(
        at_head,
        "Review of the working tree against HEAD: no change.\n"
    );
}

/// A decision file on disk the index does not hold is no decision of the
/// staged side: the staged review touches no decision it alone holds.
#[test]
fn a_decision_file_left_unstaged_is_no_decision_of_the_staged_side() {
    let project = project(&[]);
    let text = "component = \"store\"\nchoice = \"Choice of unstaged\"\nreason = \"Reason\"\n\
         alternatives = [\"Nothing: rejected\"]\nstatus = \"accepted\"\n\
         created = \"2026-01-01T00:00:00Z\"\n\
         anchors = [{ file = \"src/store.rs\", symbol = \"load\" }]\n";
    project.write("decisions/unstaged.toml", text);
    project.run_ok(&["fmt"]);
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    git(project.path(), &["add", "src/store.rs"]);

    let staged = trurlic_ok(project.path(), &["review", "--staged"]);

    assert_eq!(listed(&staged), Vec::<&str>::new(), "{staged}");
}
