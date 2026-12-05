//! The code tree of a side git holds, the index's or a commit's: the
//! staged side is the one a commit's rules are judged on, and a review
//! reads a range's side after alike. The staged side is the walk of the
//! disk, the index's blob read in place of each file git does not see the
//! disk hold, a file gone from disk or marked skip-worktree or
//! assume-unchanged among them, and no file a commit of the index leaves
//! out, an ignored one or an intent-to-add entry. Inside a
//! `pre-commit` hook the index is the commit's (`git::staged_change`), so an
//! edit left unstaged changes no result. The blobs are read in one
//! bounded `cat-file` batch and every file is indexed through the cache by
//! content, as the walk's files are. The blank sets of C and C++ files
//! come from the disk's headers, so a header whose staged macros differ
//! from its disk indexes a C file as its disk does.

use std::collections::BTreeMap;

use crate::code::CodeFacts;
use crate::git::renames::Blobs;
use crate::sources::read::{Reads, Scope, read_tree};
use crate::store::Store;

use super::sides::{Read, entries};

/// The facts of a side's tree: the walk `reads` holds, with each of
/// `held`, a file and the blob the side holds in place of the disk's, read
/// from `blobs`, and the paths of `anchored`.
pub(super) fn side_facts<'a, P: AsRef<str>>(
    store: &Store,
    reads: &mut Reads,
    held: &[(P, P)],
    blobs: &Blobs,
    anchored: impl Iterator<Item = &'a str>,
) -> CodeFacts {
    let root = store.code_root();
    let (mut entries_read, mut walked) = read_tree(store, root, Scope::Tree, anchored, reads);
    let files = held
        .iter()
        .map(|(path, id)| (path.as_ref(), Read::Blob(id.as_ref())));
    let from_held = entries(store, reads, blobs, &BTreeMap::new(), files.collect());
    walked.extend(held.iter().map(|(path, _)| path.as_ref().to_owned()));
    entries_read.extend(from_held);
    CodeFacts::new(entries_read, walked)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use tempfile::TempDir;

    use std::collections::BTreeSet;

    use super::*;
    use crate::lint::rules::{DecisionRules, RuleResult};
    use crate::sources::anchors::named;
    use crate::sources::{Compare, change, tree_rules};
    use crate::store::testing::{empty_state, rule, sample_decision, setup_store};
    use crate::store::{Anchor, ProjectState, Status};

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
        let staged = || {
            let staged = Compare::Staged { base: None };
            let (_, mut sources) = change(&store, staged, &[], None).unwrap();
            let every = named(&state.decisions);
            let (sides, _) = sources.sides(&store, &every, &BTreeSet::new()).unwrap();
            breaks(&sources.checked(&store, &state, &sides.after).rules)
        };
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

    /// A directory git ignores holds no file of the staged side, and the
    /// disk's walk passes over it too, so a rule that names it names no
    /// node of either.
    #[test]
    fn a_directory_git_ignores_is_no_node_of_the_disk_or_the_staged_side() {
        let repository = TempDir::new().unwrap();
        let dir = repository.path();
        fs::create_dir_all(dir.join("dist")).unwrap();
        fs::write(dir.join("a.rs"), "pub fn a() {}\n").unwrap();
        fs::write(dir.join("dist/bundle.js"), "function run() {}\n").unwrap();
        fs::write(dir.join(".gitignore"), "dist/\n").unwrap();
        git(dir, &["init", "--quiet"]);
        git(dir, &["add", "--all"]);
        let graph = TempDir::new().unwrap();
        let cache = setup_store(graph.path());
        let store = Store::reached_from(cache.root().to_path_buf(), dir.to_path_buf());
        let mut decision = sample_decision("project");
        decision.proof = Some(rule(&["dist"], &[]));
        let mut state = empty_state();
        state.decisions.insert("d".to_owned(), decision);
        let result = |judged: &[DecisionRules<'_>]| {
            let [rules] = judged else {
                panic!("{judged:?}");
            };
            rules.governing.as_ref().unwrap().result()
        };

        let on_disk = result(&tree_rules(&store, &state.decisions));
        let (_, mut sources) = change(&store, Compare::Staged { base: None }, &[], None).unwrap();
        let every = named(&state.decisions);
        let (sides, _) = sources.sides(&store, &every, &BTreeSet::new()).unwrap();
        let staged = result(&sources.checked(&store, &state, &sides.after).rules);

        assert_eq!(
            (on_disk, staged),
            (RuleResult::UnknownNode, RuleResult::UnknownNode)
        );
    }

    /// A file inside a submodule, which the index and a commit hold as one
    /// gitlink, is read as the disk has it, as `check` reads it: an anchor
    /// on it is no finding of the staged side or of a range's end.
    #[test]
    fn an_anchor_inside_a_submodule_is_read_as_the_disk_has_it() {
        let repository = TempDir::new().unwrap();
        let dir = repository.path();
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(dir.join("a.rs"), "pub fn a() {}\n").unwrap();
        fs::write(sub.join("lib.rs"), "pub fn s() {}\n").unwrap();
        git(&sub, &["init", "--quiet"]);
        git(&sub, &["add", "--all"]);
        git(&sub, &["commit", "--quiet", "-m", "s"]);
        git(dir, &["init", "--quiet"]);
        git(dir, &["add", "--all"]);
        git(dir, &["commit", "--quiet", "-m", "c"]);
        fs::write(dir.join("a.rs"), "pub fn a() {}\npub fn b() {}\n").unwrap();
        git(dir, &["add", "a.rs"]);
        let graph = TempDir::new().unwrap();
        let cache = setup_store(graph.path());
        let store = Store::reached_from(cache.root().to_path_buf(), dir.to_path_buf());
        let mut decision = sample_decision("project");
        let anchor = Anchor::new("sub/lib.rs".into(), Some("s".into())).unwrap();
        decision.anchors = [anchor].into();
        let mut state = empty_state();
        state.decisions.insert("on-sub".to_owned(), decision);
        let found = |compare| {
            let (_, mut sources) = change(&store, compare, &[], None).unwrap();
            let every = named(&state.decisions);
            let (sides, _) = sources.sides(&store, &every, &BTreeSet::new()).unwrap();
            let checked = sources.checked(&store, &state, &sides.after);
            checked.anchors.findings.len()
        };

        let staged = found(Compare::Staged { base: None });
        git(dir, &["commit", "--quiet", "-m", "b"]);
        let range = found(Compare::Range {
            from: "HEAD~1",
            to: "HEAD",
        });

        assert_eq!((staged, range), (0, 0));
    }
}
