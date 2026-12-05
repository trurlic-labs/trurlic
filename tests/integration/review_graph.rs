//! `trurlic review` of what a change did to the graph itself: the
//! interdiff under each placement, the accepted decisions whose change
//! waits for the owner or whose file was deleted, each with its restore,
//! and, under `shared`, the stretch of the graph's own history read: after
//! the last `accept`, after `since`, or of one origin.

use serde_json::{Value, json};

use crate::golden::{assert_golden, redacted};
use crate::harness::{Project, decision, git, graph_git, record, trurlic_ok, trurlic_refused};

const CODE: &str = "pub fn load() -> u32 {\n    1\n}\n\npub fn save() -> u32 {\n    2\n}\n";

/// A project in git whose graph is `shared`, its own repository beside
/// the project's, which ignores it; `src/store.rs` committed.
fn shared() -> Project {
    let project = Project::shared();
    git(
        project.path(),
        &["init", "--quiet", "--initial-branch=main"],
    );
    std::fs::write(
        project.path().join(".gitignore"),
        "/.trurlic/\n/batch.json\n",
    )
    .unwrap();
    project.source("src/store.rs", CODE);
    commit(&project);
    project
}

fn commit(project: &Project) {
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "work"],
    );
}

/// `ops` applied in one batch under `origin`.
fn apply(project: &Project, origin: &str, ops: &[Value]) {
    let applied = project.apply(&json!({ "origin": origin, "ops": ops }), &[]);
    assert!(applied.status.success(), "{applied:?}");
    let _ = std::fs::remove_file(project.path().join("batch.json"));
}

/// Accepted decisions on `load` written by hand, put in order and staged
/// in the graph's repository.
fn staged(project: &Project, names: &[&str]) {
    for name in names {
        let anchors = "anchors = [{ file = \"src/store.rs\", symbol = \"load\" }]\n";
        let text = decision("project", &format!("Choice of {name}"), anchors);
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    graph_git(&project.graph(), &["add", "--all"]);
}

/// Accepted decisions written by hand and committed to the graph's
/// history as the owner's `accept`.
fn accepted(project: &Project, names: &[&str]) {
    staged(project, names);
    git(
        &project.graph(),
        &[
            "commit",
            "--quiet",
            "--no-verify",
            "--allow-empty",
            "-m",
            "accept",
        ],
    );
}

/// Accepted decisions written by hand into the graph's first commit, as a
/// migration to `shared` leaves them: its history holds no `accept`.
fn migrated(project: &Project, names: &[&str]) {
    staged(project, names);
    let first = graph_git(&project.graph(), &["rev-list", "--max-parents=0", "HEAD"]);
    git(
        &project.graph(),
        &["reset", "--quiet", "--soft", first.trim()],
    );
    git(
        &project.graph(),
        &[
            "commit",
            "--quiet",
            "--no-verify",
            "--amend",
            "-m",
            "migrate",
        ],
    );
}

/// The JSON report of `trurlic review --json` with `args` after.
fn reviewed(project: &Project, args: &[&str]) -> Value {
    let args: Vec<&str> = ["review", "--json"].iter().chain(args).copied().collect();
    serde_json::from_str(&trurlic_ok(project.path(), &args)).unwrap()
}

/// The `section` items of `report`, each as `<key> <decision>`.
fn items(report: &Value, section: &str, key: &str) -> Vec<String> {
    let items = report[section]["items"].as_array().unwrap();
    let item = |item: &Value| format!("{} {}", item[key].as_str().unwrap(), item["decision"]);
    items.iter().map(item).collect()
}

/// A shared graph after the owner's `accept` of five decisions, then a
/// change: one revised, one removed, one merged into another, one deleted
/// by hand, one recorded, and `load`'s code edited.
fn changed_after_accept() -> Project {
    let project = shared();
    accepted(
        &project,
        &["kept", "revised", "removed", "merged", "deleted"],
    );
    apply(
        &project,
        "work",
        &[
            json!({ "op": "revise", "name": "revised", "choice": "The revised choice" }),
            json!({ "op": "remove", "name": "removed" }),
            json!({ "op": "merge", "survivor": "kept", "absorbed": "merged" }),
            record("recorded", "project", "A choice recorded since"),
        ],
    );
    std::fs::remove_file(project.node("decisions/deleted.toml")).unwrap();
    project.source("src/store.rs", &CODE.replace("    1", "    10"));
    project
}

/// Every section of a shared graph's change, in the text and in the
/// tool's JSON, matches its golden: the interdiff read from the graph's
/// history after the last `accept`, and the accepted decisions changed
/// with their restores.
#[test]
fn every_section_of_a_shared_change_matches_golden() {
    let project = changed_after_accept();

    let text = trurlic_ok(project.path(), &["review"]);
    let report = reviewed(&project, &[]);

    assert_golden("review_shared.txt", &redacted(&text));
    let pretty = serde_json::to_string_pretty(&report).unwrap();
    assert_golden("review_shared.json", &format!("{}\n", redacted(&pretty)));
}

/// Under `shared`, the accepted decisions changed are listed with the
/// text the owner accepted and the command that restores it: `trurlic
/// accept` answered `reject` for what waits, a `git restore` in the
/// graph's repository from the commit that holds a file deleted by hand.
#[test]
fn a_shared_graph_lists_each_accepted_change_with_its_restore() {
    let project = changed_after_accept();
    let last_accept = graph_git(&project.graph(), &["rev-parse", "HEAD~1"]);

    let report = reviewed(&project, &[]);

    assert_eq!(
        items(&report, "accepted_changes", "change"),
        [
            "deleted \"deleted\"",
            "merged \"merged\"",
            "removed \"removed\"",
            "revised \"revised\""
        ],
        "{report}"
    );
    let changes = report["accepted_changes"]["items"].as_array().unwrap();
    let deleted = &changes[0];
    let holder = deleted["commit"].as_str().unwrap();
    assert_eq!(holder, last_accept.trim(), "{deleted}");
    assert_eq!(
        deleted["restore"],
        format!(
            "git -C .trurlic restore --staged --worktree --source={holder} -- \
             decisions/deleted.toml"
        )
    );
    assert_eq!(deleted["accepted_choice"], "Choice of deleted");
    let revised = &changes[3];
    assert_eq!(
        (&revised["restore"], &revised["answer"]),
        (&json!("trurlic accept revised"), &json!("reject"))
    );
    assert_eq!(revised["accepted_choice"], "Choice of revised");
    assert_eq!(revised["choice"], "The revised choice");
    assert_eq!(changes[1]["into"], "kept", "{report}");
    assert_eq!(report["summary"]["graph_since"], last_accept.trim());

    // The restore brings the file back as the owner accepted it.
    let restore = deleted["restore"].as_str().unwrap();
    let args: Vec<&str> = restore.split(' ').skip(1).collect();
    git(project.path(), &args);
    let restored = project.read("decisions/deleted.toml");
    assert!(restored.contains("Choice of deleted"), "{restored}");
}

/// Under `tracked`, an accepted decision removed and one merged away by
/// `apply` wait with their accepted text and `trurlic accept` as the
/// restore, and one deleted by hand, its deletion staged, is restored in
/// the index and the work tree by `git restore` from the change's base.
#[test]
fn a_tracked_graph_lists_each_accepted_change_with_its_restore() {
    let project = Project::init();
    project.source("src/store.rs", CODE);
    for name in ["kept", "removed", "merged", "deleted"] {
        let anchors = "anchors = [{ file = \"src/store.rs\", symbol = \"load\" }]\n";
        let text = decision("project", &format!("Choice of {name}"), anchors);
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    commit(&project);
    let base = git(project.path(), &["rev-parse", "HEAD"]).stdout;
    let base = String::from_utf8(base).unwrap();
    apply(
        &project,
        "work",
        &[
            json!({ "op": "remove", "name": "removed" }),
            json!({ "op": "merge", "survivor": "kept", "absorbed": "merged" }),
        ],
    );
    let deleted = ".trurlic/decisions/deleted.toml";
    git(project.path(), &["rm", "--quiet", deleted]);

    let report = reviewed(&project, &[]);

    assert_eq!(
        items(&report, "accepted_changes", "change"),
        [
            "deleted \"deleted\"",
            "merged \"merged\"",
            "removed \"removed\""
        ],
        "{report}"
    );
    let changes = report["accepted_changes"]["items"].as_array().unwrap();
    assert_eq!(
        changes[0]["restore"],
        format!(
            "git restore --staged --worktree --source={} -- {deleted}",
            base.trim()
        )
    );
    let restore = changes[0]["restore"].as_str().unwrap();
    let args: Vec<&str> = restore.split(' ').skip(1).collect();
    git(project.path(), &args);
    let status = git(project.path(), &["status", "--porcelain", "--", deleted]).stdout;
    assert_eq!(String::from_utf8(status).unwrap(), "");
    for change in &changes[1..] {
        let name = change["decision"].as_str().unwrap();
        assert_eq!(change["restore"], format!("trurlic accept {name}"));
        assert_eq!(change["accepted_choice"], format!("Choice of {name}"));
    }
    let removals = items(&report, "interdiff", "removal");
    assert_eq!(
        removals,
        [
            "deleted \"deleted\"",
            "waits \"merged\"",
            "waits \"removed\""
        ],
        "{report}"
    );
    // The queue counts the two removals that wait, as `status` does.
    assert_eq!(report["queue"]["removals"], 2, "{report}");
    assert_eq!(report["queue"]["waiting"], 2, "{report}");
    let refused = trurlic_refused(project.path(), &["review", "--since", "HEAD"]);
    assert!(refused.contains("`since`"), "{refused}");
}

/// Under `tracked` a decision renamed is its revision, keyed at the base
/// by the name it had there: the interdiff of the staged change, where
/// git pairs the two files, lists it revised and renamed, never as a
/// decision the change recorded.
#[test]
fn a_tracked_decision_renamed_is_revised_from_its_old_name() {
    let project = Project::init();
    project.source("src/store.rs", CODE);
    let anchors = "anchors = [{ file = \"src/store.rs\", symbol = \"load\" }]\n";
    let text = decision("project", "Choice of kept", anchors);
    project.write("decisions/kept.toml", &text);
    project.run_ok(&["fmt"]);
    commit(&project);
    apply(
        &project,
        "work",
        &[json!({ "op": "rename", "name": "kept", "to": "renamed" })],
    );
    // Staged, git pairs the two files as one renamed.
    git(project.path(), &["add", "--all"]);

    let report = reviewed(&project, &["--staged"]);

    let interdiff = report["interdiff"]["items"].as_array().unwrap();
    assert_eq!(interdiff.len(), 1, "{report}");
    assert_eq!(interdiff[0]["decision"], "renamed", "{report}");
    assert_eq!(interdiff[0]["kind"], "revised", "{report}");
    assert_eq!(interdiff[0]["renamed_from"], "kept", "{report}");
}

/// Under `shared` an origin selects exactly the decisions its writes
/// touched, from the graph's history, though another origin's writes
/// come between; with no origin, everything after the last `accept`, or
/// after the first commit, `init`'s, before any.
#[test]
fn under_shared_an_origin_selects_the_decisions_its_writes_touched() {
    let project = shared();
    apply(
        &project,
        "one",
        &[record("first", "project", "First of one")],
    );
    apply(&project, "two", &[record("other", "project", "Of two")]);
    apply(
        &project,
        "one",
        &[
            json!({ "op": "revise", "name": "first", "choice": "First of one, revised" }),
            record("second", "project", "Second of one"),
        ],
    );

    let one = reviewed(&project, &["--origin", "one"]);
    let two = reviewed(&project, &["--origin", "two"]);
    let all = reviewed(&project, &[]);

    assert_eq!(
        items(&one, "interdiff", "kind"),
        ["added \"first\"", "added \"second\""],
        "{one}"
    );
    let first = &one["interdiff"]["items"][0];
    assert_eq!(first["choice"], "First of one, revised", "{one}");
    assert_eq!(items(&two, "interdiff", "kind"), ["added \"other\""]);
    let mut every = items(&all, "interdiff", "kind");
    every.sort();
    assert_eq!(
        every,
        ["added \"first\"", "added \"other\"", "added \"second\""]
    );
    let init = graph_git(&project.graph(), &["rev-list", "--max-parents=0", "HEAD"]);
    assert_eq!(all["summary"]["graph_since"], init.trim(), "{all}");
}

/// An `apply` op that records `name` anchored on `src/store.rs` alone,
/// so no decision anchored on `src/lib.rs` reads as its heir.
fn on_store(name: &str, choice: &str) -> Value {
    let mut op = record(name, "project", choice);
    op["anchors"] = json!([{ "file": "src/store.rs" }]);
    op
}

/// An `apply` op that adds to `name` an anchor on `load`, which leaves its
/// text, and so its `origin`, as it was.
fn anchored_on_load(name: &str) -> Value {
    let anchor = json!({ "file": "src/store.rs", "symbol": "load" });
    json!({ "op": "revise", "name": name, "add_anchors": [anchor] })
}

/// Under `shared` an origin lists every revision of its commits, whatever
/// `origin` the decision records: an anchor it added to a decision of
/// another origin and a proposal of that origin it removed, neither of
/// which writes the key.
#[test]
fn under_shared_an_origin_lists_its_commits_revisions_whatever_the_decision_records() {
    let project = shared();
    apply(
        &project,
        "two",
        &[
            record("theirs", "project", "Of two"),
            on_store("dropped", "Of two, dropped"),
        ],
    );
    apply(
        &project,
        "one",
        &[
            anchored_on_load("theirs"),
            json!({ "op": "remove", "name": "dropped" }),
        ],
    );

    let one = reviewed(&project, &["--origin", "one"]);

    assert_eq!(
        items(&one, "interdiff", "kind"),
        ["removed \"dropped\"", "revised \"theirs\""],
        "{one}"
    );
}

/// Under `tracked` an origin lists the revisions whose side after records
/// it: a decision it added or whose text it changed. An anchor added and a
/// proposal deleted record no origin, so no origin lists them, not even
/// the one the decision's text carries.
#[test]
fn under_tracked_an_origin_lists_the_revisions_the_side_after_records_it_for() {
    let project = Project::init();
    project.source("src/store.rs", CODE);
    apply(
        &project,
        "two",
        &[
            record("theirs", "project", "Of two"),
            on_store("dropped", "Of two, dropped"),
            record("rewritten", "project", "Of two, rewritten"),
        ],
    );
    commit(&project);
    apply(
        &project,
        "one",
        &[
            anchored_on_load("theirs"),
            json!({ "op": "remove", "name": "dropped" }),
            json!({ "op": "revise", "name": "rewritten", "choice": "Of one, rewritten" }),
            record("mine", "project", "Of one"),
        ],
    );

    let one = reviewed(&project, &["--origin", "one"]);
    let two = reviewed(&project, &["--origin", "two"]);

    assert_eq!(
        items(&one, "interdiff", "kind"),
        ["added \"mine\"", "revised \"rewritten\""],
        "{one}"
    );
    assert_eq!(two["interdiff"]["total"], 0, "{two}");
}

/// Under `shared`, `since` starts the interdiff after the commit it names,
/// and a removal the owner confirmed after it is no change of accepted
/// text: an `accept` deleted its file.
#[test]
fn since_starts_the_shared_interdiff_and_a_confirmed_removal_is_no_loss() {
    let project = shared();
    accepted(&project, &["confirmed", "kept"]);
    let start = graph_git(&project.graph(), &["rev-parse", "HEAD"]);
    std::fs::remove_file(project.node("decisions/confirmed.toml")).unwrap();
    graph_git(&project.graph(), &["add", "--all"]);
    git(
        &project.graph(),
        &[
            "commit",
            "--quiet",
            "--no-verify",
            "--allow-empty",
            "-m",
            "accept",
        ],
    );
    apply(
        &project,
        "later",
        &[record("later", "project", "Recorded later")],
    );

    let since = reviewed(&project, &["--since", start.trim()]);

    assert_eq!(
        items(&since, "interdiff", "kind"),
        ["removed \"confirmed\"", "added \"later\""],
        "{since}"
    );
    assert_eq!(since["interdiff"]["items"][0]["removal"], "confirmed");
    assert_eq!(since["accepted_changes"]["total"], 0, "{since}");
    let unknown = trurlic_refused(project.path(), &["review", "--since", "no-such-commit"]);
    assert!(unknown.contains("no-such-commit"), "{unknown}");
}

/// Under `shared`, a graph whose history holds no `accept` is read after
/// its first commit: a change of the code a decision there names touches
/// it, in the work tree and in a range, and the change recorded none.
#[test]
fn a_shared_graph_never_accepted_lists_the_decisions_a_change_touched() {
    let project = shared();
    migrated(&project, &["kept"]);
    let first = graph_git(&project.graph(), &["rev-parse", "HEAD"]);
    project.source("src/store.rs", &CODE.replace("    1", "    10"));

    let work_tree = reviewed(&project, &[]);
    commit(&project);
    let range = reviewed(&project, &["--range", "HEAD~1..HEAD"]);

    for report in [&work_tree, &range] {
        let touched = report["touched"]["items"].as_array().unwrap();
        let names: Vec<&Value> = touched.iter().map(|item| &item["decision"]).collect();
        assert_eq!(names, [&json!("kept")], "{report}");
        assert_eq!(report["interdiff"]["total"], 0, "{report}");
        assert_eq!(report["summary"]["graph_since"], first.trim(), "{report}");
    }
}

/// A clean tree of a shared graph whose history holds no `accept` is no
/// change: no decision of its first commit is listed as added.
#[test]
fn a_clean_tree_of_a_shared_graph_never_accepted_is_no_change() {
    let project = shared();
    migrated(&project, &["kept"]);
    let first = graph_git(&project.graph(), &["rev-parse", "--short=12", "HEAD"]);

    let text = trurlic_ok(project.path(), &["review"]);

    assert_eq!(
        text,
        format!(
            "Review of the working tree against HEAD: no change.\n\
             The graph's history is read after {}.\n",
            first.trim()
        )
    );
}
