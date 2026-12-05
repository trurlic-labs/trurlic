//! The questions about the files of a work tree: which the index tracks and
//! which an ignore rule matches, file by file or a directory at once.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::Result;

use super::encoding::paths;
use super::process::{command, failed, finish, run};

/// The paths under `pathspec` that the index of the repository holding
/// `dir` tracks, relative to `dir` as git prints them. Fails when `dir` is
/// in no work tree.
pub(crate) fn tracked(dir: &Path, pathspec: &Path) -> Result<Vec<PathBuf>> {
    let args = [
        "ls-files".as_ref(),
        "-z".as_ref(),
        "--".as_ref(),
        pathspec.as_os_str(),
    ];
    Ok(paths(&run(command(dir), dir, &args, None)?))
}

/// The files under `pathspec` that the index does not hold and an ignore
/// rule matches (`.gitignore`, `info/exclude`, `core.excludesFile`),
/// relative to `dir` as git prints them. A file the index holds is never
/// ignored, whatever rule matches it.
pub(crate) fn ignored(dir: &Path, pathspec: &Path) -> Result<Vec<PathBuf>> {
    let args = [
        "ls-files".as_ref(),
        "-z".as_ref(),
        "--others".as_ref(),
        "--ignored".as_ref(),
        "--exclude-standard".as_ref(),
        "--".as_ref(),
        pathspec.as_os_str(),
    ];
    Ok(paths(&run(command(dir), dir, &args, None)?))
}

/// The places under `dir` that the index does not hold and an ignore rule
/// matches, relative to `dir` as git prints them: a directory whose every
/// entry is such a place once, ending in `/`, its entries never read, so
/// a large build directory costs one line; any other such file by its own
/// path; and `./` alone where a rule matches `dir` itself.
pub(crate) fn ignored_places(dir: &Path) -> Result<Vec<PathBuf>> {
    let args = [
        "ls-files".as_ref(),
        "-z".as_ref(),
        "--others".as_ref(),
        "--ignored".as_ref(),
        "--exclude-standard".as_ref(),
        "--directory".as_ref(),
    ];
    Ok(paths(&run(command(dir), dir, &args, None)?))
}

/// Which of `paths`, relative to `dir`, an ignore rule matches, whether or
/// not anything is there, in one `git check-ignore` that reads them on its
/// stdin: a path the index holds, or a directory that holds one, is never
/// ignored, whatever rule matches it. Exit status 1 is none ignored.
pub(crate) fn ignored_among(dir: &Path, paths: &[&str]) -> Result<BTreeSet<String>> {
    let args = ["check-ignore".as_ref(), "-z".as_ref(), "--stdin".as_ref()];
    let input: Vec<u8> = paths
        .iter()
        .flat_map(|path| path.bytes().chain([0]))
        .collect();
    let output = finish(command(dir), &args, Some(&input))?;
    match output.status.code() {
        Some(0 | 1) => {}
        // A fatal error, or a signal.
        _ => return Err(failed(dir, &args, output.status, &output.stderr)),
    }
    let ignored = output.stdout.split(|&byte| byte == 0);
    let ignored = ignored.filter_map(|path| std::str::from_utf8(path).ok());
    Ok(ignored
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The ignore rule that makes git ignore `path`, relative to `dir`,
/// whether or not the file exists, as `git check-ignore` names it:
/// `<file>:<line>:<pattern>`; `None` when git does not ignore it. Its exit
/// status is the answer, and only a path it ignores is asked again with
/// `--verbose`, which exits with 0 for a negated rule too.
pub(crate) fn ignoring_rule(dir: &Path, path: &Path) -> Result<Option<String>> {
    let asked = |verbose: &str| {
        let args = [
            "check-ignore".as_ref(),
            verbose.as_ref(),
            "--".as_ref(),
            path.as_os_str(),
        ];
        let output = finish(command(dir), &args, None)?;
        match output.status.code() {
            Some(0) => Ok(Some(output.stdout)),
            Some(1) => Ok(None),
            // A fatal error, or a signal.
            _ => Err(failed(dir, &args, output.status, &output.stderr)),
        }
    };
    if asked("--quiet")?.is_none() {
        return Ok(None);
    }
    let Some(stdout) = asked("--verbose")? else {
        return Ok(None);
    };
    let line = String::from_utf8_lossy(&stdout);
    let rule = line.split('\t').next().unwrap_or_default();
    Ok(Some(rule.trim_end().to_owned()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::super::testing::git;
    use super::*;

    #[test]
    fn tracked_lists_the_indexed_paths_under_the_pathspec() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        fs::create_dir_all(dir.join("store/sub")).unwrap();
        for file in [
            "store/a b.toml",
            "store/sub/c\nd.toml",
            "store/new.toml",
            "outside.toml",
        ] {
            fs::write(dir.join(file), "").unwrap();
        }
        git(dir, &["add", "store/a b.toml", "store/sub", "outside.toml"]);

        let mut found = tracked(dir, Path::new("store")).unwrap();
        found.sort();

        assert_eq!(
            found,
            [
                PathBuf::from("store/a b.toml"),
                PathBuf::from("store/sub/c\nd.toml")
            ]
        );
    }

    #[test]
    fn ignored_lists_untracked_files_a_rule_matches_and_a_rule_is_named_with_no_file() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        fs::create_dir_all(dir.join("store/sub")).unwrap();
        for file in ["store/kept.toml", "store/sub/a b.toml", "store/forced.toml"] {
            fs::write(dir.join(file), "").unwrap();
        }
        fs::write(dir.join(".gitignore"), "sub/\nforced.toml\n").unwrap();
        git(dir, &["add", "--force", "store/forced.toml"]);

        assert_eq!(
            ignored(dir, Path::new("store")).unwrap(),
            [PathBuf::from("store/sub/a b.toml")]
        );
        assert_eq!(
            ignoring_rule(dir, Path::new("store/sub/new.toml")).unwrap(),
            Some(".gitignore:1:sub/".to_owned())
        );
        assert_eq!(
            ignoring_rule(dir, Path::new("store/new.toml")).unwrap(),
            None
        );
    }

    #[test]
    fn ignored_among_names_the_paths_a_rule_matches_present_or_not_but_none_holding_a_tracked_file()
    {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        for directory in ["gen", "dist"] {
            fs::create_dir_all(dir.join(directory)).unwrap();
        }
        fs::write(dir.join("gen/kept.rs"), "").unwrap();
        fs::write(dir.join("dist/a.js"), "").unwrap();
        fs::write(dir.join(".gitignore"), "gen/\ndist/\n").unwrap();
        git(dir, &["add", "--force", "gen/kept.rs"]);
        let asked = ["gen/kept.rs", "gen/new.rs", "gen", "dist", "src/lib.rs"];

        let ignored = ignored_among(dir, &asked).unwrap();

        let expected = BTreeSet::from(["dist", "gen/new.rs"].map(str::to_owned));
        assert_eq!(ignored, expected);
        assert_eq!(
            ignored_among(dir, &["src/lib.rs"]).unwrap(),
            BTreeSet::new()
        );
    }

    #[test]
    fn ignored_places_lists_an_ignored_directory_once_and_an_ignored_file_beside_a_tracked_one() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "--quiet"]);
        for file in [
            "dist/a.js",
            "dist/deep/b.js",
            "build/kept.rs",
            "build/junk.rs",
        ] {
            fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
            fs::write(dir.join(file), "").unwrap();
        }
        fs::write(dir.join(".gitignore"), "dist/\nbuild/\n").unwrap();
        git(dir, &["add", "--force", "build/kept.rs"]);

        let mut found = ignored_places(dir).unwrap();
        found.sort();

        assert_eq!(
            found,
            [PathBuf::from("build/junk.rs"), PathBuf::from("dist/")]
        );
        assert_eq!(
            ignored_places(&dir.join("dist")).unwrap(),
            [PathBuf::from("./")]
        );
    }
}
