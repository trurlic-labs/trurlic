//! The code tree of the staged side, which a commit's rules are judged
//! on: the walk of the disk, the index's blob read in place of each file
//! git does not see the disk hold, a file gone from disk or marked
//! skip-worktree or assume-unchanged among them, and no file a commit of
//! the index leaves out, an ignored one or an intent-to-add entry. Inside a
//! `pre-commit` hook the index is the commit's ([`git::staged`]), so an
//! edit left unstaged changes no result. The blobs are read in one
//! bounded `cat-file` batch and every file is indexed through the cache by
//! content, as the walk's files are. The blank sets of C and C++ files
//! come from the disk's headers, so a header whose staged macros differ
//! from its disk indexes a C file as its disk does.

use std::collections::BTreeMap;

use crate::Result;
use crate::code::{CodeFacts, CodeTree, Judge};
use crate::git;
use crate::lint::rules::{self, DecisionRules, holds_rule};
use crate::store::{Decision, Store};

use super::findings::named;
use super::reads::{Reads, Scope, read_tree};
use super::sides::{Read, entries, read_blobs};

/// The rules `decisions` hold, judged in the code tree of the staged side
/// of the tree at `store`'s code root: what a commit is judged by. No file
/// is read and git is asked nothing when none of them holds a rule. Fails
/// when git cannot say what the index stages or read its blobs.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "no command judges a commit's rules until the commit gate does"
    )
)]
pub(crate) fn staged_rules<'s>(
    store: &Store,
    decisions: impl IntoIterator<Item = (&'s String, &'s Decision)>,
) -> Result<Vec<DecisionRules<'s>>> {
    let decisions = named(decisions);
    if !decisions.iter().any(|(_, decision)| holds_rule(decision)) {
        return Ok(Vec::new());
    }
    let facts = staged_facts(store)?;
    let tree = CodeTree::of_rules(&facts);
    Ok(rules::judged(&decisions, &mut Judge::of(&tree)))
}

/// The facts of every source the walk of the staged side takes: the
/// disk's files the index holds as they are, and the index's blob of each
/// other file it holds where the walk would take one; the misses of the
/// index's cache written.
fn staged_facts(store: &Store) -> Result<CodeFacts> {
    let root = store.code_root();
    let staged = git::staged(root)?;
    let mut reads = Reads::of_tree(store);
    let indexed = reads.stage(root, &staged);
    let (mut entries_read, mut walked) =
        read_tree(store, root, Scope::Tree, std::iter::empty(), &mut reads);
    let blobs = read_blobs(store, indexed.iter().map(|&(_, id)| id))?;
    let files = indexed.iter().map(|&(path, id)| (path, Read::Blob(id)));
    let from_index = entries(store, &mut reads, &blobs, &BTreeMap::new(), files.collect());
    walked.extend(indexed.iter().map(|&(path, _)| path.to_owned()));
    entries_read.extend(from_index);
    reads.write(store);
    Ok(CodeFacts::new(entries_read, walked))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use tempfile::TempDir;

    use super::*;
    use crate::sources::tree_rules;
    use crate::store::testing::{empty_state, rule, sample_decision, setup_store};
    use crate::store::{ProjectState, Status};

    /// `git <args>` in `dir`, no configuration but the repository's.
    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid"])
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_DIR")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// An accepted decision whose rule lets `src/a.rs` name nothing.
    fn state() -> ProjectState {
        let mut decision = sample_decision("project");
        decision.status = Status::Accepted { via: None };
        decision.proof = Some(rule(&["src/a.rs"], &[]));
        let mut state = empty_state();
        state.decisions.insert("d".to_owned(), decision);
        state
    }

    /// Whether the rule of `judged`'s one decision breaks.
    fn breaks(judged: &[DecisionRules<'_>]) -> bool {
        let [rules] = judged else {
            panic!("{judged:?}");
        };
        rules.governing.as_ref().unwrap().breaks()
    }

    /// An edit left unstaged that would break a rule leaves the staged
    /// tree's result as it was, though the disk's breaks; a staged edit
    /// that breaks it breaks it whatever the disk then holds, its file
    /// restored or gone.
    #[test]
    fn an_unstaged_edit_leaves_the_staged_tree_s_result_as_it_was() {
        let repository = TempDir::new().unwrap();
        let dir = repository.path();
        let files = [
            ("Cargo.toml", "[package]\nname = \"p\"\n"),
            ("src/lib.rs", "mod a;\nmod b;\n"),
            ("src/a.rs", "pub fn g() {}\n"),
            ("src/b.rs", "pub fn f() {}\n"),
        ];
        fs::create_dir(dir.join("src")).unwrap();
        for (path, text) in files {
            fs::write(dir.join(path), text).unwrap();
        }
        git(dir, &["init", "--quiet"]);
        git(dir, &["add", "--all"]);
        git(dir, &["commit", "--quiet", "-m", "c"]);
        let graph = TempDir::new().unwrap();
        let cache = setup_store(graph.path());
        let store = Store::reached_from(cache.root().to_path_buf(), dir.to_path_buf());
        let state = state();
        let staged = || breaks(&staged_rules(&store, &state.decisions).unwrap());
        let on_disk = || breaks(&tree_rules(&store, &state.decisions));
        let a = dir.join("src/a.rs");

        fs::write(&a, "use crate::b::f;\n").unwrap();
        let unstaged = (staged(), on_disk());
        git(dir, &["add", "src/a.rs"]);
        fs::write(&a, "pub fn g() {}\n").unwrap();
        let restored = (staged(), on_disk());
        fs::remove_file(&a).unwrap();
        let gone = staged();

        assert_eq!(unstaged, (false, true));
        assert_eq!(restored, (true, false));
        assert!(gone);
    }
}
