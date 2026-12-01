//! The format version `project.toml` states, and the refusal of a store in
//! a format this binary does not read.
//!
//! The key holding the version ([`FormatVersion`]) was renamed with the
//! format: `trurl_version` in the pre-release `trurl` builds,
//! `trurlic_version` from 0.2.0 to 0.4.0, `format_version` since 0.4.1. It
//! is read under any of them ([`version_key`]), so an old store is told to
//! migrate instead of failing on a missing key. An older version the
//! migration registry names is told to migrate; one it does not name was
//! never written by trurlic, and is refused like one no chain of steps
//! leads from to the current format.

use std::path::Path;

use crate::store::model::{FORMAT_VERSION, FormatVersion, Placement, Project};
use crate::{Error, Result};

use super::Store;
use super::load::read_table;
use super::migration::{self, FORMAT_0_5, version_key};

/// The version `project`, the table of the `project.toml` at `path`,
/// states under [`version_key`].
fn stated_version(path: &Path, project: &toml::Table) -> Result<FormatVersion> {
    let value = version_key(project)
        .and_then(|key| project.get(key))
        .ok_or_else(|| Error::MissingFormatVersion {
            path: path.to_path_buf(),
        })?;
    let bad = |text: String| Error::BadFormatVersion {
        path: path.to_path_buf(),
        text,
    };
    match value {
        // clone: the error owns the text it names.
        toml::Value::String(text) => FormatVersion::parse(text).ok_or_else(|| bad(text.clone())),
        other => Err(bad(other.to_string())),
    }
}

/// Whether the store whose `project.toml` at `path` has the table
/// `project` is read as it is or migrated first. A newer format, and an
/// older one the migration registry does not name, are refused.
pub(in crate::store) fn standing(path: &Path, project: &toml::Table) -> Result<Standing> {
    let found = stated_version(path, project)?;
    if found == FORMAT_VERSION {
        Ok(Standing::Current)
    } else if found > FORMAT_VERSION {
        Err(Error::VersionMismatch {
            path: path.to_path_buf(),
            found,
            expected: FORMAT_VERSION,
        })
    } else if migration::names(found) {
        Ok(Standing::Older(found))
    } else {
        Err(Error::NoMigration {
            path: path.to_path_buf(),
            found,
            expected: FORMAT_VERSION,
        })
    }
}

/// Where a store stands against [`FORMAT_VERSION`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::store) enum Standing {
    Current,
    /// A format a migration step names.
    Older(FormatVersion),
}

/// Refuse the store of [`standing`] unless it is in the current format.
fn ensure_current(path: &Path, project: &toml::Table) -> Result<()> {
    match standing(path, project)? {
        Standing::Current => Ok(()),
        Standing::Older(found) => Err(Error::VersionMismatch {
            path: path.to_path_buf(),
            found,
            expected: FORMAT_VERSION,
        }),
    }
}

impl Store {
    /// `project.toml` as a table and its bytes, refused unless it states
    /// [`FORMAT_VERSION`], before anything else in the store is read: an
    /// older format names `trurlic migrate`.
    pub(in crate::store) fn read_current_table(&self) -> Result<(toml::Table, Vec<u8>)> {
        let path = self.project_path();
        let (table, bytes) = read_table(&path)?;
        ensure_current(&path, &table)?;
        Ok((table, bytes))
    }

    /// The `project.toml` table [`read_current_table`] read, as a
    /// [`Project`].
    ///
    /// [`read_current_table`]: Self::read_current_table
    pub(in crate::store) fn project_of(&self, table: toml::Table) -> Result<Project> {
        table.try_into().map_err(Error::toml(&self.project_path()))
    }

    /// The placement `project.toml` states under its `placement` key, in
    /// any format from [`FORMAT_0_5`] on: `None` when it states none, and
    /// for an older format, which ignored the key. Only the version is
    /// read besides, so a store of another format still answers; a version
    /// that is missing or does not parse is refused. No lock is taken: a
    /// commit replaces `project.toml` by a rename, so the file is read
    /// whole, before or after it.
    pub(crate) fn stated_placement(&self) -> Result<Option<Placement>> {
        let path = self.project_path();
        let (mut table, _) = read_table(&path)?;
        if stated_version(&path, &table)? < FORMAT_0_5 {
            return Ok(None);
        }
        let stated = table.remove("placement").map(toml::Value::try_into);
        stated.transpose().map_err(Error::toml(&path))
    }

    /// `project.toml` in the current format and its bytes, read once. A
    /// store in another format is refused before the file is parsed as the
    /// current one, so the error names the version, not a missing key.
    pub(in crate::store) fn read_current_project(&self) -> Result<(Project, Vec<u8>)> {
        let (table, bytes) = self.read_current_table()?;
        Ok((self.project_of(table)?, bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::{setup_store, setup_store_with_version};
    use tempfile::TempDir;

    #[test]
    fn the_newest_version_key_wins() {
        let path = Path::new("project.toml");
        let project: toml::Table =
            toml::from_str("trurl_version = \"0.1.0\"\nformat_version = \"0.4.1\"").unwrap();
        assert_eq!(
            stated_version(path, &project).unwrap(),
            FormatVersion::new(0, 4, 1)
        );
    }

    /// `setup_store_with_version` writes `placement = "tracked"`.
    #[test]
    fn a_store_before_0_5_states_no_placement_whatever_key_it_holds() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store_with_version(tmp.path(), "0.4.1");
        assert_eq!(store.stated_placement().unwrap(), None);
    }

    #[test]
    fn a_store_in_the_current_format_passes() {
        let tmp = TempDir::new().unwrap();
        setup_store(tmp.path()).read_current_table().unwrap();
    }

    #[test]
    fn an_unparseable_version_is_refused_by_load_and_by_the_placement_read() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store_with_version(tmp.path(), "0.4.garbage");

        for err in [
            store.read_current_table().unwrap_err(),
            store.load_state().map(|_| ()).unwrap_err(),
            store.stated_placement().unwrap_err(),
        ] {
            assert!(
                matches!(&err, Error::BadFormatVersion { path, text }
                    if *path == store.project_path() && text == "0.4.garbage"),
                "{err:?}"
            );
            let message = err.to_string();
            assert!(message.contains("project.toml"), "{message}");
            assert!(message.contains("`0.4.garbage`"), "{message}");
        }
    }

    #[test]
    fn a_version_that_is_not_a_string_is_refused_with_its_text() {
        let path = Path::new("project.toml");
        let project: toml::Table = toml::from_str("trurlic_version = 0.4").unwrap();
        let err = stated_version(path, &project).unwrap_err();
        assert!(
            matches!(&err, Error::BadFormatVersion { text, .. } if text == "0.4"),
            "{err:?}"
        );
    }

    #[test]
    fn a_missing_version_is_refused_naming_the_file() {
        let path = Path::new("project.toml");
        let project: toml::Table = toml::from_str("[project]\nname = \"x\"").unwrap();
        let err = stated_version(path, &project).unwrap_err();
        assert!(
            matches!(&err, Error::MissingFormatVersion { path: p } if p == path),
            "{err:?}"
        );
    }

    #[test]
    fn a_newer_format_is_refused_naming_both_versions() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store_with_version(tmp.path(), "99.0.0");

        for err in [
            store.read_current_table().unwrap_err(),
            store.load_state().map(|_| ()).unwrap_err(),
        ] {
            assert!(
                matches!(&err, Error::VersionMismatch { found, expected: FORMAT_VERSION, .. }
                    if *found == FormatVersion::new(99, 0, 0)),
                "{err:?}"
            );
            let message = err.to_string();
            assert!(message.contains("99.0.0"), "{message}");
            assert!(message.contains(&FORMAT_VERSION.to_string()), "{message}");
            assert!(message.contains("upgrade trurlic"), "{message}");
        }
    }

    #[test]
    fn an_older_format_is_refused_naming_migrate() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store_with_version(tmp.path(), "0.4.1");

        for err in [
            store.read_current_table().unwrap_err(),
            store.load_state().map(|_| ()).unwrap_err(),
        ] {
            assert!(
                matches!(&err, Error::VersionMismatch { found, .. }
                    if *found == FormatVersion::new(0, 4, 1)),
                "{err:?}"
            );
            assert!(err.to_string().contains("run `trurlic migrate`"), "{err}");
        }
    }

    #[test]
    fn an_older_format_no_step_names_is_refused_naming_both_versions() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store_with_version(tmp.path(), "0.3.7");

        let err = store.read_current_table().unwrap_err();
        assert!(
            matches!(&err, Error::NoMigration { found, expected: FORMAT_VERSION, .. }
                if *found == FormatVersion::new(0, 3, 7)),
            "{err:?}"
        );
        assert!(err.to_string().contains("0.3.7"), "{err}");
    }
}
