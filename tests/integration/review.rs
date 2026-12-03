//! `trurlic review`: the decisions a change touched, the working tree or
//! the index against `HEAD`, over repositories built here. Which code a
//! change touches is `review`'s unit tests'; these hold what crosses the
//! binary: git's two sides, the files read of each, the report's text and
//! bound, and the refusals.

use crate::golden::assert_golden;
use crate::harness::{Project, git, trurlic, trurlic_ok, trurlic_refused};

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

/// The names of the decisions a report lists, in its order.
fn listed(report: &str) -> Vec<&str> {
    report
        .split("\n\n")
        .skip(1)
        .filter_map(|block| block.split(" (").next())
        .collect()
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

    assert_eq!(listed(&report), ["on-render", "on-app"]);
    assert!(
        report.contains("`app`, 2 changed paths under it"),
        "{report}"
    );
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
    assert!(
        report.contains("`src/store.rs`, the file was deleted"),
        "{report}"
    );
}

/// On a branch with no commit every file is added, compared with the
/// empty tree; the graph's own files are left out and counted.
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
    assert_eq!(listed(&report), ["on-load"]);
    assert!(report.contains("its definition was added"), "{report}");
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
        "Review of the working tree against HEAD: 1 changed path, no decision touched.\n"
    );
}

/// A path no anchor could name is refused, naming the rule.
#[test]
fn a_path_outside_the_code_root_is_refused() {
    let project = on_both_functions();

    let refused = trurlic_refused(project.path(), &["review", "../elsewhere"]);

    assert!(
        refused.contains("`../elsewhere`: a path to review"),
        "{refused}"
    );
    assert!(refused.contains("`..` segment"), "{refused}");
}

/// A project no git work tree holds cannot be reviewed, and says so.
#[test]
fn a_project_outside_git_is_refused() {
    let project = Project::shared();

    let refused = trurlic_refused(project.path(), &["review"]);

    assert!(refused.contains("no git work tree holds"), "{refused}");
}

/// More decisions touched than the report's budget holds are listed while
/// they fit, and the rest counted, with the call that narrows the review.
#[test]
fn a_report_past_its_budget_counts_the_decisions_it_leaves_out() {
    let long = "word ".repeat(45);
    let alternatives = format!("alternatives = [\"{long}\", \"{long}\", \"{long}\"]\n");
    let extra = format!("{alternatives}anchors = [{{ file = \"src\" }}]\n");
    let project = Project::init();
    for n in 0..60 {
        let text = crate::harness::decision("project", &format!("Rule {n}"), &extra);
        project.write(&format!("decisions/rule-{n:02}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    commit(&project);
    project.source("src/lib.rs", "pub fn changed() {}\n");

    let report = trurlic_ok(project.path(), &["review"]);

    let shown = listed(&report).len() - 1;
    assert!(report.len() <= 24 * 1024, "{}", report.len());
    assert!(shown > 0 && shown < 60, "{shown}");
    let more = format!("{} more decisions touched", 60 - shown);
    assert!(report.contains(&more), "{report}");
    assert!(
        report.trim_end().ends_with("trurlic review -- <path>..."),
        "{report}"
    );
}

/// The report of a change that touches each kind of anchor, a decision
/// of each label among them, in the order of a brief: a revision of one
/// that asks first shows the accepted choice standing, any other revision
/// the proposed choice binding, one a rule holds says so and asks first,
/// and one a test holds says so alone.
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
    ]);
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

    let report = trurlic_ok(project.path(), &["review"]);

    assert_golden("review.txt", &report);
}

/// Neither review writes the project's index, though a file whose time
/// moved leaves git's view of it stale, nor the code index's cache.
#[test]
fn a_review_writes_neither_the_index_nor_the_cache() {
    let project = on_both_functions();
    project.run_ok(&["check"]);
    // A time before any test ran: the file's stat no longer matches the index.
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    for file in ["src/store.rs", ".git/index"] {
        let file = std::fs::File::options()
            .write(true)
            .open(project.path().join(file));
        file.unwrap().set_modified(old).unwrap();
    }
    project.source("app/view.py", &PYTHON.replace("return 1", "return 0"));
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
    trurlic_ok(project.path(), &["review", "--staged"]);

    assert!(written() == before, "the index or the cache was written");
}

/// A symbol no side defines, as one a macro expands to, is reported when
/// its file changes, with the cause.
#[test]
fn a_symbol_neither_side_defines_is_reported_when_its_file_changes() {
    let project = project(&[(
        "on-generated",
        "store",
        &["src/made.rs::generated"],
        ACCEPTED,
    )]);
    project.source("src/made.rs", "make!(generated, 1);\n");
    commit(&project);
    project.source("src/made.rs", "make!(generated, 2);\n");

    let report = trurlic_ok(project.path(), &["review"]);

    assert!(
        report.contains("`src/made.rs::generated`, its file changed and its code cannot be judged: neither side defines what it names"),
        "{report}"
    );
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

    assert_eq!(listed(&report), ["on-app"]);
    assert!(report.starts_with("Review of the working tree against HEAD: 1 changed path, 1 decision touched.\nOf them: 1 path named in bytes that are not UTF-8"), "{report}");
    assert!(
        report.contains("`app`, 1 changed path under it"),
        "{report}"
    );
}

/// A decision that passes the report's budget alone is shown with its
/// alternatives counted, and the decisions after it still are.
#[test]
fn a_decision_past_the_budget_alone_is_shown_with_its_alternatives_counted() {
    let long = format!("Rejected {}", "word ".repeat(180).trim_end());
    let alternatives: Vec<String> = (0..60).map(|n| format!("\"{n} {long}\"")).collect();
    let huge = format!(
        "alternatives = [{}]\nanchors = [{{ file = \"src\" }}]\n",
        alternatives.join(", ")
    );
    let project = Project::init();
    project.write(
        "decisions/a-huge.toml",
        &crate::harness::decision("project", "Huge", &huge),
    );
    let small = "anchors = [{ file = \"src\" }]\n";
    project.write(
        "decisions/b-small.toml",
        &crate::harness::decision("project", "Small", small),
    );
    project.run_ok(&["fmt"]);
    commit(&project);
    project.source("src/lib.rs", "pub fn changed() {}\n");

    let report = trurlic_ok(project.path(), &["review"]);

    assert_eq!(listed(&report), ["a-huge", "b-small"]);
    assert!(
        report.contains("  choice: Huge\n  rejected: 60 alternatives left out to fit the report"),
        "{report}"
    );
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
    assert_eq!(listed(&staged), ["on-load", "on-file"], "{staged}");
    assert!(staged.contains("the file was deleted"), "{staged}");
}

/// A file staged and then restored on disk to `HEAD`'s bytes is no change
/// of the working tree, though the staged review still sees the change.
#[test]
fn a_file_restored_to_head_s_bytes_is_no_change_of_the_working_tree() {
    let project = project(&[
        ("on-file", "store", &["src/store.rs"], ACCEPTED),
        ("on-load", "store", &["src/store.rs::load"], ACCEPTED),
    ]);
    project.source("src/store.rs", &RUST.replace("    1", "    10"));
    git(project.path(), &["add", "src/store.rs"]);
    project.source("src/store.rs", RUST);

    let worked = trurlic_ok(project.path(), &["review"]);
    let staged = trurlic_ok(project.path(), &["review", "--staged"]);

    assert_eq!(
        worked,
        "Review of the working tree against HEAD: no change.\n"
    );
    assert_eq!(listed(&staged), ["on-load", "on-file"], "{staged}");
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
        report.starts_with("Review of the working tree against HEAD: 2 changed paths, 1 decision"),
        "{report}"
    );
    assert!(
        report.contains("`src`, 2 changed paths under it"),
        "{report}"
    );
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
    let made = std::process::Command::new("mkfifo")
        .arg(&file)
        .status()
        .unwrap();
    assert!(made.success());

    let mut review = crate::harness::trurlic(project.path())
        .arg("review")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while review.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > deadline {
            review.kill().unwrap();
            // A writer frees the reader that waits on the FIFO.
            drop(std::fs::OpenOptions::new().write(true).open(&file));
            panic!("the review waits on the FIFO");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let output = review.wait_with_output().unwrap();

    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert_eq!(listed(&report), ["on-file"], "{report}");
}

/// Under `core.fileMode=false` a file taken out of the index and kept with
/// `HEAD`'s bytes and another executable bit is no change: git would not
/// read the bit, and the mode of a path the index does not hold is not
/// compared.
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
