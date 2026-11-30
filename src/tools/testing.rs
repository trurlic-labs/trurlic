//! What the tests of the tool layer share.

use std::path::Path;

/// Assert that `actual` equals the golden file
/// `tests/integration/golden/<name>`, or write it there when
/// `TRURLIC_UPDATE_GOLDEN=1`: the rule of `tests/integration/golden.rs`,
/// for a value no surface prints for an integration test to read.
pub(super) fn assert_golden(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/integration/golden")
        .join(name);
    if std::env::var_os("TRURLIC_UPDATE_GOLDEN").is_some_and(|setting| setting == "1") {
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "cannot read golden file {}: {e}\nrun with TRURLIC_UPDATE_GOLDEN=1 to create it",
            path.display()
        )
    });
    // A Windows checkout may convert line endings; the content is what counts.
    assert_eq!(expected.replace("\r\n", "\n"), actual, "{}", path.display());
}
