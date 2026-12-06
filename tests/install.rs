//! `install.sh` installs a release served from a directory.
//!
//! Each case runs the script under `bash` with stubs for `curl`, which
//! copies a URL's last segment from the release's directory, and for `gh`,
//! which answers as a `gh` that is logged out. The release is one archive
//! whose binary prints its version, and its checksum file. The signature
//! check is skipped: no test holds a key to sign with.

#![cfg(target_os = "linux")]

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

const VERSION: &str = "0.0.0";
const TARGET: &str = "x86_64-unknown-linux-gnu";

#[test]
fn a_gh_that_is_logged_out_skips_the_provenance_check_with_a_warning_and_installs() {
    let release = staged();
    let output = install(release.path());
    assert!(output.status.success(), "{}", text(&output));
    assert!(release.path().join("install/trurlic").is_file());
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("gh is not logged in"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_checksum_mismatch_prints_each_part_of_its_message_on_a_line_of_its_own() {
    let release = staged();
    let zeros = "0".repeat(64);
    fs::write(
        release.path().join(format!("release/{}", checksums())),
        format!("{zeros}  {}\n", archive()),
    )
    .unwrap();
    let output = install(release.path());
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains(&format!("Checksum mismatch!\n  Expected: {zeros}\n")),
        "{}",
        text(&output)
    );
}

/// A directory holding `release/` (the archive and its checksum file),
/// `bin/` (the stubs) and `install/` (where the script installs).
fn staged() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let unpacked = root.join(format!("trurlic-v{VERSION}-{TARGET}"));
    fs::create_dir(&unpacked).unwrap();
    executable(
        &unpacked.join("trurlic"),
        &format!("#!/bin/sh\necho 'trurlic {VERSION}'\n"),
    );
    fs::create_dir(root.join("release")).unwrap();
    run(Command::new("tar")
        .arg("czf")
        .arg(root.join("release").join(archive()))
        .arg("-C")
        .arg(root)
        .arg(unpacked.file_name().unwrap()));
    let sum = run(Command::new("sha256sum")
        .arg(archive())
        .current_dir(root.join("release")));
    fs::write(root.join("release").join(checksums()), sum.stdout).unwrap();
    fs::create_dir(root.join("bin")).unwrap();
    executable(
        &root.join("bin/curl"),
        &format!(
            "#!/bin/sh\nwhile [ $# -gt 0 ]; do\n  case $1 in\n    -o) dest=$2; shift 2 ;;\n    \
             -*) shift ;;\n    *) url=$1; shift ;;\n  esac\ndone\n\
             cp '{}'/\"${{url##*/}}\" \"$dest\"\n",
            root.join("release").display()
        ),
    );
    executable(
        &root.join("bin/gh"),
        "#!/bin/sh\necho 'To get started with GitHub CLI, please run:  gh auth login' >&2\nexit 4\n",
    );
    fs::create_dir(root.join("install")).unwrap();
    dir
}

/// `install.sh` run in `root` with nothing of this process's environment
/// but its `PATH`, behind the stubs.
fn install(root: &Path) -> Output {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh");
    let path = format!(
        "{}:{}",
        root.join("bin").display(),
        env::var("PATH").unwrap()
    );
    Command::new("bash")
        .arg(script)
        .current_dir(root)
        .env_clear()
        .env("PATH", path)
        .env("HOME", root)
        .env("TRURLIC_VERSION", VERSION)
        .env("TRURLIC_TARGET", TARGET)
        .env("TRURLIC_INSTALL", root.join("install"))
        .env("TRURLIC_SKIP_SIGNATURE_CHECK", "1")
        .output()
        .unwrap()
}

fn archive() -> String {
    format!("trurlic-v{VERSION}-{TARGET}.tar.gz")
}

fn checksums() -> String {
    format!("trurlic-v{VERSION}-checksums.sha256")
}

fn executable(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn run(command: &mut Command) -> Output {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?}: {}", text(&output));
    output
}

fn text(output: &Output) -> String {
    format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}
