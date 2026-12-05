//! The repairs git's history shows for stale anchors ([`with_history`]):
//! a gone file followed by its blob, and a symbol's code followed into the
//! one file its loss changed that shows it moved there; and the anchors
//! it shows replaced, whose file lost their whole path while they resolve
//! through a path they only end. What each needs of the history is read
//! first, and the walk only as far as the last of it: a symbol's loss is
//! found among its file's newest versions, listed by a log limited to that
//! file, before any walk.

use std::collections::{BTreeMap, BTreeSet};

use crate::code::CodeFacts;
use crate::git::renames::{Change, PathChanges, newest_changes};
use crate::git::{self, DotGit, uncommitted};
use crate::lint::anchors::repair::{self, Search, Shown};
use crate::lint::anchors::{Asked, Here, Prior, Renames, Repair};
use crate::sources::read::{Blobs, Reads, read_paths};
use crate::store::{Anchor, Store};

use super::renames::History;

/// The newest changes of an anchor's file read for where it lost the
/// code: one that lost it before them gets no repair.
const MAX_LOSS_CHANGES: usize = 8;

/// The changes of a candidate since the code moved into it, each read to
/// see the code kept there: a loss with a candidate changed more often gets
/// no repair, since the move cannot be judged among all of them.
const MAX_SINCE_CHANGES: usize = 128;

/// The files one loss changed that are judged as where its code went:
/// those of the anchor's language that write its symbol now. A loss with
/// more gets no repair rather than a judgement among some of them, which
/// could pick the wrong one of two; each is two blobs and its changes
/// since, so a commit of thousands of files is never read whole.
const MAX_LOSS_CANDIDATES: usize = 16;

/// `asked` with the repair of each stale anchor git's history shows: a
/// move of its gone file's blob, or of its symbol's code into the one file
/// its loss changed that shows it; with each anchor `here` resolves
/// through a path its symbol only ends whose file's history shows the loss
/// of its whole path, replaced; and the commit `HEAD` named, `None` when no
/// repair needed git's history. The walk is read only when a gone path's
/// newest change or a stale symbol's loss is a commit, to the oldest of
/// them.
pub(in crate::sources) fn with_history<'s>(
    store: &Store,
    facts: &CodeFacts,
    here: &Here<'s, '_>,
    asked: Asked<'s>,
    reads: &mut Reads,
) -> (Asked<'s>, Option<String>) {
    let gone = asked.gone(here);
    let missing = repair::missing(&asked, here);
    let suffixed = here.suffixed();
    let root = store.code_root();
    let absent = || {
        git::dot_git(root)
            .ok()
            .is_none_or(|found| found == DotGit::Absent)
    };
    if (gone.is_empty() && missing.is_empty() && suffixed.is_empty()) || absent() {
        return (asked, None);
    }
    // Without what is not committed, the history would be asked of every
    // gone path, a rename on disk among them, and no loss on disk found:
    // the anchors are left stale, unrepaired, with why.
    let (head_now, uncommitted) = match uncommitted(root) {
        Ok(read) => read,
        Err(failed) => return (asked.unrepaired(Some(failed.to_string())), None),
    };
    let committed = |path: &&str| !uncommitted.iter().any(|change| change.path == *path);
    let gone_committed: BTreeSet<&str> = gone.iter().copied().filter(committed).collect();
    let mut paths: BTreeMap<&str, usize> = gone_committed.iter().map(|&path| (path, 1)).collect();
    let symbols = missing.keys().chain(&suffixed).copied();
    paths.extend(symbols.map(|anchor| (anchor.file(), MAX_LOSS_CHANGES)));
    let (changes, unread) = match newest_changes(root, &paths) {
        Ok(changes) => (changes, None),
        Err(failed) => (BTreeMap::new(), Some(failed.to_string())),
    };
    let read = (&changes, uncommitted.as_slice());
    let (lost, replaced, prior) = losses(store, (&missing, suffixed), read, reads);
    let newest = gone_committed
        .iter()
        .filter_map(|path| changes.get(*path)?.first());
    let mut questions: BTreeSet<&str> = newest.map(|(id, _)| id.as_str()).collect();
    questions.extend(lost.iter().filter_map(|l| l.version.commit.as_deref()));
    let history = History::read(root, uncommitted, questions);
    let to = history.renamed(&gone);
    let mut repairs = BTreeMap::new();
    if !to.is_empty() {
        // clone: the paths are read apart from the map that keeps them.
        let paths = to.values().cloned().collect();
        let read = facts.beside(&read_paths(store, root, paths, reads));
        repairs = repair::followed(&asked, here, &Renames { to, facts: read });
    }
    repairs.extend(moves(store, &history, facts, (lost, prior), reads));
    let head = head(&history, head_now, &repairs);
    let unrepaired = unread.or_else(|| history.unread());
    let asked = asked.with_repairs(repairs).with_replaced(replaced);
    (asked.unrepaired(unrepaired), head)
}

/// The commit `HEAD` names: the walk's newest, else, when there are
/// `repairs`, which the write holds to the same `HEAD`, the one the read
/// of what is not committed named, `now`.
fn head(
    history: &History,
    now: Option<String>,
    repairs: &BTreeMap<&Anchor, Repair>,
) -> Option<String> {
    match history.head() {
        Some(head) => Some(head.to_owned()),
        None if repairs.is_empty() => None,
        None => now,
    }
}

/// A stale symbol anchor, the files that write its symbol now, and the
/// version of its file that lost its code.
struct Lost<'s, 'w> {
    anchor: &'s Anchor,
    writers: &'w BTreeSet<&'w str>,
    version: Version,
}

/// Each of `missing`, the stale symbol anchors with the files that write
/// their symbol now, whose file lost its code, with the newest version that
/// lost it; and those of `suffixed`, whose symbol resolves through a path
/// it only ends, whose file lost an item of their whole path. A loss is
/// looked for in the work tree's version, in `uncommitted`, and the file's
/// newest `changes`, each read before and after in one batch, newest
/// versions first, kept in the [`Prior`] given beside them.
fn losses<'s, 'w>(
    store: &Store,
    (missing, suffixed): (
        &'w BTreeMap<&'s Anchor, BTreeSet<&'w str>>,
        BTreeSet<&'s Anchor>,
    ),
    (changes, uncommitted): (&PathChanges, &[Change]),
    reads: &mut Reads,
) -> (Vec<Lost<'s, 'w>>, BTreeSet<&'s Anchor>, Prior) {
    let root = store.code_root();
    let anchors = missing.keys().copied().chain(suffixed);
    let versions: BTreeMap<&Anchor, Vec<Version>> = anchors
        .map(|anchor| (anchor, versions(changes, uncommitted, anchor.file())))
        .collect();
    let mut prior = Prior::default();
    prior.extend(Blobs { root, store }.read(reads, &around_versions(&versions)));
    let (mut lost, mut replaced) = (Vec::new(), BTreeSet::new());
    for (anchor, versions) in versions {
        let sides = versions
            .iter()
            .map(|v| (v.before.as_str(), v.after.as_deref()));
        let Some(at) = repair::lost(anchor, sides, &prior) else {
            continue;
        };
        let Some(writers) = missing.get(anchor) else {
            replaced.insert(anchor);
            continue;
        };
        if let Some(version) = versions.into_iter().nth(at) {
            lost.push(Lost {
                anchor,
                writers,
                version,
            });
        }
    }
    (lost, replaced, prior)
}

/// The repair of each of `lost`, whose files the [`Prior`] beside it holds
/// around its versions, that git's history shows moved, by the calling
/// tree's facts `here`: the files its loss changed that write its symbol
/// now, around it and after each change since, read in a second batch.
fn moves<'s>(
    store: &Store,
    history: &History,
    here: &CodeFacts,
    (lost, mut prior): (Vec<Lost<'s, '_>>, Prior),
    reads: &mut Reads,
) -> BTreeMap<&'s Anchor, Repair> {
    let writers: BTreeSet<&str> = lost
        .iter()
        .flat_map(|l| l.writers.iter().copied())
        .collect();
    let lineages = Lineages {
        history,
        of: writers
            .into_iter()
            .map(|path| (path, history.lineage(path)))
            .collect(),
    };
    let judged: Vec<(&'s Anchor, Vec<(Search<'s>, Shown)>)> = lost
        .into_iter()
        .filter_map(|lost| {
            let loss = match &lost.version.commit {
                Some(id) => Loss::Commit(history.place(id)?),
                None => Loss::WorkTree,
            };
            let at = (lost.anchor, loss, lost.version.before.as_str());
            Some((lost.anchor, lineages.candidates(at, lost.writers)?))
        })
        .collect();
    // The versions read for the losses but the losses themselves are done
    // with: their indexes are dropped before the second read.
    let kept = judged.iter().flat_map(|(anchor, searches)| {
        // clone: each file kept is named by its blob and path.
        let names = searches.iter().map(|(_, shown)| shown.lost.clone());
        names.map(|name| (name, anchor.file().to_owned()))
    });
    prior.retain(&kept.collect());
    let root = store.code_root();
    prior.extend(Blobs { root, store }.read(reads, &around(&judged)));
    judged
        .iter()
        .filter_map(|(anchor, searches)| Some((*anchor, repair::moved_to(searches, here, &prior)?)))
        .collect()
}

/// Where a file lost an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Loss {
    /// In the work tree: `HEAD` wrote it.
    WorkTree,
    /// In the commit at this place of the walk: its parent wrote it.
    Commit(usize),
}

/// A change of an anchor's file that may have lost its code: the commit
/// that made it, `None` for the work tree, and the file's blob before it
/// and after it, `None` after a deletion or for the work tree's file, which
/// writes nothing the anchor names.
struct Version {
    commit: Option<String>,
    before: String,
    after: Option<String>,
}

/// The history, and the lineage of each file that writes a missing
/// anchor's symbol now ([`History::lineage`]).
struct Lineages<'h, 'f> {
    history: &'h History,
    of: BTreeMap<&'f str, BTreeMap<usize, String>>,
}

impl Lineages<'_, '_> {
    /// The change `loss` made to the file of `writer`'s lineage there, one
    /// that left a file at the path.
    fn at(&self, writer: &str, loss: Loss) -> Option<&Change> {
        let change = match loss {
            Loss::Commit(at) => {
                let path = self.of.get(writer)?.get(&at)?;
                let mut made = self.history.made(at).iter();
                made.find(|change| change.path == *path)?
            }
            Loss::WorkTree => self.history.uncommitted(writer)?,
        };
        (change.status != b'D').then_some(change)
    }

    /// The candidates of `anchor`, whose file was `lost` before `loss`: the
    /// files of `writers` whose lineage `loss` changed at another path,
    /// followed from that change to them, each with what git shows of it
    /// around the loss. `None` past [`MAX_LOSS_CANDIDATES`], or when one
    /// changed more than [`MAX_SINCE_CHANGES`] times since.
    fn candidates<'s>(
        &self,
        (anchor, loss, lost): (&'s Anchor, Loss, &str),
        writers: &BTreeSet<&str>,
    ) -> Option<Vec<(Search<'s>, Shown)>> {
        let mut found = Vec::new();
        for writer in writers {
            let Some(change) = self.at(writer, loss).filter(|c| c.path != anchor.file()) else {
                continue;
            };
            let Some((to, since)) = followed(self.history, loss, change) else {
                continue;
            };
            if to != *writer {
                continue;
            }
            if since.len() > MAX_SINCE_CHANGES || found.len() == MAX_LOSS_CANDIDATES {
                return None;
            }
            let there = Anchor::new(to, anchor.symbol().map(str::to_owned)).ok()?;
            let shown = Shown {
                lost: lost.to_owned(),
                // clone: each read names its blob.
                before: change.before.clone(),
                // clone: as above; a work tree's file is the tree's.
                after: change.after.clone().filter(|_| loss != Loss::WorkTree),
                since,
            };
            found.push((Search { anchor, there }, shown));
        }
        Some(found)
    }
}

/// The file at `path` around each of its newest changes, newest first,
/// where each may have lost an item: the work tree's, in `uncommitted`,
/// then each of `changes`, its newest commits, that held it before.
fn versions(changes: &PathChanges, uncommitted: &[Change], path: &str) -> Vec<Version> {
    let version = |commit: Option<&String>, change: &Change| {
        Some(Version {
            commit: commit.cloned(),
            // clone: each version names its blobs.
            before: change.before.clone()?,
            // clone: as above; the work tree's file is the tree's.
            after: change.after.clone().filter(|_| commit.is_some()),
        })
    };
    let head = uncommitted.iter().find(|change| change.path == path);
    let head = head.and_then(|change| version(None, change));
    let committed = changes.get(path).into_iter().flatten();
    let committed = committed.filter_map(|(id, change)| version(Some(id), change));
    head.into_iter().chain(committed).collect()
}

/// Where the file `change`, one of `loss`'s, is now, and the blob after
/// each edit since; the file itself for a loss in the work tree.
fn followed(history: &History, loss: Loss, change: &Change) -> Option<(String, Vec<String>)> {
    match loss {
        // clone: the blob followed changes as the file moves.
        Loss::Commit(at) => history.kept(change.path.clone(), change.after.clone()?, at),
        // clone: the file is named by its path.
        Loss::WorkTree => Some((change.path.clone(), Vec::new())),
    }
}

/// The reads of the anchors' files around their losses: each file before
/// and after each of its `versions`, every anchor's newest version first,
/// then every anchor's next, so a read cut at its bound leaves out the
/// oldest.
fn around_versions(versions: &BTreeMap<&Anchor, Vec<Version>>) -> Vec<(String, String)> {
    let deepest = versions.values().map(Vec::len).max().unwrap_or(0);
    let (mut reads, mut seen) = (Vec::new(), BTreeSet::new());
    for at in 0..deepest {
        for (anchor, versions) in versions {
            let Some(version) = versions.get(at) else {
                continue;
            };
            for name in std::iter::once(&version.before).chain(&version.after) {
                // clone: each read names its blob and path.
                let read = (name.clone(), anchor.file().to_owned());
                // clone: the set keeps each read the list holds, to name it once.
                if seen.insert(read.clone()) {
                    reads.push(read);
                }
            }
        }
    }
    reads
}

/// The reads of each candidate of `judged` around its loss, by its name
/// and the candidate's path, in their order.
fn around(judged: &[(&Anchor, Vec<(Search<'_>, Shown)>)]) -> Vec<(String, String)> {
    let mut reads = BTreeSet::new();
    for (search, shown) in judged.iter().flat_map(|(_, searches)| searches) {
        let path = search.there.file();
        let names = shown.before.iter().chain(&shown.after).chain(&shown.since);
        // clone: each read names its blob and path.
        reads.extend(names.map(|name| (name.clone(), path.to_owned())));
    }
    reads.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files around the losses are read every anchor's newest version
    /// first, then every anchor's next, so a read its bound cuts leaves out
    /// the oldest; a blob two versions share is read once.
    #[test]
    fn the_newest_version_of_every_anchor_is_read_before_any_older_one() {
        let version = |before: &str, after: Option<&str>| Version {
            commit: Some("c".to_owned()),
            before: before.to_owned(),
            after: after.map(str::to_owned),
        };
        let a = Anchor::new("a.rs".to_owned(), Some("f".to_owned())).unwrap();
        let b = Anchor::new("b.rs".to_owned(), Some("g".to_owned())).unwrap();
        let versions = BTreeMap::from([
            (
                &a,
                vec![
                    version("a1", Some("a0")),
                    version("a2", Some("a1")),
                    version("a3", None),
                ],
            ),
            (&b, vec![version("b1", None)]),
        ]);

        let reads = around_versions(&versions);

        let read = |name: &str, path: &str| (name.to_owned(), path.to_owned());
        let expected = [
            read("a1", "a.rs"),
            read("a0", "a.rs"),
            read("b1", "b.rs"),
            read("a2", "a.rs"),
            read("a3", "a.rs"),
        ];
        assert_eq!(reads, expected);
    }
}
