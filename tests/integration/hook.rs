//! The commit gate as git runs it: `trurlic install --git-hook` writes the
//! hooks, and a real `git commit` or `git merge` runs them with the
//! `trurlic` on `PATH`. The project is a crate whose `src/a.rs` an
//! accepted decision bars from naming anything; a commit that has it name
//! `src/b.rs` breaks the decision's rule. Each test judges what the commit
//! holds, never what the work tree does.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::golden::assert_golden;
use crate::harness::{Project, decision, git, isolated_git, trurlic};

/// What `src/a.rs` holds when it names nothing.
const CLEAN: &str = "pub fn g() {}\n";

/// What `src/a.rs` holds when it names `src/b.rs`, breaking the rule.
const BREAKING: &str = "use crate::b::f;\npub fn g() {\n    f();\n}\n";

/// The rule of `a-names-nothing`: `src/a.rs` names nothing outside itself.
const RULE: &str = r#"proof = { rule = { nodes = ["src/a.rs"] } }"#;

/// A committed crate under the decision `a-names-nothing`, `status`, its
/// `[hooks] commit` set to `mode`, the hooks installed.
fn gated(mode: &str, status: &str) -> Project {
    let project = Project::init();
    crate_sources(&project);
    rule_decision(&project, status, RULE);
    if mode == "block" {
        blocking(&project);
    }
    project.run_ok(&["fmt"]);
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "crate"],
    );
    install(project.path());
    project
}

/// The crate: `src/lib.rs` holding the modules `a` and `b`, `a` naming
/// nothing.
fn crate_sources(project: &Project) {
    project.source("Cargo.toml", "[package]\nname = \"p\"\n");
    project.source("src/lib.rs", "mod a;\nmod b;\n");
    project.source("src/a.rs", CLEAN);
    project.source("src/b.rs", "pub fn f() {}\n");
}

/// Write `a-names-nothing`, `status`, anchored on `src/a.rs`, holding
/// `proof`.
fn rule_decision(project: &Project, status: &str, proof: &str) {
    let lines = format!("anchors = [{{ file = \"src/a.rs\" }}]\n{proof}\n");
    let text = decision("project", "Module a names nothing", &lines)
        .replace("status = \"accepted\"", &format!("status = \"{status}\""));
    project.write("decisions/a-names-nothing.toml", &text);
}

/// Set `[hooks] commit = "block"` in `project.toml`.
fn blocking(project: &Project) {
    let toml = project.read("project.toml");
    project.write(
        "project.toml",
        &format!("{toml}\n[hooks]\ncommit = \"block\"\n"),
    );
}

/// Run `trurlic install --git-hook` in `dir`; it must succeed.
fn install(dir: &Path) -> String {
    installed(dir, &[])
}

/// Run `trurlic install --git-hook <args>` in `dir`; it must succeed.
fn installed(dir: &Path, args: &[&str]) -> String {
    let output = trurlic(dir)
        .args(["install", "--git-hook"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "install failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The `PATH` of the test process without any directory that holds a
/// `trurlic`, so a hook finds none.
fn path_without_trurlic() -> OsString {
    let path = std::env::var_os("PATH").unwrap();
    let dirs = std::env::split_paths(&path).filter(|dir| !dir.join("trurlic").exists());
    std::env::join_paths(dirs).unwrap()
}

/// [`path_without_trurlic`] with the built binary's directory first.
fn path_with_trurlic() -> OsString {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_trurlic"));
    let path = path_without_trurlic();
    let dirs =
        std::iter::once(bin.parent().unwrap().to_path_buf()).chain(std::env::split_paths(&path));
    std::env::join_paths(dirs).unwrap()
}

/// `git <args>` in `dir` as a person runs it, the hooks run with `path`:
/// isolated from the user's configuration, with a fixed identity, its
/// status unasserted.
fn git_run(dir: &Path, path: &OsString, args: &[&str]) -> Output {
    isolated_git(dir)
        .env("PATH", path)
        .args([
            "-c",
            "user.name=trurlic-tests",
            "-c",
            "user.email=tests@trurlic.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap()
}

/// `git commit --quiet -m change <args>` in `dir`, the hooks finding the
/// built `trurlic`.
fn commit(dir: &Path, args: &[&str]) -> Output {
    let mut all = vec!["commit", "--quiet", "-m", "change"];
    all.extend(args);
    git_run(dir, &path_with_trurlic(), &all)
}

/// The commit `HEAD` names in `dir`.
fn head(dir: &Path) -> String {
    let output = git(dir, &["rev-parse", "HEAD"]);
    String::from_utf8(output.stdout).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Assert `output`, a commit's, was refused by the gate for the broken
/// rule of `a-names-nothing`, and `HEAD` in `dir` is still `before`.
fn assert_refused(output: &Output, dir: &Path, before: &str) {
    let text = stderr(output);
    assert!(!output.status.success(), "the commit passed:\n{text}");
    assert!(text.contains("a-names-nothing"), "{text}");
    assert!(text.contains("trurlic review --staged"), "{text}");
    assert!(text.contains("the commit is refused"), "{text}");
    assert_eq!(head(dir), before);
}

/// Assert `output`, a commit's, passed and moved `HEAD` in `dir` from
/// `before`.
fn assert_committed(output: &Output, dir: &Path, before: &str) {
    assert!(output.status.success(), "refused:\n{}", stderr(output));
    assert_ne!(head(dir), before);
}

#[test]
fn a_commit_that_breaks_an_accepted_rule_is_refused_where_the_gate_blocks() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "src/a.rs"]);

    let output = commit(project.path(), &[]);

    assert_refused(&output, project.path(), &before);
    assert!(stderr(&output).contains("error:"), "{}", stderr(&output));
}

/// A commit whose staged decision does not read as its kind cannot be
/// judged: where the gate blocks it is refused, naming the file, though
/// the disk's decision reads.
#[test]
fn a_commit_whose_staged_decision_does_not_read_is_refused_where_the_gate_blocks() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    let text = project.read("decisions/a-names-nothing.toml");
    project.write("decisions/a-names-nothing.toml", "choice = [unclosed\n");
    git(project.path(), &["add", "--all"]);
    project.write("decisions/a-names-nothing.toml", &text);

    let output = commit(project.path(), &[]);

    let text = stderr(&output);
    assert!(!output.status.success(), "the commit passed:\n{text}");
    assert!(text.contains("could not be checked"), "{text}");
    assert!(
        text.contains("`.trurlic/decisions/a-names-nothing.toml`, which does not read"),
        "{text}"
    );
    assert_eq!(head(project.path()), before);
}

/// A commit whose staged `project.toml` does not read is refused as one
/// whose staged decision does not read, though the disk's reads.
#[test]
fn a_commit_whose_staged_project_toml_does_not_read_is_refused_where_the_gate_blocks() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    let text = project.read("project.toml");
    project.write("project.toml", "this is not TOML\n");
    git(project.path(), &["add", "--all"]);
    project.write("project.toml", &text);

    let output = commit(project.path(), &[]);

    let text = stderr(&output);
    assert!(!output.status.success(), "the commit passed:\n{text}");
    assert!(text.contains("could not be checked"), "{text}");
    assert!(
        text.contains("`.trurlic/project.toml`, which does not read"),
        "{text}"
    );
    assert_eq!(head(project.path()), before);
}

#[test]
fn a_commit_that_breaks_an_accepted_rule_is_reported_and_made_where_the_gate_reports() {
    let project = gated("report", "accepted");
    let before = head(project.path());
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "src/a.rs"]);

    let output = commit(project.path(), &[]);

    assert_committed(&output, project.path(), &before);
    let text = stderr(&output);
    assert!(text.contains("a-names-nothing"), "{text}");
    assert!(text.contains("trurlic review --staged"), "{text}");
}

/// A commit that stages `[hooks] commit = "report"` beside a break is
/// judged by the `"block"` at `HEAD`, and its output names the change.
#[test]
fn a_commit_that_stages_report_beside_a_break_is_refused_where_head_blocks() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    let toml = project.read("project.toml");
    let reporting = toml.replace("\n[hooks]\ncommit = \"block\"\n", "");
    assert_ne!(reporting, toml, "no [hooks] table to take out:\n{toml}");
    project.write("project.toml", &reporting);
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "--all"]);

    let output = commit(project.path(), &[]);

    assert_refused(&output, project.path(), &before);
    assert_golden("hook_mode_lowered.txt", &stderr(&output));
}

/// Set `placement = "shared"` in `project.toml` on disk and take out its
/// `[hooks] commit = "block"`.
fn stating_shared(project: &Project) {
    let toml = project.read("project.toml");
    let shared = toml
        .replace("\n[hooks]\ncommit = \"block\"\n", "")
        .replace("placement = \"tracked\"", "placement = \"shared\"");
    let stated = ["placement = \"tracked\"", "commit = \"block\""];
    assert!(!stated.iter().any(|line| shared.contains(line)), "{shared}");
    project.write("project.toml", &shared);
}

/// A commit that stages `placement = "shared"` and `[hooks] commit =
/// "report"` beside a break, while the project's git holds the graph on
/// both sides, is judged as tracked by the `"block"` at `HEAD`, and its
/// output names both changes.
#[test]
fn a_commit_that_stages_shared_beside_a_break_is_judged_as_tracked_where_head_blocks() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    stating_shared(&project);
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "--all"]);

    let output = commit(project.path(), &[]);

    assert_refused(&output, project.path(), &before);
    assert_golden("hook_placement_changed.txt", &stderr(&output));
}

/// The index holds the graph as `HEAD` does, so `placement = "shared"`
/// and `"report"` on disk alone judge nothing.
#[test]
fn a_disk_that_states_shared_beside_a_staged_break_is_refused_where_the_index_blocks() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "src/a.rs"]);
    stating_shared(&project);

    let output = commit(project.path(), &[]);

    assert_refused(&output, project.path(), &before);
}

/// [`stating_shared`], and the graph taken out of the index, as the move
/// to `shared` is made.
fn moved_to_shared(project: &Project) {
    stating_shared(project);
    git(
        project.path(),
        &["rm", "-r", "--cached", "--quiet", ".trurlic"],
    );
}

/// The move from `tracked` to `shared` commits under the gate, which names
/// it.
#[test]
fn a_commit_that_takes_the_graph_out_of_git_passes_and_says_so() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    moved_to_shared(&project);

    let output = commit(project.path(), &[]);

    assert_committed(&output, project.path(), &before);
    let text = stderr(&output);
    assert!(
        text.contains("project.toml: the commit takes `.trurlic/` out of the project's git"),
        "{text}"
    );
}

/// A commit that takes the graph out of the project's git beside a break
/// is judged by the graph on disk, held to the `"block"` at `HEAD`.
#[test]
fn a_commit_that_takes_the_graph_out_of_git_beside_a_break_is_refused_where_head_blocks() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    moved_to_shared(&project);
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "src/a.rs"]);

    let output = commit(project.path(), &[]);

    assert_refused(&output, project.path(), &before);
    assert_golden("hook_graph_left_git.txt", &stderr(&output));
}

#[test]
fn a_commit_that_stages_block_beside_a_break_is_refused_where_head_reports() {
    let project = gated("report", "accepted");
    let before = head(project.path());
    blocking(&project);
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "--all"]);

    let output = commit(project.path(), &[]);

    assert_refused(&output, project.path(), &before);
    let text = stderr(&output);
    assert!(
        text.contains(
            "project.toml: the commit changes `[hooks] commit` from \"report\" to \"block\""
        ),
        "{text}"
    );
}

#[test]
fn a_commit_that_breaks_nothing_passes_and_prints_nothing() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    project.source("src/b.rs", "pub fn f() {}\npub fn h() {}\n");
    git(project.path(), &["add", "src/b.rs"]);

    let output = commit(project.path(), &[]);

    assert_committed(&output, project.path(), &before);
    assert_eq!(stderr(&output), "");
}

#[test]
fn a_rule_of_a_decision_never_accepted_is_reported_and_never_refuses() {
    let project = gated("block", "accepted");
    let dir = project.path();
    // Anchored away from `src/a.rs`, so the commit touches none of it.
    let text = decision("project", "Module a names nothing", &format!("{RULE}\n"))
        .replace("status = \"accepted\"", "status = \"proposed\"");
    project.write(
        "decisions/a-names-nothing.toml",
        &format!("{text}anchors = [{{ file = \"src/lib.rs\" }}]\n"),
    );
    project.run_ok(&["fmt"]);
    git(dir, &["add", "--all"]);
    git(dir, &["commit", "--quiet", "--no-verify", "-m", "proposed"]);
    let before = head(dir);
    project.source("src/a.rs", BREAKING);
    git(dir, &["add", "src/a.rs"]);

    let output = commit(dir, &[]);

    assert_committed(&output, dir, &before);
    let text = stderr(&output);
    assert!(
        text.contains("rule of `a-names-nothing` is broken"),
        "{text}"
    );
    assert!(!text.contains("pending:"), "{text}");
}

#[test]
fn without_trurlic_on_path_the_hook_says_so_and_lets_the_commit_through() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "src/a.rs"]);
    let args = ["commit", "--quiet", "-m", "change"];

    let output = git_run(project.path(), &path_without_trurlic(), &args);

    assert_committed(&output, project.path(), &before);
    let text = stderr(&output);
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.contains("trurlic is not on PATH"), "{text}");
}

#[test]
fn an_unstaged_break_passes_and_a_staged_one_fixed_only_on_disk_is_refused() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    // Staged clean, the work tree breaking: the commit holds no break.
    project.source("src/b.rs", "pub fn f() {}\npub fn h() {}\n");
    git(project.path(), &["add", "src/b.rs"]);
    project.source("src/a.rs", BREAKING);
    let output = commit(project.path(), &[]);
    assert_committed(&output, project.path(), &before);

    // Staged breaking, the work tree clean: the commit holds the break.
    let before = head(project.path());
    git(project.path(), &["add", "src/a.rs"]);
    project.source("src/a.rs", CLEAN);
    let output = commit(project.path(), &[]);
    assert_refused(&output, project.path(), &before);
}

#[test]
fn commit_all_is_judged_on_the_work_tree_s_changes_it_stages() {
    let project = gated("block", "accepted");
    let before = head(project.path());
    project.source("src/a.rs", BREAKING);

    let output = commit(project.path(), &["--all"]);

    assert_refused(&output, project.path(), &before);
}

#[test]
fn a_commit_of_named_paths_is_judged_on_them_alone() {
    let project = gated("block", "accepted");
    // The break is staged, but the commit holds `src/b.rs` alone.
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "src/a.rs"]);
    project.source("src/b.rs", "pub fn f() {}\npub fn h() {}\n");
    let before = head(project.path());

    let output = commit(project.path(), &["--", "src/b.rs"]);
    assert_committed(&output, project.path(), &before);

    // The break named: refused.
    let before = head(project.path());
    let output = commit(project.path(), &["--", "src/a.rs"]);
    assert_refused(&output, project.path(), &before);
}

#[test]
fn an_amend_is_judged_on_the_commit_it_makes() {
    let project = gated("block", "accepted");
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "src/a.rs"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "broken"],
    );
    let before = head(project.path());

    let output = commit(project.path(), &["--amend", "--no-edit"]);
    assert_refused(&output, project.path(), &before);

    project.source("src/a.rs", "pub fn g() {}\npub fn k() {}\n");
    git(project.path(), &["add", "src/a.rs"]);
    let output = commit(project.path(), &["--amend", "--no-edit"]);
    assert_committed(&output, project.path(), &before);
}

#[test]
fn a_merge_git_commits_itself_is_judged_on_its_result() {
    let project = gated("block", "accepted");
    let dir = project.path();
    git(dir, &["switch", "--quiet", "-c", "side"]);
    project.source("src/a.rs", BREAKING);
    git(dir, &["add", "src/a.rs"]);
    git(dir, &["commit", "--quiet", "--no-verify", "-m", "side"]);
    git(dir, &["switch", "--quiet", "main"]);
    project.source("src/b.rs", "pub fn f() {}\npub fn h() {}\n");
    git(dir, &["add", "src/b.rs"]);
    git(dir, &["commit", "--quiet", "--no-verify", "-m", "main"]);
    let before = head(dir);

    let args = ["merge", "--quiet", "--no-ff", "-m", "merge", "side"];
    let output = git_run(dir, &path_with_trurlic(), &args);

    assert_refused(&output, dir, &before);
}

#[test]
fn the_first_commit_of_an_unborn_branch_is_judged() {
    let project = Project::init_uncommitted();
    crate_sources(&project);
    rule_decision(&project, "accepted", RULE);
    blocking(&project);
    project.run_ok(&["fmt"]);
    install(project.path());
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "--all"]);

    let output = commit(project.path(), &[]);
    assert!(!output.status.success(), "the commit passed");
    assert!(
        stderr(&output).contains("a-names-nothing"),
        "{}",
        stderr(&output)
    );

    project.source("src/a.rs", CLEAN);
    git(project.path(), &["add", "src/a.rs"]);
    let output = commit(project.path(), &[]);
    assert!(output.status.success(), "refused:\n{}", stderr(&output));
}

#[test]
fn a_staged_decision_is_judged_against_the_staged_code_not_the_disk_s() {
    let project = gated("block", "accepted");
    let dir = project.path();
    // `src/a.rs` names `b`, which the rule allows once its revision does.
    let allows = r#"proof = { rule = { nodes = ["src/a.rs"], names_only = ["src/b.rs"] } }"#;
    let graph = |proof: &str| {
        rule_decision(&project, "accepted", proof);
        project.run_ok(&["fmt"]);
    };
    graph(allows);
    project.source("src/a.rs", BREAKING);
    git(dir, &["add", "--all"]);
    git(dir, &["commit", "--quiet", "--no-verify", "-m", "allowed"]);

    // A commit of the graph alone that bars it again, the disk's graph
    // still allowing it: wrong.
    graph(RULE);
    git(dir, &["add", ".trurlic"]);
    graph(allows);
    let before = head(dir);
    let output = commit(dir, &[]);
    assert_refused(&output, dir, &before);

    // Barred in `HEAD` and on disk, allowed by the staged graph: right.
    git(dir, &["reset", "--quiet"]);
    graph(RULE);
    git(dir, &["add", ".trurlic"]);
    git(dir, &["commit", "--quiet", "--no-verify", "-m", "barred"]);
    graph(allows);
    git(dir, &["add", ".trurlic"]);
    graph(RULE);
    let before = head(dir);
    let output = commit(dir, &[]);
    assert_committed(&output, dir, &before);
}

/// A blocking crate whose `a-names-nothing`, of `project`, which
/// `[ownership] ask_first` lists by default, waits proposed, committed.
fn asking() -> Project {
    let project = gated("block", "accepted");
    let dir = project.path();
    rule_decision(&project, "proposed", "");
    project.run_ok(&["fmt"]);
    git(dir, &["add", "--all"]);
    git(dir, &["commit", "--quiet", "--no-verify", "-m", "asks"]);
    project
}

/// Assert `output`, a commit's, was refused for the pending proposal of
/// `a-names-nothing`, and `HEAD` in `dir` is still `before`.
fn assert_pending(output: &Output, dir: &Path, before: &str) {
    let text = stderr(output);
    assert!(!output.status.success(), "the commit passed:\n{text}");
    assert!(text.contains("pending:"), "{text}");
    assert!(text.contains("trurlic accept a-names-nothing"), "{text}");
    assert_eq!(head(dir), before);
}

#[test]
fn a_change_touching_a_pending_decision_that_asks_first_is_refused() {
    let project = asking();
    let dir = project.path();
    let before = head(dir);
    project.source("src/a.rs", "pub fn g() {}\npub fn k() {}\n");
    git(dir, &["add", "src/a.rs"]);

    let output = commit(dir, &[]);

    assert_pending(&output, dir, &before);
}

/// A commit that empties `[ownership] ask_first` beside a change of a
/// decision it lists is judged by `HEAD`'s list, and its output names the
/// change.
#[test]
fn a_commit_that_takes_a_component_out_of_ask_first_is_judged_by_head_s_list() {
    let project = asking();
    let dir = project.path();
    let before = head(dir);
    let toml = project.read("project.toml");
    let lowered = toml.replace("[hooks]", "[ownership]\nask_first = []\n\n[hooks]");
    assert_ne!(lowered, toml, "no [hooks] table:\n{toml}");
    project.write("project.toml", &lowered);
    project.source("src/a.rs", "pub fn g() {}\npub fn k() {}\n");
    git(dir, &["add", "--all"]);

    let output = commit(dir, &[]);

    assert_pending(&output, dir, &before);
    assert_golden("hook_ask_first_lowered.txt", &stderr(&output));
}

#[test]
fn an_accepted_decision_proposed_again_is_reported_and_never_refuses() {
    let project = gated("block", "accepted");
    let dir = project.path();
    let revised = decision("project", "Module a names nothing at all", "")
        .replace("status = \"accepted\"", "status = \"proposed\"");
    let lines = format!(
        "{revised}anchors = [{{ file = \"src/a.rs\" }}]\n{RULE}\n\n[accepted_text]\nchoice = \
         \"Module a names nothing\"\nreason = \"Recorded so the test has a decision to read\"\n{RULE}\n"
    );
    project.write("decisions/a-names-nothing.toml", &lines);
    project.run_ok(&["fmt"]);
    git(dir, &["add", ".trurlic"]);
    let before = head(dir);

    let output = commit(dir, &[]);

    assert_committed(&output, dir, &before);
    let text = stderr(&output);
    assert!(text.contains("accepted: `a-names-nothing`"), "{text}");
    assert!(text.contains("is revised"), "{text}");
    assert!(text.contains("`trurlic accept a-names-nothing`"), "{text}");
}

#[test]
fn a_removal_of_an_accepted_decision_waiting_for_the_owner_is_reported() {
    let project = gated("block", "accepted");
    let dir = project.path();
    let batch = serde_json::json!({
        "origin": "drop the rule",
        "ops": [{ "op": "remove", "name": "a-names-nothing" }],
    });
    let applied = project.apply(&batch, &[]);
    assert!(applied.status.success(), "{}", stderr(&applied));
    git(dir, &["add", ".trurlic"]);
    let before = head(dir);

    let output = commit(dir, &[]);

    assert_committed(&output, dir, &before);
    let text = stderr(&output);
    assert!(text.contains("accepted: `a-names-nothing`"), "{text}");
    assert!(text.contains("is removed"), "{text}");
}

#[test]
fn an_anchor_another_worktree_holds_is_pending_and_never_refuses() {
    let project = gated("block", "accepted");
    let dir = project.path();
    let anchors = "anchors = [{ file = \"src/b.rs\", symbol = \"h\" }]\n";
    project.write(
        "decisions/b-gets-h.toml",
        &decision("project", "Module b gets h", anchors),
    );
    project.run_ok(&["fmt"]);
    git(dir, &["add", "--all"]);
    git(dir, &["commit", "--quiet", "--no-verify", "-m", "b gets h"]);
    let outer = tempfile::TempDir::new().unwrap();
    let linked = outer.path().join("linked");
    let linked_arg = linked.to_str().unwrap();
    git(dir, &["worktree", "add", "--quiet", "-b", "h", linked_arg]);
    std::fs::write(linked.join("src/b.rs"), "pub fn f() {}\npub fn h() {}\n").unwrap();
    let before = head(dir);
    project.source("src/b.rs", "pub fn f() {}\npub fn k() {}\n");
    git(dir, &["add", "src/b.rs"]);

    let output = commit(dir, &[]);

    assert_committed(&output, dir, &before);
    let text = stderr(&output);
    assert!(text.contains("note:"), "{text}");
    assert!(text.contains("src/b.rs::h"), "{text}");
}

#[test]
fn install_writes_where_core_hooks_path_points() {
    let project = gated("block", "accepted");
    let dir = project.path();
    git(dir, &["config", "core.hooksPath", "hooks"]);

    let printed = install(dir);

    assert!(dir.join("hooks/pre-commit").is_file(), "{printed}");
    assert!(dir.join("hooks/pre-merge-commit").is_file(), "{printed}");
    let before = head(dir);
    project.source("src/a.rs", BREAKING);
    git(dir, &["add", "src/a.rs"]);
    assert_refused(&commit(dir, &[]), dir, &before);
}

#[test]
fn install_in_a_linked_worktree_gates_its_commits() {
    let project = gated("block", "accepted");
    let outer = tempfile::TempDir::new().unwrap();
    let linked = outer.path().join("linked");
    let linked_arg = linked.to_str().unwrap();
    git(
        project.path(),
        &["worktree", "add", "--quiet", "-b", "other", linked_arg],
    );
    installed(project.path(), &["--remove"]);

    let printed = install(&linked);

    let hooks = project.path().join(".git/hooks");
    assert!(hooks.join("pre-commit").is_file(), "{printed}");
    let before = head(&linked);
    std::fs::write(linked.join("src/a.rs"), BREAKING).unwrap();
    git(&linked, &["add", "src/a.rs"]);
    assert_refused(&commit(&linked, &[]), &linked, &before);
}

#[test]
fn install_refuses_a_hook_of_the_owner_s_and_prints_the_line_to_add() {
    let project = gated("block", "accepted");
    let dir = project.path();
    installed(dir, &["--remove"]);
    let owned = dir.join(".git/hooks/pre-commit");
    std::fs::write(&owned, "#!/bin/sh\nmake lint\n").unwrap();

    let output = trurlic(dir)
        .args(["install", "--git-hook"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    let line = "trurlic hook pre-commit || { [ $? -ne 1 ] || exit 1; }";
    assert!(text.contains(line), "{text}");
    assert_eq!(
        std::fs::read_to_string(&owned).unwrap(),
        "#!/bin/sh\nmake lint\n"
    );
    assert!(!dir.join(".git/hooks/pre-merge-commit").exists());
    let output = trurlic(dir)
        .args(["install", "--git-hook", "--remove"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(owned.is_file());
}

#[test]
fn install_twice_writes_nothing_and_remove_deletes_its_hooks_alone() {
    let project = gated("block", "accepted");
    let dir = project.path();
    let hook = dir.join(".git/hooks/pre-commit");
    let written = std::fs::read(&hook).unwrap();

    let again = install(dir);

    assert!(again.contains("pre-commit: current"), "{again}");
    assert!(again.contains("pre-merge-commit: current"), "{again}");
    assert_eq!(std::fs::read(&hook).unwrap(), written);
    let removed = installed(dir, &["--remove"]);
    assert!(removed.contains("pre-commit: removed"), "{removed}");
    assert!(!hook.exists());
    assert!(!dir.join(".git/hooks/pre-merge-commit").exists());
    let none = installed(dir, &["--remove"]);
    assert!(none.contains("pre-commit: none to remove"), "{none}");
}

#[test]
fn the_gate_where_no_graph_is_lets_the_commit_through_silently() {
    let project = Project::without_store();
    git(project.path(), &["init", "--quiet"]);

    let output = trurlic(project.path())
        .args(["hook", "pre-commit"])
        .output()
        .unwrap();

    assert!(output.status.success());
    assert_eq!(stderr(&output), "");
}

/// A commit that breaks `project.toml` on disk and in the index beside a
/// break cannot be judged, and `"block"` in `HEAD`'s, read for a graph
/// below the top of the work tree, refuses it.
#[test]
fn a_project_toml_the_gate_cannot_read_is_refused_where_head_blocks() {
    let (top, sub) = below_the_top();
    let dir = top.path();
    install(&sub);
    let before = head(dir);
    std::fs::write(sub.join(".trurlic/project.toml"), "this is not TOML\n").unwrap();
    std::fs::write(sub.join("src/a.rs"), BREAKING).unwrap();
    git(dir, &["add", "--all"]);

    let output = commit(dir, &[]);

    let text = stderr(&output);
    assert!(!output.status.success(), "the commit passed:\n{text}");
    assert!(text.contains("could not be checked"), "{text}");
    assert!(text.contains("project.toml"), "{text}");
    assert!(text.contains("--no-verify"), "{text}");
    assert_eq!(head(dir), before);
}

#[test]
fn a_project_toml_the_gate_cannot_read_lets_the_commit_through_where_head_reports() {
    let project = gated("report", "accepted");
    let before = head(project.path());
    project.write("project.toml", "this is not TOML\n");
    git(project.path(), &["add", "--all"]);

    let output = commit(project.path(), &[]);

    assert_committed(&output, project.path(), &before);
    let text = stderr(&output);
    assert!(text.contains("the commit is not checked"), "{text}");
}

#[test]
fn an_unmerged_index_is_never_judged_as_a_commit() {
    let project = gated("block", "accepted");
    let dir = project.path();
    git(dir, &["switch", "--quiet", "-c", "side"]);
    project.source("src/b.rs", "pub fn f() {}\npub fn side() {}\n");
    git(dir, &["commit", "--quiet", "--no-verify", "-am", "side"]);
    git(dir, &["switch", "--quiet", "main"]);
    project.source("src/b.rs", "pub fn f() {}\npub fn main() {}\n");
    git(dir, &["commit", "--quiet", "--no-verify", "-am", "main"]);
    let merge = git_run(dir, &path_with_trurlic(), &["merge", "--quiet", "side"]);
    assert!(!merge.status.success(), "the merge has no conflict");
    let before = head(dir);

    // Git refuses the commit before it runs a hook.
    let output = commit(dir, &[]);
    assert!(!output.status.success());
    assert!(!stderr(&output).contains("trurlic"), "{}", stderr(&output));
    assert_eq!(head(dir), before);

    // The gate run by hand names the paths and judges nothing.
    let output = trurlic(dir).args(["hook", "pre-commit"]).output().unwrap();
    let text = stderr(&output);
    assert!(!output.status.success(), "an unmerged index passed: {text}");
    assert!(text.contains("could not be checked"), "{text}");
    assert!(text.contains("src/b.rs unmerged"), "{text}");
}

/// A `trurlic` in `dir`/stub that runs `script`, and a `PATH` that finds
/// it before the built one: an older binary, or one that dies.
fn stub_trurlic(dir: &Path, script: &str) -> OsString {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("stub");
    std::fs::create_dir_all(&bin).unwrap();
    let stub = bin.join("trurlic");
    std::fs::write(&stub, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = path_with_trurlic();
    let dirs = std::iter::once(bin).chain(std::env::split_paths(&path));
    std::env::join_paths(dirs).unwrap()
}

#[test]
fn the_gate_s_refusal_alone_exits_one() {
    let project = gated("block", "accepted");
    project.source("src/a.rs", BREAKING);
    git(project.path(), &["add", "src/a.rs"]);

    let output = trurlic(project.path())
        .args(["hook", "pre-commit"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let usage = trurlic(project.path()).arg("hook").output().unwrap();
    assert_eq!(usage.status.code(), Some(2), "{}", stderr(&usage));
}

#[test]
fn a_trurlic_with_no_gate_or_that_dies_lets_the_commit_through_with_a_line() {
    let project = gated("block", "accepted");
    let dir = project.path();
    let scripts = [
        (
            "usage",
            "echo \"error: unrecognized subcommand 'hook'\" >&2; exit 2",
        ),
        ("not runnable", "exit 126"),
        ("not found", "exit 127"),
        ("killed", "kill -TERM $$"),
    ];
    for (n, (what, script)) in scripts.into_iter().enumerate() {
        let path = stub_trurlic(dir, script);
        project.source("src/a.rs", &format!("{BREAKING}// {n}\n"));
        git(dir, &["add", "src/a.rs"]);
        let before = head(dir);

        let output = git_run(dir, &path, &["commit", "--quiet", "-m", what]);

        assert_committed(&output, dir, &before);
        let text = stderr(&output);
        assert!(text.contains("gave no verdict"), "{what}: {text}");
    }
}

/// A repository whose graph sits in `sub/` below its top, holding the
/// crate under `a-names-nothing`, blocking and committed.
fn below_the_top() -> (tempfile::TempDir, PathBuf) {
    let top = tempfile::TempDir::new().unwrap();
    let sub = top.path().join("sub");
    std::fs::create_dir_all(sub.join("src")).unwrap();
    git(top.path(), &["init", "--quiet", "--initial-branch=main"]);
    for (file, text) in [
        ("Cargo.toml", "[package]\nname = \"p\"\n"),
        ("src/lib.rs", "mod a;\nmod b;\n"),
        ("src/a.rs", CLEAN),
        ("src/b.rs", "pub fn f() {}\n"),
    ] {
        std::fs::write(sub.join(file), text).unwrap();
    }
    let init = trurlic(&sub)
        .args(["init", "--placement", "tracked"])
        .output()
        .unwrap();
    assert!(init.status.success(), "{}", stderr(&init));
    let lines = format!("anchors = [{{ file = \"src/a.rs\" }}]\n{RULE}\n");
    let graph = sub.join(".trurlic");
    let text = decision("project", "Module a names nothing", &lines);
    std::fs::write(graph.join("decisions/a-names-nothing.toml"), text).unwrap();
    let toml = std::fs::read_to_string(graph.join("project.toml")).unwrap();
    let toml = format!("{toml}\n[hooks]\ncommit = \"block\"\n");
    std::fs::write(graph.join("project.toml"), toml).unwrap();
    let fmt = trurlic(&sub).arg("fmt").output().unwrap();
    assert!(fmt.status.success(), "{}", stderr(&fmt));
    git(top.path(), &["add", "--all"]);
    git(
        top.path(),
        &["commit", "--quiet", "--no-verify", "-m", "sub"],
    );
    (top, sub)
}

#[test]
fn a_graph_below_the_top_of_the_work_tree_gates_the_commits_made_there() {
    let (top, sub) = below_the_top();
    let dir = top.path();

    let printed = install(&sub.join("src"));

    let hook = std::fs::read_to_string(dir.join(".git/hooks/pre-commit")).unwrap();
    assert!(hook.contains("\ngate 'sub'\n"), "{printed}\n{hook}");
    let before = head(dir);
    std::fs::write(sub.join("src/a.rs"), BREAKING).unwrap();
    git(dir, &["add", "sub/src/a.rs"]);
    assert_refused(&commit(dir, &[]), dir, &before);
    let again = install(&sub);
    assert!(again.contains("pre-commit: current"), "{again}");
}

#[test]
fn one_hook_runs_the_gate_of_each_graph_installed_into_it() {
    let (top, sub) = below_the_top();
    let dir = top.path();
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let init = trurlic(&other)
        .args(["init", "--placement", "tracked"])
        .output()
        .unwrap();
    assert!(init.status.success(), "{}", stderr(&init));
    git(dir, &["add", "--all"]);
    git(dir, &["commit", "--quiet", "--no-verify", "-m", "other"]);
    install(&sub);

    install(&other);

    let path = dir.join(".git/hooks/pre-commit");
    let hook = std::fs::read_to_string(&path).unwrap();
    assert!(hook.contains("\ngate 'other'\ngate 'sub'\n"), "{hook}");
    installed(&other, &["--remove"]);
    let hook = std::fs::read_to_string(&path).unwrap();
    assert!(hook.contains("\ngate 'sub'\nexit"), "{hook}");
    installed(&sub, &["--remove"]);
    assert!(!path.exists());
}

#[test]
fn a_graph_whose_directory_a_shell_could_misread_gets_no_hook() {
    let top = tempfile::TempDir::new().unwrap();
    let sub = top.path().join("it's here");
    std::fs::create_dir_all(&sub).unwrap();
    git(top.path(), &["init", "--quiet"]);
    let init = trurlic(&sub)
        .args(["init", "--placement", "tracked"])
        .output()
        .unwrap();
    assert!(init.status.success(), "{}", stderr(&init));

    let output = trurlic(&sub)
        .args(["install", "--git-hook"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("would have to quote"),
        "{}",
        stderr(&output)
    );
    assert!(!top.path().join(".git/hooks/pre-commit").exists());
}

#[test]
fn no_control_byte_of_a_staged_name_or_text_reaches_the_terminal() {
    let project = gated("block", "accepted");
    let dir = project.path();
    let hostile = "decisions/a\u{1b}]0;owned\u{7}\u{1b}[2J.toml";
    // A text that parses, so the gate judges and prints it, and one that
    // does not, so the gate prints why it could not judge.
    for choice in ["Choice \\u001b[31mred\\u001b[0m", "Choice \u{1b}[31mred"] {
        project.write(hostile, &decision("project", choice, ""));
        git(dir, &["add", "--all"]);
        let before = head(dir);

        let output = commit(dir, &[]);

        let text = stderr(&output);
        assert!(
            !output.status.success(),
            "the hostile graph passed:\n{text}"
        );
        assert_eq!(head(dir), before);
        assert!(text.contains("<U+001B>"), "{text}");
        let raw = text
            .chars()
            .filter(|c| c.is_control() && !matches!(c, '\n' | '\t'));
        assert_eq!(raw.count(), 0, "{text:?}");
    }
}

/// [`gated`] under `block`, with a repository of its own at `sub` that
/// the project's index holds as a submodule's gitlink, and an accepted
/// decision on `s` in its `lib.rs`, which `check` finds where it is.
fn with_submodule() -> Project {
    let project = gated("block", "accepted");
    let sub = project.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    std::fs::write(sub.join("lib.rs"), "pub fn s() -> u32 {\n    1\n}\n").unwrap();
    git(&sub, &["init", "--quiet"]);
    git(&sub, &["add", "--all"]);
    git(&sub, &["commit", "--quiet", "-m", "s"]);
    let anchors = "anchors = [{ file = \"sub/lib.rs\", symbol = \"s\" }]\n";
    project.write(
        "decisions/on-sub.toml",
        &decision("project", "Choice of on-sub", anchors),
    );
    project.run_ok(&["fmt"]);
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "sub"],
    );
    project.run_ok(&["check"]);
    project
}

/// The index holds a submodule as one gitlink: an anchor inside it is read
/// as the disk has it, so a commit of other code, and one that bumps the
/// submodule, pass where the gate blocks; one that removes it loses the
/// anchored file and is refused.
#[test]
fn an_anchor_inside_a_submodule_is_read_as_the_disk_has_it() {
    let project = with_submodule();
    let dir = project.path();
    project.source("src/b.rs", "pub fn f() {}\npub fn g() {}\n");
    git(dir, &["add", "src/b.rs"]);
    let before = head(dir);
    let unrelated = commit(dir, &[]);
    assert_committed(&unrelated, dir, &before);

    let sub = dir.join("sub");
    std::fs::write(sub.join("lib.rs"), "pub fn s() -> u32 {\n    2\n}\n").unwrap();
    git(&sub, &["commit", "--quiet", "--all", "-m", "bump"]);
    git(dir, &["add", "sub"]);
    let before = head(dir);
    let bumped = commit(dir, &[]);
    assert_committed(&bumped, dir, &before);

    git(dir, &["rm", "--quiet", "-r", "--cached", "sub"]);
    let before = head(dir);
    let removed = commit(dir, &[]);
    let text = stderr(&removed);
    assert!(!removed.status.success(), "the removal passed:\n{text}");
    assert!(text.contains("on-sub"), "{text}");
    assert_eq!(head(dir), before);
}
