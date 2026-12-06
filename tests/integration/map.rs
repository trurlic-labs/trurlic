//! `trurlic map --json`: one level of the code tree, over a project built
//! for it whose every value below was derived by hand from its files and
//! decisions. A level and its refusals are JSON on stdout; the command
//! prints no other form.

use serde_json::Value;

use crate::golden::assert_golden;
use crate::harness::{Project, anchored, trurlic};

/// The largest source file the index reads, past which a file's bytes are
/// left unread.
const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;

/// A shared graph over a workspace of three crates: `app` at the root, a
/// `core` crate, and one whose manifest does not parse. `app` holds a
/// directory module, one-file modules, an inline module with a file below
/// it, a test-only module, a module whose file is not UTF-8, an import
/// that resolves to nothing, and a Python directory with a file past the
/// size the index reads. Seven decisions are anchored on them, one
/// outside the walk.
fn project() -> Project {
    let project = Project::shared();
    for (path, text) in [
        (
            "Cargo.toml",
            "[workspace]\n[package]\nname = \"app\"\n[dependencies]\n\
             core = { path = \"crates/core\" }\n[dev-dependencies]\nfar = { path = \"../far\" }\n",
        ),
        (
            "src/lib.rs",
            "//! The app.\npub mod store;\nmod util;\nmod broken;\nmod inline {\n    mod deep;\n}\n\
             #[cfg(test)]\nmod tests;\n",
        ),
        (
            "src/store/mod.rs",
            "//! Where things are kept.\npub mod disk;\npub fn keep() {}\n",
        ),
        (
            "src/store/disk.rs",
            "use crate::util::helper;\npub fn write() {\n    helper();\n}\nfn lost() {\n    \
             crate::missing::thing();\n}\n",
        ),
        ("src/util.rs", "//! Small helpers.\npub fn helper() {}\n"),
        (
            "src/inline/deep.rs",
            "pub fn deep() {\n    crate::store::keep();\n}\n",
        ),
        (
            "src/tests.rs",
            "use crate::store::keep;\n#[test]\nfn kept() {\n    keep();\n}\n",
        ),
        ("tools/check.py", "def main():\n    pass\n"),
        ("crates/core/Cargo.toml", "[package]\nname = \"core\"\n"),
        (
            "crates/core/src/lib.rs",
            "//! The core.\npub fn core() {}\n",
        ),
        ("crates/old/Cargo.toml", "[package\n"),
    ] {
        project.source(path, text);
    }
    let broken = project.path().join("src/broken.rs");
    std::fs::write(broken, b"pub fn x() {}\n\xff\n").unwrap();
    let huge = project.path().join("tools/huge.py");
    std::fs::write(huge, vec![b'#'; MAX_SOURCE_BYTES + 1]).unwrap();
    for (name, anchors, status) in [
        (
            "keep-store",
            &["src/store/mod.rs::keep", "src/store/disk.rs"][..],
            "accepted",
        ),
        ("help-util", &["src/util.rs::helper"], "proposed"),
        ("check-tools", &["tools"], "proposed"),
        (
            "share-core",
            &["crates/core/src/lib.rs::core", "src/util.rs"],
            "accepted",
        ),
        ("write-disk", &["src/store/disk.rs::nothing"], "accepted"),
        ("outside", &["README.md"], "accepted"),
        ("all-of-src", &["src"], "proposed"),
    ] {
        anchored(&project, name, anchors, status);
    }
    project
}

/// `trurlic map --json` with `args` after it, its JSON.
fn map(project: &Project, args: &[&str]) -> Value {
    let output = trurlic(project.path())
        .args(["map", "--json"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The decisions of `level`'s holder, all and proposed, then those that
/// ask first, those revised and those that do not resolve, with what the
/// holder is; then each child, one a line: its address and kind, its
/// lines and unread files, its definitions, non-test ones and unindexed
/// files, its decisions, its unresolved imports and the files whose
/// imports are unread, what else it is, and its edges.
fn spelled(level: &Value) -> Vec<String> {
    let counts = |counts: &Value| {
        format!(
            "{}/{} !{} M{} ?{}",
            counts["total"],
            counts["proposed"],
            counts["asks_first"],
            counts["revised"],
            counts["decisions_not_resolving"]
        )
    };
    let holder = format!("holder {} {}", counts(&level["decisions"]), level["holder"]);
    let children = level["children"].as_array().unwrap().iter().map(|child| {
        let (lines, definitions) = (&child["lines"], &child["definitions"]);
        let imports = &child["imports"];
        let mut roles = child.as_object().unwrap().clone();
        for key in [
            "address",
            "lines",
            "definitions",
            "decisions",
            "imports",
            "edges",
        ] {
            roles.remove(key);
        }
        let sums = match child.get("lines") {
            None => "no walked file".to_owned(),
            Some(_) => format!(
                "lines {}+{} definitions {}/{}+{} imports {}+{}",
                lines["counted"],
                lines["unread_files"],
                definitions["all"],
                definitions["non_test"],
                definitions["unindexed_files"],
                imports["unresolved"],
                imports["unread_files"],
            ),
        };
        format!(
            "{}: {sums} decisions {} {} {}",
            child["address"].as_str().unwrap(),
            counts(&child["decisions"]),
            Value::Object(roles),
            child["edges"],
        )
    });
    std::iter::once(holder).chain(children).collect()
}

/// The code root's level, which the golden holds too, as a reader checks
/// it by hand: the crates' directories with no crate hop, a `src` that
/// holds a target's root and is no module, the imports unread of the
/// file not UTF-8 and of the two Python files, the missing README an
/// anchor names with no sums, and the dependency of `app` on `core` drawn
/// from its manifest to the directory that holds `core`.
#[test]
fn a_level_holds_the_hand_checked_sums_decisions_roles_and_edges() {
    let project = project();

    let top = map(&project, &[]);

    assert_eq!(
        spelled(&top),
        [
            "holder 7/3 !3 M0 ?2 {\"crate\":{\"dependencies\":{\"build\":[],\"dev\":[{\"endpoint\":\
             \"unwalked\",\"value\":\"../far\"}],\"normal\":[{\"endpoint\":\"crate\",\"value\":\
             \"crates/core\"}]},\"name\":\"app\",\"standing\":\"member\"},\"kind\":\"directory\"}",
            "crates: lines 5+0 definitions 3/3+1 imports 0+0 decisions 1/0 !0 M0 ?0 \
             {\"kind\":\"directory\"} {\"outside\":[],\"siblings\":[]}",
            "src: lines 31+0 definitions 13/11+1 imports 1+1 decisions 5/2 !2 M0 ?1 \
             {\"kind\":\"directory\"} {\"outside\":[],\"siblings\":[]}",
            "tools: lines 2+1 definitions 1/1+1 imports 0+2 decisions 1/1 !1 M0 ?0 \
             {\"kind\":\"directory\"} {\"outside\":[],\"siblings\":[]}",
            "Cargo.toml: lines 7+0 definitions 9/9+0 imports 0+0 decisions 0/0 !0 M0 ?0 \
             {\"kind\":\"file\"} {\"outside\":[],\"siblings\":[{\
             \"dependencies\":{\"build\":0,\"dev\":0,\"normal\":1},\"to\":\"crates\"}]}",
            "README.md: no walked file decisions 1/0 !0 M0 ?1 \
             {\"kind\":\"missing\"} {\"outside\":[],\"siblings\":[]}",
        ]
    );
}

#[test]
fn a_page_starts_at_the_child_from_names() {
    let project = project();

    let tools = map(&project, &["tools", "--from", "tools/huge.py"]);

    assert_eq!(tools["total"], 2);
    let children = tools["children"].as_array().unwrap();
    let listed: Vec<&str> = children
        .iter()
        .map(|child| child["address"].as_str().unwrap())
        .collect();
    assert_eq!(listed, ["tools/huge.py"]);
    assert_eq!(tools.get("next"), None);
}

#[test]
fn three_levels_match_golden() {
    let project = project();
    let levels = [
        map(&project, &[]),
        map(&project, &["src"]),
        map(&project, &["crates/core"]),
    ];

    let rendered = serde_json::to_string_pretty(&levels).unwrap() + "\n";

    assert_golden("map_levels.json", &rendered);
}

/// `outside` names a file that is not there: a missing node of the code
/// root, where it is listed like any other, its anchor not resolving.
#[test]
fn the_decisions_of_a_node_are_each_listed_once_with_the_children_it_lies_in() {
    let project = project();

    let listed = map(&project, &["--decisions"]);

    let decisions = listed["decisions"].as_array().unwrap().iter();
    let spelled: Vec<String> = decisions
        .map(|decision| {
            format!(
                "{} {} ?{} {}",
                decision["decision"].as_str().unwrap(),
                decision["status"].as_str().unwrap(),
                decision["anchors_not_resolving"],
                decision["children"]
            )
        })
        .collect();
    assert_eq!(listed["total"], 7);
    assert_eq!(
        spelled,
        [
            "all-of-src proposed ?0 [\"src\"]",
            "check-tools proposed ?0 [\"tools\"]",
            "help-util proposed ?0 [\"src\"]",
            "keep-store accepted ?0 [\"src\"]",
            "outside accepted ?1 [\"README.md\"]",
            "share-core accepted ?0 [\"crates\",\"src\"]",
            "write-disk accepted ?1 [\"src\"]",
        ]
    );
}

/// The walk takes no Markdown file, so the facts a level judges anchors
/// by hold the files the anchors name besides the walk's, and the level
/// lists the one an anchor names.
#[test]
fn an_anchor_on_a_file_the_walk_does_not_take_resolves_in_a_level_and_is_a_node() {
    let project = Project::init();
    project.source("Cargo.toml", "[package]\nname = \"app\"\n");
    project.source("src/lib.rs", "pub fn run() {}\n");
    project.source("docs/notes.md", "# Notes\n");
    anchored(
        &project,
        "notes",
        &["docs/notes.md", "src/lib.rs"],
        "accepted",
    );

    let level = map(&project, &["docs"]);

    assert_eq!(level["decisions"]["decisions_not_resolving"], 0, "{level}");
    assert_eq!(level["children"][0]["address"], "docs/notes.md");
    assert_eq!(level["children"][0]["kind"], "file");
}

/// The walk passes over a directory git ignores, so no file of it but the
/// one an anchor names is a child of its level or holds a definition a
/// search finds. That file is read, as an anchored file the walk does not
/// take, so the anchors on it and on a symbol it defines resolve, `check`
/// passes, and a search finds its definition.
#[test]
fn a_directory_git_ignores_is_unread_but_for_the_file_an_anchor_names() {
    let project = Project::init();
    project.source(".gitignore", "dist/\n");
    project.source("dist/bundle.js", "export function start() {}\n");
    project.source("dist/chunk.js", "export function start_chunk() {}\n");
    let anchors = ["dist/bundle.js", "dist/bundle.js::start"];
    anchored(&project, "bundle", &anchors, "accepted");

    let found = map(&project, &["--search", "start"]);
    let level = map(&project, &["dist"]);
    project.run_ok(&["check"]);

    let children = level["children"].as_array().unwrap().iter();
    let children: Vec<&Value> = children.map(|child| &child["address"]).collect();
    let hits = found["hits"].as_array().unwrap().iter();
    let hits: Vec<&Value> = hits.map(|hit| &hit["definition"]["file"]).collect();
    assert_eq!(hits, ["dist/bundle.js"], "{found}");
    assert_eq!(children, ["dist/bundle.js"], "{level}");
    assert_eq!(level["decisions"]["decisions_not_resolving"], 0, "{level}");
}

/// A directory of CUDA kernels: a `.cu` file, of a kind no resolver
/// reads, beside the header that declares its function, which the C++
/// resolver reads; and a Python script, a language whose imports the
/// index does not read.
fn kernels() -> Project {
    let project = Project::init();
    project.source("kernels/add.h", "int add(int a, int b);\n");
    project.source(
        "kernels/add.cu",
        "__global__ void add_kernel(int* x) {\n    x[0] = 1;\n}\nint add(int a, int b) {\n    \
         return a + b;\n}\n",
    );
    project.source("tools/run.py", "import os\nfrom kernels import add\n");
    project
}

/// The kernel's lines are not read, so its directory counts the header's
/// line alone and the kernel as a file whose lines are unknown.
#[test]
fn a_file_no_resolver_reads_is_an_unread_file_of_its_directory() {
    let project = kernels();

    let level = map(&project, &[]);

    let kernels = &level["children"][0];
    assert_eq!(kernels["address"], "kernels", "{level}");
    let lines = serde_json::json!({ "counted": 1, "unread_files": 1 });
    assert_eq!(kernels["lines"], lines, "{level}");
}

#[test]
fn a_file_no_resolver_reads_is_a_node_a_search_finds_and_its_frame_says_not_read() {
    let project = kernels();

    let found = map(&project, &["--search", "add.cu"]);
    let frame = map(&project, &["--frame", "kernels/add.cu"]);

    let hit =
        serde_json::json!({ "address": "kernels/add.cu", "kind": "file", "match": "exact_name" });
    assert_eq!(found["hits"], serde_json::json!([hit]), "{found}");
    assert_eq!(frame["index_state"], "not_read", "{frame}");
}

/// The script's imports are not read: its level counts the file whose
/// imports are unread beside no unresolved import, and its frame lists
/// none, as no number of them is known.
#[test]
fn a_file_whose_imports_are_unread_says_so_on_its_level_and_its_frame() {
    let project = kernels();

    let level = map(&project, &["tools"]);
    let frame = map(&project, &["--frame", "tools/run.py"]);

    let script = &level["children"][0];
    let imports = serde_json::json!({ "unresolved": 0, "unread_files": 1 });
    assert_eq!(script["imports"], imports, "{level}");
    assert_eq!(frame.get("unresolved_imports"), None, "{frame}");
}

/// A Python file has no module path, as no file of a language without
/// modules has: `place` is a Rust file's.
#[test]
fn a_file_of_another_language_than_rust_has_no_place() {
    let project = kernels();

    let level = map(&project, &["tools"]);

    assert_eq!(level["children"][0].get("place"), None, "{level}");
}

/// A TOML file under a hidden directory, which the walk passes over, that
/// the anchor on its key brings to the TOML resolver, and a
/// `pyproject.toml` the walk takes and no anchor names.
fn configured() -> Project {
    let project = Project::init();
    project.source(".config/tool.toml", "[tool.ruff]\nline-length = 100\n");
    project.source("pyproject.toml", "[project]\nname = \"app\"\n");
    let anchor = ".config/tool.toml::tool::ruff::line-length";
    anchored(&project, "ruff-width", &[anchor], "proposed");
    project
}

/// The anchor's key lies on line 2, which its range covers.
#[test]
fn a_data_file_an_anchor_reads_has_its_frame_with_lines_keys_and_ranges() {
    let project = configured();

    let frame = map(&project, &["--frame", ".config/tool.toml"]);

    assert_eq!(frame["index_state"], "indexed", "{frame}");
    let paths = frame["definitions"].as_array().unwrap().iter();
    let paths: Vec<&Value> = paths.map(|definition| &definition["path"]).collect();
    let key = serde_json::json!(["tool", "ruff", "line-length"]);
    assert!(paths.contains(&&key), "{frame}");
    let ranges = frame["ranges"].as_array().unwrap().iter().map(|range| {
        let lines = format!("{}-{}", range["first_line"], range["last_line"]);
        format!("{lines} {:?}", decided(&range["decisions"]))
    });
    let ranges: Vec<String> = ranges.collect();
    assert_eq!(
        ranges,
        ["1-1 []", "2-2 [\"ruff-width proposed\"]"],
        "{frame}"
    );
}

#[test]
fn a_search_finds_the_keys_of_a_data_file_an_anchor_reads() {
    let project = configured();

    let found = map(&project, &["--search", "line-length"]);

    let hit = serde_json::json!({
        "definition": {
            "file": ".config/tool.toml",
            "first_line": 2,
            "kind": "key",
            "last_line": 2,
            "path": ["tool", "ruff", "line-length"],
        },
        "kind": "definition",
        "match": "exact_name",
    });
    assert_eq!(found["hits"], serde_json::json!([hit]), "{found}");
}

/// No anchor names `pyproject.toml`, so it is not read: its frame says
/// why, and a search finds it by its path alone.
#[test]
fn a_data_file_no_anchor_names_is_framed_as_not_read_saying_an_anchor_reads_it() {
    let project = configured();

    let frame = map(&project, &["--frame", "pyproject.toml"]);

    assert_eq!(frame["index_state"], "not_read", "{frame}");
    let cause = "is data or prose, which is read only where an anchor names it";
    assert_eq!(frame["cause"], cause, "{frame}");
}

/// From a subdirectory a node and a frame are read from it, `.` naming
/// the subdirectory, as their paths from the code root are read from the
/// root.
#[test]
fn a_node_and_a_frame_from_a_subdirectory_are_read_from_it() {
    let project = project();
    let subdirectory = project.path().join("src/store");

    for (from_root, from_store) in [
        (&["src/store"][..], &["."][..]),
        (&["src/store", "--decisions"], &[".", "--decisions"]),
        (&["--frame", "src/store/disk.rs"], &["--frame", "disk.rs"]),
    ] {
        let expected = map(&project, from_root);

        let output = trurlic(&subdirectory)
            .args(["map", "--json"])
            .args(from_store)
            .output()
            .unwrap();

        assert!(output.status.success(), "{output:?}");
        let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(printed, expected, "{from_store:?}");
    }
}

/// Decisions are anchored on this file: its frame lists them, and the
/// refusal names it.
#[test]
fn the_decisions_of_a_file_address_are_refused_naming_its_frame() {
    let project = project();

    let output = trurlic(project.path())
        .args(["map", "--json", "src/util.rs", "--decisions"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    let refusal: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(refusal["error"]["field"], "node");
    let message = refusal["error"]["message"].as_str().unwrap();
    assert!(message.contains("--frame src/util.rs"), "{message}");
}

#[test]
fn the_decisions_of_two_nodes_match_golden() {
    let project = project();
    let lists = [
        map(&project, &["--decisions"]),
        map(&project, &["src", "--decisions"]),
    ];

    let rendered = serde_json::to_string_pretty(&lists).unwrap() + "\n";

    assert_golden("map_decisions.json", &rendered);
}

/// A node is a path from the working directory: `./src`, `src/` and
/// `src/../src` are `src`. The old kinds of address and a path to no node
/// name no node, a path outside the code root is refused naming the root,
/// and a `from` that is no child names no child.
#[test]
fn an_address_of_no_node_or_no_child_is_refused_as_json_naming_it() {
    let project = project();
    for spelling in ["./src", "src/", "src//store/..", "src/../src"] {
        assert_eq!(
            map(&project, &[spelling]),
            map(&project, &["src"]),
            "{spelling}"
        );
    }
    let no_nodes = [
        "crate:.",
        "file:src/lib.rs",
        "directory:tools",
        "module:store@src",
        "outside_crates",
        "src/gone",
    ];
    let nodes = no_nodes.map(|address| (vec![address], "node", format!("`{address}`")));
    let outside = (vec!["/src"], "node", "outside the code root".to_owned());
    let from = (
        vec!["src", "--from", "src/gone.rs"],
        "from",
        "`src/gone.rs`".to_owned(),
    );
    for (args, field, named) in nodes.into_iter().chain([outside, from]) {
        let output = trurlic(project.path())
            .args(["map", "--json"])
            .args(&args)
            .output()
            .unwrap();

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let refusal: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(refusal["error"]["kind"], "invalid_argument");
        assert_eq!(refusal["error"]["field"], field);
        let message = refusal["error"]["message"].as_str().unwrap();
        assert!(message.contains(&named), "{message}");
    }
    assert_eq!(map(&project, &["."]), map(&project, &[]));
}

#[test]
fn map_without_json_is_a_usage_error_naming_json() {
    let project = project();

    let output = trurlic(project.path()).arg("map").output().unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("--json"), "{stderr}");
}

/// A shared graph over one crate whose `src/shapes.rs` holds a struct with
/// a field, inherent impls of it and of a second struct, cfg twins and a
/// test, and whose `src/other.rs` holds a trait impl and an inherent impl
/// of the first struct and a second struct of the second's name. Ten
/// decisions are anchored on the first file: on the file, on its
/// directory, on the struct, on its field, two on one method, on the
/// twins, on a symbol it does not define and on one it defines at two
/// paths, and one on both the file and a method; another on the second
/// file.
fn shapes() -> Project {
    let project = Project::shared();
    for (path, text) in [
        ("Cargo.toml", "[package]\nname = \"shapes\"\n"),
        ("src/lib.rs", "mod shapes;\nmod other;\n"),
        (
            "src/shapes.rs",
            "//! Shapes.\npub struct Square {\n    pub side: u32,\n}\n\nimpl Square {\n    \
             pub fn area(&self) -> u32 {\n        self.side * self.side\n    }\n}\n\n\
             pub struct Circle;\n\nimpl Circle {\n    pub fn area(&self) -> u32 {\n        3\n    \
             }\n}\n\n#[cfg(unix)]\npub fn twin() {}\n#[cfg(not(unix))]\npub fn twin() {}\n\n\
             #[test]\nfn checks() {}\n",
        ),
        (
            "src/other.rs",
            "use crate::shapes::Square;\n\nimpl std::fmt::Display for Square {\n    fn fmt(&self, \
             f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {\n        write!(f, \
             \"square\")\n    }\n}\n\nimpl Square {\n    pub fn more(&self) {}\n\n    pub fn \
             most(&self) {}\n}\n\npub struct Circle;\n\nimpl Circle {\n    pub fn square(&self) \
             {}\n}\n\npub fn squared() {}\n\npub fn square_root_of_a_number() {}\n",
        ),
    ] {
        project.source(path, text);
    }
    for (name, anchors, status) in [
        ("a-on-file", &["src/shapes.rs"][..], "accepted"),
        ("b-square", &["src/shapes.rs::Square"], "accepted"),
        ("c-side", &["src/shapes.rs::Square::side"], "proposed"),
        ("d-area-one", &["src/shapes.rs::Square::area"], "accepted"),
        ("e-area-two", &["src/shapes.rs::Square::area"], "proposed"),
        ("f-twin", &["src/shapes.rs::twin"], "accepted"),
        ("g-missing", &["src/shapes.rs::missing"], "proposed"),
        ("h-ambiguous", &["src/shapes.rs::area"], "accepted"),
        ("i-src", &["src"], "proposed"),
        ("j-other", &["src/other.rs::squared"], "accepted"),
        (
            "k-both",
            &["src/shapes.rs", "src/shapes.rs::Square::area"],
            "accepted",
        ),
    ] {
        anchored(&project, name, anchors, status);
    }
    project
}

/// Each item of `items`, a list of decisions, as `name status`.
fn decided(items: &Value) -> Vec<String> {
    let items = items.as_array().unwrap().iter();
    let spelled = items.map(|item| {
        let (name, status) = (&item["decision"], &item["status"]);
        format!("{} {}", name.as_str().unwrap(), status.as_str().unwrap())
    });
    spelled.collect()
}

/// The ranges of `src/shapes.rs`, derived by hand: the struct covers lines
/// 2 to 4 and its field line 3, so the field's line splits the struct's
/// range; the two decisions on `Square::area` cover its lines 7 to 9
/// together; the twins' spans, 20 to 21 and 22 to 23, are one set's, so
/// they are one range. Lines no span covers are ranges of no decision. The
/// file and directory anchors are on the file, apart, a decision with one
/// of them in no range whatever its symbol covers. The missing symbol of a
/// decision never accepted is unresolved, and the ambiguous one covers
/// nothing.
#[test]
fn a_frame_cuts_its_lines_where_the_spans_of_its_anchors_start_and_end() {
    let project = shapes();

    let frame = map(&project, &["--frame", "src/shapes.rs"]);

    let ranges = frame["ranges"].as_array().unwrap().iter().map(|range| {
        let lines = format!("{}-{}", range["first_line"], range["last_line"]);
        format!("{lines} {:?}", decided(&range["decisions"]))
    });
    assert_eq!(
        ranges.collect::<Vec<String>>(),
        [
            "1-1 []",
            "2-2 [\"b-square accepted\"]",
            "3-3 [\"b-square accepted\", \"c-side proposed\"]",
            "4-4 [\"b-square accepted\"]",
            "5-6 []",
            "7-9 [\"d-area-one accepted\", \"e-area-two proposed\"]",
            "10-19 []",
            "20-23 [\"f-twin accepted\"]",
            "24-26 []",
        ]
    );
    assert_eq!(frame["line_count"], 26);
    assert_eq!(
        decided(&frame["on_file"]),
        ["a-on-file accepted", "i-src proposed", "k-both accepted"]
    );
    let unspanned = frame["unspanned_anchors"].as_array().unwrap().iter();
    let unspanned = unspanned.map(|anchor| {
        let decision = anchor["decision"].as_str().unwrap();
        let kind = anchor["finding"]["kind"].as_str().unwrap();
        format!("{decision} {} {kind}", anchor["anchor"].as_str().unwrap())
    });
    assert_eq!(
        unspanned.collect::<Vec<String>>(),
        [
            "g-missing src/shapes.rs::missing unresolved",
            "h-ambiguous src/shapes.rs::area ambiguous"
        ]
    );
}

/// The impls of `Square` that `src/other.rs` holds: its `Display` impl,
/// lines 3 to 7, and an inherent impl whose members run from line 10 to
/// line 12; `Circle` is a struct of both files, so its impls are no one's.
#[test]
fn a_type_lists_the_impls_of_its_name_in_other_files_unless_another_type_has_it() {
    let project = shapes();

    let frame = map(&project, &["--frame", "src/shapes.rs"]);

    let definitions = frame["definitions"].as_array().unwrap().iter();
    let types = definitions
        .filter(|definition| definition["kind"] == "struct")
        .map(|definition| format!("{} {}", definition["path"], definition["impls"]));
    assert_eq!(
        types.collect::<Vec<String>>(),
        [
            "[\"Square\"] {\"elsewhere\":[{\"file\":\"src/other.rs\",\"first_line\":3,\
             \"last_line\":7,\"path\":[\"Square\",\"<Display>\"]},{\"file\":\
             \"src/other.rs\",\"first_line\":10,\"last_line\":12,\"path\":[\"Square\"]}],\
             \"types_named\":1}",
            "[\"Circle\"] {\"types_named\":2}",
        ]
    );
}

/// The hits of `square`, ranked by hand: the two names that are the query
/// in any case, `Square` before `Circle::square` by its shorter path; the
/// two names it starts, the longer `square_root_of_a_number` still before
/// every path it is a substring of; those, the shorter first, the four of
/// 12 bytes by their bytes.
#[test]
fn a_search_ranks_an_exact_name_then_a_prefix_then_a_substring_the_shorter_path_first() {
    let project = shapes();

    let found = map(&project, &["--search", "square"]);

    let hits = found["hits"].as_array().unwrap().iter().map(|hit| {
        let definition = &hit["definition"];
        let (matched, file) = (hit["match"].as_str().unwrap(), &definition["file"]);
        let lines = &definition["first_line"];
        format!(
            "{matched} {} {} {lines}",
            file.as_str().unwrap(),
            definition["path"]
        )
    });
    assert_eq!(
        hits.collect::<Vec<String>>(),
        [
            "exact_name src/shapes.rs [\"Square\"] 2",
            "exact_name src/other.rs [\"Circle\",\"square\"] 18",
            "name_prefix src/other.rs [\"squared\"] 21",
            "name_prefix src/other.rs [\"square_root_of_a_number\"] 23",
            "path_substring src/shapes.rs [\"Square\",\"area\"] 7",
            "path_substring src/other.rs [\"Square\",\"more\"] 10",
            "path_substring src/other.rs [\"Square\",\"most\"] 12",
            "path_substring src/shapes.rs [\"Square\",\"side\"] 3",
            "path_substring src/other.rs [\"Square\",\"<Display>\"] 3",
            "path_substring src/other.rs [\"Square\",\"<Display>\",\"fmt\"] 4",
        ]
    );
    assert_eq!(found["total"], 10);
}

#[test]
fn a_frame_and_a_search_match_golden() {
    let project = shapes();
    let units = [
        map(&project, &["--frame", "src/other.rs"]),
        map(&project, &["--search", "CIRCLE"]),
    ];

    let rendered = serde_json::to_string_pretty(&units).unwrap() + "\n";

    assert_golden("map_frame_and_search.json", &rendered);
}

/// The fixture's file that is not UTF-8 was read, so its line count is
/// known and one range spans its lines; it lists no definition.
#[test]
fn a_frame_of_a_file_the_index_refuses_says_why_and_lists_no_definition() {
    let project = project();

    let frame = map(&project, &["--frame", "src/broken.rs"]);

    let spelled = format!(
        "{} {} lines {} ranges {} definitions {}",
        frame["address"].as_str().unwrap(),
        frame["index_state"].as_str().unwrap(),
        frame["line_count"],
        frame["ranges"],
        frame["definitions"],
    );
    assert_eq!(
        spelled,
        "src/broken.rs not_utf8 lines 2 ranges [{\"decisions\":[],\"first_line\":1,\
         \"last_line\":2}] definitions []"
    );
    assert!(frame["cause"].is_string());
}

#[test]
fn a_frame_of_no_file_a_position_past_the_end_and_a_query_out_of_bounds_are_refused_as_json() {
    let project = shapes();
    let long = "a".repeat(257);
    for (args, field, named) in [
        (&["--frame", "."][..], "file", "`.`"),
        (
            &["--frame", "src"],
            "file",
            "`src` is no file node of the code tree",
        ),
        (
            &["--frame", "file:src/shapes.rs"],
            "file",
            "`file:src/shapes.rs`",
        ),
        (
            &["--frame", "src/shapes.rs", "--from-position", "999"],
            "from_position",
            "999",
        ),
        (&["--search", ""], "query", "is empty"),
        (&["--search", long.as_str()], "query", "257 bytes"),
    ] {
        let output = trurlic(project.path())
            .args(["map", "--json"])
            .args(args)
            .output()
            .unwrap();

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let refusal: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(refusal["error"]["kind"], "invalid_argument", "{args:?}");
        assert_eq!(refusal["error"]["field"], field, "{args:?}");
        let message = refusal["error"]["message"].as_str().unwrap();
        assert!(message.contains(named), "{message}");
    }
}

#[test]
fn two_units_or_a_start_of_another_unit_s_kind_is_a_usage_error() {
    let project = shapes();
    for (args, flag) in [
        (&[".", "--frame", "src/shapes.rs"][..], "--frame"),
        (&["--frame", "src/shapes.rs", "--search", "x"], "--search"),
        (
            &["--frame", "src/shapes.rs", "--from", "src/lib.rs"],
            "--from <ADDRESS>",
        ),
        (&["crate:.", "--from-position", "1"], "--frame"),
        (&["--decisions", "--frame", "src/shapes.rs"], "--frame"),
        (&["--decisions", "--from", "crate:."], "--from <ADDRESS>"),
        (
            &["--search", "x", "--from-position", "next"],
            "--from-position",
        ),
    ] {
        let output = trurlic(project.path())
            .args(["map", "--json"])
            .args(args)
            .output()
            .unwrap();

        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(flag), "{stderr}");
    }
}

/// A crate whose `ui` names `Thing` through the facade `api`, which
/// re-exports it from `store`, beside a script of a language whose
/// imports the index does not read. One accepted rule lets `ui` name
/// `store` alone, so its line 1 names a node the rule forbids; another
/// judges the scripts, whose names no index tells.
fn ruled() -> Project {
    let project = Project::init();
    for (path, text) in [
        ("Cargo.toml", "[package]\nname = \"app\"\n"),
        ("src/lib.rs", "mod api;\nmod store;\nmod ui;\n"),
        ("src/api.rs", "pub use crate::store::Thing;\n"),
        ("src/store.rs", "pub struct Thing;\n"),
        (
            "src/ui.rs",
            "use crate::api::Thing;\npub fn show(_: Thing) {}\n",
        ),
        ("scripts/tool.py", "import os\n"),
    ] {
        project.source(path, text);
    }
    for (name, anchor, rule) in [
        (
            "ui-names-the-store",
            "src/ui.rs",
            r#"nodes = ["src/ui.rs"], names_only = ["src/store.rs"]"#,
        ),
        ("scripts-name-nothing", "scripts", r#"nodes = ["scripts"]"#),
    ] {
        let extra =
            format!("anchors = [{{ file = \"{anchor}\" }}]\nproof = {{ rule = {{ {rule} }} }}\n");
        let text = crate::harness::decision("project", &format!("Rule {name}"), &extra);
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    project
}

/// The import of `ui` resolves to `store`, which the rule allows, and
/// names `api`, which it forbids. The forbidden name counts on the edge
/// from `ui` to `api`, where no resolved import runs; the edge to `store`
/// carries the import alone.
#[test]
fn a_forbidden_name_counts_on_the_edge_to_the_node_it_names_not_where_it_resolves() {
    let project = ruled();

    let level = map(&project, &["src"]);

    let ui = &level["children"][3];
    assert_eq!(ui["address"], "src/ui.rs");
    assert_eq!(
        ui["edges"]["siblings"],
        serde_json::json!([
            { "to": "src/api.rs", "forbidden_names": 1 },
            { "to": "src/store.rs", "imports": { "count": 1, "reexports": 0, "test_only": false } },
        ])
    );
}

#[test]
fn a_child_counts_the_decision_whose_rule_its_forbidden_name_breaks_as_broken() {
    let project = ruled();

    let level = map(&project, &["src"]);

    let ui = &level["children"][3];
    assert_eq!(ui["address"], "src/ui.rs");
    assert_eq!(ui["decisions"]["broken"], 1);
}

#[test]
fn each_end_of_a_forbidden_edge_carries_its_names_and_the_decisions_they_break() {
    let project = ruled();

    let level = map(&project, &["src"]);

    let children = level["children"].as_array().unwrap();
    let forbidden = |address: &str| {
        let child = children.iter().find(|child| child["address"] == address);
        child.unwrap()["forbidden"].clone()
    };
    let decisions = serde_json::json!(["ui-names-the-store"]);
    assert_eq!(
        [forbidden("src/ui.rs"), forbidden("src/api.rs")],
        [
            serde_json::json!({ "names": 1, "named": 0, "decisions": decisions }),
            serde_json::json!({ "names": 0, "named": 1, "decisions": decisions }),
        ]
    );
}

#[test]
fn a_level_of_a_forbidden_import_and_an_undecided_node_matches_golden() {
    let project = ruled();
    let levels = [map(&project, &[]), map(&project, &["src"])];

    let rendered = serde_json::to_string_pretty(&levels).unwrap() + "\n";

    assert_golden("map_rules.json", &rendered);
}
