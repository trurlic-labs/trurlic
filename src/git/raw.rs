//! A diff's file pairs read as changes by raw path, and those as the facts
//! of a change: a pair's sides from its modes and blob ids, a file on disk
//! whose content is as it was left out, and each path read as text, one
//! that is not UTF-8 kept as its longest directory that is
//! (`diff.rs`).

use std::collections::BTreeMap;

use super::diff::{DiffFacts, FileChange, Mode, Side};
use super::patch::{Lines, Pair};

/// One file pair before its paths are read as text: the raw path it was
/// renamed from, and what it made of the file.
#[derive(Debug)]
pub(super) struct Raw {
    pub(super) from: Option<Vec<u8>>,
    pub(super) before: Side,
    pub(super) after: Side,
    pub(super) lines: Lines,
}

impl Raw {
    /// A file a change made of `before` and `after` whose lines no patch
    /// compares.
    pub(super) fn whole(before: Side, after: Side) -> Self {
        Self {
            from: None,
            before,
            after,
            lines: Lines::Whole,
        }
    }
}

/// The changes by raw path.
pub(super) type Changes = BTreeMap<Vec<u8>, Raw>;

/// The changes of `pairs`, by raw path; `None` for a pair of another
/// shape. A pair with no section and no mode changed is a file on disk
/// whose content is as it was, and no change.
pub(super) fn changes(pairs: Vec<Pair>) -> Option<Changes> {
    let mut changes = Changes::new();
    for pair in pairs {
        let before = side(&pair.modes[0], &pair.ids[0])?;
        let after = side(&pair.modes[1], &pair.ids[1])?;
        let lines = match pair.lines {
            Some(lines) => lines,
            None if is_unchanged(&pair, &after) => continue,
            None => return None,
        };
        let (path, raw) = match (pair.status, pair.renamed) {
            (b'U', None) => (pair.path, Raw::whole(Side::Unmerged, Side::Unmerged)),
            (b'R', Some(to)) => {
                let from = Some(pair.path);
                let raw = Raw {
                    from,
                    before,
                    after,
                    lines,
                };
                (to, raw)
            }
            (b'A' | b'D' | b'M' | b'T', None) => {
                let raw = Raw {
                    from: None,
                    before,
                    after,
                    lines,
                };
                (pair.path, raw)
            }
            _ => return None,
        };
        changes.insert(path, raw);
    }
    Some(changes)
}

/// Whether `pair`, which the patch has no section for, is no change: a
/// file on disk git did not hash, of the mode it had, whose content git
/// found as it was.
fn is_unchanged(pair: &Pair, after: &Side) -> bool {
    let on_disk = match after {
        Side::Disk(_) => true,
        Side::Absent | Side::Blob(..) | Side::Untracked | Side::Unmerged => false,
    };
    pair.status == b'M' && on_disk && pair.modes[0] == pair.modes[1]
}

/// The side of a mode and a blob id as a raw record prints them: nothing
/// for mode `000000`, the file on disk for the id of zeros; `None` for a
/// field of another shape.
pub(super) fn side(mode: &[u8], id: &[u8]) -> Option<Side> {
    let mode = match mode {
        b"000000" => return Some(Side::Absent),
        b"120000" => Mode::Link,
        b"160000" => Mode::Submodule,
        b"100644" => Mode::File { executable: false },
        b"100755" => Mode::File { executable: true },
        _ => return None,
    };
    if id.iter().all(|&byte| byte == b'0') {
        return Some(Side::Disk(mode));
    }
    let id = std::str::from_utf8(id).ok()?;
    Some(Side::Blob(mode, id.to_owned()))
}

/// Take apart each rename of `changes` for which `split` holds, given its
/// path after and its path before: its file deleted at the path it left
/// and added at the path it reached, every line of each changed.
pub(super) fn take_apart(changes: &mut Changes, split: impl Fn(&[u8], &[u8]) -> bool) {
    let renames: Vec<Vec<u8>> = changes
        .iter()
        .filter(|(to, raw)| raw.from.as_deref().is_some_and(|from| split(to, from)))
        // clone: the renames are taken out of the map they key.
        .map(|(to, _)| to.clone())
        .collect();
    for to in renames {
        let Some(Raw {
            from: Some(from),
            before,
            after,
            ..
        }) = changes.remove(&to)
        else {
            continue;
        };
        changes.insert(to, Raw::whole(Side::Absent, after));
        changes.insert(from, Raw::whole(before, Side::Absent));
    }
}

/// The facts of `changes` from `base`, each path read as text: a path
/// that is not UTF-8 kept as its longest directory that is, and a rename
/// one of whose paths is not UTF-8 taken apart into its two paths.
pub(super) fn facts(base: Option<String>, at_head: bool, mut changes: Changes) -> DiffFacts {
    let is_text = |path: &[u8]| std::str::from_utf8(path).is_ok();
    take_apart(&mut changes, |to, from| !is_text(to) || !is_text(from));
    let mut facts = DiffFacts {
        base,
        at_head,
        ..DiffFacts::default()
    };
    for (path, raw) in changes {
        // Every rename left has paths of text.
        let from = raw.from.and_then(|from| String::from_utf8(from).ok());
        let change = FileChange {
            from,
            before: raw.before,
            after: raw.after,
            lines: raw.lines,
        };
        match String::from_utf8(path) {
            Ok(path) => {
                facts.files.insert(path, change);
            }
            Err(error) => {
                let path = error.as_bytes();
                let valid = path.get(..error.utf8_error().valid_up_to());
                let valid = valid.unwrap_or_default();
                let directory = valid.iter().rposition(|&byte| byte == b'/');
                let directory = valid.get(..directory.unwrap_or(0)).unwrap_or_default();
                let directory = String::from_utf8_lossy(directory).into_owned();
                facts.unread.push((directory, change));
            }
        }
    }
    facts
}
