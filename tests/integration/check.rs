//! `trurlic check` over fixtures that together hold every part of its
//! verdict and each way it ends: a shared graph in a repository with two
//! linked worktrees that holds one of each part, a stale anchor with its
//! repair and nothing that refuses a write, a consistent graph, a
//! graph with warnings and notes alone, a history whose one finding is an
//! error, a git that fails, and a directory with no graph. What each
//! prints is pinned in a golden, what differs from run to run written as
//! a placeholder. Unix only, for the `git` a fixture plants.

use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::json;
use tempfile::TempDir;

use crate::golden::assert_golden;
use crate::harness::{Project, anchored, decision, fake_git, git, record, trurlic};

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
/// part of the verdict: a decision of a component that does not exist; a
/// file of the graph the project's index tracks; a `[quality]` pattern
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
