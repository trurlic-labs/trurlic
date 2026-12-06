use std::collections::BTreeMap;

use super::finding::{Broken, Missing, NotTest, Replaced, Unread};
use super::testing::{anchor, decision};
use super::*;
use crate::code::testing::facts;
use crate::code::{
    Ambiguity, CodeFacts, Declarations, DefinitionKind, Entry, FileFault, FileKind, ReadFault,
    Resolution, Role,
};
use crate::lint::Severity;
use crate::store::limits::MAX_ANCHOR_SYMBOL_BYTES;
use crate::store::testing::test_proof;
use crate::store::{AcceptedText, Decision, Status, StatusName};

/// The findings of `decisions` as `check` prints them, after its label,
/// with git asked and `elsewhere` the other worktrees it gave, or, with
/// `None`, not asked.
fn judged(
    decisions: &[(&str, Decision)],
    here: &CodeFacts,
    elsewhere: Option<Vec<Elsewhere>>,
) -> Vec<String> {
    let named: Vec<(&str, &Decision)> = decisions.iter().map(|(n, d)| (*n, d)).collect();
    let here = Here::of(&named, here);
    let Some(elsewhere) = elsewhere else {
        return unasked(&named, &here)
            .iter()
            .map(ToString::to_string)
            .collect();
    };
    let mut asked = Asked::new(&here, &named);
    for tree in elsewhere {
        asked.read(tree);
    }
    findings(&named, &here, &asked)
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// No other worktree: git asked, and it named none.
const ASKED: Option<Vec<Elsewhere>> = Some(Vec::new());

const LIB: &str = "pub struct Book { pages: u32 }\nimpl Book { fn pages(&self) -> u32 { self.pages } }\npub fn open() {}\n";

/// A second type with a field `pages`, which makes `pages` alone ambiguous
/// beside [`LIB`].
const SHELF: &str = "pub struct Shelf { pages: u32 }\n";

/// The verdict follows the cause, which it keeps: a file or a symbol
/// missing is stale on an accepted decision and unresolved on a proposed
/// one; a symbol out of the grammar or on a directory is malformed, and a
/// symbol on a file trurlic cannot read unverified, whatever the status.
#[test]
fn the_verdict_on_an_anchor_that_names_nothing_follows_its_cause() {
    let here = facts(
        &[("src/lib.rs", LIB), ("bad.json", "{")],
        &[
            ("docs", Entry::Directory),
            ("notes.txt", Entry::Unindexed),
            (
                "fifo.rs",
                Entry::File {
                    kind: FileKind::Rust,
                    lines: None,
                    index: Err(FileFault::Read(ReadFault::NotAFile)),
                },
            ),
        ],
    );
    let anchors = [
        "gone.rs",
        "src/lib.rs::close",
        "docs::intro",
        "notes.txt::line",
        "fifo.rs::read",
        "bad.json::key",
        "src/lib.rs::a::<B",
        "src/lib.rs::open",
        "docs",
    ];
    let decisions = [
        ("kept", decision(&anchors, StatusName::Accepted)),
        ("drafted", decision(&anchors, StatusName::Proposed)),
    ];

    let missing = [
        ("gone.rs", "nothing is at its path"),
        (
            "src/lib.rs::close",
            "its file defines nothing its symbol names",
        ),
    ];
    let broken = [
        ("docs::intro", "its symbol is on a directory"),
        (
            "src/lib.rs::a::<B",
            "its symbol has an angle bracket that does not pair",
        ),
    ];
    let unread = [
        ("bad.json::key", "its file does not parse, near byte 1"),
        ("fifo.rs::read", "its file is not a regular file"),
        (
            "notes.txt::line",
            "its symbol is on a kind of file no resolver reads",
        ),
    ];
    let line = |name: &str, kind: &str, at: &str, cause: &str| {
        format!("anchor `{at}` of `{name}` is {kind}: {cause}")
    };
    let mut expected: Vec<String> = Vec::new();
    expected.extend(
        missing
            .iter()
            .map(|(at, why)| line("kept", "stale", at, why)),
    );
    expected.extend(
        missing
            .iter()
            .map(|(at, why)| line("drafted", "unresolved", at, why)),
    );
    for name in ["drafted", "kept"] {
        expected.extend(
            broken
                .iter()
                .map(|(at, why)| line(name, "malformed", at, why)),
        );
    }
    for name in ["drafted", "kept"] {
        expected.extend(unread.iter().map(|(at, why)| {
            let why = format!("{why}, so what it names is not verified");
            line(name, "unverified", at, &why)
        }));
    }
    assert_eq!(judged(&decisions, &here, ASKED), expected);
}

/// A missing anchor of a decision never accepted with nothing at its path,
/// a file anchor or a symbol anchor, names the change git's history shows
/// removed the file there, a commit or a change not committed, and no more
/// where it shows none; a symbol its file no longer defines is never asked
/// of the history. The same anchor of a decision ever accepted is stale,
/// as it was. None is asked of another worktree.
#[test]
fn an_unresolved_anchor_names_the_change_that_removed_its_file() {
    let here = facts(&[("src/lib.rs", LIB)], &[]);
    let decisions = [
        ("kept", decision(&["gone.rs"], StatusName::Accepted)),
        (
            "drafted",
            decision(
                &[
                    "gone.rs",
                    "src/lib.rs::close",
                    "never.rs",
                    "src/old.rs::open",
                    "src/lib.rs::open",
                ],
                StatusName::Proposed,
            ),
        ),
    ];
    let named: Vec<(&str, &Decision)> = decisions.iter().map(|(n, d)| (*n, d)).collect();
    let here = Here::of(&named, &here);
    let asked = Asked::new(&here, &named);
    let (gone, old) = (anchor("gone.rs"), anchor("src/old.rs::open"));
    let unaccepted: Vec<String> = asked.unaccepted().iter().map(ToString::to_string).collect();
    let stale: Vec<String> = asked.stale().iter().map(ToString::to_string).collect();
    let asked = asked.with_removed(BTreeMap::from([
        (&gone, Removed::Commit("c0ffee".to_owned())),
        (&old, Removed::NotCommitted),
    ]));

    let found: Vec<String> = findings(&named, &here, &asked)
        .iter()
        .map(ToString::to_string)
        .collect();

    assert_eq!(unaccepted, ["gone.rs", "never.rs", "src/old.rs::open"]);
    assert_eq!(stale, ["gone.rs"]);
    assert_eq!(
        found,
        [
            "anchor `gone.rs` of `kept` is stale: nothing is at its path",
            "anchor `gone.rs` of `drafted` is unresolved: nothing is at its path; commit `c0ffee` \
             removed the file there",
            "anchor `never.rs` of `drafted` is unresolved: nothing is at its path",
            "anchor `src/lib.rs::close` of `drafted` is unresolved: its file defines nothing its \
             symbol names",
            "anchor `src/old.rs::open` of `drafted` is unresolved: nothing is at its path; a change \
             not committed removed the file there",
        ]
    );
}

/// A stale symbol that writes a trait as a plain segment names the
/// spelling with the trait's segment, and an unverified one on a file no
/// resolver reads names the anchor on the header that declares it, each
/// after its cause and with no repair.
#[test]
fn a_stale_or_unverified_anchor_names_the_spelling_that_resolves() {
    let displayed = "pub struct Book;\nimpl std::fmt::Display for Book {\n    \
                     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { Ok(()) }\n}\n";
    let here = facts(
        &[("src/lib.rs", displayed), ("k/add.h", "void add(int n);\n")],
        &[("k/add.cu", Entry::Unindexed)],
    );
    let anchors = ["src/lib.rs::Display::fmt", "k/add.cu::add"];
    let decisions = [("kept", decision(&anchors, StatusName::Accepted))];

    assert_eq!(
        judged(&decisions, &here, ASKED),
        [
            "anchor `src/lib.rs::Display::fmt` of `kept` is stale: its file defines nothing its \
             symbol names; with its trait as a `<Trait>` segment after the type, it names \
             `Book::<Display>::fmt`",
            "anchor `k/add.cu::add` of `kept` is unverified: its symbol is on a kind of file no \
             resolver reads, so what it names is not verified; the anchor `k/add.h::add` names \
             its declaration in a header the index reads",
        ]
    );
}

/// With no other worktree or history read, an anchor that names nothing
/// here is unresolved, stale, pending and never written alike, its cause
/// kept, whatever its decision's status: only those tell them apart.
/// Ambiguous and weak need neither and are judged alike.
#[test]
fn with_git_not_asked_an_anchor_that_names_nothing_is_unresolved() {
    let here = facts(&[("src/lib.rs", &format!("{LIB}{SHELF}"))], &[]);
    let anchors = ["gone.rs", "src/lib.rs::close", "src/lib.rs::pages"];
    let decisions = [
        ("kept", decision(&anchors, StatusName::Accepted)),
        ("drafted", decision(&anchors, StatusName::Proposed)),
    ];
    let holder = Elsewhere {
        worktree: Worktree {
            path: "/w/feature".into(),
            branch: Some("feature".to_owned()),
        },
        facts: facts(&[("src/lib.rs", "pub fn close() {}\n")], &[]),
        fork: None,
    };

    let unasked = judged(&decisions, &here, None);

    assert_eq!(
        unasked,
        [
            "anchor `gone.rs` of `drafted` is unresolved: nothing is at its path in this tree",
            "anchor `src/lib.rs::close` of `drafted` is unresolved: its file defines nothing its symbol names in this tree",
            "anchor `gone.rs` of `kept` is unresolved: nothing is at its path in this tree",
            "anchor `src/lib.rs::close` of `kept` is unresolved: its file defines nothing its symbol names in this tree",
            "anchor `src/lib.rs::pages` of `drafted` is ambiguous: its symbol names definitions of 2 paths, `Book::pages` and `Shelf::pages`",
            "anchor `src/lib.rs::pages` of `kept` is ambiguous: its symbol names definitions of 2 paths, `Book::pages` and `Shelf::pages`",
        ]
    );
    let asked = judged(&decisions, &here, Some(vec![holder]));
    let kinds: Vec<&str> = asked
        .iter()
        .map(|line| line.split(": ").next().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "anchor `gone.rs` of `kept` is stale",
            "anchor `gone.rs` of `drafted` is unresolved",
            "anchor `src/lib.rs::close` of `drafted` is unresolved",
            "anchor `src/lib.rs::pages` of `drafted` is ambiguous",
            "anchor `src/lib.rs::pages` of `kept` is ambiguous",
            "anchor `src/lib.rs::close` of `kept` is pending",
        ]
    );
}

/// An anchor of a decision ever accepted that names nothing here and
/// names what another worktree holds is pending on the first such
/// worktree, a definition it names twice there and definitions of two
/// paths there included; one of a decision never accepted is unresolved,
/// wherever its code is.
#[test]
fn an_anchor_another_worktree_holds_is_pending_on_its_branch() {
    let here = facts(&[("src/lib.rs", LIB)], &[]);
    let tree = |path: &str, branch: Option<&str>, files: &[(&str, &str)]| Elsewhere {
        worktree: Worktree {
            path: path.into(),
            branch: branch.map(str::to_owned),
        },
        facts: facts(files, &[]),
        fork: None,
    };
    let elsewhere = [
        tree("/w/old", Some("old"), &[("src/lib.rs", LIB)]),
        tree(
            "/w/feature",
            Some("feature"),
            &[
                (
                    "src/lib.rs",
                    "pub fn close() {}\npub struct X;\nimpl X { fn twice(&self) {} }\nimpl X { fn twice(&self) {} }\nimpl X { fn run(&self) {} }\npub struct Y;\nimpl Y { fn run(&self) {} }\n",
                ),
                ("src/new.rs", ""),
            ],
        ),
        tree(
            "/w/detached",
            None,
            &[("src/lib.rs", "pub fn close() {}\npub fn late() {}\n")],
        ),
    ];
    let decisions = [
        (
            "accepted",
            decision(
                &[
                    "src/lib.rs::close",
                    "src/new.rs",
                    "src/lib.rs::twice",
                    "src/lib.rs::late",
                    "src/lib.rs::run",
                ],
                StatusName::Accepted,
            ),
        ),
        (
            "proposed",
            decision(
                &["src/lib.rs::late", "src/lib.rs::never"],
                StatusName::Proposed,
            ),
        ),
    ];

    let missing = "its file defines nothing its symbol names here";
    let unresolved = "its file defines nothing its symbol names";
    assert_eq!(
        judged(&decisions, &here, Some(elsewhere.into())),
        [
            format!("anchor `src/lib.rs::late` of `proposed` is unresolved: {unresolved}"),
            format!("anchor `src/lib.rs::never` of `proposed` is unresolved: {unresolved}"),
            format!("anchor `src/lib.rs::close` of `accepted` is pending: {missing}; it resolves in the worktree at /w/feature on branch `feature`"),
            format!("anchor `src/lib.rs::late` of `accepted` is pending: {missing}; it resolves in the worktree at /w/detached, whose HEAD is detached"),
            format!("anchor `src/lib.rs::run` of `accepted` is pending: {missing}; it resolves in the worktree at /w/feature on branch `feature`"),
            format!("anchor `src/lib.rs::twice` of `accepted` is pending: {missing}; it resolves in the worktree at /w/feature on branch `feature`"),
            "anchor `src/new.rs` of `accepted` is pending: nothing is at its path here; it resolves in the worktree at /w/feature on branch `feature`".to_owned(),
        ]
    );
}

/// Another worktree holds an anchor only when the commit its line forked
/// at did not: code the fork held is code the calling tree's line removed
/// since, which that worktree's older copy, edited elsewhere in the file,
/// brings back to nothing. Code the fork lacked is pending there.
#[test]
fn code_the_fork_held_is_stale_though_another_worktree_holds_it() {
    let here = facts(&[("src/lib.rs", "pub fn close() {}\n")], &[]);
    let there = Elsewhere {
        worktree: Worktree {
            path: "/w/fix".into(),
            branch: Some("fix".to_owned()),
        },
        facts: facts(
            &[(
                "src/lib.rs",
                "/// Reworded.\npub fn close() {}\npub fn gone() {}\npub fn fresh() {}\n",
            )],
            &[],
        ),
        fork: Some(facts(
            &[("src/lib.rs", "pub fn close() {}\npub fn gone() {}\n")],
            &[],
        )),
    };
    let decisions = [(
        "d",
        decision(
            &["src/lib.rs::gone", "src/lib.rs::fresh"],
            StatusName::Accepted,
        ),
    )];

    let kinds: Vec<String> = judged(&decisions, &here, Some(vec![there]))
        .iter()
        .map(|line| line.split(": ").next().unwrap().to_owned())
        .collect();

    assert_eq!(
        kinds,
        [
            "anchor `src/lib.rs::gone` of `d` is stale",
            "anchor `src/lib.rs::fresh` of `d` is pending",
        ]
    );
}

/// A symbol that names definitions of several paths is ambiguous with
/// their count and their spellings; one that names definitions of one path and more than one
/// kind, a field and its getter, is no finding: the index makes them one
/// place on purpose.
#[test]
fn several_paths_are_ambiguous_and_one_path_of_several_kinds_is_no_finding() {
    let here = facts(&[("src/lib.rs", &format!("{LIB}{SHELF}"))], &[]);
    let decisions = [(
        "d",
        decision(
            &[
                "src/lib.rs::pages",
                "src/lib.rs::Book::pages",
                "src/lib.rs::Book",
            ],
            StatusName::Accepted,
        ),
    )];

    assert_eq!(
        judged(&decisions, &here, ASKED),
        [
            "anchor `src/lib.rs::pages` of `d` is ambiguous: its symbol names definitions of 2 paths, `Book::pages` and `Shelf::pages`",
        ]
    );
}

/// A method named alone, which resolves through a suffix of its path.
const RUN_METHOD: &str = "pub struct R;\nimpl R { pub fn run() {} }\n";

/// A resolved symbol of one plain name that is not the whole path of what
/// it names is weak when [`WEAK_FILES`] or more walked files of its kind
/// hold a definition of it at any depth: a symbol that is the whole path
/// of a module-level item, a qualified symbol, a file anchor and a kind
/// that is no code never are.
#[test]
fn one_name_that_ten_files_of_its_kind_define_is_weak() {
    let mut files: Vec<(String, String)> = (0..WEAK_FILES - 1)
        .map(|n| {
            (
                format!("src/m{n}.rs"),
                "mod inner { struct S { run: u8 } }\npub fn top() {}\n".to_owned(),
            )
        })
        .collect();
    files.push(("src/lib.rs".to_owned(), RUN_METHOD.to_owned()));
    files.push(("src/top.rs".to_owned(), "pub fn top() {}\n".to_owned()));
    for n in 0..WEAK_FILES {
        files.push((format!("docs/d{n}.md"), "# run\n".to_owned()));
    }
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let here = facts(&borrowed, &[]);
    let decisions = [(
        "d",
        decision(
            &[
                "src/lib.rs::run",
                "src/top.rs::top",
                "src/m0.rs::S::run",
                "src/lib.rs",
                "docs/d0.md::run",
            ],
            StatusName::Accepted,
        ),
    )];

    assert_eq!(
        judged(&decisions, &here, ASKED),
        [format!(
            "anchor `src/lib.rs::run` of `d` is weak: its symbol is one name, defined in {WEAK_FILES} files of its kind"
        )]
    );
    let fewer: Vec<(&str, &str)> = borrowed
        .iter()
        .copied()
        .filter(|(path, _)| *path != "src/m1.rs")
        .collect();
    let below = facts(&fewer, &[]);
    assert_eq!(judged(&decisions, &below, ASKED), Vec::<String>::new());
}

/// The most severe kind first, then the decision, then the anchor; the
/// anchors [`Here::unresolved`] gives, those another worktree is asked
/// about, are those of decisions ever accepted alone.
#[test]
fn findings_sort_by_kind_then_decision_then_anchor() {
    let here = facts(&[("src/lib.rs", &format!("{LIB}{SHELF}"))], &[]);
    let decisions = [
        (
            "a",
            decision(&["src/lib.rs::pages", "z.rs", "y.rs"], StatusName::Proposed),
        ),
        (
            "b",
            decision(
                &["src/lib.rs::pages", "x.rs", "src/lib.rs::open"],
                StatusName::Accepted,
            ),
        ),
    ];

    let kinds: Vec<String> = judged(&decisions, &here, ASKED)
        .iter()
        .map(|line| line.split(": ").next().unwrap().to_owned())
        .collect();
    assert_eq!(
        kinds,
        [
            "anchor `x.rs` of `b` is stale",
            "anchor `y.rs` of `a` is unresolved",
            "anchor `z.rs` of `a` is unresolved",
            "anchor `src/lib.rs::pages` of `a` is ambiguous",
            "anchor `src/lib.rs::pages` of `b` is ambiguous",
        ]
    );
    let named: Vec<(&str, &Decision)> = decisions.iter().map(|(n, d)| (*n, d)).collect();
    let asked: Vec<String> = Here::of(&named, &here)
        .unresolved(&named)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(asked, ["x.rs"]);
}

/// `check` fails on a stale, a malformed and an ambiguous anchor and on a
/// proof that names no test, warns of a replaced, an unverified or a weak
/// one and notes a pending or an unresolved one.
#[test]
fn each_kind_has_its_severity() {
    let missing = || Missing(Resolution::FileMissing);
    let worktree = Worktree {
        path: "/w".into(),
        branch: None,
    };
    let not_test = NotTest {
        kind: DefinitionKind::Function,
        role: Role::Test,
    };
    let replaced = Replaced {
        now: "S::alpha".into(),
        repair: None,
    };
    let kinds: [Kind<Checked>; 9] = [
        Kind::Missing(
            missing(),
            Checked::Stale {
                repair: None,
                unrepaired: None,
            },
        ),
        Kind::Malformed(Broken(Resolution::SymbolOnDirectory)),
        Kind::NotTest(not_test),
        Kind::Ambiguous(Ambiguity::of(&["f", "m::f"])),
        Kind::Replaced(replaced),
        Kind::Unverified(Unread::File(Resolution::NoResolver(Declarations::none()))),
        Kind::Weak(10),
        Kind::Missing(missing(), Checked::Pending(worktree)),
        Kind::Missing(missing(), Checked::Unresolved(None)),
    ];
    let severities: Vec<Severity> = kinds.iter().map(Kind::severity).collect();
    assert_eq!(
        severities,
        [
            Severity::Error,
            Severity::Error,
            Severity::Error,
            Severity::Error,
            Severity::Warning,
            Severity::Warning,
            Severity::Warning,
            Severity::Note,
            Severity::Note
        ]
    );
}

/// The kinds `check` fails on, and unresolved, whatever its decision's
/// status, count as not resolving; a replaced, a pending, an unverified
/// and a weak anchor do not.
#[test]
fn a_kind_check_fails_on_or_unresolved_counts_as_not_resolving() {
    let not_resolving: Vec<KindName> = KindName::ALL
        .into_iter()
        .filter(|kind| kind.is_not_resolving())
        .collect();

    assert_eq!(
        not_resolving,
        [
            KindName::Stale,
            KindName::Unresolved,
            KindName::Malformed,
            KindName::NotTest,
            KindName::Ambiguous
        ]
    );
}

/// A test module beside a helper, and a function under a macro the index
/// does not expand.
const TESTED: &str = "#[cfg(test)]\nmod tests {\n    fn helper() {}\n    #[test]\n    fn holds() {}\n    \
                      #[rstest]\n    fn cases() {}\n}\n";

/// Production code: a function under an attribute the index does not
/// expand, and a test whose `cfg` twin outside the tests holds its path.
const PRODUCTION: &str = "#[tracing::instrument]\npub fn traced() {}\n#[cfg(test)]\n#[test]\n\
                          fn twin() {}\n#[cfg(not(test))]\nfn twin() {}\n";

/// C++ test code: a Qt Test slot, a test by a form the index does not
/// read, beside a googletest case, which it reads.
const QT_AND_GOOGLETEST: &str = "class TestQString : public QObject {\n    Q_OBJECT\nprivate slots:\n    void toUpper();\n};\nvoid TestQString::toUpper() {}\nTEST(Shelf, Opens) {}\n";

/// Test code where a test shares its path with a namesake that is no
/// callable, a module.
const NAMESAKES: &str =
    "#[cfg(test)]\nmod tests {\n    mod roundtrip {}\n    #[test]\n    fn roundtrip() {}\n}\n";

/// A decision anchored at `tests.rs::tests::helper`, `status`, whose proof
/// names `proof`, the test the owner accepted `accepted` when given.
fn proved(status: StatusName, proof: &str, accepted: Option<&str>) -> Decision {
    let mut proved = decision(&["tests.rs::tests::helper"], status);
    let (file, symbol) = proof.split_once("::").unwrap();
    proved.proof = Some(test_proof(file, symbol));
    if let Some(accepted) = accepted {
        let (file, symbol) = accepted.split_once("::").unwrap();
        proved.status = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: proved.choice.clone(),
                reason: proved.reason.clone(),
                alternatives: Vec::new(),
                via: None,
                proof: Some(test_proof(file, symbol)),
            }),
        };
    }
    proved
}

/// A test a proof names is judged as an anchor, then held to being a
/// test: a test is no finding, a helper of a test module is `not_test`
/// whatever the status, which an anchor naming it never is, and so is a
/// definition outside test code whatever its mark (under an attribute the
/// index does not expand, a `cfg` twin of a test, a Python function),
/// while in test code a namesake that is no callable (a module, a nested
/// function, a variable) leaves a test as its own mark judges it;
/// one not written is unresolved on a decision never accepted and stale on
/// one ever accepted; one the index cannot tell is unverified; and a
/// revision's own test is unresolved while the accepted one governs.
#[test]
fn a_test_a_proof_names_is_judged_as_an_anchor_and_held_to_being_a_test() {
    let here = facts(
        &[
            ("tests.rs", TESTED),
            ("test_a.py", "def test_opens(): pass\n"),
            ("app.py", "def helper(): pass\n"),
            ("src.rs", PRODUCTION),
            ("named.rs", NAMESAKES),
            (
                "a.test.ts",
                "describe(\"a\", () => { function opens() {} it(\"opens\", () => {}); });\n",
            ),
            ("test_b.py", "test_v2 = 1\ndef test_v2(): pass\n"),
            ("tests/qstring_test.cpp", QT_AND_GOOGLETEST),
            ("shelf.cpp", "void helper() {}\n"),
        ],
        &[],
    );
    let decisions = [
        (
            "held",
            proved(StatusName::Accepted, "tests.rs::tests::holds", None),
        ),
        (
            "helper",
            proved(StatusName::Proposed, "tests.rs::tests::helper", None),
        ),
        (
            "drafted",
            proved(StatusName::Proposed, "tests.rs::tests::later", None),
        ),
        (
            "stale",
            proved(StatusName::Accepted, "tests.rs::tests::later", None),
        ),
        (
            "cases",
            proved(StatusName::Accepted, "tests.rs::tests::cases", None),
        ),
        (
            "python",
            proved(StatusName::Accepted, "test_a.py::test_opens", None),
        ),
        ("app", proved(StatusName::Accepted, "app.py::helper", None)),
        (
            "traced",
            proved(StatusName::Accepted, "src.rs::traced", None),
        ),
        ("twin", proved(StatusName::Accepted, "src.rs::twin", None)),
        (
            "module",
            proved(StatusName::Accepted, "named.rs::tests::roundtrip", None),
        ),
        (
            "ts",
            proved(StatusName::Accepted, "a.test.ts::a::opens", None),
        ),
        (
            "pyvar",
            proved(StatusName::Accepted, "test_b.py::test_v2", None),
        ),
        (
            "qt",
            proved(
                StatusName::Accepted,
                "tests/qstring_test.cpp::TestQString::toUpper",
                None,
            ),
        ),
        (
            "gtest",
            proved(
                StatusName::Accepted,
                "tests/qstring_test.cpp::Shelf::Opens",
                None,
            ),
        ),
        (
            "cpp",
            proved(StatusName::Accepted, "shelf.cpp::helper", None),
        ),
        (
            "revised",
            proved(
                StatusName::Proposed,
                "tests.rs::tests::later",
                Some("tests.rs::tests::holds"),
            ),
        ),
    ];

    let found = judged(&decisions, &here, ASKED);

    assert_eq!(
        found,
        [
            "proof `tests.rs::tests::later` of `stale` is stale: its file defines nothing its \
             symbol names",
            "proof `tests.rs::tests::later` of `drafted` is unresolved: its file defines nothing \
             its symbol names",
            "proof `tests.rs::tests::later` of `revised` is unresolved: its file defines nothing \
             its symbol names",
            "proof `app.py::helper` of `app` is not_test: it names a function outside test code, \
             where no test lies",
            "proof `shelf.cpp::helper` of `cpp` is not_test: it names a function outside test \
             code, where no test lies",
            "proof `tests.rs::tests::helper` of `helper` is not_test: it names a function of \
             test code that is no test itself",
            "proof `src.rs::traced` of `traced` is not_test: it names a function outside test \
             code, where no test lies",
            "proof `src.rs::twin` of `twin` is not_test: it names a function outside test code, \
             where no test lies",
            "proof `tests.rs::tests::cases` of `cases` is unverified: it is under an attribute \
             the index does not expand, so whether it is a test is not verified",
            "proof `test_a.py::test_opens` of `python` is unverified: its language has forms of \
             a test the index does not read, so whether it is a test is not verified",
            "proof `test_b.py::test_v2` of `pyvar` is unverified: its language has forms of a \
             test the index does not read, so whether it is a test is not verified",
            "proof `tests/qstring_test.cpp::TestQString::toUpper` of `qt` is unverified: its \
             language has forms of a test the index does not read, so whether it is a test is \
             not verified",
        ]
    );
    let named: Vec<(&str, &Decision)> = decisions.iter().map(|(n, d)| (*n, d)).collect();
    let here = Here::of(&named, &here);
    let asked: Vec<String> = here
        .unresolved(&named)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(asked, ["tests.rs::tests::later"]);
}

/// A proposed revision of an accepted decision has all its anchors judged
/// as the accepted decision's, since the accepted text keeps none: one
/// that names nothing is stale on it, as on the accepted one, never
/// unresolved as on a decision never accepted.
#[test]
fn a_proposed_revision_has_its_anchors_judged_as_accepted() {
    use crate::store::AcceptedText;

    let here = facts(&[("src/lib.rs", LIB)], &[]);
    let mut revised = decision(&["src/lib.rs::close"], StatusName::Proposed);
    revised.status = Status::Proposed {
        accepted_text: Some(AcceptedText {
            choice: "The accepted choice".into(),
            reason: "The accepted reason".into(),
            alternatives: Vec::new(),
            via: None,
            proof: None,
        }),
    };

    assert_eq!(
        judged(&[("revised", revised)], &here, ASKED),
        [
            "anchor `src/lib.rs::close` of `revised` is stale: its file defines nothing its symbol names"
        ]
    );
}

/// An accept of a proposed text is refused while a test that text names
/// does not resolve: a revision's own test, kept from the accepted proof or
/// new, and a never accepted decision's; never the test of an accepted
/// proof that the revision replaces or drops, which the accept leaves.
#[test]
fn an_accept_is_refused_while_a_test_of_its_own_text_does_not_resolve() {
    let here = facts(&[("tests.rs", TESTED)], &[]);
    let mut dropped = proved(
        StatusName::Proposed,
        "tests.rs::tests::holds",
        Some("tests.rs::tests::gone"),
    );
    dropped.proof = None;
    let decisions = [
        (
            "replaced",
            proved(
                StatusName::Proposed,
                "tests.rs::tests::holds",
                Some("tests.rs::tests::gone"),
            ),
        ),
        ("dropped", dropped),
        (
            "kept",
            proved(
                StatusName::Proposed,
                "tests.rs::tests::gone",
                Some("tests.rs::tests::gone"),
            ),
        ),
        (
            "unwritten",
            proved(
                StatusName::Proposed,
                "tests.rs::tests::later",
                Some("tests.rs::tests::holds"),
            ),
        ),
        (
            "never",
            proved(StatusName::Proposed, "tests.rs::tests::later", None),
        ),
        (
            "written",
            proved(StatusName::Proposed, "tests.rs::tests::holds", None),
        ),
    ];
    let named: Vec<(&str, &Decision)> = decisions.iter().map(|(n, d)| (*n, d)).collect();

    let found = unresolved(&named, &Here::of(&named, &here));

    assert_eq!(
        found.into_iter().collect::<Vec<_>>(),
        ["kept", "never", "unwritten"]
    );
}

/// A file only an anchor brought into the facts, one the walk passed over,
/// is not counted: the count is the tree's whatever decisions are judged.
#[test]
fn a_file_no_walk_took_is_not_counted_for_weak() {
    let mut files: Vec<(String, String)> = (0..WEAK_FILES - 1)
        .map(|n| (format!("src/m{n}.rs"), "pub fn run() {}\n".to_owned()))
        .collect();
    files.push(("src/lib.rs".to_owned(), RUN_METHOD.to_owned()));
    let walked: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let hidden = Entry::File {
        kind: FileKind::Rust,
        lines: Some(1),
        index: crate::code::testing::index(FileKind::Rust, b"pub fn run() {}\n")
            .map_err(FileFault::Index),
    };
    let here = facts(&walked[1..], &[(".hidden/x.rs", hidden)]);
    let decisions = [(
        "d",
        decision(
            &["src/lib.rs::run", ".hidden/x.rs::run"],
            StatusName::Accepted,
        ),
    )];

    assert_eq!(judged(&decisions, &here, ASKED), Vec::<String>::new());
    let all = facts(&walked, &[]);
    let one = [("d", decision(&["src/lib.rs::run"], StatusName::Accepted))];
    assert_eq!(
        judged(&one, &all, ASKED),
        [format!(
            "anchor `src/lib.rs::run` of `d` is weak: its symbol is one name, defined in \
             {WEAK_FILES} files of its kind"
        )]
    );
}

/// The test a proof names is weak as an anchor is: one plain name that
/// ten test files define, so a reader cannot tell which test holds it.
#[test]
fn a_test_a_proof_names_by_one_name_ten_files_define_is_weak() {
    let test = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn holds() {}\n}\n";
    // `tests.rs`, which the decision is anchored in, defines it too.
    let mut files: Vec<(String, &str)> = (1..WEAK_FILES)
        .map(|n| (format!("tests/t{n}.rs"), test))
        .collect();
    files.push(("tests.rs".to_owned(), TESTED));
    let borrowed: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), *t)).collect();
    let here = facts(&borrowed, &[]);
    let decisions = [(
        "d",
        proved(StatusName::Accepted, "tests/t1.rs::holds", None),
    )];

    assert_eq!(
        judged(&decisions, &here, ASKED),
        [format!(
            "proof `tests/t1.rs::holds` of `d` is weak: its symbol is one name, defined in \
             {WEAK_FILES} files of its kind"
        )]
    );
}

/// The anchors git's history is asked about are those that resolve through
/// a path their symbol only ends, of any status: never one that names its
/// whole path, nor one that names nothing.
#[test]
fn only_an_anchor_that_resolves_through_a_path_it_ends_is_asked_whether_it_was_replaced() {
    let here = facts(&[("src/lib.rs", LIB)], &[]);
    let decisions = [
        (
            "a",
            decision(
                &["src/lib.rs::open", "src/lib.rs::gone"],
                StatusName::Accepted,
            ),
        ),
        (
            "b",
            decision(
                &["src/lib.rs::pages", "src/lib.rs::Book::pages"],
                StatusName::Proposed,
            ),
        ),
        ("c", decision(&["src/lib.rs::Book"], StatusName::Proposed)),
    ];
    let named: Vec<(&str, &Decision)> = decisions.iter().map(|(n, d)| (*n, d)).collect();

    let suffixed: Vec<String> = Here::of(&named, &here)
        .suffixed()
        .iter()
        .map(ToString::to_string)
        .collect();

    assert_eq!(suffixed, ["src/lib.rs::pages"]);
}

/// An anchor git's history shows replaced says what its symbol names now,
/// with that path whole as its repair where the whole path is an anchor
/// that names the same definitions: a path past the bound of a symbol has
/// no such spelling, so no repair.
#[test]
fn a_replaced_anchor_is_repaired_by_its_whole_path_where_that_names_it() {
    let module = "m".repeat(MAX_ANCHOR_SYMBOL_BYTES);
    let nested = format!("mod {module} {{\n    pub fn alpha() {{}}\n}}\n");
    let here = facts(&[("src/lib.rs", LIB), ("src/deep.rs", &nested)], &[]);
    let decisions = [(
        "d",
        decision(
            &["src/lib.rs::pages", "src/deep.rs::alpha"],
            StatusName::Accepted,
        ),
    )];
    let named: Vec<(&str, &Decision)> = decisions.iter().map(|(n, d)| (*n, d)).collect();
    let here = Here::of(&named, &here);
    let asked = Asked::new(&here, &named).with_replaced(here.suffixed());

    let lines: Vec<String> = findings(&named, &here, &asked)
        .iter()
        .map(ToString::to_string)
        .collect();

    let cause = "is replaced: a change of its file removed the definitions of its whole path, \
                 so its symbol now names";
    assert_eq!(
        lines,
        [
            format!("anchor `src/deep.rs::alpha` of `d` {cause} `{module}::alpha`, a path it ends"),
            format!(
                "anchor `src/lib.rs::pages` of `d` {cause} `Book::pages`, a path it ends; \
                 repair: `src/lib.rs::Book::pages`"
            ),
        ]
    );
}
