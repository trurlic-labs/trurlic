//! Loading the graph from its files: `project.toml` and every node file,
//! each read as its type or as a TOML table, and nothing else.
//!
//! A load fails only when a file cannot be read as its type: it cannot be
//! read, it is no regular file, its name ends in `.toml` but is not UTF-8,
//! it is larger than [`MAX_NODE_FILE_BYTES`], it is not TOML, or it holds a
//! key, a value or a combination of values its type has no place for.
//! Everything a loaded graph can hold but should not, such as an edge to
//! no node or two nodes of one name, is an issue `validate.rs` reports, so
//! a hand edit that breaks the graph leaves it readable to `check`.
//!
//! Nothing here takes a lock. Every load runs inside `access`, which holds
//! the shared or the exclusive lock around it, so a load never reads a
//! commit halfway through its renames.

use std::collections::BTreeMap;
use std::fs::{self, ReadDir};
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::de::DeserializeOwned;

use crate::{Error, Result};

use super::Store;
use super::canonical::{Canonical, is_canonical};
use super::layout::is_dir_at;
use super::regular::{ReadFailure, read_regular_nofollow};
use crate::store::graph::{NodeFile, ProjectState};
use crate::store::model::limits::MAX_NODE_FILE_BYTES;
use crate::store::model::{
    COMPONENTS_DIR, Component, DECISIONS_DIR, Decision, PROJECT_FILE, Project,
};

/// The bytes of the node file or `project.toml` at `path`, refused when it
/// is no regular file or a symlink, and unread past [`MAX_NODE_FILE_BYTES`]
/// ([`read_regular_nofollow`]): no bytes of a file a link leads to reach a
/// parse error.
fn read_node_bytes(path: &Path) -> Result<Vec<u8>> {
    read_regular_nofollow(path, MAX_NODE_FILE_BYTES).map_err(|failure| match failure {
        ReadFailure::TooLarge { max, .. } => Error::NodeTooLarge {
            path: path.to_path_buf(),
            max,
        },
        ReadFailure::NotAFile | ReadFailure::Io(_) => failure.at(path),
    })
}

/// The TOML file at `path` as a table, with its bytes; `project.toml` and
/// a node file are refused unread past their cap.
pub(in crate::store) fn read_table(path: &Path) -> Result<(toml::Table, Vec<u8>)> {
    let bytes = read_node_bytes(path)?;
    let table = toml::from_slice(&bytes).map_err(Error::toml(path))?;
    Ok((table, bytes))
}

/// The entries of the directory of the graph at `dir`; `None` when it is
/// gone, [`Error::NotADirectory`] where a symlink stands at its name
/// ([`is_dir_at`]).
pub(in crate::store) fn read_dir_if_present(dir: &Path) -> Result<Option<ReadDir>> {
    if !is_dir_at(dir)? {
        return Ok(None);
    }
    fs::read_dir(dir).map(Some).map_err(Error::io(dir))
}

/// The stems of the node files in `dir`, sorted; none when `dir` is gone.
/// A node file is every entry whose name ends in `.toml`, as the history's
/// pathspecs match them, so none is skipped: a name that is not UTF-8 is
/// [`Error::NodeFileName`]. A stem that is no node name is listed, and
/// validation reports it; an entry that is no regular file is refused by
/// the read of it ([`read_node_bytes`]), which runs in parallel.
pub(in crate::store) fn list_toml_stems(dir: &Path) -> Result<Vec<String>> {
    let Some(entries) = read_dir_if_present(dir)? else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(Error::io(dir))?;
        let name = entry.file_name();
        if !name.as_encoded_bytes().ends_with(b".toml") {
            continue;
        }
        let Some(stem) = name.to_str().and_then(|name| name.strip_suffix(".toml")) else {
            return Err(Error::NodeFileName { path: entry.path() });
        };
        names.push(stem.to_owned());
    }
    names.sort_unstable();
    Ok(names)
}

/// The bytes of graph files that stand in for the disk's in a load, by
/// path from the graph's root (`decisions/<name>.toml`, `project.toml`):
/// `None` where the side read has no file there. A file it does not name
/// is read from disk, and so is `project.toml` where the side holds none.
pub(crate) type Overlay = BTreeMap<String, Option<Vec<u8>>>;

/// A decision read from the bytes of its file, as a load reads it; `None`
/// where they are not one. No file is read.
pub(crate) fn parse_decision(bytes: &[u8]) -> Option<Decision> {
    toml::from_slice(bytes).ok()
}

/// The BLAKE3 of the bytes of each graph file a writer's load read, by
/// path: what a write expects at a file it names, unless a hand changed
/// the file since. A graph file the map lacks was absent.
pub(in crate::store) type FileHashes = BTreeMap<PathBuf, blake3::Hash>;

/// What a load keeps of the bytes of each node file beside the node read
/// from them: nothing for a read, which costs it nothing, and their BLAKE3
/// for a writer's load ([`FileHashes`]).
pub(in crate::store) trait Kept: Send {
    fn of(bytes: &[u8]) -> Self;
}

impl Kept for () {
    fn of(_bytes: &[u8]) -> Self {}
}

impl Kept for blake3::Hash {
    fn of(bytes: &[u8]) -> Self {
        blake3::hash(bytes)
    }
}

/// A node file read as `T`, whether its bytes are `T`'s canonical form,
/// and what the load keeps of them.
struct NodeRead<T, K> {
    name: String,
    node: T,
    canonical: bool,
    kept: K,
}

impl Store {
    /// The graph of `project`, read from `project_bytes`, or of the
    /// `project.toml` `overlay` holds in their place, and of every node
    /// file, each given to `keep` by its directory and name with what the
    /// load keeps of its bytes. The two kinds are read concurrently:
    /// listing a directory and waiting for its last file are serial steps
    /// of each.
    pub(in crate::store) fn read_graph<K: Kept>(
        &self,
        project: Project,
        project_bytes: &[u8],
        overlay: &Overlay,
        mut keep: impl FnMut(&str, &str, K),
    ) -> Result<ProjectState> {
        let (project, project_bytes) = match overlay.get(PROJECT_FILE) {
            Some(Some(bytes)) => (overlaid(PROJECT_FILE.to_owned(), bytes)?, bytes.as_slice()),
            Some(None) | None => (project, project_bytes),
        };
        let (components, decisions) = rayon::join(
            || self.read_nodes::<Component, K>(COMPONENTS_DIR, overlay),
            || self.read_nodes::<Decision, K>(DECISIONS_DIR, overlay),
        );
        let (components, decisions) = (components?, decisions?);
        let mut non_canonical = Vec::new();
        if !is_canonical(&project, project_bytes) {
            non_canonical.push(NodeFile::Project);
        }
        let listed = &mut non_canonical;
        let mut keep_component = |name: &str, kept| keep(COMPONENTS_DIR, name, kept);
        let components = by_name(components, NodeFile::Component, listed, &mut keep_component);
        let mut keep_decision = |name: &str, kept| keep(DECISIONS_DIR, name, kept);
        let decisions = by_name(decisions, NodeFile::Decision, listed, &mut keep_decision);
        Ok(ProjectState::new(
            project,
            components,
            decisions,
            non_canonical,
        ))
    }

    /// Every file of `dir` read as `T`, in name order, in parallel, as
    /// `overlay` gives it where it names the file, whose bytes that are not
    /// `T` fail as [`Error::OverlayUnread`], naming the file from the
    /// graph's root. When several fail, the error is the first file's by
    /// name, whichever thread met it first.
    fn read_nodes<T: DeserializeOwned + Canonical + Send, K: Kept>(
        &self,
        kind: &str,
        overlay: &Overlay,
    ) -> Result<Vec<NodeRead<T, K>>> {
        let dir = self.root.join(kind);
        let stems = stems(&dir, kind, overlay)?;
        let reads: Vec<Result<NodeRead<T, K>>> = stems
            .into_par_iter()
            .map(|name| read_node(&dir, kind, name, overlay))
            .collect();
        reads.into_iter().collect()
    }

    /// The files a load reads: `project.toml` and every node file, by the
    /// listing a load makes, each directory's by name. It takes no lock, so a write in
    /// flight can show some of its files renamed and not the rest.
    pub(crate) fn graph_files(&self) -> Result<Vec<PathBuf>> {
        let mut files = vec![self.project_path()];
        for kind in [COMPONENTS_DIR, DECISIONS_DIR] {
            let dir = self.root.join(kind);
            let stems = list_toml_stems(&dir)?.into_iter();
            files.extend(stems.map(|name| dir.join(format!("{name}.toml"))));
        }
        Ok(files)
    }
}

/// The nodes of `reads`, which are sorted by name, keyed by name; each one
/// whose bytes are not canonical is pushed to `non_canonical` as `file`
/// names it, and what the load keeps of each one's bytes given to `keep`
/// with its name.
fn by_name<T, K>(
    reads: Vec<NodeRead<T, K>>,
    file: fn(String) -> NodeFile,
    non_canonical: &mut Vec<NodeFile>,
    keep: &mut impl FnMut(&str, K),
) -> BTreeMap<String, T> {
    reads
        .into_iter()
        .map(|read| {
            keep(&read.name, read.kept);
            if !read.canonical {
                // clone: the list and the map each own the name.
                non_canonical.push(file(read.name.clone()));
            }
            (read.name, read.node)
        })
        .collect()
}

/// The stems of the node files of `kind` in `dir`, as `overlay` changes
/// them: one it holds none at taken out, one it adds put in, by name.
fn stems(dir: &Path, kind: &str, overlay: &Overlay) -> Result<Vec<String>> {
    let mut stems = list_toml_stems(dir)?;
    stems.retain(|stem| !matches!(overlay.get(&format!("{kind}/{stem}.toml")), Some(None)));
    let added = overlay.iter().filter_map(|(path, bytes)| {
        bytes.as_ref()?;
        let stem = path.strip_prefix(kind)?.strip_prefix('/')?;
        stem.strip_suffix(".toml")
            .filter(|stem| !stem.contains('/'))
    });
    stems.extend(added.map(str::to_owned));
    stems.sort_unstable();
    stems.dedup();
    Ok(stems)
}

/// The node file `name` of `kind` read as `T`: from `overlay` where it
/// holds the file, whose bytes that are not `T` fail as
/// [`Error::OverlayUnread`], and else from `dir`.
fn read_node<T: DeserializeOwned + Canonical, K: Kept>(
    dir: &Path,
    kind: &str,
    name: String,
    overlay: &Overlay,
) -> Result<NodeRead<T, K>> {
    let file = format!("{kind}/{name}.toml");
    let node_bytes;
    let (bytes, node) = match overlay.get(&file) {
        Some(Some(bytes)) => (bytes, overlaid(file, bytes)?),
        Some(None) | None => {
            let path = dir.join(format!("{name}.toml"));
            node_bytes = read_node_bytes(&path)?;
            let node = toml::from_slice(&node_bytes).map_err(Error::toml(&path))?;
            (&node_bytes, node)
        }
    };
    let node: T = node;
    let canonical = is_canonical(&node, bytes);
    Ok(NodeRead {
        name,
        node,
        canonical,
        kept: K::of(bytes),
    })
}

/// The graph file `file`, from the graph's root, read as `T` from `bytes`,
/// an overlay's: [`Error::OverlayUnread`] where they are not `T`.
fn overlaid<T: DeserializeOwned>(file: String, bytes: &[u8]) -> Result<T> {
    toml::from_slice(bytes).map_err(|error| Error::OverlayUnread {
        file,
        message: error.message().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::store::format::canonical;
    use crate::store::model::CommitGate;
    use crate::store::testing::{
        fifo, sample_component, sample_decision, setup_store, within_bound, write_node,
    };
    use tempfile::TempDir;

    #[test]
    fn load_state_reads_every_node_file_and_nothing_else() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        write_node(
            &store,
            &NodeFile::Component("auth".into()),
            &sample_component(),
        );
        write_node(
            &store,
            &NodeFile::Decision("sign".into()),
            &sample_decision("auth"),
        );
        fs::write(store.root().join("graph.toml"), "not = [toml").unwrap();
        fs::write(store.root().join(DECISIONS_DIR).join("notes.md"), "#").unwrap();

        let state = store.load_state().unwrap();

        assert_eq!(state.components.keys().collect::<Vec<_>>(), ["auth"]);
        assert_eq!(state.decisions["sign"], sample_decision("auth"));
        assert_eq!(state.non_canonical, []);
    }

    /// A side of a change is judged by its own `project.toml`, not the
    /// disk's.
    #[test]
    fn an_overlaid_project_toml_stands_for_the_disk_s() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let disk = fs::read_to_string(store.project_path()).unwrap();
        let side = format!("{disk}\n[hooks]\ncommit = \"block\"\n");
        let overlay = Overlay::from([(PROJECT_FILE.to_owned(), Some(side.into_bytes()))]);

        let state = store.load_state_overlaid(&overlay).unwrap();

        assert_eq!(state.project.hooks.commit, CommitGate::Block);
        assert_eq!(
            store.load_state().unwrap().project.hooks.commit,
            CommitGate::Report
        );
    }

    #[test]
    fn a_node_file_that_does_not_parse_is_named() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let broken = store.decision_path("broken");
        fs::write(&broken, "choice = [\n").unwrap();

        let err = store.load_state().map(|_| ()).unwrap_err();

        assert!(
            matches!(&err, Error::Toml { path, .. } if *path == broken),
            "{err:?}"
        );
        assert!(err.to_string().starts_with(&broken.display().to_string()));
    }

    #[test]
    fn of_two_broken_files_the_first_by_name_is_named() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        for name in ["b", "a", "c"] {
            fs::write(store.decision_path(name), "x = [\n").unwrap();
        }
        for _ in 0..20 {
            let err = store.load_state().map(|_| ()).unwrap_err();
            assert!(
                matches!(&err, Error::Toml { path, .. } if *path == store.decision_path("a")),
                "{err:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_node_file_that_cannot_be_read_is_named() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let unreadable = store.decision_path("unreadable");
        fs::write(&unreadable, "").unwrap();
        let mut permissions = fs::metadata(&unreadable).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o000);
        fs::set_permissions(&unreadable, permissions).unwrap();
        if fs::File::open(&unreadable).is_ok() {
            // Run as root, which reads any file.
            return;
        }

        let err = store.load_state().map(|_| ()).unwrap_err();

        assert!(
            matches!(&err, Error::Io { path, .. } if *path == unreadable),
            "{err:?}"
        );
    }

    /// A directory, a FIFO, a symlink to either or to a file, and
    /// `project.toml` as a FIFO or a symlink fail the load at once, naming
    /// the entry: a load that waits on the FIFO for a writer fails the test
    /// at the bound, and one that reads through a link quotes the bytes of
    /// its target in a parse error.
    #[cfg(unix)]
    #[test]
    fn an_entry_that_is_no_regular_file_fails_the_load_at_once() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let decisions = store.root().join(DECISIONS_DIR);
        let load = || {
            let root = store.root().to_path_buf();
            within_bound(move || Store::at(root).load_state().map(|_| ()))
        };
        /// What a case makes at the entry's path.
        type Make = fn(&Path);
        let cases: [(&str, Make); 5] = [
            ("directory.toml", |path| fs::create_dir(path).unwrap()),
            ("fifo.toml", fifo),
            ("to-fifo.toml", |path| {
                fifo(&path.with_file_name("elsewhere"));
                std::os::unix::fs::symlink("elsewhere", path).unwrap();
            }),
            ("to-dir.toml", |path| {
                std::os::unix::fs::symlink(".", path).unwrap();
            }),
            ("to-file.toml", |path| {
                fs::write(path.with_file_name("secret"), "TOKEN = hunter2\n").unwrap();
                std::os::unix::fs::symlink("secret", path).unwrap();
            }),
        ];
        for (name, make) in cases {
            let path = decisions.join(name);
            make(&path);

            let err = load().unwrap_err();

            assert!(
                matches!(&err, Error::NotAFile { path: named } if *named == path),
                "{name}: {err:?}"
            );
            fs::remove_file(&path)
                .or_else(|_| fs::remove_dir(&path))
                .unwrap();
        }
        let project = store.project_path();
        fs::rename(&project, decisions.join("project")).unwrap();
        std::os::unix::fs::symlink("decisions/project", &project).unwrap();
        let err = load().unwrap_err();
        assert!(
            matches!(&err, Error::NotAFile { path } if *path == project),
            "{err:?}"
        );
        fs::remove_file(&project).unwrap();
        fifo(&project);
        let err = load().unwrap_err();
        assert!(
            matches!(&err, Error::NotAFile { path } if *path == project),
            "{err:?}"
        );
    }

    /// A node directory that is a symlink is refused before it is listed,
    /// so no file it leads to is read as a node.
    #[cfg(unix)]
    #[test]
    fn a_node_directory_that_is_a_symlink_fails_the_load_unlisted() {
        let tmp = TempDir::new().unwrap();
        let outside = tmp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("secret.toml"), "TOKEN = hunter2\n").unwrap();
        for kind in [COMPONENTS_DIR, DECISIONS_DIR] {
            let store = setup_store(&tmp.path().join(kind));
            let dir = store.root().join(kind);
            fs::remove_dir(&dir).unwrap();
            std::os::unix::fs::symlink(&outside, &dir).unwrap();

            let err = store.load_state().map(|_| ()).unwrap_err();

            assert!(
                matches!(&err, Error::NotADirectory { path } if *path == dir),
                "{kind}: {err:?}"
            );
        }
    }

    /// Every entry the history commits is a node file to the load: one
    /// named `.toml` is the empty stem, an issue; one whose name is not
    /// UTF-8 is refused, naming it.
    #[cfg(unix)]
    #[test]
    fn every_entry_named_toml_is_a_node_file_none_skipped() {
        use std::os::unix::ffi::OsStrExt;

        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let decisions = store.root().join(DECISIONS_DIR);
        fs::write(
            decisions.join(".toml"),
            canonical(&sample_decision("project")),
        )
        .unwrap();
        let state = store.load_state().unwrap();
        assert!(state.decisions.contains_key(""));
        assert_eq!(
            state.validate()[0].kind,
            crate::store::IssueKind::NameInvalid
        );

        let foreign = decisions.join(std::ffi::OsStr::from_bytes(b"caf\xe9.toml"));
        fs::write(&foreign, canonical(&sample_decision("project"))).unwrap();
        let err = store.load_state().map(|_| ()).unwrap_err();
        assert!(
            matches!(&err, Error::NodeFileName { path } if *path == foreign),
            "{err:?}"
        );
    }

    #[test]
    fn a_node_file_over_the_cap_is_refused_before_it_is_parsed() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let at_cap = store.component_path("at-cap");
        let mut text = canonical(&sample_component()).into_bytes();
        text.resize(MAX_NODE_FILE_BYTES, b'\n');
        fs::write(&at_cap, &text).unwrap();
        assert!(store.load_state().is_ok(), "a file at the cap loads");

        // One byte more, and not TOML: only the size can refuse it.
        text.push(b'[');
        fs::write(&at_cap, &text).unwrap();
        let err = store.load_state().map(|_| ()).unwrap_err();

        assert!(
            matches!(&err, Error::NodeTooLarge { path, max: MAX_NODE_FILE_BYTES } if *path == at_cap),
            "{err:?}"
        );
        assert!(err.to_string().contains(&at_cap.display().to_string()));
    }

    #[test]
    fn a_hand_edit_that_is_not_canonical_loads_and_is_listed() {
        let tmp = TempDir::new().unwrap();
        let store = setup_store(tmp.path());
        let decision = sample_decision("project");
        write_node(&store, &NodeFile::Decision("kept".into()), &decision);
        let edited =
            canonical(&decision).replace("status = \"accepted\"\n", "") + "status = 'accepted'\n";
        fs::write(store.decision_path("edited"), edited).unwrap();

        let state = store.load_state().unwrap();

        assert_eq!(state.decisions["edited"], decision);
        assert_eq!(state.non_canonical, [NodeFile::Decision("edited".into())]);
    }
}
