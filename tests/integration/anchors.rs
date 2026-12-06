//! The anchor findings of `status` and `check`: an anchor that names
//! nothing is stale on an accepted decision in `check`, which fails on it
//! as on an ambiguous one, unresolved on a proposed one, a note that names
//! the change that deleted it, and unresolved in `status`, which runs no
//! git in the project, whatever the status; a weak anchor is a
//! warning, and so is a replaced one, whose file's history shows the loss
//! of its whole path while it resolves through a path it only ends, which
//! a listed repair alone writes. `status --section anchors` prints a line
//! per finding for a terminal, gives the same bytes cold and warm, and is
//! read in a tree with no git. The pending findings of a linked worktree
//! are `placement.rs`'s, whose trees they need.

use std::fs;

use serde_json::{Value, json};

use crate::harness::{McpClient, Project, anchored, git};

/// A project with a source tree: `src/lib.rs` defines `open`, a `Book`
/// with a field and a method `pages`, a `Shelf` with a field `pages`, and
/// a `Runner` with a method `run`, a name nine other files define as a
/// function.
fn project() -> Project {
    let project = Project::init();
    project.source(
        "src/lib.rs",
        "pub fn open() {}\npub struct Runner;\nimpl Runner { pub fn run(&self) {} }\n\
         pub struct Book { pages: u32 }\n\
         impl Book { pub fn pages(&self) -> u32 { self.pages } }\n\
         pub struct Shelf { pages: u32 }\n",
    );
    for n in 1..10 {
        project.source(&format!("src/m{n}.rs"), "pub fn run() {}\n");
    }
    project
}

fn anchors(client: &mut McpClient) -> Value {
    client.call_tool("status", json!({ "section": "anchors" }))
}

/// `status` lists each kind with its cause, the unresolved first, and
/// counts them, whatever the status; a field and its getter, one place,
/// and a function named by its whole path are none; the default report
/// leaves the section out.
#[test]
fn status_lists_each_finding_with_its_kind_and_cause() {
    let project = project();
    let kinds = [
        "src/lib.rs::open",
        "src/lib.rs::close",
        "src/gone.rs",
        "src/lib.rs::pages",
        "src/lib.rs::Book::pages",
        "src/lib.rs::run",
        "src/m1.rs::run",
        "src/lib.rs::a::<B",
        "notes.txt::line",
    ];
    project.source("notes.txt", "line\n");
    anchored(&project, "kept", &kinds, "accepted");
    anchored(&project, "drafted", &kinds, "proposed");
    let (mut client, _) = McpClient::connect(&project);

    let status = anchors(&mut client);

    let missing = "its file defines nothing its symbol names in this tree";
    let ambiguous = "its symbol names definitions of 2 paths, `Book::pages` and `Shelf::pages`";
    let weak = "its symbol is one name, defined in 10 files of its kind";
    let malformed = "its symbol has an angle bracket that does not pair";
    let unverified =
        "its symbol is on a kind of file no resolver reads, so what it names is not verified";
    // An unverified or weak anchor resolves, as far as this tree says.
    let item = |decision: &str, anchor: &str, kind: &str, cause: &str| {
        let not_resolving = !matches!(kind, "unverified" | "weak");
        let finding = json!({ "kind": kind, "cause": cause, "not_resolving": not_resolving });
        json!({ "decision": decision, "part": "anchor", "anchor": anchor, "finding": finding })
    };
    assert_eq!(
        status["anchors"]["items"],
        json!([
            item(
                "drafted",
                "src/gone.rs",
                "unresolved",
                "nothing is at its path in this tree"
            ),
            item("drafted", "src/lib.rs::close", "unresolved", missing),
            item(
                "kept",
                "src/gone.rs",
                "unresolved",
                "nothing is at its path in this tree"
            ),
            item("kept", "src/lib.rs::close", "unresolved", missing),
            item("drafted", "src/lib.rs::a::<B", "malformed", malformed),
            item("kept", "src/lib.rs::a::<B", "malformed", malformed),
            item("drafted", "src/lib.rs::pages", "ambiguous", ambiguous),
            item("kept", "src/lib.rs::pages", "ambiguous", ambiguous),
            item("drafted", "notes.txt::line", "unverified", unverified),
            item("kept", "notes.txt::line", "unverified", unverified),
            item("drafted", "src/lib.rs::run", "weak", weak),
            item("kept", "src/lib.rs::run", "weak", weak),
        ])
    );
    assert_eq!(
        status["counts"]["anchors"],
        json!({
            "unresolved": 4, "malformed": 2, "not_test": 0, "ambiguous": 2, "unverified": 2,
            "weak": 2,
        })
    );
    let whole = client.call_tool("status", json!({}));
    assert!(whole.get("anchors").is_none(), "{whole}");
    assert!(whole["counts"].get("anchors").is_none(), "{whole}");
}

/// `origin` narrows the findings to the decisions recorded under it.
#[test]
fn an_origin_narrows_the_findings_to_its_decisions() {
    let project = project();
    anchored(&project, "kept", &["src/gone.rs"], "accepted");
    anchored(&project, "drafted", &["src/gone.rs"], "accepted");
    let text = project.read("decisions/drafted.toml");
    project.write(
        "decisions/drafted.toml",
        &format!("{text}origin = \"first change\"\n"),
    );
    let (mut client, _) = McpClient::connect(&project);

    let narrowed = client.call_tool(
        "status",
        json!({ "section": "anchors", "origin": "first change" }),
    );

    let items = narrowed["anchors"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{narrowed}");
    assert_eq!(items[0]["decision"], "drafted");
    assert_eq!(narrowed["counts"]["anchors"]["unresolved"], 1);
}

/// `check` fails on a stale, a malformed or an ambiguous anchor, each an
/// error, a malformed one on a proposed decision too: an unverified or a
/// weak one is a warning, an unresolved one a note, and none of those fails
/// it. A pending one, a note too, is `placement.rs`'s.
#[test]
fn check_fails_on_a_stale_or_an_ambiguous_anchor() {
    let cases = [
        (
            "src/gone.rs",
            "accepted",
            Some(1),
            "  error: anchor `src/gone.rs` of `d` is stale: nothing is at its path\n",
        ),
        (
            "src/gone.rs",
            "proposed",
            Some(0),
            "  note: anchor `src/gone.rs` of `d` is unresolved: nothing is at its path\n",
        ),
        (
            "src/lib.rs::pages",
            "accepted",
            Some(1),
            "  error: anchor `src/lib.rs::pages` of `d` is ambiguous: its symbol names definitions of 2 paths, `Book::pages` and `Shelf::pages`\n",
        ),
        (
            "src/lib.rs::run",
            "accepted",
            Some(0),
            "  warning: anchor `src/lib.rs::run` of `d` is weak: its symbol is one name, defined in 10 files of its kind\n",
        ),
        (
            "src/lib.rs::a::<B",
            "proposed",
            Some(1),
            "  error: anchor `src/lib.rs::a::<B` of `d` is malformed: its symbol has an angle bracket that does not pair\n",
        ),
        (
            "notes.txt::line",
            "accepted",
            Some(0),
            "  warning: anchor `notes.txt::line` of `d` is unverified: its symbol is on a kind of file no resolver reads, so what it names is not verified\n",
        ),
        ("src/lib.rs::open", "accepted", Some(0), ""),
    ];
    for (anchor, status, code, line) in cases {
        let project = project();
        project.source("notes.txt", "line\n");
        anchored(&project, "d", &[anchor], status);

        let output = project.command().arg("check").output().unwrap();

        let stderr = String::from_utf8(output.stderr).unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(output.status.code(), code, "{anchor}: {stderr}");
        assert!(stderr.starts_with(line), "{anchor}: {stderr}");
        let consistent = if line.is_empty() {
            ".trurlic/ is consistent\n"
        } else {
            ""
        };
        assert_eq!(stdout, consistent, "{anchor}");
    }
    // A proposed revision of an accepted decision has all its anchors
    // judged as accepted, since the accepted text keeps none: stale.
    let revised = project();
    anchored(&revised, "d", &["src/gone.rs"], "proposed");
    let text = revised.read("decisions/d.toml");
    let accepted = "\n[accepted_text]\nchoice = \"Rule d\"\nreason = \"The accepted reason\"\n";
    revised.write("decisions/d.toml", &format!("{text}{accepted}"));
    let stderr = revised.run_refused(&["check"]);
    assert!(stderr.contains("`src/gone.rs` of `d` is stale"), "{stderr}");
    let project = project();
    anchored(&project, "d", &["src/gone.rs"], "accepted");
    let stderr = project.run_refused(&["check"]);
    assert!(
        stderr.ends_with("error: 1 consistency error(s) found\n"),
        "{stderr}"
    );
}

/// On a decision never accepted, a missing anchor is unresolved, a note
/// `check` never fails on. With nothing at its path, a file anchor's and a
/// symbol anchor's alike, it names the commit that removed the file there,
/// a move as a deletion, or a change not committed that did; a symbol its
/// file no longer defines, and a path git's history never held, say their
/// cause alone, as no file's version is read for them.
#[test]
fn check_names_the_change_that_removed_the_file_of_a_missing_anchor_of_a_proposal() {
    let project = project();
    for file in ["old", "dropped", "moved", "gone"] {
        project.source(
            &format!("src/{file}.rs"),
            &format!("pub fn {file}() {{}}\n"),
        );
    }
    project.source("src/close.rs", "pub fn open() {}\npub fn close() {}\n");
    let anchors = [
        "src/old.rs",
        "src/close.rs::close",
        "src/dropped.rs",
        "src/new.rs",
        "src/moved.rs",
        "src/gone.rs::gone",
    ];
    anchored(&project, "d", &anchors, "proposed");
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "code"],
    );
    git(
        project.path(),
        &["rm", "--quiet", "src/old.rs", "src/gone.rs"],
    );
    git(project.path(), &["mv", "src/moved.rs", "src/elsewhere.rs"]);
    project.source("src/close.rs", "pub fn open() {}\n");
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-am", "gone"],
    );
    fs::remove_file(project.path().join("src/dropped.rs")).unwrap();
    let head = git(project.path(), &["rev-parse", "HEAD"]).stdout;
    let head = String::from_utf8(head).unwrap();
    let removed = format!(
        "nothing is at its path; commit `{}` removed the file there",
        head.trim_end()
    );

    let output = project.command().arg("check").output().unwrap();

    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    let note = |anchor: &str, cause: &str| {
        format!("  note: anchor `{anchor}` of `d` is unresolved: {cause}\n")
    };
    let expected = [
        note(
            "src/close.rs::close",
            "its file defines nothing its symbol names",
        ),
        note(
            "src/dropped.rs",
            "nothing is at its path; a change not committed removed the file there",
        ),
        note("src/gone.rs::gone", &removed),
        note("src/moved.rs", &removed),
        note("src/new.rs", "nothing is at its path"),
        note("src/old.rs", &removed),
    ];
    assert_eq!(stderr, expected.concat(), "{stderr}");
}

/// For a terminal, `status --section anchors` prints a line per finding
/// under its count line.
#[test]
fn the_anchors_section_prints_a_line_per_finding_on_a_terminal() {
    let project = project();
    anchored(
        &project,
        "d",
        &["src/gone.rs", "src/lib.rs::run"],
        "accepted",
    );

    let text = project.run_ok(&["status", "--section", "anchors"]).stdout;

    let text = String::from_utf8(text).unwrap();
    assert!(
        text.contains(
            "anchors: 1 unresolved, 0 malformed, 0 not a test, 0 ambiguous, 0 unverified, 1 \
             weak\n  \
             unresolved: `src/gone.rs` of `d`: nothing is at its path in this tree\n  \
             weak: `src/lib.rs::run` of `d`: its symbol is one name, defined in 10 files of its kind\n"
        ),
        "{text}"
    );
}

/// The first call indexes the tree and fills the cache; the next reads
/// it, and both answer the same bytes.
#[test]
fn a_cold_and_a_warm_cache_give_the_same_bytes() {
    let project = project();
    anchored(
        &project,
        "d",
        &["src/lib.rs::close", "src/lib.rs::run", "src/lib.rs::pages"],
        "accepted",
    );
    let cache = project.node(".state/symbols");
    let section = || {
        let output = project
            .command()
            .args(["status", "--json", "--section", "anchors"])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };

    assert!(!cache.exists());
    let cold = section();
    let entries = fs::read_dir(&cache).unwrap().count();
    let warm = section();

    // `src/lib.rs`, and the nine files of one content as one entry.
    assert_eq!(entries, 2);
    assert_eq!(cold, warm);
    assert!(cold.contains("\"unresolved\":1"), "{cold}");
}

/// A tree in no git work tree is judged by the same rules, its anchors
/// asked of no other worktree.
#[test]
fn a_tree_with_no_git_is_judged_alike() {
    let project = Project::shared();
    project.source("src/lib.rs", "pub fn open() {}\n");
    anchored(
        &project,
        "kept",
        &["src/lib.rs::close", "src/lib.rs::open"],
        "accepted",
    );
    anchored(&project, "drafted", &["src/lib.rs::close"], "proposed");
    let (mut client, _) = McpClient::connect(&project);

    let status = anchors(&mut client);

    assert_eq!(
        status["counts"]["anchors"],
        json!({
            "unresolved": 2, "malformed": 0, "not_test": 0, "ambiguous": 0, "unverified": 0,
            "weak": 0,
        })
    );
    let stderr = project.run_refused(&["check"]);
    assert!(
        stderr.contains("`src/lib.rs::close` of `kept` is stale"),
        "{stderr}"
    );
    assert!(
        stderr.contains("`src/lib.rs::close` of `drafted` is unresolved: its file defines nothing its symbol names\n"),
        "{stderr}"
    );
}

/// On a terminal the section prints its count line even with no finding,
/// so a clean tree is told from a section not asked for.
#[test]
fn the_count_line_is_printed_with_no_finding() {
    let project = project();
    anchored(&project, "d", &["src/lib.rs::open"], "accepted");

    let text = project.run_ok(&["status", "--section", "anchors"]).stdout;
    let whole = project.run_ok(&["status"]).stdout;

    let line =
        "anchors: 0 unresolved, 0 malformed, 0 not a test, 0 ambiguous, 0 unverified, 0 weak\n";
    assert!(String::from_utf8(text).unwrap().contains(line));
    assert!(!String::from_utf8(whole).unwrap().contains("anchors:"));
}

/// `status` runs no git in the project: with no `git` on `PATH` its
/// section names a missing anchor of a tracked graph unresolved, while
/// `check`, which runs git, cannot run.
#[test]
fn status_asks_the_project_s_git_nothing() {
    let project = project();
    anchored(&project, "d", &["src/gone.rs"], "accepted");
    let empty = tempfile::TempDir::new().unwrap();
    let no_git = |args: &[&str]| {
        project
            .command()
            .args(args)
            .env("PATH", empty.path())
            .output()
            .unwrap()
    };

    let status = no_git(&["status", "--json", "--section", "anchors"]);
    let check = no_git(&["check"]);

    assert!(status.status.success(), "{status:?}");
    let report: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(report["counts"]["anchors"]["unresolved"], 1, "{report}");
    assert_eq!(check.status.code(), Some(1));
    let stderr = String::from_utf8(check.stderr).unwrap();
    assert!(stderr.contains("cannot run `git`"), "{stderr}");
}

/// When git cannot say whether another worktree is ahead (its HEAD names
/// a commit the repository lacks), `check` warns that it went unread
/// beside the stale anchor that may be pending there; `status`, which
/// never runs it, carries no such notice.
#[test]
fn a_worktree_git_cannot_say_enough_of_is_a_check_warning() {
    let project = project();
    anchored(&project, "d", &["src/gone.rs"], "accepted");
    git(project.path(), &["add", "--all"]);
    git(project.path(), &["commit", "--quiet", "-m", "anchored"]);
    let other = tempfile::TempDir::new().unwrap();
    let linked = other.path().canonicalize().unwrap().join("linked");
    let to = linked.to_str().unwrap();
    git(
        project.path(),
        &["worktree", "add", "--quiet", "--detach", to],
    );
    let head = project.path().join(".git/worktrees/linked/HEAD");
    fs::write(head, format!("{}\n", "1".repeat(40))).unwrap();
    let (mut client, _) = McpClient::connect(&project);

    let status = anchors(&mut client);
    let check = project.command().arg("check").output().unwrap();

    assert_eq!(status["counts"]["anchors"]["unresolved"], 1, "{status}");
    assert!(status.get("unread_worktrees").is_none(), "{status}");
    let stderr = String::from_utf8(check.stderr).unwrap();
    assert_eq!(check.status.code(), Some(1), "{stderr}");
    let unread = format!(
        "  warning: the worktree at {} was not read for pending anchors: ",
        linked.display()
    );
    assert!(
        stderr
            .starts_with("  error: anchor `src/gone.rs` of `d` is stale: nothing is at its path\n"),
        "{stderr}"
    );
    assert!(stderr.contains(&unread), "{stderr}");
}

/// A git that prints without end is killed past the bytes a git command's
/// output is read to, and the call fails naming them: `check`, which lists
/// the worktrees, fails with that error rather than hang or fill memory.
#[cfg(unix)]
#[test]
fn a_git_that_prints_without_end_is_cut_off_at_the_stated_bytes() {
    let project = project();
    anchored(&project, "d", &["src/gone.rs"], "accepted");
    git(project.path(), &["add", "--all"]);
    git(project.path(), &["commit", "--quiet", "-m", "anchored"]);
    let tools = tempfile::TempDir::new().unwrap();
    let script = "case \" $* \" in *\" worktree list \"*) exec cat /dev/zero ;; esac\n\
                  exec \"$REAL\" \"$@\"";
    let path = crate::harness::fake_git(tools.path(), script);

    let check = project
        .command()
        .arg("check")
        .env("PATH", &path)
        .output()
        .unwrap();

    let stderr = String::from_utf8(check.stderr).unwrap();
    assert_eq!(check.status.code(), Some(1), "{stderr}");
    let cut = format!(
        "`git worktree list --porcelain -z` printed more than {} bytes",
        256 * 1024 * 1024
    );
    assert!(stderr.contains(&cut), "{stderr}");
}

/// `origin` narrows which decisions are judged, never the verdict on an
/// anchor: a file only another origin's decision anchors, which the walk
/// passes over, is not counted for weak with or without it.
#[test]
fn an_origin_leaves_the_verdict_on_an_anchor_as_it_is() {
    let project = project();
    fs::remove_file(project.path().join("src/m9.rs")).unwrap();
    project.source(".hidden/x.rs", "pub fn run() {}\n");
    anchored(&project, "kept", &["src/lib.rs::run"], "accepted");
    anchored(&project, "other", &[".hidden/x.rs::run"], "accepted");
    let text = project.read("decisions/kept.toml");
    project.write(
        "decisions/kept.toml",
        &format!("{text}origin = \"first change\"\n"),
    );
    let (mut client, _) = McpClient::connect(&project);

    let whole = anchors(&mut client);
    let narrowed = client.call_tool(
        "status",
        json!({ "section": "anchors", "origin": "first change" }),
    );

    assert_eq!(whole["anchors"]["items"], json!([]), "{whole}");
    assert_eq!(narrowed["anchors"]["items"], json!([]), "{narrowed}");
}

/// A decision anchored at `src/lib.rs::open`, `status`, whose proof names
/// the test `test` of `tests/lib.rs`.
fn proved(project: &Project, status: &str, test: &str) {
    anchored(project, "d", &["src/lib.rs::open"], status);
    let text = project.read("decisions/d.toml");
    let proof =
        format!("proof = {{ test = {{ file = \"tests/lib.rs\", symbol = \"{test}\" }} }}\n");
    project.write("decisions/d.toml", &format!("{text}{proof}"));
    project.run_ok(&["fmt"]);
}

/// The test a proof names is judged as an anchor by `check`: one not
/// written is unresolved on a proposed decision, which passes, and stale on
/// an accepted one, which fails; one that names a helper of a test module
/// fails whatever the status; a test passes, and trurlic runs none.
#[test]
fn check_judges_the_test_a_proof_names_as_an_anchor_and_holds_it_to_being_a_test() {
    let tests = "#[cfg(test)]\nmod tests {\n    fn helper() {}\n    #[test]\n    fn opens() {\n        \
                 std::process::abort();\n    }\n}\n";
    let cases = [
        (
            "proposed",
            "tests::later",
            Some(0),
            "  note: proof `tests/lib.rs::tests::later` of `d` is unresolved: its file defines nothing \
             its symbol names\n",
        ),
        (
            "accepted",
            "tests::later",
            Some(1),
            "  error: proof `tests/lib.rs::tests::later` of `d` is stale: its file defines nothing its \
             symbol names\n",
        ),
        (
            "proposed",
            "tests::helper",
            Some(1),
            "  error: proof `tests/lib.rs::tests::helper` of `d` is not_test: it names a function of \
             test code that is no test itself\n",
        ),
        ("accepted", "tests::opens", Some(0), ""),
    ];
    for (status, test, code, line) in cases {
        let project = project();
        project.source("tests/lib.rs", tests);
        proved(&project, status, test);

        let output = project.command().arg("check").output().unwrap();

        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), code, "{test}: {stderr}");
        assert!(stderr.starts_with(line), "{test}: {stderr}");
    }
}

/// A decision with no anchor has the test its proof names judged all the
/// same, read where the walk does not go, under a dot directory: a test
/// there holds it, and a name that is nothing there is stale.
#[test]
fn the_test_of_a_decision_with_no_anchor_is_judged_where_the_walk_does_not_go() {
    let tests = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn holds() {}\n}\n";
    for (symbol, code) in [("tests::holds", Some(0)), ("tests::gone", Some(1))] {
        let project = project();
        project.source(".ci/lib.rs", tests);
        anchored(&project, "d", &[], "accepted");
        let text = project.read("decisions/d.toml");
        let proof =
            format!("proof = {{ test = {{ file = \".ci/lib.rs\", symbol = \"{symbol}\" }} }}\n");
        project.write("decisions/d.toml", &format!("{text}{proof}"));
        project.run_ok(&["fmt"]);

        let output = project.command().arg("check").output().unwrap();

        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), code, "{symbol}: {stderr}");
    }
}

/// A committed project whose accepted decision `alpha` anchors the
/// module-level `alpha` of a Rust and of a Python file, each beside a
/// method of the name, and `beta` the method `beta` of the Rust file by
/// its name alone; then both functions removed, committed.
fn replaced() -> Project {
    let project = Project::init();
    let method =
        "pub struct S;\nimpl S {\n    pub fn alpha() -> u32 { 2 }\n    pub fn beta() {}\n}\n";
    let python = "class S:\n    def alpha(self):\n        return 2\n";
    project.source(
        "src/lib.rs",
        &format!("pub fn alpha() -> u32 {{ 1 }}\n{method}"),
    );
    project.source("m.py", &format!("def alpha():\n    return 1\n\n{python}"));
    anchored(
        &project,
        "alpha",
        &["src/lib.rs::alpha", "m.py::alpha"],
        "accepted",
    );
    anchored(&project, "beta", &["src/lib.rs::beta"], "accepted");
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "code"],
    );
    project.source("src/lib.rs", method);
    project.source("m.py", python);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-am", "removed"],
    );
    project
}

/// A module-level function removed, committed, beside a method of its
/// name, in Rust and in Python: `check` warns that the anchor that named it
/// names the method now, with the method's whole path as its repair, and
/// passes; an anchor its file never defined whole, a method by its name,
/// is no finding.
#[test]
fn check_warns_of_an_anchor_whose_function_a_method_of_its_name_replaced() {
    let project = replaced();

    let output = project.command().arg("check").output().unwrap();

    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    let line = |file: &str| {
        format!(
            "  warning: anchor `{file}::alpha` of `alpha` is replaced: a change of its file \
             removed the definitions of its whole path, so its symbol now names `S::alpha`, a \
             path it ends; repair: `{file}::S::alpha`\n"
        )
    };
    assert_eq!(stderr, format!("{}{}", line("m.py"), line("src/lib.rs")));
}

/// The repairs of replaced anchors are no stale anchor's: `repair_anchors`
/// with no `repairs` writes none, and no repair prompt names them; listed,
/// of a decision that does not ask the owner first, they are written and
/// `check` is clean.
#[test]
fn a_replaced_anchor_is_repaired_by_a_listed_repair_alone() {
    let project = replaced();
    let header = project.read("project.toml");
    project.write(
        "project.toml",
        &format!("{header}\n[ownership]\nask_first = []\n"),
    );
    let every = json!({ "origin": "repair", "ops": [{ "op": "repair_anchors" }] });
    let anchor = |file: &str, symbol: &str| json!({ "file": file, "symbol": symbol });
    let listed: Vec<Value> = ["src/lib.rs", "m.py"]
        .iter()
        .map(|file| {
            let (from, to) = (anchor(file, "alpha"), anchor(file, "S::alpha"));
            json!({ "decision": "alpha", "from": from, "to": to })
        })
        .collect();
    let listed =
        json!({ "origin": "repair", "ops": [{ "op": "repair_anchors", "repairs": listed }] });

    let before = project.graph_files();
    let unattended = project.apply(&every, &[]);
    let after_every = project.graph_files();
    let check = project.run_ok(&["check", "--json"]).stdout;
    let decision = project
        .run_ok(&["check", "--json", "--decision", "alpha"])
        .stdout;
    let written = project.apply(&listed, &[]);

    assert!(unattended.status.success(), "{unattended:?}");
    assert_eq!(after_every, before);
    for prompted in [check, decision] {
        let prompted: Value = serde_json::from_slice(&prompted).unwrap();
        assert!(prompted.get("repair_prompt").is_none(), "{prompted}");
    }
    assert!(written.status.success(), "{written:?}");
    let stdout = String::from_utf8(project.run_ok(&["check"]).stdout).unwrap();
    assert_eq!(stdout, ".trurlic/ is consistent\n");
}
