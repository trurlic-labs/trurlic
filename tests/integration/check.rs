//! `trurlic check` over fixtures that together hold every part of its
//! verdict and each way it ends: a shared graph in a repository with two
//! linked worktrees that holds one of each part, a stale anchor with its
//! repair and nothing that refuses a write, a consistent graph, a
//! graph with warnings and notes alone, a history whose one finding is an
//! error, a git that fails, and a directory with no graph. What each
//! prints is pinned in a golden, what differs from run to run written as
//! a placeholder, and so is what each prints with `--json`, which names
//! every reason `check` fails and pages from a position. Unix only, for
//! the `git` a fixture plants.

use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::{Map, Value, json};
use tempfile::TempDir;

use crate::golden::assert_golden;
use crate::harness::{
    Project, accept_in_history, anchored, decision, fake_git, git, record, trurlic,
};

/// A directory `check` runs in, kept alive with the directories it reads,
/// the `PATH` it runs with when not the test's, and what its output may
/// name that differs from run to run, a temporary path or a commit, each
/// with the placeholder a golden writes for it.
struct Fixture {
    project: Project,
    kept: Vec<TempDir>,
    path: Option<String>,
    named: Vec<(String, &'static str)>,
}

impl Fixture {
    fn of(project: Project) -> Self {
        let root = project.path().to_path_buf();
        let mut fixture = Self {
            project,
            kept: Vec::new(),
            path: None,
            named: Vec::new(),
        };
        fixture.name_path(&root, "<project>");
        fixture
    }

    /// Write `path`, as given and canonical, as `placeholder`.
    fn name_path(&mut self, path: &Path, placeholder: &'static str) {
        let canonical = path.canonicalize().unwrap();
        for path in [path, canonical.as_path()] {
            self.named.push((path.display().to_string(), placeholder));
        }
    }

    /// `trurlic check` with `args` after it, run in the fixture.
    fn check(&self, args: &[&str]) -> Output {
        let mut command = trurlic(self.project.path());
        if let Some(path) = &self.path {
            command.env("PATH", path);
        }
        command.arg("check").args(args).output().unwrap()
    }

    /// `text` with what the fixture named written as its placeholder, the
    /// longest first, so no name is replaced inside a longer one.
    fn placeheld(&self, text: &str) -> String {
        let mut named = self.named.clone();
        named.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        let replaced = named.into_iter();
        replaced.fold(text.to_owned(), |text, (name, placeholder)| {
            text.replace(&name, placeholder)
        })
    }

    /// The exit status, stdout and stderr of `check` with `args`, what the
    /// fixture named placeheld.
    fn rendered(&self, args: &[&str]) -> String {
        let output = self.check(args);
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        self.placeheld(&format!(
            "exit status: {:?}\n--- stdout\n{stdout}--- stderr\n{stderr}",
            output.status.code()
        ))
    }
}

/// The source tree of [`all_parts`]: a package whose `src/lib.rs` defines
/// `open`, `moved`, a `Book` with a field and a method `pages`, a `Shelf`
/// with a field `pages`, and a `Runner` with a method `run`, a name nine
/// other files define as a function; and a text file no resolver reads.
fn sources(project: &Project) {
    project.source("Cargo.toml", "[package]\nname = \"p\"\n");
    project.source(
        "src/lib.rs",
        "pub fn open() {}\npub fn moved() {}\npub struct Runner;\n\
         impl Runner { pub fn run(&self) {} }\npub struct Book { pages: u32 }\n\
         impl Book { pub fn pages(&self) -> u32 { self.pages } }\n\
         pub struct Shelf { pages: u32 }\n",
    );
    for n in 1..10 {
        project.source(&format!("src/m{n}.rs"), "pub fn run() {}\n");
    }
    project.source("notes.txt", "line\n");
}

/// A shared graph in a repository on branch `main` that holds one of each
/// part of the verdict: a decision of a component that does not exist,
/// accepted by a hand edit after the owner accepted the others; a file of
/// the graph the project's index tracks; a `[quality]` pattern
/// that does not compile; graph files its own history has not committed,
/// one of them not in canonical form; an anchor of each kind, a stale one
/// whose symbol a commit moved with its repair, and one pending on the
/// linked worktree `feature`; and the linked worktree `broken`, whose HEAD
/// names a commit the repository lacks, unread.
fn all_parts() -> Fixture {
    let project = Project::without_store();
    let main = project.path();
    sources(&project);
    git(main, &["init", "--quiet", "--initial-branch=main"]);
    git(main, &["add", "--all"]);
    git(main, &["commit", "--quiet", "-m", "code"]);
    project.run_ok(&["init", "--placement", "shared"]);
    for (name, anchor, status) in [
        ("moved-rule", "src/lib.rs::moved", "accepted"),
        ("pending-rule", "src/lib.rs::only_here", "accepted"),
        ("malformed-rule", "src/lib.rs::a::<B", "accepted"),
        ("ambiguous-rule", "src/lib.rs::pages", "accepted"),
        ("unverified-rule", "notes.txt::line", "accepted"),
        ("weak-rule", "src/lib.rs::run", "accepted"),
        ("planned-rule", "src/later.rs", "proposed"),
        ("kept-rule", "src/lib.rs::open", "accepted"),
    ] {
        anchored(&project, name, &[anchor], status);
    }
    accept_in_history(&project.graph());
    project.write(
        "decisions/orphan-rule.toml",
        &decision(
            "nowhere",
            "Orphan",
            "anchors = [\n    { file = \"src/lib.rs\" },\n]\n",
        ),
    );
    project.run_ok(&["fmt"]);
    project.source("src/lib.rs", &lib_without_moved());
    project.source("src/other.rs", "pub fn moved() {}\n");
    git(main, &["add", "--all"]);
    git(main, &["commit", "--quiet", "-m", "move"]);

    let worktrees = TempDir::new().unwrap();
    let feature = worktrees.path().join("feature");
    let broken = worktrees.path().join("broken");
    let at = |path: &Path| path.to_str().unwrap().to_owned();
    git(
        main,
        &["worktree", "add", "--quiet", "-b", "feature", &at(&feature)],
    );
    fs::write(
        feature.join("src/lib.rs"),
        format!("{}pub fn only_here() {{}}\n", lib_without_moved()),
    )
    .unwrap();
    git(&feature, &["commit", "--quiet", "-a", "-m", "only here"]);
    git(
        main,
        &["worktree", "add", "--quiet", "--detach", &at(&broken)],
    );
    let head = main.join(".git/worktrees/broken/HEAD");
    fs::write(head, format!("{}\n", "1".repeat(40))).unwrap();

    track(main, ".trurlic/project.toml");
    let kept = project.read("decisions/kept-rule.toml");
    project.write("decisions/kept-rule.toml", &format!("\n{kept}"));
    let quality = "\n[quality]\n\n[[quality.patterns]]\npattern = '('\nfields = [\n    \
                   \"choice\",\n]\nlevel = \"refuse\"\nmessage = \"No group.\"\n";
    let text = project.read("project.toml");
    project.write("project.toml", &format!("{text}{quality}"));

    let head = git(main, &["rev-parse", "HEAD"]);
    let head = String::from_utf8(head.stdout).unwrap();
    let mut fixture = Fixture::of(project);
    fixture.name_path(worktrees.path(), "<worktrees>");
    fixture.named.push((head.trim().to_owned(), "<head>"));
    fixture.kept.push(worktrees);
    fixture
}

/// [`sources`]'s `src/lib.rs` after `moved` left it.
fn lib_without_moved() -> String {
    let lib = "pub fn open() {}\npub struct Runner;\n\
               impl Runner { pub fn run(&self) {} }\npub struct Book { pages: u32 }\n\
               impl Book { pub fn pages(&self) -> u32 { self.pages } }\n\
               pub struct Shelf { pages: u32 }\n";
    lib.to_owned()
}

/// Put `path`, a file under the repository at `main`, in its index as an
/// empty blob: `git add` passes over a file of a shared graph, which its
/// own repository holds.
fn track(main: &Path, path: &str) {
    let object = git(main, &["hash-object", "-w", "--stdin"]);
    let object = String::from_utf8(object.stdout).unwrap();
    let info = format!("100644,{},{path}", object.trim());
    git(main, &["update-index", "--add", "--cacheinfo", &info]);
}

/// A shared graph in a repository whose one accepted decision anchors a
/// function a commit moved to another file: a stale anchor with its
/// repair, and nothing that refuses a write.
fn repairable() -> Fixture {
    let project = Project::without_store();
    let main = project.path();
    sources(&project);
    git(main, &["init", "--quiet", "--initial-branch=main"]);
    git(main, &["add", "--all"]);
    git(main, &["commit", "--quiet", "-m", "code"]);
    project.run_ok(&["init", "--placement", "shared"]);
    anchored(&project, "moved-rule", &["src/lib.rs::moved"], "accepted");
    accept_in_history(&project.graph());
    project.source("src/lib.rs", &lib_without_moved());
    project.source("src/other.rs", "pub fn moved() {}\n");
    git(main, &["add", "--all"]);
    git(main, &["commit", "--quiet", "-m", "move"]);
    Fixture::of(project)
}

/// A tracked graph, committed, holding a decision recorded through
/// `apply` whose anchor resolves.
fn consistent() -> Fixture {
    let project = Project::init();
    let batch = json!({ "origin": "check fixture", "ops": [record("sign", "project", "Sign")] });
    let output = project.apply(&batch, &[]);
    assert!(output.status.success(), "{output:?}");
    Fixture::of(project)
}

/// A tracked graph, committed, whose one decision is proposed with an
/// anchor no file holds, planned, and is not in canonical form.
fn warnings_and_notes() -> Fixture {
    let project = Project::init();
    anchored(&project, "planned-rule", &["src/later.rs"], "proposed");
    let text = project.read("decisions/planned-rule.toml");
    project.write("decisions/planned-rule.toml", &format!("\n{text}"));
    Fixture::of(project)
}

/// A shared graph in no work tree whose own repository holds a lock git
/// left on its index: the one error a history finding is.
fn index_locked() -> Fixture {
    let project = Project::shared();
    fs::write(project.graph().join(".git/index.lock"), "").unwrap();
    Fixture::of(project)
}

/// A tracked graph, committed, read with a `git` that fails to list the
/// files the project's index tracks, which `check` cannot judge the
/// placement without.
fn git_fails() -> Fixture {
    let project = Project::init();
    let tools = TempDir::new().unwrap();
    let script = "case \" $* \" in *\" ls-files \"*) echo 'fatal: planted' >&2; exit 128 ;; esac\n\
                  exec \"$REAL\" \"$@\"";
    let path = fake_git(tools.path(), script);
    let mut fixture = Fixture::of(project);
    fixture.path = Some(path);
    fixture.kept.push(tools);
    fixture
}

/// A directory with no graph above it.
fn no_graph() -> Fixture {
    Fixture::of(Project::without_store())
}

/// A shared graph in a repository with the linked worktree `feature`:
/// `mixed-rule` anchors a function a commit moved to another file (stale,
/// with its repair), one only `feature` defines (pending) and one that
/// resolves; `other-rule` a file gone (stale); `kept-rule` one that
/// resolves.
fn decisions() -> Fixture {
    let project = Project::without_store();
    let main = project.path();
    sources(&project);
    git(main, &["init", "--quiet", "--initial-branch=main"]);
    git(main, &["add", "--all"]);
    git(main, &["commit", "--quiet", "-m", "code"]);
    project.run_ok(&["init", "--placement", "shared"]);
    let mixed = [
        "src/lib.rs::moved",
        "src/lib.rs::only_here",
        "src/lib.rs::open",
    ];
    anchored(&project, "mixed-rule", &mixed, "accepted");
    anchored(&project, "other-rule", &["src/gone.rs"], "accepted");
    anchored(&project, "kept-rule", &["src/lib.rs::open"], "accepted");
    project.source("src/lib.rs", &lib_without_moved());
    project.source("src/other.rs", "pub fn moved() {}\n");
    git(main, &["add", "--all"]);
    git(main, &["commit", "--quiet", "-m", "move"]);
    let worktrees = TempDir::new().unwrap();
    let feature = worktrees.path().join("feature");
    let at = feature.to_str().unwrap();
    git(main, &["worktree", "add", "--quiet", "-b", "feature", at]);
    let lib = format!("{}pub fn only_here() {{}}\n", lib_without_moved());
    fs::write(feature.join("src/lib.rs"), lib).unwrap();
    git(&feature, &["commit", "--quiet", "-a", "-m", "only here"]);
    let mut fixture = Fixture::of(project);
    fixture.name_path(worktrees.path(), "<worktrees>");
    fixture.kept.push(worktrees);
    fixture
}

/// The decisions [`decisions`] asks `check --json --decision` of, a name
/// no decision has last.
const NAMES: [&str; 4] = ["mixed-rule", "other-rule", "kept-rule", "nope"];

/// While a `[quality]` pattern does not compile, which refuses every
/// write, one decision's result offers no prompt beside its repair, as
/// the whole verdict offers none.
#[test]
fn one_decision_s_result_offers_no_prompt_while_an_item_refuses_every_write() {
    let fixture = all_parts();

    let (_, json) = json(&fixture, &["--decision", "moved-rule"]);

    let repair = &json["anchors"][0]["finding"]["repair"];
    assert_eq!(repair, "src/other.rs::moved", "{json}");
    assert_eq!(json.get("repair_prompt"), None, "{json}");
}

#[test]
fn the_json_of_one_decision_matches_golden() {
    let fixture = decisions();
    let mut all = Map::new();
    for name in NAMES {
        let (status, json) = json(&fixture, &["--decision", name]);

        all.insert(
            name.to_owned(),
            json!({ "exit_status": status, "json": json }),
        );
    }

    let rendered = serde_json::to_string_pretty(&all).unwrap() + "\n";
    assert_golden("check_decision.json", &rendered);
}

/// `check --json --decision` gives the anchor items the whole verdict
/// lists of that decision, in its order, though it asks git of its
/// anchors alone.
#[test]
fn the_anchors_of_one_decision_are_those_the_whole_verdict_lists_of_it() {
    let fixture = decisions();
    let (_, whole) = json(&fixture, &[]);
    for name in NAMES.into_iter().filter(|&name| name != "nope") {
        let (_, json) = json(&fixture, &["--decision", name]);

        let listed = whole["anchors"].as_array().unwrap().iter();
        let of: Vec<&Value> = listed.filter(|item| item["decision"] == name).collect();
        let anchors: Vec<&Value> = json["anchors"].as_array().unwrap().iter().collect();
        assert_eq!(anchors, of, "{name}");
    }
}

/// Each fixture by the name of its golden.
fn fixtures() -> [(&'static str, Fixture); 7] {
    [
        ("all_parts", all_parts()),
        ("repairable", repairable()),
        ("consistent", consistent()),
        ("warnings_and_notes", warnings_and_notes()),
        ("index_locked", index_locked()),
        ("git_fails", git_fails()),
        ("no_graph", no_graph()),
    ]
}

#[test]
fn the_text_of_each_fixture_matches_golden() {
    for (name, fixture) in fixtures() {
        let rendered = fixture.rendered(&[]);

        assert_golden(&format!("check_{name}.txt"), &rendered);
    }
}

/// `check --json` in `fixture`: its exit status and the JSON it printed,
/// what the fixture named placeheld.
fn json(fixture: &Fixture, args: &[&str]) -> (Option<i32>, Value) {
    let output = fixture.check(&[&["--json"], args].concat());
    let stdout = fixture.placeheld(&String::from_utf8(output.stdout).unwrap());
    let json = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    (output.status.code(), json)
}

#[test]
fn the_json_of_each_fixture_matches_golden() {
    let mut all = Map::new();
    for (name, fixture) in fixtures() {
        let (status, json) = json(&fixture, &[]);

        all.insert(
            name.to_owned(),
            json!({ "exit_status": status, "json": json }),
        );
    }

    let rendered = serde_json::to_string_pretty(&all).unwrap() + "\n";
    assert_golden("check_json.json", &rendered);
}

/// The lists of a page of the verdict, each holding items of one part.
const LISTS: [&str; 8] = [
    "issues",
    "placement_issues",
    "patterns",
    "history",
    "non_canonical",
    "anchors",
    "rules",
    "unread_worktrees",
];

/// Whether `page` lists an item that fails `check`: every item of an
/// error-only list is one, and a history, anchor or rule item says so.
fn lists_an_error(page: &Value) -> bool {
    let errors_only = ["issues", "placement_issues", "patterns"];
    LISTS.iter().any(|list| {
        let items = page[list].as_array().unwrap();
        let error = |item: &Value| {
            let locked = item["kind"] == "index_locked" && *list == "history";
            errors_only.contains(list) || locked || item["finding"]["severity"] == "error"
        };
        items.iter().any(error)
    })
}

/// Every way `check` ends is an item of its JSON: it fails with the
/// status its JSON states, and only on a refusal or an error a page
/// lists; it passes with no error counted.
#[test]
fn check_json_exits_as_its_json_states_and_names_why_it_fails() {
    let mut statuses = Vec::new();
    for (name, fixture) in fixtures() {
        let (status, json) = json(&fixture, &[]);

        match json.get("error") {
            Some(error) => assert!(error["message"].is_string(), "{name}: {json}"),
            None => {
                let code = json["exit_code"].as_i64().map(|code| code as i32);
                assert_eq!(code, status, "{name}: {json}");
                let errors = json["counts"]["errors"].as_u64().unwrap();
                assert_eq!(errors > 0, status == Some(1), "{name}: {json}");
                assert_eq!(lists_an_error(&json), errors > 0, "{name}: {json}");
            }
        }
        statuses.push((name, status, json.get("error").is_some()));
    }
    assert_eq!(
        statuses,
        [
            ("all_parts", Some(1), false),
            ("repairable", Some(1), false),
            ("consistent", Some(0), false),
            ("warnings_and_notes", Some(0), false),
            ("index_locked", Some(1), false),
            ("git_fails", Some(1), true),
            ("no_graph", Some(1), true),
        ]
    );
}

/// A decision whose `depends_on` names a decision of 30,000 bytes fails
/// `check`, and its JSON lists that error: the message quotes the name to
/// the name limit, and the subject, cut to the page, says how many bytes
/// it left out.
#[test]
fn an_issue_longer_than_a_page_is_listed() {
    let project = Project::init();
    let long = "m".repeat(30_000);
    let extra = format!("depends_on = [\"{long}\"]\n");
    project.write("decisions/deps.toml", &decision("project", "Deps", &extra));
    let fixture = Fixture::of(project);

    let (status, json) = json(&fixture, &[]);

    assert_eq!(status, Some(1));
    let issues = json["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 1, "{json}");
    let message = issues[0]["message"].as_str().unwrap();
    assert!(message.len() < 300, "{message}");
    let subject = issues[0]["subject"].as_str().unwrap();
    let (kept, end) = subject.split_once("... [").unwrap();
    let omitted: usize = end.strip_suffix(" bytes cut]").unwrap().parse().unwrap();
    assert_eq!(
        kept.len() + omitted,
        format!("deps -> {long} (depends_on)").len()
    );
}

/// The text form and the JSON are one verdict: the text prints a line of
/// each severity for each item the JSON counts of it, and a line of an
/// anchor for each anchor the JSON lists.
#[test]
fn the_text_prints_a_line_for_each_item_of_the_json() {
    let fixture = all_parts();
    let output = fixture.check(&[]);
    let (_, json) = json(&fixture, &[]);

    let stderr = format!("\n{}", String::from_utf8(output.stderr).unwrap());
    let printed = |prefix: &str| stderr.matches(&format!("\n  {prefix}")).count();
    let counts = &json["counts"];
    assert_eq!(
        [
            printed("error: "),
            printed("warning: "),
            printed("note: "),
            printed("error: anchor `") + printed("warning: anchor `") + printed("note: anchor `"),
        ],
        [
            counts["errors"].as_u64().unwrap() as usize,
            counts["warnings"].as_u64().unwrap() as usize,
            counts["notes"].as_u64().unwrap() as usize,
            json["anchors"].as_array().unwrap().len(),
        ]
    );
}

/// The repair prompt, followed as it reads, writes every repair `check`
/// showed, after which `check` passes.
#[test]
fn the_repair_prompt_followed_as_it_reads_repairs_every_stale_anchor() {
    let fixture = repairable();
    let (_, before) = json(&fixture, &[]);
    let prompt = before["repair_prompt"].as_str().unwrap();
    let batch = prompt.split_once(" with ").unwrap().1;
    let batch = batch.split_once(", or run").unwrap().0;
    let applied = trurlic(fixture.project.path())
        .args(["apply", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(batch.as_bytes())?;
            child.wait_with_output()
        })
        .unwrap();
    let (status, after) = json(&fixture, &[]);

    assert!(applied.status.success(), "{applied:?}");
    assert_eq!(status, Some(0), "{after}");
}

/// A page from a position lists the items from there on, in the order
/// the text prints them, with the counts and the exit status of the
/// whole; a position past the last item is refused as JSON naming the
/// flag.
#[test]
fn a_page_from_a_position_lists_the_items_from_there() {
    let fixture = all_parts();
    let (_, whole) = json(&fixture, &[]);
    let total = whole["total"].as_u64().unwrap();

    let (status, last) = json(&fixture, &["--from-position", &(total - 1).to_string()]);
    let (refused, past) = json(&fixture, &["--from-position", &total.to_string()]);

    assert_eq!(status, Some(1));
    for key in ["exit_code", "counts", "total"] {
        assert_eq!(last[key], whole[key], "{key}");
    }
    let listed: Vec<&Value> = LISTS
        .iter()
        .flat_map(|list| last[list].as_array().unwrap())
        .collect();
    let planned = whole["anchors"].as_array().unwrap().last().unwrap();
    assert_eq!(listed, [planned]);
    assert_eq!(refused, Some(1));
    assert_eq!(past["error"]["field"], "from_position", "{past}");
}
