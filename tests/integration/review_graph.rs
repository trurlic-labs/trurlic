//! `trurlic review` of what a change did to the graph itself: the
//! interdiff under each placement, the accepted decisions whose change
//! waits for the owner or whose file was deleted, each with its restore,
//! and, under `shared`, the stretch of the graph's own history read: after
//! the last `accept`, after `since`, or of one origin. And the accepted
//! texts no tool may have written, as `review`, `trurlic check` and the
//! commit gate (`trurlic hook pre-commit`) each judge them under each
//! placement.

use std::process::Output;

use serde_json::{Value, json};

use crate::golden::{assert_golden, redacted};
use crate::harness::{
    McpClient, Project, accept_in_history, decision, git, graph_git, record, trurlic, trurlic_ok,
    trurlic_refused,
};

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
    accept_in_history(&project.graph());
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

/// A revision of an accepted decision's reason alone names the field it
/// changes and shows the accepted choice once, no proposed choice
/// repeating it, in the text and in the JSON; a revision of the choice
/// shows both.
#[test]
fn a_revision_of_an_accepted_reason_names_the_field_and_shows_its_choice_once() {
    let project = Project::init();
    project.source("src/store.rs", CODE);
    for name in ["reasoned", "rechosen"] {
        let anchors = "anchors = [{ file = \"src/store.rs\", symbol = \"load\" }]\n";
        let text = decision("project", &format!("Choice of {name}"), anchors);
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    commit(&project);
    apply(
        &project,
        "work",
        &[
            json!({ "op": "revise", "name": "reasoned", "reason": "A reason the test revised" }),
            json!({ "op": "revise", "name": "rechosen", "choice": "The revised choice" }),
        ],
    );

    let report = reviewed(&project, &[]);
    let text = trurlic_ok(project.path(), &["review"]);

    let changes = report["accepted_changes"]["items"].as_array().unwrap();
    let shown = |item: &Value| (item.get("choice").cloned(), item["changed"].clone());
    assert_eq!(shown(&changes[0]), (None, json!(["reason"])), "{report}");
    let rechosen = (Some(json!("The revised choice")), json!(["choice"]));
    assert_eq!(shown(&changes[1]), rechosen, "{report}");
    assert!(
        text.contains(
            "  revised reasoned (origin \"work\")\n    accepted: Choice of reasoned\n    \
             changed: reason\n    restore: "
        ),
        "{text}"
    );
}

/// Under `shared` no commit of the project holds the graph, so a range is
/// judged by the decisions on disk today, which its summary and a line
/// say; a review of the work tree, judged by its own, says neither.
#[test]
fn under_shared_a_range_says_today_s_decisions_judge_it() {
    let project = shared();
    project.source("src/store.rs", &CODE.replace("    1", "    10"));
    let work_tree = reviewed(&project, &[]);
    let work_tree_text = trurlic_ok(project.path(), &["review"]);
    commit(&project);

    let range = reviewed(&project, &["--range", "HEAD~1..HEAD"]);
    let range_text = trurlic_ok(project.path(), &["review", "--range", "HEAD~1..HEAD"]);

    let line = "\nThe decisions on disk today judge it, not those of the range's end.\n";
    assert_eq!(range["summary"]["decisions_today"], true, "{range}");
    assert!(range_text.contains(line), "{range_text}");
    assert_eq!(
        work_tree["summary"].get("decisions_today"),
        None,
        "{work_tree}"
    );
    assert!(!work_tree_text.contains(line), "{work_tree_text}");
}

/// Under `tracked` a decision renamed is its revision, keyed at the base
/// by the name it had there: the interdiff of the staged change, where
/// git pairs the two files, lists it revised and renamed, never as a
/// decision the change recorded, and no accepted decision changed.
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
    assert_eq!(report["accepted_changes"]["total"], 0, "{report}");
}

/// Where the project's git holds the graph, a `placement = "shared"` the
/// disk states does not make it shared: the interdiff is read from the
/// project's diff, which holds no change of a decision, never from a
/// history the graph does not have.
#[test]
fn a_graph_git_holds_is_reviewed_from_the_diff_whatever_placement_the_disk_states() {
    let project = tracked("report");
    let toml = project.read("project.toml");
    let shared = toml.replace("placement = \"tracked\"", "placement = \"shared\"");
    assert_ne!(shared, toml, "no placement to change:\n{toml}");
    project.write("project.toml", &shared);

    let report = reviewed(&project, &[]);

    assert_eq!(report["summary"]["interdiff_read"], true, "{report}");
    assert_eq!(report["interdiff"]["total"], 0, "{report}");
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

/// The proposal `name` set accepted by hand.
fn flip(project: &Project, name: &str) {
    let file = format!("decisions/{name}.toml");
    let flipped = project.read(&file).replace(
        "status = \"proposed\"",
        "status = \"accepted\"\naccepted_via = \"cli\"",
    );
    project.write(&file, &flipped);
}

/// The three acceptances a hand edit can make: the proposal `flipped` set
/// accepted, the accepted `rewritten`'s choice rewritten in place, and
/// `written`, a new file written accepted.
fn accept_by_hand(project: &Project) {
    flip(project, "flipped");
    let rewritten = project
        .read("decisions/rewritten.toml")
        .replace("Choice of rewritten", "A choice no one accepted");
    project.write("decisions/rewritten.toml", &rewritten);
    project.write(
        "decisions/written.toml",
        &decision("project", "Choice of written", ""),
    );
}

/// The decisions the three edits of [`accept_by_hand`] change, as `items`
/// lists each under `change`.
fn by_hand(change: &str) -> [String; 3] {
    ["flipped", "rewritten", "written"].map(|name| format!("{change} \"{name}\""))
}

/// A tracked project's committed graph: the accepted `rewritten` and the
/// proposal `flipped`, with `[hooks] commit` set to `mode`.
fn tracked(mode: &str) -> Project {
    let project = Project::init();
    project.source("src/store.rs", CODE);
    let anchors = "anchors = [{ file = \"src/store.rs\", symbol = \"load\" }]\n";
    project.write(
        "decisions/rewritten.toml",
        &decision("project", "Choice of rewritten", anchors),
    );
    let proposal = decision("project", "Choice of flipped", anchors)
        .replace("status = \"accepted\"", "status = \"proposed\"");
    project.write("decisions/flipped.toml", &proposal);
    let toml = project.read("project.toml");
    project.write(
        "project.toml",
        &format!("{toml}\n[hooks]\ncommit = \"{mode}\"\n"),
    );
    project.run_ok(&["fmt"]);
    commit(&project);
    project
}

/// A shared graph: `rewritten` accepted, then the proposal `flipped`
/// recorded through `apply`, with `[hooks] commit` set to `mode`.
fn shared_with(mode: &str) -> Project {
    let project = shared();
    accepted(&project, &["rewritten"]);
    apply(
        &project,
        "work",
        &[record("flipped", "project", "Choice of flipped")],
    );
    let toml = project.read("project.toml");
    project.write(
        "project.toml",
        &format!("{toml}\n[hooks]\ncommit = \"{mode}\"\n"),
    );
    project.run_ok(&["fmt"]);
    project
}

/// `trurlic hook pre-commit` run in `project`, as git runs the hook.
fn gate(project: &Project) -> Output {
    trurlic(project.path())
        .args(["hook", "pre-commit"])
        .output()
        .unwrap()
}

/// Run `command`, a restore a report gave, with `sh` in `project`.
fn run_restore(project: &Project, command: &str) {
    let output = std::process::Command::new("sh")
        .args(["-c", command])
        .current_dir(project.path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "{command}: {output:?}");
}

/// `names` accepted by the owner through the form an eliciting client is
/// sent, one call each, every form answered `accept`.
fn accept_through_form(project: &Project, names: &[&str]) {
    let calls: Vec<Value> = names
        .iter()
        .map(|name| json!({ "names": [name] }))
        .collect();
    answer_through_form(project, &calls);
}

/// `accept` called with each of `calls`, its arguments, through an
/// eliciting client, every form answered `accept`.
fn answer_through_form(project: &Project, calls: &[Value]) {
    let capabilities = json!({ "elicitation": {} });
    let (mut client, _) = McpClient::connect_declaring(project, &[], capabilities);
    for arguments in calls {
        let call = client.next_id();
        client.send(&json!({
            "jsonrpc": "2.0", "id": call, "method": "tools/call",
            "params": { "name": "accept", "arguments": arguments },
        }));
        loop {
            let message = client.receive();
            if message["id"] == call {
                assert_ne!(message["result"]["isError"], true, "{message}");
                break;
            }
            assert_eq!(message["method"], "elicitation/create", "{message}");
            client.send(&json!({
                "jsonrpc": "2.0", "id": message["id"],
                "result": { "action": "accept", "content": { "answer": "accept" } },
            }));
        }
    }
}

/// Under `tracked` each acceptance a change makes by hand is listed as
/// accepted in the change, with the command that brings back the side
/// before: a `git restore` from the base, or the deletion of a file the
/// base lacked; after them the change accepts nothing.
#[test]
fn under_tracked_each_acceptance_by_hand_is_listed_with_its_restore() {
    let project = tracked("report");
    let base = git(project.path(), &["rev-parse", "HEAD"]).stdout;
    let base = String::from_utf8(base).unwrap();
    accept_by_hand(&project);
    git(project.path(), &["add", "--all"]);

    let report = reviewed(&project, &["--staged"]);

    assert_eq!(
        items(&report, "accepted_changes", "change"),
        by_hand("accepted"),
        "{report}"
    );
    let changes = report["accepted_changes"]["items"].as_array().unwrap();
    for change in &changes[..2] {
        let name = change["decision"].as_str().unwrap();
        let file = format!(".trurlic/decisions/{name}.toml");
        let restore = format!(
            "git restore --staged --worktree --source={} -- {file}",
            base.trim()
        );
        assert_eq!(change["restore"], restore, "{change}");
    }
    assert_eq!(changes[1]["accepted_choice"], "A choice no one accepted");
    for change in changes {
        run_restore(&project, change["restore"].as_str().unwrap());
    }
    let restored = reviewed(&project, &["--staged"]);
    assert_eq!(restored["summary"]["graph_files"], 0, "{restored}");
}

/// Under `tracked` the gate prints each acceptance a commit makes by hand
/// and lets it through, under `block` as under `report`, and `check`,
/// which reads one tree, passes: an `accept` writes the same diff.
#[test]
fn under_tracked_an_acceptance_by_hand_is_reported_and_never_refused() {
    for mode in ["report", "block"] {
        let project = tracked(mode);
        accept_by_hand(&project);
        git(project.path(), &["add", "--all"]);

        let output = gate(&project);

        let text = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{mode}: {text}");
        for name in ["flipped", "rewritten", "written"] {
            let line = format!("accepted: `{name}` is accepted in this change");
            assert!(text.contains(&line), "{mode}: {text}");
        }
        project.run_ok(&["check"]);
    }
}

/// Under `tracked` an `accept` the change holds, of a proposal and of a
/// revision recorded in the same change, is listed as accepted in it and
/// never refuses the commit: the project's diff cannot tell it from a hand
/// edit, nor a revision accepted from a choice rewritten.
#[test]
fn under_tracked_an_accept_in_the_change_is_reported_and_never_refused() {
    let project = tracked("block");
    apply(
        &project,
        "work",
        &[json!({ "op": "revise", "name": "rewritten", "choice": "The revised choice" })],
    );
    accept_through_form(&project, &["flipped", "rewritten"]);
    git(project.path(), &["add", "--all"]);

    let report = reviewed(&project, &["--staged"]);
    let output = gate(&project);

    assert_eq!(
        items(&report, "accepted_changes", "change"),
        ["accepted \"flipped\"", "accepted \"rewritten\""],
        "{report}"
    );
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}");
    assert!(
        text.contains("`rewritten` is accepted in this change"),
        "{text}"
    );
}

/// Under `shared` each acceptance a hand edit makes fails `check` and is
/// listed by `review` with its restore, before `trurlic fmt` commits it
/// as `hand edit` and after; the restores bring back each file as a tool
/// last wrote it, the proposal included, and `check` passes again.
#[test]
fn under_shared_an_acceptance_by_hand_fails_check_until_restored() {
    let project = shared_with("report");
    accept_by_hand(&project);

    let uncommitted = project.run_refused(&["check"]);
    project.run_ok(&["fmt"]);
    let committed = project.run_refused(&["check"]);
    let report = reviewed(&project, &[]);

    for text in [&uncommitted, &committed] {
        for name in ["flipped", "rewritten", "written"] {
            let line = format!("error: `{name}` is accepted by a hand edit");
            assert!(text.contains(&line), "{text}");
        }
    }
    assert_eq!(
        items(&report, "accepted_changes", "change"),
        by_hand("accepted_by_hand"),
        "{report}"
    );
    let changes = report["accepted_changes"]["items"].as_array().unwrap();
    assert_eq!(
        changes[2]["restore"],
        "rm -f -- .trurlic/decisions/written.toml"
    );
    for change in changes {
        run_restore(&project, change["restore"].as_str().unwrap());
    }
    project.run_ok(&["check"]);
    assert!(
        project
            .read("decisions/flipped.toml")
            .contains("status = \"proposed\"")
    );
    let restored = reviewed(&project, &[]);
    assert_eq!(restored["accepted_changes"]["total"], 0, "{restored}");
}

/// Under `shared` the gate refuses an acceptance by hand where it blocks,
/// and prints it and lets the commit through where it reports.
#[test]
fn under_shared_the_gate_refuses_an_acceptance_by_hand_where_it_blocks() {
    for (mode, refused) in [("block", true), ("report", false)] {
        let project = shared_with(mode);
        accept_by_hand(&project);
        project.source("src/store.rs", &CODE.replace("    1", "    10"));
        git(project.path(), &["add", "--all"]);

        let output = gate(&project);

        let text = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(i32::from(refused)),
            "{mode}: {text}"
        );
        for name in ["flipped", "rewritten", "written"] {
            let line = format!("error: `{name}` is accepted by a hand edit");
            assert!(text.contains(&line), "{mode}: {text}");
        }
    }
}

/// Under `shared` an `accept` is never an acceptance by hand: a proposal
/// and a revision accepted through the form pass `check`, and a review
/// from before them, its stretch holding the `accept`, lists neither.
#[test]
fn under_shared_an_accept_is_never_an_acceptance_by_hand() {
    let project = shared_with("block");
    let before = graph_git(&project.graph(), &["rev-parse", "HEAD"]);
    apply(
        &project,
        "work",
        &[json!({ "op": "revise", "name": "rewritten", "choice": "The revised choice" })],
    );

    accept_through_form(&project, &["flipped", "rewritten"]);

    project.run_ok(&["check"]);
    let since = reviewed(&project, &["--since", before.trim()]);
    assert_eq!(since["accepted_changes"]["total"], 0, "{since}");
}

/// Under `shared` an `accept` refuses while the graph holds an acceptance
/// by hand, before any form, naming each with its restore, so no `accept`
/// commit seals one; after the restores it writes and `check` passes.
#[test]
fn under_shared_an_accept_is_refused_until_each_acceptance_by_hand_is_restored() {
    let project = shared_with("report");
    apply(
        &project,
        "later",
        &[record("later", "project", "Accepted later")],
    );
    accept_by_hand(&project);
    project.run_ok(&["fmt"]);
    let before = graph_git(&project.graph(), &["rev-parse", "HEAD"]);
    let capabilities = json!({ "elicitation": {} });
    let (mut client, _) = McpClient::connect_declaring(&project, &[], capabilities);

    let refusal = client.call_tool_refusal("accept", json!({ "names": ["later"] }));

    assert_eq!(refusal["kind"], "accepted_by_hand", "{refusal}");
    let message = refusal["message"].as_str().unwrap();
    for name in ["flipped", "rewritten", "written"] {
        let line = format!("`{name}` is accepted by a hand edit");
        assert!(message.contains(&line), "{message}");
    }
    let after = graph_git(&project.graph(), &["rev-parse", "HEAD"]);
    assert_eq!(after, before);
    let report = reviewed(&project, &[]);
    let changes = report["accepted_changes"]["items"].as_array().unwrap();
    for change in changes {
        run_restore(&project, change["restore"].as_str().unwrap());
    }
    accept_through_form(&project, &["later"]);
    project.run_ok(&["check"]);
}

/// A shared graph migrated with decisions already accepted in its first
/// commit, its history holding no `accept`, passes `check`.
#[test]
fn a_shared_graph_migrated_with_accepted_decisions_passes_check() {
    let project = shared();
    migrated(&project, &["kept"]);

    project.run_ok(&["check"]);
}

/// An `apply` op that records `name` proved by the test `proves` of
/// `tests/t.rs`.
fn proved(name: &str) -> Value {
    let mut op = record(name, "project", &format!("Choice of {name}"));
    op["proof"] = json!({ "test": { "file": "tests/t.rs", "symbol": "proves" } });
    op
}

/// [`shared_with`] whose project also holds the test `proves` in
/// `tests/t.rs`, committed, and the proposal `proved` it proves.
fn shared_proved(mode: &str) -> Project {
    let project = shared_with(mode);
    project.source("tests/t.rs", "#[test]\nfn proves() {}\n");
    commit(&project);
    apply(&project, "work", &[proved("proved")]);
    project
}

/// `tests/t.rs` moved to `tests/u.rs` and committed, then every repair
/// `check` finds applied: the proof of `proved` follows its test.
fn repair_moved_test(project: &Project) {
    git(project.path(), &["mv", "tests/t.rs", "tests/u.rs"]);
    commit(project);
    apply(project, "repair", &[json!({ "op": "repair_anchors" })]);
    assert!(project.read("decisions/proved.toml").contains("tests/u.rs"));
}

/// The decisions `check` names as accepted by a hand edit, from its
/// output `text`.
fn named_by_hand(text: &str) -> Vec<&str> {
    let lines = text.lines().filter_map(|line| {
        let rest = line.trim_start().strip_prefix("error: `")?;
        let (name, rest) = rest.split_once('`')?;
        rest.starts_with(" is accepted by a hand edit")
            .then_some(name)
    });
    lines.collect()
}

/// Under `shared` a tool's write over an accepted text is no acceptance
/// by hand: a repair that moves an accepted decision's proof to its
/// test's new file leaves `check` passing, `accept` of another proposal
/// writing, and the gate, where it blocks, letting a commit through.
#[test]
fn under_shared_a_repair_of_an_accepted_proof_is_no_acceptance_by_hand() {
    let project = shared_proved("block");
    accept_through_form(&project, &["proved"]);

    repair_moved_test(&project);

    project.run_ok(&["check"]);
    accept_through_form(&project, &["flipped"]);
    project.source("src/store.rs", &CODE.replace("    1", "    10"));
    git(project.path(), &["add", "--all"]);
    let output = gate(&project);
    assert!(output.status.success(), "{output:?}");
}

/// Under `shared` a tool's write over an accepted text a hand edit wrote
/// leaves it by hand: a repair of the proof of a proposal flipped by hand
/// still fails `check`, and the restore, which takes the file from before
/// the hand edit, the repair undone too, clears it.
#[test]
fn under_shared_a_tool_s_write_over_a_hand_acceptance_leaves_it_by_hand() {
    let project = shared_proved("report");
    flip(&project, "proved");

    repair_moved_test(&project);

    let text = project.run_refused(&["check"]);
    assert_eq!(named_by_hand(&text), ["proved"], "{text}");
    let report = reviewed(&project, &[]);
    let restore = &report["accepted_changes"]["items"][0]["restore"];
    run_restore(&project, restore.as_str().unwrap());
    let restored = project.read("decisions/proved.toml");
    assert!(restored.contains("status = \"proposed\""), "{restored}");
    let text = trurlic(project.path()).arg("check").output().unwrap();
    let text = String::from_utf8_lossy(&text.stderr);
    assert_eq!(named_by_hand(&text), [] as [&str; 0], "{text}");
}

/// Under `shared` a hand acceptance undone by hand is none, whatever a
/// tool wrote after: a proposal flipped, committed as `hand edit`, flipped
/// back by hand and committed by a later `apply` passes `check`.
#[test]
fn under_shared_a_hand_acceptance_undone_by_hand_is_none() {
    let project = shared_with("report");
    let proposal = project.read("decisions/flipped.toml");
    flip(&project, "flipped");
    project.run_ok(&["fmt"]);

    project.write("decisions/flipped.toml", &proposal);
    apply(
        &project,
        "later",
        &[record("later", "project", "Recorded later")],
    );

    project.run_ok(&["check"]);
}

/// Under `shared` a hand acceptance committed as `hand edit` stays one
/// after a tool's write of another decision.
#[test]
fn under_shared_a_hand_acceptance_outlives_a_later_write() {
    let project = shared_with("report");
    flip(&project, "flipped");
    project.run_ok(&["fmt"]);

    apply(
        &project,
        "later",
        &[record("later", "project", "Recorded later")],
    );

    let text = project.run_refused(&["check"]);
    assert_eq!(named_by_hand(&text), ["flipped"], "{text}");
}

/// Under `shared` a rename through `apply` carries a hand acceptance to
/// the new name, and its restore brings back the proposal under its old
/// name and deletes the new one, after which `check` passes.
#[test]
fn under_shared_a_rename_carries_a_hand_acceptance_to_the_new_name() {
    let project = shared_with("report");
    flip(&project, "flipped");

    apply(
        &project,
        "rename",
        &[json!({ "op": "rename", "name": "flipped", "to": "renamed" })],
    );

    let text = project.run_refused(&["check"]);
    assert_eq!(named_by_hand(&text), ["renamed"], "{text}");
    let report = reviewed(&project, &[]);
    let restore = &report["accepted_changes"]["items"][0]["restore"];
    run_restore(&project, restore.as_str().unwrap());
    assert!(!project.node("decisions/renamed.toml").exists());
    let restored = project.read("decisions/flipped.toml");
    assert!(restored.contains("status = \"proposed\""), "{restored}");
    project.run_ok(&["check"]);
}

/// Under `shared` an origin's stretch holds that origin's writes alone,
/// none a hand edit: a decision recorded, accepted and revised under one
/// origin is listed as a revision waiting, never as accepted by hand.
#[test]
fn under_shared_an_origin_lists_no_acceptance_by_hand() {
    let project = shared();
    apply(
        &project,
        "feature",
        &[record("x-rule", "project", "Choice of x")],
    );
    answer_through_form(&project, &[json!({ "origin": "feature" })]);
    apply(
        &project,
        "feature",
        &[json!({ "op": "revise", "name": "x-rule", "choice": "Choice of x, revised" })],
    );

    let report = reviewed(&project, &["--origin", "feature"]);

    assert_eq!(
        items(&report, "accepted_changes", "change"),
        ["revised \"x-rule\""],
        "{report}"
    );
}

/// Under `tracked` an origin hides no acceptance: an `accept` and a hand
/// edit write the same diff, and neither is any origin's write, so a
/// proposal recorded under one origin and set accepted is listed under
/// another.
#[test]
fn under_tracked_an_origin_hides_no_acceptance() {
    let project = tracked("report");
    apply(
        &project,
        "work",
        &[record("later", "project", "Recorded later")],
    );
    commit(&project);
    flip(&project, "later");

    let report = reviewed(&project, &["--base", "HEAD", "--origin", "unrelated"]);

    assert_eq!(
        items(&report, "accepted_changes", "change"),
        ["accepted \"later\""],
        "{report}"
    );
}

/// Each restore a report prints is one shell command whatever the name it
/// restores holds: run by `sh`, the restores of decisions whose file names
/// hold a `;`, a quote, a space and a `$(...)` restore those files and
/// run nothing else.
#[test]
fn a_restore_runs_nothing_but_the_restore_whatever_the_name() {
    let project = shared_with("report");
    let names = ["x;touch PWNED", "it's a $(touch PWNED) name"];
    for name in names {
        let text = decision("project", "Choice of a strange name", "")
            .replace("status = \"accepted\"", "status = \"proposed\"");
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    for name in names {
        flip(&project, name);
    }
    project.run_ok(&["fmt"]);
    project.write(
        "decisions/new;touch PWNED.toml",
        &decision("project", "Choice written accepted", ""),
    );

    let report = reviewed(&project, &[]);

    let changes = report["accepted_changes"]["items"].as_array().unwrap();
    assert_eq!(changes.len(), 3, "{report}");
    for change in changes {
        run_restore(&project, change["restore"].as_str().unwrap());
    }
    for name in names {
        let restored = project.read(&format!("decisions/{name}.toml"));
        assert!(restored.contains("status = \"proposed\""), "{restored}");
    }
    assert!(!project.node("decisions/new;touch PWNED.toml").exists());
    for dir in [project.path(), &project.graph()] {
        assert!(!dir.join("PWNED").exists());
    }
}

/// What `report` lists of the graph: its interdiff items, each as
/// `<kind> <decision> <renamed_from>`, and the total of its accepted
/// changes.
fn graph_listed(report: &Value) -> (Vec<String>, u64) {
    let items = report["interdiff"]["items"].as_array().unwrap();
    let item = |item: &Value| {
        let (kind, from) = (&item["kind"], &item["renamed_from"]);
        format!("{kind} {} {from}", item["decision"])
    };
    let total = report["accepted_changes"]["total"].as_u64().unwrap();
    (items.iter().map(item).collect(), total)
}

/// A shared graph whose `kept` the owner accepted, and the commit of
/// that `accept`.
fn shared_kept() -> (Project, String) {
    let project = shared();
    accepted(&project, &["kept"]);
    let accept = graph_git(&project.graph(), &["rev-parse", "HEAD"]);
    (project, accept.trim().to_owned())
}

/// Under `shared` an accepted decision renamed through `apply` is listed
/// once, revised from its old name, and changes no accepted decision, as
/// under `tracked`: after the last `accept`, under the rename's origin and
/// after `since`, though a second rename, under another origin, chains on.
#[test]
fn under_shared_a_rename_through_apply_is_a_revision_from_its_old_name() {
    let (project, accept) = shared_kept();
    let rename = |origin, name, to| {
        let op = json!({ "op": "rename", "name": name, "to": to });
        apply(&project, origin, &[op]);
    };
    rename("rename", "kept", "renamed");
    let once = reviewed(&project, &["--origin", "rename"]);
    rename("again", "renamed", "named-again");

    let reports = [
        reviewed(&project, &[]),
        reviewed(&project, &["--since", &accept]),
    ];

    let revised = |name: &str| (vec![format!("\"revised\" \"{name}\" \"kept\"")], 0);
    assert_eq!(graph_listed(&once), revised("renamed"), "{once}");
    for report in &reports {
        assert_eq!(graph_listed(report), revised("named-again"), "{report}");
    }
}

/// Under `shared` a proposal never accepted renamed through `apply` reads
/// as under `tracked`: revised from its old name though the batch also
/// rewrote its choice, as its `created` tells; recorded and renamed within
/// the stretch, it is added under its new name alone.
#[test]
fn under_shared_a_proposal_renamed_and_revised_in_one_batch_is_revised_from_its_old_name() {
    let project = shared();
    apply(
        &project,
        "one",
        &[record("fresh", "project", "Choice of fresh")],
    );
    let recorded = graph_git(&project.graph(), &["rev-parse", "HEAD"]);
    apply(
        &project,
        "two",
        &[
            json!({ "op": "rename", "name": "fresh", "to": "renamed" }),
            json!({ "op": "revise", "name": "renamed", "choice": "Choice of renamed" }),
        ],
    );

    let since = reviewed(&project, &["--since", recorded.trim()]);
    let whole = reviewed(&project, &[]);

    let (listed, _) = graph_listed(&since);
    assert_eq!(listed, ["\"revised\" \"renamed\" \"fresh\""], "{since}");
    let item = &since["interdiff"]["items"][0];
    assert_eq!(item["choice_before"], "Choice of fresh", "{since}");
    let (listed, _) = graph_listed(&whole);
    assert_eq!(listed, ["\"added\" \"renamed\" null"], "{whole}");
}

/// Under `shared` a file of an accepted decision moved by hand on disk,
/// its text kept, is a rename too, and changes no accepted decision.
#[test]
fn under_shared_an_accepted_decision_moved_by_hand_is_a_revision_from_its_old_name() {
    let (project, _) = shared_kept();
    let graph = project.graph().join("decisions");
    std::fs::rename(graph.join("kept.toml"), graph.join("moved.toml")).unwrap();

    let report = reviewed(&project, &[]);

    let listed = (vec!["\"revised\" \"moved\" \"kept\"".to_owned()], 0);
    assert_eq!(graph_listed(&report), listed, "{report}");
}

/// Under `shared` an accepted decision renamed through `apply`, its new
/// file then deleted by hand, is listed deleted under its old name, and
/// its restore, run by `sh`, brings back the graph as it was before the
/// change: `check` passes and no file holds the new name.
#[test]
fn under_shared_a_renamed_decision_deleted_by_hand_is_restored_under_its_old_name() {
    let (project, _) = shared_kept();
    apply(
        &project,
        "rename",
        &[json!({ "op": "rename", "name": "kept", "to": "renamed" })],
    );
    std::fs::remove_file(project.node("decisions/renamed.toml")).unwrap();

    let report = reviewed(&project, &[]);

    assert_eq!(
        items(&report, "accepted_changes", "change"),
        ["deleted \"kept\""],
        "{report}"
    );
    let restore = &report["accepted_changes"]["items"][0]["restore"];
    run_restore(&project, restore.as_str().unwrap());
    let restored = project.read("decisions/kept.toml");
    assert!(restored.contains("status = \"accepted\""), "{restored}");
    assert!(!project.node("decisions/renamed.toml").exists());
    project.run_ok(&["check"]);
}
