//! `TRURLIC_FAILPOINT` stops the binary at a named site of a commit, with
//! an abort or an injected I/O error. The next run recovers the graph as
//! it was before the commit or as the commit leaves it, never in between.
//! `trurlic fmt` is the commit: it rewrites several files in one.

use std::collections::BTreeSet;
use std::fs;
use std::process::{ExitStatus, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::json;

use crate::harness::{GraphFiles, McpClient, Pause, Project, decision};

const FAILPOINT: &str = "TRURLIC_FAILPOINT";

fn assert_aborted(status: ExitStatus) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(6), "expected SIGABRT, got {status}");
    }
    // Exit code 1 is an ordinary error; an abort is neither success nor that.
    assert!(!status.success());
    assert_ne!(status.code(), Some(1), "{status}");
}

/// Run `trurlic <args>` with `spec` armed and assert it aborted there.
fn run_aborting(project: &Project, args: &[&str], spec: &str) {
    let output = project
        .command()
        .args(args)
        .env(FAILPOINT, spec)
        .output()
        .unwrap();
    assert_aborted(output.status);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("failpoint {spec} hit")),
        "{stderr}"
    );
}

/// The next CLI run finishes the interrupted write and finds a graph with
/// no issue, with no journal or temp file left.
fn assert_recovers(project: &Project) {
    project.run_ok(&["check"]);
    assert_eq!(temp_files(project), BTreeSet::new(), "temp files survived");
    assert!(!journal_exists(project), "the journal survived");
}

fn temp_files(project: &Project) -> BTreeSet<String> {
    fs::read_dir(project.path().join(".trurlic/.state/tmp"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

fn journal_exists(project: &Project) -> bool {
    project.path().join(".trurlic/.state/txn.toml").exists()
}

fn snapshot(project: &Project) -> GraphFiles {
    project.graph_files()
}

/// Replace the store's graph files with `files`.
fn restore(project: &Project, files: &GraphFiles) {
    let root = project.graph();
    for path in snapshot(project).keys() {
        fs::remove_file(root.join(path)).unwrap();
    }
    for (path, content) in files {
        fs::write(root.join(path), content).unwrap();
    }
}

/// One commit, run on copies of one store.
struct Scenario {
    /// Writes the store the commit starts from, and any file the command
    /// reads.
    setup: fn(&Project),
    args: &'static [&'static str],
    /// The store the commit starts from.
    before: GraphFiles,
    /// The store the commit leaves when nothing stops it.
    after: GraphFiles,
}

impl Scenario {
    fn new(setup: fn(&Project), args: &'static [&'static str]) -> Self {
        let project = Project::init();
        setup(&project);
        let before = snapshot(&project);
        project.run_ok(args);
        Self {
            setup,
            args,
            before,
            after: snapshot(&project),
        }
    }

    fn fresh_copy(&self) -> Project {
        let project = Project::init();
        (self.setup)(&project);
        restore(&project, &self.before);
        project
    }

    /// Stop the commit at `spec` on a fresh copy, recover, and return what
    /// the store holds then.
    fn recovered_from(&self, spec: &str) -> GraphFiles {
        let project = self.fresh_copy();
        run_aborting(&project, self.args, spec);
        assert_recovers(&project);
        snapshot(&project)
    }

    /// Abort before the journal, at the journal, and after each of the
    /// commit's `entries` renames. A stop before the journal recovers the
    /// old store, every later one the new store.
    fn assert_every_stop_recovers(&self, entries: usize) {
        assert_ne!(self.before, self.after);
        assert_eq!(self.recovered_from("commit.staged:1"), self.before);
        assert_eq!(self.recovered_from("commit.journaled:1"), self.after);
        for n in 1..=entries {
            let spec = format!("commit.applied:{n}");
            assert_eq!(self.recovered_from(&spec), self.after, "stopped at {spec}");
        }
        for spec in ["commit.placed:1", "commit.finished:1"] {
            assert_eq!(self.recovered_from(spec), self.after, "stopped at {spec}");
        }

        // The commit has no further entry: armed past it, the run completes.
        let project = self.fresh_copy();
        let past = format!("commit.applied:{}", entries + 1);
        let output = project
            .command()
            .args(self.args)
            .env(FAILPOINT, &past)
            .output()
            .unwrap();
        assert!(output.status.success(), "{past}: {}", output.status);
    }
}

/// Three files a hand edit left out of canonical form, which `fmt` rewrites
/// in one commit.
fn hand_edits(project: &Project) {
    project.write("components/auth.toml", "description='Auth'\n");
    project.write("components/store.toml", "description='Store'\n");
    project.write(
        "decisions/use-jwt.toml",
        &decision(
            "auth",
            "Use JWT",
            "alternatives = [\"Sessions\", \"Cookies\"]\n",
        ),
    );
}

/// Renamed: the two component files, then the decision file.
#[test]
fn every_stop_in_a_format_recovers_the_old_or_the_new_graph() {
    Scenario::new(hand_edits, &["fmt"]).assert_every_stop_recovers(3);
}

/// A graph a batch changes in every way a commit can: `sign` renamed,
/// with `rotate`'s edge to it rewritten, `old`, never accepted, removed
/// and `auth` revised; the batch file beside it.
fn graph_and_batch(project: &Project) {
    project.write("components/auth.toml", "description = \"Auth\"\n");
    project.write("decisions/sign.toml", &decision("auth", "Sign tokens", ""));
    project.write(
        "decisions/rotate.toml",
        &decision("auth", "Rotate keys", "depends_on = [\"sign\"]\n"),
    );
    let old = decision("auth", "An old rule", "").replace("accepted", "proposed");
    project.write("decisions/old.toml", &old);
    let batch = json!({ "origin": "signing keys", "ops": [
        { "op": "rename", "name": "sign", "to": "sign-tokens" },
        { "op": "remove", "name": "old" },
        { "op": "revise_component", "name": "auth", "description": "Sign-in" },
    ]});
    fs::write(project.path().join("batch.json"), batch.to_string()).unwrap();
}

/// Renamed: the two decision files, then the component file; removed:
/// the two old decision files.
#[test]
fn every_stop_in_a_batch_with_removals_recovers_the_old_or_the_new_graph() {
    let scenario = Scenario::new(graph_and_batch, &["apply", "batch.json"]);
    assert!(!scenario.after.contains_key("decisions/old.toml"));
    assert!(scenario.after.contains_key("decisions/sign-tokens.toml"));
    scenario.assert_every_stop_recovers(5);
}

/// A component `[ownership] ask_first` lists, with one decision, and a
/// batch that renames it: the batch's files and `project.toml` in one
/// commit.
fn listed_component_and_batch(project: &Project) {
    let settings = project.read("project.toml");
    project.write(
        "project.toml",
        &format!("{settings}\n[ownership]\nask_first = [\n    \"auth\",\n]\n"),
    );
    project.write("components/auth.toml", "description = \"Auth\"\n");
    project.write("decisions/sign.toml", &decision("auth", "Sign tokens", ""));
    let batch = json!({ "origin": "signing keys", "ops": [
        { "op": "rename_component", "name": "auth", "to": "identity" },
    ]});
    fs::write(project.path().join("batch.json"), batch.to_string()).unwrap();
}

/// Renamed: the decision file, the component file, then `project.toml`;
/// removed: the old component file.
#[test]
fn every_stop_in_a_batch_that_writes_project_toml_recovers_the_old_or_the_new_graph() {
    let scenario = Scenario::new(listed_component_and_batch, &["apply", "batch.json"]);
    assert!(scenario.after["project.toml"].contains("\"identity\""));
    scenario.assert_every_stop_recovers(4);
}

/// The second rename fails once the journal is in place: the command
/// reports the commit as not applied, and the next command applies it.
#[test]
fn a_failed_rename_is_applied_by_the_next_command() {
    let project = Project::init();
    hand_edits(&project);

    let output = project
        .command()
        .arg("fmt")
        .env(FAILPOINT, "commit.rename:2")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", output.status);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not finished"), "{stderr}");
    assert!(journal_exists(&project));
    assert_eq!(
        project.read("components/store.toml"),
        "description='Store'\n"
    );
    assert_recovers(&project);
    assert_eq!(
        project.read("components/store.toml"),
        "description = \"Store\"\n"
    );
}

/// The journal's deletion is flushed before the writer returns, under the
/// lock: a flush that fails is reported, and the write stands.
#[test]
fn the_journal_deletion_is_flushed_before_the_write_returns() {
    let project = Project::init();
    hand_edits(&project);

    let output = project
        .command()
        .arg("fmt")
        .env(FAILPOINT, "commit.forgotten:1")
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("txn.toml is not flushed: injected failure at commit.forgotten:1"),
        "{stderr}"
    );
    assert!(!journal_exists(&project));
    assert_eq!(
        project.read("components/store.toml"),
        "description = \"Store\"\n"
    );
}

/// A finished batch whose journal cannot be deleted leaves one that names
/// no step: the owner re-creates the file the batch removed, and the next
/// command deletes the journal and removes nothing again.
#[test]
fn a_journal_that_cannot_be_deleted_is_left_naming_no_step() {
    let project = Project::init();
    graph_and_batch(&project);
    let old = project.read("decisions/old.toml");

    let output = project
        .command()
        .args(["apply", "batch.json"])
        .env(FAILPOINT, "commit.forget:1")
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    assert!(journal_exists(&project));
    assert_eq!(project.read(".state/txn.toml"), "");
    project.write("decisions/old.toml", &old);
    project.run_ok(&["status"]);
    assert!(!journal_exists(&project));
    assert_eq!(project.read("decisions/old.toml"), old);
}

/// A read command runs while another process holds the lock with its files
/// staged. It waits for the commit, leaves its files alone, and then reads
/// the commit whole.
#[test]
fn status_during_a_staged_commit_waits_for_it() {
    let project = Project::init();
    hand_edits(&project);
    let pause = Pause::arm(&project, "commit.staged:1");
    let mut writer = project
        .command()
        .arg("fmt")
        .envs(pause.env())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    pause.wait();
    let staged = temp_files(&project);
    assert!(!staged.is_empty());

    let status = project
        .command()
        .arg("status")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // Several lock polls, well inside the lock timeout.
    thread::sleep(Duration::from_millis(500));
    assert_eq!(temp_files(&project), staged);
    pause.resume();

    let output = status.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("components: 2"), "{stdout}");
    assert!(
        !stdout.contains("canonical"),
        "the whole commit is read: {stdout}"
    );
    assert!(writer.wait().unwrap().success());
    assert_recovers(&project);
}

/// A CLI commit fails after its journal is in place. The server's next
/// read finishes that commit before it loads.
#[test]
fn a_server_read_applies_a_commit_another_process_left_unfinished() {
    let project = Project::init();
    hand_edits(&project);
    let (mut client, _) = McpClient::connect(&project);
    let output = project
        .command()
        .arg("fmt")
        .env(FAILPOINT, "commit.rename:2")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", output.status);
    assert!(journal_exists(&project));

    let brief = client.call_tool("brief", json!({ "component": "auth" }));

    assert_eq!(brief["decisions"][0]["choice"], "Use JWT", "{brief}");
    assert!(!journal_exists(&project));
    assert_eq!(
        project.read("components/store.toml"),
        "description = \"Store\"\n"
    );
    assert_recovers(&project);
}

/// A malformed spec is reported and ignored; it never aborts.
#[test]
fn malformed_failpoint_is_ignored() {
    let project = Project::init();
    hand_edits(&project);

    let output = project
        .command()
        .arg("fmt")
        .env(FAILPOINT, "commit.nowhere:1")
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", output.status);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("ignoring malformed TRURLIC_FAILPOINT"),
        "{stderr}"
    );
    assert_eq!(
        project.read("components/auth.toml"),
        "description = \"Auth\"\n"
    );
}
