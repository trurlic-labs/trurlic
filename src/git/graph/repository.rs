//! The graph's repository and the git commands run in it: made empty,
//! its status, a commit written from a tree, and `HEAD` moved to a commit,
//! with the lock files that move takes.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, Result};

use super::super::encoding::path;
use super::super::process::{failed, finish, run, shown};
use super::isolation::{ATTRIBUTES, isolated};
use super::oid::Oid;

/// The branch a new repository starts on, whatever `init.defaultBranch`
/// says.
const BRANCH: &str = "main";

/// The repository at `<work tree>/.git`, whose work tree is a graph
/// directory.
#[derive(Debug)]
pub(crate) struct Repository {
    pub(super) work_tree: PathBuf,
    pub(super) git_dir: PathBuf,
}

/// What `git status` says of the graph's files.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Status {
    /// The branch's commit; `None` in a new repository, which has none.
    pub(crate) head: Option<Oid>,
    /// The branch `HEAD` names, below `refs/heads/`; `None` when `HEAD` is
    /// detached.
    pub(crate) branch: Option<PathBuf>,
    /// The paths the pathspecs matched that differ between the work tree,
    /// the index and the last commit, or that no commit holds: modified,
    /// deleted, untracked and ignored ones alike, in git's order.
    pub(crate) changed: Vec<PathBuf>,
}

impl Repository {
    /// The repository of the graph directory `work_tree`, which may not
    /// exist yet.
    pub(crate) fn of(work_tree: &Path) -> Self {
        Self {
            work_tree: work_tree.to_path_buf(),
            git_dir: work_tree.join(".git"),
        }
    }

    pub(crate) fn git_dir(&self) -> &Path {
        &self.git_dir
    }

    /// The repository's own index, which git in the graph directory reads.
    pub(crate) fn index_file(&self) -> PathBuf {
        self.git_dir.join("index")
    }

    /// The locks of the files a history commit writes, as `status` found
    /// `HEAD`: `index.lock`, of the [`index_file`](Self::index_file) the
    /// commit replaces, then `HEAD.lock` and the lock of the branch `HEAD`
    /// names, which [`update_head`](Self::update_head) takes. One that
    /// outlives its git process makes every later move of `HEAD` fail, or
    /// keeps the index a git's to write.
    pub(crate) fn commit_locks(&self, status: &Status) -> Vec<PathBuf> {
        let files = [self.index_file(), self.git_dir.join("HEAD")];
        let branch = status
            .branch
            .as_ref()
            .map(|branch| self.git_dir.join("refs/heads").join(branch));
        files
            .into_iter()
            .chain(branch)
            .map(|file| lock_of(&file))
            .collect()
    }

    pub(crate) fn exists(&self) -> Result<bool> {
        self.git_dir.try_exists().map_err(Error::io(&self.git_dir))
    }

    /// Make the repository, empty, on [`BRANCH`], from no template, so no
    /// hook or exclude of a template comes with it, with [`ATTRIBUTES`];
    /// `excluded` are the lines of its `info/exclude`.
    pub(crate) fn create(&self, excluded: &[&str]) -> Result<()> {
        // In the work tree, with no `--git-dir`, which init would record
        // as the repository's work tree setting.
        let branch = format!("--initial-branch={BRANCH}");
        let args = [
            "init".as_ref(),
            "--quiet".as_ref(),
            "--template=".as_ref(),
            OsStr::new(&branch),
        ];
        run(isolated(&self.work_tree), &self.work_tree, &args, None)?;
        let info = self.git_dir.join("info");
        fs::create_dir_all(&info).map_err(Error::io(&info))?;
        let attributes = info.join("attributes");
        fs::write(&attributes, ATTRIBUTES).map_err(Error::io(&attributes))?;
        let exclude = info.join("exclude");
        let lines: String = excluded.iter().map(|line| format!("{line}\n")).collect();
        fs::write(&exclude, lines).map_err(Error::io(&exclude))
    }

    /// The state of the files `pathspecs` match against the repository's
    /// own index. It writes nothing: no index refresh is saved
    /// (`--no-optional-locks`), so a read can ask it and a leftover
    /// `index.lock` does not stop it.
    pub(crate) fn status(&self, pathspecs: &[&str]) -> Result<Status> {
        let mut command = self.command();
        command.arg("--no-optional-locks");
        status(command, &self.work_tree, pathspecs)
    }

    /// The commit `HEAD` is at; `None` when its branch has no commit yet.
    pub(crate) fn head(&self) -> Result<Option<Oid>> {
        let args = ["rev-parse", "--quiet", "--verify", "HEAD"].map(OsStr::new);
        let output = finish(self.command(), &args, None)?;
        match output.status.code() {
            Some(0) => object_name(&output.stdout, &args).map(Some),
            // `--quiet --verify` fails with status 1 and says nothing when
            // `HEAD` names no commit.
            Some(1) if output.stderr.is_empty() => Ok(None),
            _ => Err(failed(
                &self.work_tree,
                &args,
                output.status,
                &output.stderr,
            )),
        }
    }

    /// Write the commit of `tree` on `parent`, a root commit with none,
    /// with `message` kept verbatim, and return its name. No ref moves.
    pub(crate) fn commit_tree(
        &self,
        tree: &Oid,
        parent: Option<&Oid>,
        message: &str,
    ) -> Result<Oid> {
        let mut args = vec![OsStr::new("commit-tree"), tree.as_os_str()];
        if let Some(parent) = parent {
            args.extend([OsStr::new("-p"), parent.as_os_str()]);
        }
        let stdout = self.run(&args, Some(message.as_bytes()))?;
        object_name(&stdout, &args)
    }

    /// Move `HEAD`, and the branch it names, from `parent` to `commit`;
    /// `parent` is `None` for a branch with no commit yet. Refused when
    /// `HEAD` is elsewhere, when `commit` is no object of the repository,
    /// and while `HEAD.lock` or the branch's lock is there: the one step of
    /// a history commit that takes a lock in `.git`.
    pub(crate) fn update_head(&self, commit: &Oid, parent: Option<&Oid>) -> Result<()> {
        // The empty old value means "no such ref yet".
        let old = parent.map_or(OsStr::new(""), Oid::as_os_str);
        let args = [
            OsStr::new("update-ref"),
            OsStr::new("HEAD"),
            commit.as_os_str(),
            old,
        ];
        self.run(&args, None).map(drop)
    }

    /// `gc --auto`, which `git commit` runs through `maintenance run
    /// --auto`: it packs loose objects once they pass git's threshold, and
    /// does nothing below it. It runs in the foreground, so no git outlives
    /// its caller, and prunes no unreachable object younger than git's
    /// default two weeks, whatever the repository's own configuration says.
    pub(crate) fn gc_auto(&self) -> Result<()> {
        let mut command = self.command();
        command.args([
            "-c",
            "gc.autoDetach=false",
            "-c",
            "gc.pruneExpire=2.weeks.ago",
        ]);
        let args = ["gc", "--auto", "--quiet"].map(OsStr::new);
        run(command, &self.work_tree, &args, None).map(drop)
    }

    /// Those of `oids` the repository holds no object of.
    pub(crate) fn missing<'o>(&self, oids: &[&'o Oid]) -> Result<BTreeSet<&'o Oid>> {
        let input: Vec<u8> = oids
            .iter()
            .flat_map(|oid| oid.as_bytes().iter().copied().chain(*b"\n"))
            .collect();
        let args = ["cat-file".as_ref(), "--batch-check".as_ref()];
        let stdout = self.run(&args, Some(&input))?;
        let answers: Vec<&[u8]> = stdout
            .split(|&byte| byte == b'\n')
            .filter(|answer| !answer.is_empty())
            .collect();
        if answers.len() != oids.len() {
            return Err(Error::GitOutput {
                args: shown(&args),
                detail: "a different number of answers than object names",
            });
        }
        Ok(oids
            .iter()
            .zip(answers)
            .filter(|(_, answer)| answer.ends_with(b" missing"))
            .map(|(&oid, _)| oid)
            .collect())
    }

    /// The stdout of `git <args>` in this repository, which must exit with
    /// status 0.
    pub(super) fn run(&self, args: &[&OsStr], input: Option<&[u8]>) -> Result<Vec<u8>> {
        run(self.command(), &self.work_tree, args, input)
    }

    /// [`isolated`] git, pointed at this repository and its work tree.
    pub(super) fn command(&self) -> Command {
        self.command_in(&self.work_tree)
    }

    /// [`isolated`] git in `dir`, pointed at this repository with `dir` as
    /// its work tree.
    pub(super) fn command_in(&self, dir: &Path) -> Command {
        let mut command = isolated(dir);
        command
            .arg("--git-dir")
            .arg(&self.git_dir)
            .arg("--work-tree")
            .arg(dir);
        command
    }
}

/// The lock git takes on `file` while it writes it: `<file>.lock`.
pub(super) fn lock_of(file: &Path) -> PathBuf {
    let mut lock = OsString::from(file);
    lock.push(".lock");
    PathBuf::from(lock)
}

/// The state `command`, git pointed at a repository and an index, gives
/// of the files `pathspecs` match in `dir`.
pub(super) fn status(command: Command, dir: &Path, pathspecs: &[&str]) -> Result<Status> {
    let options = [
        "status",
        "--porcelain=v2",
        "--branch",
        "-z",
        "--untracked-files=all",
        "--ignored",
        "--no-renames",
        "--",
    ];
    let mut args: Vec<&OsStr> = options.iter().map(OsStr::new).collect();
    args.extend(pathspecs.iter().map(OsStr::new));
    let stdout = run(command, dir, &args, None)?;
    parse_status(&stdout).ok_or_else(|| Error::GitOutput {
        args: shown(&args),
        detail: "a status record it cannot read",
    })
}

/// The one object name `stdout` holds, on a line of its own.
pub(super) fn object_name(stdout: &[u8], args: &[&OsStr]) -> Result<Oid> {
    Oid::parse(stdout.strip_suffix(b"\n").unwrap_or(stdout)).ok_or_else(|| Error::GitOutput {
        args: shown(args),
        detail: "no object name",
    })
}

/// The records of `status --porcelain=v2 --branch -z`; `None` when one is
/// of a kind or shape this reader does not know.
fn parse_status(stdout: &[u8]) -> Option<Status> {
    let mut status = Status {
        head: None,
        branch: None,
        changed: Vec::new(),
    };
    let mut records = stdout.split(|&byte| byte == 0).filter(|r| !r.is_empty());
    while let Some(record) = records.next() {
        let (kind, rest) = record.split_first()?;
        let changed = match kind {
            b'#' => {
                if let Some(oid) = rest.strip_prefix(b" branch.oid ") {
                    status.head = match oid {
                        b"(initial)" => None,
                        oid => Some(Oid::parse(oid)?),
                    };
                } else if let Some(branch) = rest.strip_prefix(b" branch.head ") {
                    status.branch = match branch {
                        b"(detached)" => None,
                        branch => Some(path(branch)),
                    };
                }
                continue;
            }
            b'?' | b'!' => rest.strip_prefix(b" ")?,
            // XY, submodule state, three modes and two object names.
            b'1' => after_fields(rest, 7)?,
            // A rename, which `--no-renames` rules out: a score follows the
            // names, and the source path is a record of its own.
            b'2' => {
                records.next()?;
                after_fields(rest, 8)?
            }
            // An unmerged path: XY, submodule state, four modes, three names.
            b'u' => after_fields(rest, 9)?,
            _ => return None,
        };
        status.changed.push(path(changed));
    }
    Some(status)
}

/// What follows the first `n` fields of `rest`, which starts with a space:
/// the path, spaces and all.
fn after_fields(rest: &[u8], n: usize) -> Option<&[u8]> {
    let mut fields = rest.strip_prefix(b" ")?.splitn(n + 1, |&byte| byte == b' ');
    fields.nth(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// A repository made by [`Repository::create`] in a new directory,
    /// with an empty `.state/` it excludes.
    fn created() -> (TempDir, Repository) {
        let tmp = TempDir::new().unwrap();
        let repository = Repository::of(tmp.path());
        repository.create(&["/.state/"]).unwrap();
        fs::create_dir(tmp.path().join(".state")).unwrap();
        (tmp, repository)
    }

    /// `git <args>` in the repository, with no configuration of the user's.
    fn git(repository: &Repository, args: &[&str]) -> String {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        String::from_utf8(repository.run(&args, None).unwrap()).unwrap()
    }

    /// The commit of `files` of the work tree, as they are, by porcelain
    /// git, which updates the repository's own index.
    fn commit(repository: &Repository, files: &[&str], message: &str) -> Oid {
        git(repository, &[&["add", "--all", "--"], files].concat());
        git(repository, &["commit", "--quiet", "-m", message]);
        repository.head().unwrap().unwrap()
    }

    const GRAPH: [&str; 2] = [":(glob)*.toml", ":(glob)decisions/*.toml"];

    #[test]
    fn a_new_repository_is_empty_on_main_and_ignores_what_it_is_told() {
        let (tmp, repository) = created();
        fs::write(tmp.path().join(".state/lock"), "1").unwrap();

        assert!(repository.exists().unwrap());
        assert!(!repository.git_dir().join("hooks").exists());
        assert_eq!(repository.head().unwrap(), None);
        assert_eq!(
            git(
                &repository,
                &["status", "--porcelain", "--untracked-files=all"]
            ),
            ""
        );
        assert_eq!(
            repository.status(&GRAPH).unwrap(),
            Status {
                head: None,
                branch: Some(PathBuf::from("main")),
                changed: vec![]
            }
        );
    }

    #[test]
    fn status_lists_every_kind_of_change_the_pathspecs_match_only() {
        let (tmp, repository) = created();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("decisions/sub")).unwrap();
        for file in [
            "kept.toml",
            "edited.toml",
            "gone.toml",
            "decisions/a b.toml",
        ] {
            fs::write(dir.join(file), file).unwrap();
        }
        commit(
            &repository,
            &["kept.toml", "edited.toml", "gone.toml"],
            "first",
        );
        fs::write(dir.join("edited.toml"), "edited").unwrap();
        fs::remove_file(dir.join("gone.toml")).unwrap();
        fs::write(dir.join(".gitignore"), "ignored.toml\n").unwrap();
        fs::write(dir.join("ignored.toml"), "").unwrap();
        fs::write(dir.join("decisions/sub/deep.toml"), "").unwrap();
        fs::write(dir.join("notes.md"), "").unwrap();

        let status = repository.status(&GRAPH).unwrap();

        assert!(status.head.is_some());
        let mut changed = status.changed;
        changed.sort();
        assert_eq!(
            changed,
            [
                PathBuf::from("decisions/a b.toml"),
                PathBuf::from("edited.toml"),
                PathBuf::from("gone.toml"),
                PathBuf::from("ignored.toml"),
            ]
        );
    }

    /// `dir` with a `.gitattributes` that converts every file, through a
    /// filter whose failure fails the command that runs it.
    fn converting(repository: &Repository, dir: &Path) {
        fs::write(
            dir.join(".gitattributes"),
            "* text eol=lf ident filter=broken\n",
        )
        .unwrap();
        git(repository, &["config", "filter.broken.clean", "false"]);
        git(repository, &["config", "filter.broken.required", "true"]);
    }

    /// The id and the bytes of the blob `write_blobs` writes for one staged
    /// file of `bytes` in `dir/.state/tmp/`, whose own `.gitattributes`
    /// holds `attributes`.
    fn blob_of_staged(
        repository: &Repository,
        dir: &Path,
        attributes: &str,
        bytes: &[u8],
    ) -> (Oid, Vec<u8>) {
        let tmp = dir.join(".state/tmp");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join(".gitattributes"), attributes).unwrap();
        fs::write(tmp.join("4242-0"), bytes).unwrap();
        let index = tmp.join("4242-1");

        let ids = repository
            .write_blobs(&tmp, &[OsStr::new("4242-0")], &index)
            .unwrap();

        let [id] = ids.as_slice() else {
            panic!("{ids:?}");
        };
        let args = ["cat-file".as_ref(), "blob".as_ref(), id.as_os_str()];
        let blob = repository.run(&args, None).unwrap();
        (id.clone(), blob)
    }

    /// An index in `.state/` of the repository's work tree.
    fn index_of(repository: &Repository) -> super::super::index::Index<'_> {
        repository.index(&repository.work_tree.join(".state/index"))
    }

    /// The bytes `path` holds in the tree the index of `repository` writes.
    fn written(repository: &Repository, path: &str) -> Vec<u8> {
        let tree = index_of(repository).write_tree().unwrap();
        let object = format!("{tree}:{path}");
        let args = ["cat-file".as_ref(), "blob".as_ref(), object.as_ref()];
        repository.run(&args, None).unwrap()
    }

    /// Each attribute that converts what is staged or written as a blob,
    /// asked for by a `.gitattributes` in the work tree and in the staging
    /// directory, and the repository's own attributes edited away first:
    /// staging and writing a blob restore them and take the bytes on disk.
    /// Each case fails when its attribute is not unset.
    #[test]
    fn stage_and_blobs_unset_every_converting_attribute_whatever_info_attributes_held() {
        let utf16 = b"\xff\xfea\x00\n\x00".as_slice();
        let cases: [(&str, &[u8]); 5] = [
            ("* text\n", b"crlf\r\nline\r\n"),
            ("* eol=lf\n", b"crlf\r\n"),
            ("* ident\n", b"$Id: 0123456789abcdef $\n"),
            ("* filter=upper\n", b"lower case\n"),
            ("* working-tree-encoding=UTF-16\n", utf16),
        ];
        for (attributes, bytes) in cases {
            let (tmp, repository) = created();
            let dir = tmp.path();
            fs::write(dir.join(".gitattributes"), attributes).unwrap();
            git(&repository, &["config", "filter.upper.clean", "tr a-z A-Z"]);
            let info = repository.git_dir().join("info/attributes");
            fs::write(&info, "* text ident\n").unwrap();
            fs::write(dir.join("a.toml"), bytes).unwrap();

            index_of(&repository).stage(&["a.toml".into()]).unwrap();

            assert_eq!(written(&repository, "a.toml"), bytes, "{attributes}");
            assert_eq!(fs::read_to_string(&info).unwrap(), ATTRIBUTES);

            fs::write(&info, "* text ident\n").unwrap();
            let (_, blob) = blob_of_staged(&repository, dir, attributes, bytes);
            assert_eq!(blob, bytes, "a blob, {attributes}");
            assert_eq!(fs::read_to_string(&info).unwrap(), ATTRIBUTES);
        }
    }

    /// Blobs are written from staged files through no filter, whatever
    /// filter a `.gitattributes` names, and read back by their ids; the
    /// repository's index stays as it was.
    #[test]
    fn blobs_are_written_through_no_filter_and_leave_the_index_alone() {
        let (tmp, repository) = created();
        let dir = tmp.path();
        converting(&repository, dir);
        fs::remove_file(repository.git_dir().join("info/attributes")).unwrap();
        let bytes = b"line one\r\nline two $Id$\n";

        let attributes = "* text eol=lf ident filter=broken\n";
        let (_, blob) = blob_of_staged(&repository, dir, attributes, bytes);

        assert_eq!(blob, bytes);
        assert_eq!(git(&repository, &["ls-files"]), "");
        assert!(!repository.index_file().exists());
    }

    /// A commit built on an index outside `.git` holds each path at the
    /// blob it was set to, whatever the work tree holds, and no removed
    /// path; it lands when `HEAD` moves to it from its parent, and from no
    /// other commit. Nothing of the build touched `.git/index`.
    #[test]
    fn a_commit_built_on_an_index_holds_its_blobs_and_lands_only_from_its_parent() {
        let (tmp, repository) = created();
        let dir = tmp.path();
        fs::write(dir.join("a.toml"), "a").unwrap();
        fs::write(dir.join("gone.toml"), "gone").unwrap();
        let parent = commit(&repository, &["a.toml", "gone.toml"], "first");
        let before = fs::read(repository.index_file()).unwrap();
        let (id, _) = blob_of_staged(&repository, dir, "", b"the write's bytes");
        fs::write(dir.join("a.toml"), "a hand edit").unwrap();
        let index = index_of(&repository);

        index.reset(Some(&parent)).unwrap();
        index.set(&[(Path::new("a.toml"), &id)]).unwrap();
        index.remove(&[Path::new("gone.toml")]).unwrap();
        let tree = index.write_tree().unwrap();
        let second = repository
            .commit_tree(&tree, Some(&parent), "second\n")
            .unwrap();
        let elsewhere = repository.commit_tree(&tree, None, "root\n").unwrap();

        assert!(repository.update_head(&second, Some(&elsewhere)).is_err());
        assert_eq!(repository.head().unwrap(), Some(parent.clone()));
        repository.update_head(&second, Some(&parent)).unwrap();
        assert_eq!(repository.head().unwrap(), Some(second));
        assert_eq!(
            git(&repository, &["show", "HEAD:a.toml"]),
            "the write's bytes"
        );
        assert_eq!(
            git(&repository, &["ls-tree", "--name-only", "HEAD"]),
            "a.toml\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("a.toml")).unwrap(),
            "a hand edit"
        );
        assert_eq!(fs::read(repository.index_file()).unwrap(), before);
        let absent = Oid::try_from("1".repeat(40)).unwrap();
        assert_eq!(
            repository.missing(&[&id, &absent, &parent]).unwrap(),
            BTreeSet::from([&absent])
        );
    }

    /// A symlinked node file is staged as the bytes a load reads through
    /// it, not as the link.
    #[cfg(unix)]
    #[test]
    fn a_symlinked_file_is_staged_as_the_bytes_it_leads_to() {
        let (tmp, repository) = created();
        let dir = tmp.path();
        fs::write(dir.join("target.md"), "the bytes\n").unwrap();
        std::os::unix::fs::symlink("target.md", dir.join("a.toml")).unwrap();
        fs::write(dir.join("b.toml"), "plain\n").unwrap();

        index_of(&repository)
            .stage(&["a.toml".into(), "b.toml".into()])
            .unwrap();

        assert_eq!(written(&repository, "a.toml"), b"the bytes\n");
        assert_eq!(written(&repository, "b.toml"), b"plain\n");
        let tree = index_of(&repository).write_tree().unwrap();
        assert_eq!(
            git(&repository, &["ls-tree", &tree.to_string(), "a.toml"])
                .split(' ')
                .next(),
            Some("100644")
        );
    }

    /// The repository's own attributes beat a `.gitattributes`, so status
    /// compares the bytes on disk unconverted, and the staging, which
    /// reads them again, runs no filter.
    #[test]
    fn status_and_staging_run_no_filter_a_gitattributes_names() {
        let (tmp, repository) = created();
        let dir = tmp.path();
        fs::write(dir.join("a.toml"), "a\n").unwrap();
        commit(&repository, &["a.toml"], "first");
        converting(&repository, dir);
        fs::write(dir.join("a.toml"), "a\r\n").unwrap();

        assert_eq!(
            repository.status(&GRAPH).unwrap().changed,
            [PathBuf::from("a.toml")]
        );
        index_of(&repository).stage(&["a.toml".into()]).unwrap();
        assert_eq!(written(&repository, "a.toml"), b"a\r\n");
    }

    #[test]
    fn stage_removes_a_deleted_path_and_ignores_one_never_held() {
        let (tmp, repository) = created();
        fs::write(tmp.path().join("a.toml"), "a").unwrap();
        let index = index_of(&repository);
        index.stage(&["a.toml".into()]).unwrap();
        fs::remove_file(tmp.path().join("a.toml")).unwrap();

        index
            .stage(&["a.toml".into(), "never.toml".into()])
            .unwrap();

        let tree = index.write_tree().unwrap();
        assert_eq!(
            git(&repository, &["ls-tree", "--name-only", &tree.to_string()]),
            ""
        );
    }

    #[test]
    fn a_commit_is_the_fixed_identity_with_the_message_verbatim() {
        let (_tmp, repository) = created();
        let tree = index_of(&repository).write_tree().unwrap();

        let commit = repository
            .commit_tree(&tree, None, "fmt\n\n# kept\nOrigin: x\n")
            .unwrap();

        assert_eq!(
            git(
                &repository,
                &[
                    "log",
                    "--format=%an <%ae>%n%cn <%ce>%n%B",
                    &commit.to_string()
                ]
            ),
            "trurlic <trurlic@trurlic.invalid>\ntrurlic <trurlic@trurlic.invalid>\n\
             fmt\n\n# kept\nOrigin: x\n\n"
        );
    }

    #[test]
    fn a_missing_repository_is_a_failure_not_another_repository() {
        let tmp = TempDir::new().unwrap();
        let outer = Repository::of(tmp.path());
        outer.create(&[]).unwrap();
        let graph = tmp.path().join(".trurlic");
        fs::create_dir_all(&graph).unwrap();

        let err = Repository::of(&graph).status(&["."]).unwrap_err();

        assert!(matches!(err, Error::GitFailed { .. }), "{err:?}");
    }

    #[test]
    fn status_records_of_every_kind_are_read_and_unknown_ones_refused() {
        let stdout = b"# branch.oid (initial)\0# branch.head main\0\
            1 .M N... 100644 100644 100644 aa bb sp ace.toml\0\
            2 R. N... 100644 100644 100644 aa bb R100 new.toml\0old.toml\0\
            u UU N... 100644 100644 100644 100644 aa bb cc both.toml\0\
            ? new\nline.toml\0! ignored.toml\0";

        assert_eq!(
            parse_status(stdout).unwrap(),
            Status {
                head: None,
                branch: Some(PathBuf::from("main")),
                changed: [
                    "sp ace.toml",
                    "new.toml",
                    "both.toml",
                    "new\nline.toml",
                    "ignored.toml"
                ]
                .map(PathBuf::from)
                .to_vec(),
            }
        );
        let oid = "01ab".repeat(10);
        let born = format!("# branch.oid {oid}\0# branch.head (detached)\0");
        let born = parse_status(born.as_bytes()).unwrap();
        assert_eq!(born.head, Some(Oid::try_from(oid).unwrap()));
        assert_eq!(born.branch, None);
        assert_eq!(parse_status(b"# branch.oid 01ab\0"), None);
        assert_eq!(parse_status(b"x what\0"), None);
        assert_eq!(parse_status(b"1 .M short\0"), None);
    }
}
