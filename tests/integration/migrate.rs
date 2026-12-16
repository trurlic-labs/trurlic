//! `trurlic migrate` over the fixture graph of every historical format
//! (`tests/fixtures/formats/<version>/`, each written by the trurlic of its
//! time), the placement it reads from git, and the refusal of a format
//! version the binary cannot read.

use std::fs;
use std::path::{Path, PathBuf};

use crate::golden::assert_golden;
#[cfg(unix)]
use crate::harness::fifo;
use crate::harness::{Project, git, graph_git, graph_log, isolated_git, output_within_bound};

/// The report's file in the backup directory.
const REPORT_FILE: &str = "migration-report.txt";

/// `migrate` with the placement stated, so no test of a store before 0.5
/// but the placement ones asks git.
const MIGRATE: [&str; 3] = ["migrate", "--placement", "tracked"];

/// `migrate` of a store that states its placement, which asks no git.
const MIGRATE_STATED: [&str; 1] = ["migrate"];

/// A project whose `.trurlic/` holds the fixture graph of format `version`,
/// in the git repository of an `init`-ed tracked graph, whose index still
/// holds the `project.toml` it committed.
fn fixture_project(version: &str) -> Project {
    let project = Project::init();
    fs::remove_dir_all(project.graph()).unwrap();
    copy_fixture(&project, version);
    project
}

/// The files the fixtures' anchors name, each defining what they name.
const FIXTURE_SOURCES: [(&str, &str); 6] = [
    ("Cargo.toml", "[profile.release]\npanic = \"abort\"\n"),
    ("README.md", "# Install\n"),
    ("src/store/commit.rs", "pub fn commit_batch() {}\n"),
    (
        "src/store/lock.rs",
        "pub struct StoreLock;\npub fn lock() {}\n",
    ),
    ("src/store/schema.rs", "pub struct DecisionFile;\n"),
    (
        "tools/check.py",
        "class Checker:\n    def run(self):\n        pass\n",
    ),
];

/// A directory in no git work tree whose `.trurlic/` holds the fixture
/// graph of format `version`.
fn untracked_fixture(version: &str) -> Project {
    let project = Project::without_store();
    copy_fixture(&project, version);
    project
}

/// The fixture graph of `version` as the project's `.trurlic/`, and the
/// files its anchors name.
fn copy_fixture(project: &Project, version: &str) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/formats")
        .join(version);
    copy_dir(&fixture, &project.graph());
    for (file, text) in FIXTURE_SOURCES {
        project.source(file, text);
    }
}

/// `check` of the migrated fixture of `version` in a tree of
/// [`FIXTURE_SOURCES`], whose stderr is `before`, what the command
/// recovered first: the graph is consistent and every anchor resolves.
fn checked(project: &Project, before: &str) {
    let output = project.command().arg("check").output().unwrap();
    let printed = (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    );
    let expected = (
        Some(0),
        ".trurlic/ is consistent\n".to_owned(),
        before.to_owned(),
    );
    assert_eq!(printed, expected);
}

/// What a command prints when it finishes a migration a stop left.
#[cfg(feature = "failpoints")]
const RECOVERED: &str = "warning: finished a write an interrupted commit left\n";

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Every file under `dir` but `.state/` and a shared graph's `.git/`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|name| name != ".state" && name != ".git")
            {
                found.extend(files(&path));
            }
        } else {
            found.push(path);
        }
    }
    found
}

/// The files under `root` as text: each one's path, then its content, in
/// path order.
fn render(root: &Path) -> String {
    let mut paths = files(root);
    paths.sort();
    let mut text = String::new();
    for path in paths {
        let name = path.strip_prefix(root).unwrap().display();
        text.push_str(&format!(
            "--- {name}\n{}",
            fs::read_to_string(&path).unwrap()
        ));
    }
    text
}

/// The backup directories beside `.trurlic/`.
fn backups(project: &Project) -> Vec<PathBuf> {
    fs::read_dir(project.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".trurlic-backup-"))
        })
        .collect()
}

fn stdout(project: &Project, args: &[&str]) -> String {
    String::from_utf8(project.run_ok(args).stdout).unwrap()
}

/// The report a migration printed and the backup directory it names.
fn split_report(project: &Project, output: &str) -> (String, PathBuf) {
    let (report, rest) = output.split_once("backup: ").unwrap();
    let (backup, report_line) = rest.split_once('\n').unwrap();
    let backup = project.path().join(backup.trim_end_matches('/'));
    let name = backup.file_name().unwrap().to_str().unwrap();
    assert_eq!(report_line, format!("report: {name}/{REPORT_FILE}\n"));
    (report.to_owned(), backup)
}

/// Migrate the fixture of `version` with `args`, check the result, and
/// compare the report and every migrated byte with the golden file. The
/// backup holds the files as they were and the report, and a second run
/// finds nothing to do.
fn migrates_and_passes_check(version: &str, args: &[&str]) {
    let project = fixture_project(version);
    let before = render(&project.graph());

    let output = stdout(&project, args);

    let (report, backup) = split_report(&project, &output);
    assert_eq!(backups(&project), std::slice::from_ref(&backup));
    assert_eq!(
        fs::read_to_string(backup.join(REPORT_FILE)).unwrap(),
        report
    );
    fs::remove_file(backup.join(REPORT_FILE)).unwrap();
    assert_eq!(render(&backup), before);
    // No issue, no file out of canonical form, no history finding.
    checked(&project, "");
    assert_golden(
        &format!("migrate_{version}.txt"),
        &format!("{report}\n{}", render(&project.graph())),
    );
    assert!(!project.graph().join("patterns").exists());
    let again = stdout(&project, &MIGRATE_STATED);
    assert!(again.starts_with("Already up to date"), "{again}");
}

#[test]
fn format_0_1_0_migrates_and_passes_check() {
    migrates_and_passes_check("0.1.0", &MIGRATE);
}

#[test]
fn format_0_2_0_migrates_and_passes_check() {
    migrates_and_passes_check("0.2.0", &MIGRATE);
}

#[test]
fn format_0_3_0_migrates_and_passes_check() {
    migrates_and_passes_check("0.3.0", &MIGRATE);
}

#[test]
fn format_0_4_0_migrates_and_passes_check() {
    migrates_and_passes_check("0.4.0", &MIGRATE);
}

#[test]
fn format_0_4_1_migrates_and_passes_check() {
    migrates_and_passes_check("0.4.1", &MIGRATE);
}

/// The step to 0.6 counts each key it drops, the `tags` it takes out of a
/// pattern's `fields` and the pattern it leaves with none.
#[test]
fn format_0_5_0_migrates_and_passes_check() {
    migrates_and_passes_check("0.5.0", &MIGRATE_STATED);
}

/// A FIFO in the graph directory, which is no graph file, is never opened:
/// the migration ends at once, and its backup holds the graph files as
/// they were and the report.
#[cfg(unix)]
#[test]
fn a_fifo_in_the_graph_directory_holds_no_migration() {
    let project = fixture_project("0.5.0");
    let before = render(&project.graph());
    fifo(&project.graph().join("notes.fifo"));

    let output = output_within_bound(project.command().args(MIGRATE_STATED));

    assert!(output.status.success(), "{output:?}");
    let (_, backup) = split_report(&project, &String::from_utf8(output.stdout).unwrap());
    fs::remove_file(backup.join(REPORT_FILE)).unwrap();
    assert_eq!(render(&backup), before);
}

#[test]
fn a_dry_run_prints_the_report_and_writes_nothing() {
    let project = fixture_project("0.4.1");
    let before = render(&project.graph());

    let dry = stdout(
        &project,
        &["migrate", "--dry-run", "--placement", "tracked"],
    );

    assert_eq!(render(&project.graph()), before);
    assert!(backups(&project).is_empty());
    let migrated = stdout(&project, &MIGRATE);
    let (report, _) = split_report(&project, &migrated);
    let same = |text: &str| {
        text.replace("Would migrate", "Migrated")
            .replace("Would rewrite", "Rewrote")
            .replace("Would remove", "Removed")
    };
    assert_eq!(same(&dry), report);
}

/// A project whose `project.toml` states `version` as its format version.
fn project_with_version(version: &str) -> (Project, PathBuf) {
    let project = Project::init();
    let path = project.graph().join("project.toml");
    let text = fs::read_to_string(&path).unwrap();
    let (_, rest) = text.split_once('\n').unwrap();
    fs::write(&path, format!("format_version = \"{version}\"\n{rest}")).unwrap();
    (project, fs::canonicalize(path).unwrap())
}

#[test]
fn an_unparseable_version_is_refused_by_load_and_by_migrate() {
    let (project, path) = project_with_version("0.4.one");
    let expected = format!(
        "{}: format version `0.4.one` is not MAJOR.MINOR.PATCH",
        path.display()
    );

    for args in [
        &["check"][..],
        &["status"],
        &["migrate"],
        &["migrate", "--dry-run"],
    ] {
        let stderr = project.run_refused(args);
        assert!(stderr.contains(&expected), "{args:?}: {stderr}");
    }
    assert!(backups(&project).is_empty());
}

#[test]
fn a_newer_format_is_refused_naming_both_versions() {
    let (project, path) = project_with_version("0.9.0");

    for args in [&["check"][..], &["migrate"]] {
        let stderr = project.run_refused(args);
        assert!(
            stderr.contains(&format!(
                "{}: format version 0.9.0 is newer than the 0.6.0",
                path.display()
            )),
            "{args:?}: {stderr}"
        );
        assert!(stderr.contains("upgrade trurlic"), "{stderr}");
    }
}

/// A store of the format before this one: every command but `migrate`
/// names `trurlic migrate`, and touches nothing; `migrate` brings it to the
/// current format.
#[test]
fn the_format_before_this_one_is_refused_until_migrated() {
    let project = fixture_project("0.5.0");
    let before = render(&project.graph());

    for args in [&["check"][..], &["status"], &["fmt"]] {
        let stderr = project.run_refused(args);
        assert!(
            stderr.contains("run `trurlic migrate`"),
            "{args:?}: {stderr}"
        );
    }
    assert_eq!(render(&project.graph()), before);
    project.run_ok(&MIGRATE_STATED);
    checked(&project, "");
}

/// The 0.4.1 fixture in a git repository, its graph committed, every git
/// call isolated from the user's configuration.
fn tracked_fixture() -> Project {
    let project = untracked_fixture("0.4.1");
    git(project.path(), &["init", "--quiet"]);
    git(project.path(), &["add", ".trurlic"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "graph"],
    );
    project
}

/// `trurlic migrate` reading git, with no configuration of the user's.
fn migrate_reading_git(project: &Project) -> std::process::Output {
    project.command().arg("migrate").output().unwrap()
}

fn placement(project: &Project) -> String {
    let text = fs::read_to_string(project.graph().join("project.toml")).unwrap();
    let line = text
        .lines()
        .find(|line| line.starts_with("placement"))
        .unwrap();
    line.to_owned()
}

#[test]
fn a_graph_git_tracks_whole_is_tracked() {
    let project = tracked_fixture();
    project.write(".gitignore", ".state/\n");
    git(project.path(), &["add", ".trurlic/.gitignore"]);

    let output = migrate_reading_git(&project);

    assert!(output.status.success(), "{output:?}");
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        report.contains("placement = \"tracked\": git tracks all 10 files of the store"),
        "{report}"
    );
    assert_eq!(placement(&project), "placement = \"tracked\"");
}

#[test]
fn a_graph_git_does_not_track_is_shared() {
    let project = untracked_fixture("0.4.1");
    git(project.path(), &["init", "--quiet"]);
    fs::write(project.path().join(".git/info/exclude"), ".trurlic/\n").unwrap();

    let output = migrate_reading_git(&project);

    assert!(output.status.success(), "{output:?}");
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        report.contains("placement = \"shared\": git tracks none of the 10 files of the store"),
        "{report}"
    );
    assert_eq!(placement(&project), "placement = \"shared\"");
}

#[test]
fn migration_refuses_index_entries_that_name_no_graph_file() {
    for (mode, file, object, named) in [
        ("160000", ".trurlic", "HEAD", "the graph directory itself"),
        (
            "100644",
            ".trurlic/.gitignore",
            "HEAD:README.md",
            ".gitignore",
        ),
    ] {
        let project = untracked_fixture("0.4.1");
        let before = render(&project.graph());
        git(project.path(), &["init", "--quiet"]);
        git(project.path(), &["add", "README.md"]);
        git(project.path(), &["commit", "--quiet", "-m", "first"]);
        let hash = git(project.path(), &["rev-parse", object]);
        let hash = String::from_utf8(hash.stdout).unwrap();
        git(
            project.path(),
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("{mode},{},{file}", hash.trim()),
            ],
        );

        let output = migrate_reading_git(&project);

        let stderr = refused_untouched(&project, &output);
        assert!(
            stderr.contains(&format!("git tracks {named} but no graph file")),
            "{stderr}"
        );
        assert_eq!(render(&project.graph()), before);
    }
}

/// `migrate` refused before anything is written: the store is as it was,
/// and no backup is made.
fn refused_untouched(project: &Project, output: &std::process::Output) -> String {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(backups(project).is_empty());
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// A store that states its placement keeps it and asks no git: outside
/// any work tree, where git could not tell it, it migrates.
#[test]
fn a_store_that_states_its_placement_migrates_outside_git() {
    let project = untracked_fixture("0.5.0");

    let output = migrate_reading_git(&project);

    assert!(output.status.success(), "{output:?}");
    assert_eq!(placement(&project), "placement = \"tracked\"");
}

/// `--placement` on a store that states its placement is refused, naming
/// `project.toml`, and nothing is written.
#[test]
fn placement_given_for_a_store_that_states_one_is_refused() {
    let project = untracked_fixture("0.5.0");
    let before = render(&project.graph());

    let output = project
        .command()
        .args(["migrate", "--placement", "shared"])
        .output()
        .unwrap();

    let stderr = refused_untouched(&project, &output);
    let path = fs::canonicalize(project.graph().join("project.toml")).unwrap();
    assert!(
        stderr.contains(&format!(
            "{}: states its placement already, and `--placement shared`",
            path.display()
        )),
        "{stderr}"
    );
    assert_eq!(render(&project.graph()), before);
}

#[test]
fn a_graph_git_tracks_in_part_is_refused_naming_how_to_state_it() {
    let project = tracked_fixture();
    project.write(
        "decisions/added-after-the-commit.toml",
        &project.read("decisions/no-unsafe-code.toml"),
    );
    let before = render(&project.graph());

    let output = migrate_reading_git(&project);

    let stderr = refused_untouched(&project, &output);
    assert!(
        stderr.contains(
            "git tracks 10 of its 11 files; not tracked: decisions/added-after-the-commit.toml"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("`trurlic migrate --placement tracked`"),
        "{stderr}"
    );
    assert!(stderr.contains("`--placement shared`"), "{stderr}");
    assert_eq!(render(&project.graph()), before);
    project.run_ok(&MIGRATE);
}

#[test]
fn a_graph_in_no_work_tree_is_refused_naming_how_to_state_it() {
    let project = untracked_fixture("0.4.1");

    let output = migrate_reading_git(&project);

    let stderr = refused_untouched(&project, &output);
    assert!(stderr.contains(": no git work tree holds it;"), "{stderr}");
    assert!(
        stderr.contains("`trurlic migrate --placement tracked`"),
        "{stderr}"
    );
}

/// A `trurlic migrate` started from a git hook of another repository
/// inherits its variables; git still answers for the project.
#[test]
fn the_callers_git_variables_do_not_redirect_the_placement() {
    let project = untracked_fixture("0.4.1");
    git(project.path(), &["init", "--quiet"]);
    let other = Project::without_store();
    git(other.path(), &["init", "--quiet"]);
    fs::create_dir_all(other.graph()).unwrap();
    other.write("project.toml", "");
    git(other.path(), &["add", ".trurlic"]);
    let other_git = other.path().join(".git");

    let output = project
        .command()
        .arg("migrate")
        .env("GIT_DIR", &other_git)
        .env("GIT_WORK_TREE", other.path())
        .env("GIT_INDEX_FILE", other_git.join("index"))
        .env("GIT_COMMON_DIR", &other_git)
        .env(
            "GIT_CONFIG_PARAMETERS",
            format!("'core.worktree'='{}'", other.path().display()),
        )
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    assert_eq!(placement(&project), "placement = \"shared\"");
    let plain = isolated_git(project.path())
        .args(["ls-files", "--", ".trurlic"])
        .env("GIT_DIR", &other_git)
        .env("GIT_WORK_TREE", other.path())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(plain.stdout).unwrap(),
        ".trurlic/project.toml\n"
    );
}

/// A migration to `shared` makes the graph's own repository, whose first
/// commit is the migration's and holds every file of the migrated graph.
/// The backup beside `.trurlic/` holds the old files, and no repository.
#[test]
fn a_migration_to_shared_makes_the_repository_whose_first_commit_is_the_graph() {
    let project = untracked_fixture("0.4.1");

    let output = stdout(&project, &["migrate", "--placement", "shared"]);

    let (_, backup) = split_report(&project, &output);
    assert_eq!(graph_log(&project.graph()), ["migrate"]);
    let committed = graph_git(&project.graph(), &["ls-tree", "-r", "--name-only", "HEAD"]);
    let mut migrated: Vec<String> = files(&project.graph())
        .iter()
        .map(|path| {
            path.strip_prefix(project.graph())
                .unwrap()
                .display()
                .to_string()
        })
        .collect();
    migrated.sort();
    assert_eq!(committed.lines().collect::<Vec<_>>(), migrated);
    assert!(backup.join("graph.toml").is_file());
    assert!(!backup.join(".git").exists());
    checked(&project, "");
}

/// Writing `A constrains B` as `B depends_on A` must not close a cycle:
/// `write-through-a-temp-file-and-rename` already depends on
/// `one-toml-file-per-node`.
#[test]
fn a_constrains_edge_that_closes_a_cycle_is_refused_naming_its_members() {
    let project = fixture_project("0.4.1");
    let graph = project.read("graph.toml");
    project.write(
        "graph.toml",
        &format!(
            "{graph}\n[[edges]]\nfrom = \"write-through-a-temp-file-and-rename\"\n\
             to = \"one-toml-file-per-node\"\nkind = \"constrains\"\n"
        ),
    );
    let before = render(&project.graph());

    let output = project.command().args(MIGRATE).output().unwrap();

    let stderr = refused_untouched(&project, &output);
    assert!(
        stderr.contains(
            "closes a depends_on cycle among `one-toml-file-per-node`, \
             `write-through-a-temp-file-and-rename`"
        ),
        "{stderr}"
    );
    assert_eq!(render(&project.graph()), before);
}

/// Run `trurlic migrate` on the 0.4.1 fixture stopped at failpoint `spec`,
/// beside a reference project migrated without a stop.
#[cfg(feature = "failpoints")]
fn stopped_migration(spec: &str) -> (Project, Project) {
    let reference = fixture_project("0.4.1");
    reference.run_ok(&MIGRATE);
    let project = fixture_project("0.4.1");
    let output = project
        .command()
        .args(MIGRATE)
        .env("TRURLIC_FAILPOINT", spec)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("failpoint {spec} hit")),
        "{stderr}"
    );
    (project, reference)
}

/// Stopped with its files staged and no journal: nothing is committed, so
/// the store is the 0.4.1 one, and the next migrate makes the whole commit.
#[cfg(feature = "failpoints")]
#[test]
fn a_migration_stopped_before_its_journal_is_made_again_by_the_next_migrate() {
    let before = render(&fixture_project("0.4.1").graph());
    let (project, reference) = stopped_migration("commit.staged:1");

    assert_eq!(render(&project.graph()), before);
    assert!(!project.graph().join(".state/txn.toml").exists());
    project.run_ok(&MIGRATE);
    checked(&project, "");
    assert_eq!(render(&project.graph()), render(&reference.graph()));
}

/// Stopped after its journal, the commit point, with `project.toml` still
/// in the old format and `graph.toml` and the pattern still to remove:
/// every other command refuses the store, naming `trurlic migrate`, and
/// touches nothing; the next migrate finishes the commit and finds the
/// store current.
#[cfg(feature = "failpoints")]
#[test]
fn a_migration_stopped_after_its_journal_lands_on_the_next_migrate() {
    let (project, reference) = stopped_migration("commit.journaled:1");

    let stderr = project.run_refused(&["check"]);
    assert!(stderr.contains("run `trurlic migrate`"), "{stderr}");
    assert!(project.graph().join(".state/txn.toml").is_file());
    assert!(project.graph().join("graph.toml").is_file());
    let again = stdout(&project, &MIGRATE);
    assert!(again.starts_with("Already up to date"), "{again}");
    checked(&project, "");
    assert_eq!(render(&project.graph()), render(&reference.graph()));
}

/// Stopped after its first rename, which puts `project.toml` in the
/// current format: the store is a current one with a commit to finish, and
/// the next command of any kind finishes it.
#[cfg(feature = "failpoints")]
#[test]
fn a_migration_stopped_after_project_toml_lands_on_the_next_command() {
    let (project, reference) = stopped_migration("commit.applied:1");

    checked(&project, RECOVERED);
    assert!(!project.graph().join(".state/txn.toml").exists());
    assert_eq!(render(&project.graph()), render(&reference.graph()));
}

/// The 0.4.1 fixture's migration renames eight files, then removes
/// `graph.toml` and the pattern: stopped after the first removal, the next
/// command removes the pattern too.
#[cfg(feature = "failpoints")]
#[test]
fn a_migration_stopped_between_its_removals_lands_on_the_next_command() {
    let (project, reference) = stopped_migration("commit.applied:9");

    assert!(!project.graph().join("graph.toml").exists());
    assert!(
        project
            .graph()
            .join("patterns/durable-storage.toml")
            .is_file()
    );
    checked(&project, RECOVERED);
    assert!(
        !project
            .graph()
            .join("patterns/durable-storage.toml")
            .exists()
    );
    assert_eq!(render(&project.graph()), render(&reference.graph()));
}
