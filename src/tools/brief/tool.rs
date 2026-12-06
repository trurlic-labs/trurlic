//! The `brief` tool: its spec, its arguments, and the handler that
//! selects the decisions a call names, by files or by component.

use std::fs;
use std::path::Path;

use crate::sources;
use crate::store::limits::MAX_LISTED_NAME_BYTES;
use crate::store::{PROJECT_COMPONENT, ProjectState, Store};
use crate::tools::message::Message;
use crate::tools::paging::decisions_page;
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{AnchorPath, Choice, List, Position, Text};
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields, to_value};
use crate::tools::truncate::json_len;

use super::page::{Below, BriefItem, BriefPage, Depth, Matched, PathNotes};

pub(crate) static BRIEF: ToolSpec<BriefArgs, BriefPage> = ToolSpec {
    name: "brief",
    title: "Brief",
    description: DESCRIPTION,
    destructive: Destructive::No,
    access: Access::Read(brief),
};

const DESCRIPTION: &str = "The decisions that bind the files you will read or edit, or those \
of one component, each with its choice, status and anchors. Give `files` or `component`, \
not both. A path is relative to the code root, or absolute under it, and need not exist: \
it gets the decisions anchored at a symbol in it, at it, and at each directory above it, so a \
file not yet written gets those of its directories; `file::symbol` gets its file's, and `.` or \
the code root's own path is the code root, a directory. The page names the paths that name \
nothing under the code root (`missing`) and counts the decisions anchored below each path, \
which it does not list (`below`). Project-wide rules anchored \
nowhere in the files are not listed: `component: \"project\"` lists them, and a brief of \
files that lists none counts them (`project_wide`). The order: the decisions that ask the owner \
first (architecture, `asks_first`), then by the anchor that reaches a path, a symbol in it \
first, then the path, then the directories above it, the nearer first, then by name; a \
component's, those that ask first first, then by name. A decision is `proposed` until the owner accepts it: one that \
asks first and is proposed may not be built on. A proposed revision of an accepted decision \
is `revised`, with the `origin` that proposed it and the `accepted_choice`: its `choice` \
binds at once, but where it asks first `accepted_choice` binds until the owner answers. A \
decision that asks first and carries a `removal` binds until the owner confirms the removal. \
`depth: \"full\"` adds each reason and its alternatives. A page lists the decisions from \
`from_position` while they fit the result budget, with `total`; `next` names where the next \
page starts. A decision past a page alone is cut, then leaves out its alternatives and its \
anchors but the matched one, counted. The whole text of a decision is its file, \
.trurlic/decisions/<decision>.toml.";

/// The most paths one call names.
const MAX_FILES: usize = 100;

/// The depths `depth` takes, by name, the default first.
const DEPTHS: [(&str, Depth); 2] = [("choices", Depth::Choices), ("full", Depth::Full)];

/// The names `depth` takes, in the order the schema lists them.
pub(crate) fn depth_names() -> impl Iterator<Item = &'static str> {
    DEPTHS.iter().map(|&(name, _)| name)
}

/// The arguments of `brief`, and of `trurlic brief`.
#[derive(Debug)]
pub(crate) struct BriefArgs {
    files: Option<Vec<String>>,
    component: Option<String>,
    depth: Option<Depth>,
    from_position: Option<usize>,
}

impl Args for BriefArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let files = List {
            item: AnchorPath {
                code_root: fields.code_root(),
            },
            min_items: 1,
            max_items: MAX_FILES,
        };
        let name = Text {
            max_bytes: MAX_LISTED_NAME_BYTES,
        };
        Self {
            files: fields.optional(
                "files",
                "The files, or directories, whose decisions to give: paths relative to the code \
                 root, `/`-separated, or absolute under it, which need not exist; \
                 `file::symbol` names its file, and `.` or the code root's own path the code \
                 root. Each is read as a command reads a path from the code root: a `.` or \
                 empty segment and a trailing `/` dropped, a `..` taking the segment before \
                 it. Refused: a path outside the code root, and one no anchor's file can hold (a \
                 backslash, a drive, a hidden character, past the bound of its bytes).",
                &files,
            ),
            component: fields.optional(
                "component",
                "The component whose decisions to give, by name; `project` for the \
                 project-wide rules.",
                &name,
            ),
            depth: fields.optional(
                "depth",
                "`choices` (the default): each decision's choice; `full` adds its reason and \
                 alternatives.",
                &Choice { values: &DEPTHS },
            ),
            from_position: fields.optional(
                "from_position",
                "The position of the first decision to list: a previous page's `next`.",
                &Position,
            ),
        }
    }
}

/// The page of the decisions `arguments` select from `from_position` on,
/// with what the brief says of the paths asked. Refused: neither or both
/// of `files` and `component`, no file, and a component that is neither
/// `project`, nor a component of the graph, nor one a decision names.
fn brief(store: &Store, state: &ProjectState, arguments: BriefArgs) -> Outcome<BriefPage> {
    let depth = arguments.depth.unwrap_or(Depth::Choices);
    let (items, paths) = match (arguments.files, arguments.component) {
        (Some(files), None) => {
            let files: Vec<String> = files.into_iter().map(file_of).collect();
            let items = on_files(state, &files, depth);
            let notes = notes(store.code_root(), state, &files, items.is_empty());
            (items, notes)
        }
        (None, Some(component)) => (
            of_component(state, &component, depth)?,
            PathNotes::default(),
        ),
        (Some(_), Some(_)) | (None, None) => {
            let message = Message::from("give ")
                .argument("files")
                .text(" or ")
                .argument("component")
                .text(", exactly one of them");
            return Err(ToolError::invalid("files", message));
        }
    };
    let beside = json_len(&to_value(&paths));
    let decisions = decisions_page(items, arguments.from_position, beside)?;
    Ok(BriefPage { decisions, paths })
}

/// The file of `path`: the path before its first `::`, the spelling of an
/// anchor `file::symbol` every command prints, else the path whole.
fn file_of(path: String) -> String {
    match path.split_once("::") {
        Some((file, _)) if !file.is_empty() => file.to_owned(),
        Some(_) | None => path,
    }
}

/// Whether `path` under `code_root` runs through a symlink, at its last
/// segment or one before it, judged without following it: the walk
/// follows none, so no anchor lies there.
fn is_through_symlink(code_root: &Path, path: &str) -> bool {
    let mut at = code_root.to_path_buf();
    path.split('/').any(|segment| {
        at.push(segment);
        fs::symlink_metadata(&at).is_ok_and(|metadata| metadata.file_type().is_symlink())
    })
}

/// What a brief of `files` says of them under `code_root`: those that name
/// nothing there, those with decisions below them, and where `listed_none`
/// the project-wide decisions, which no brief of files lists unless one is
/// anchored on them.
fn notes(code_root: &Path, state: &ProjectState, files: &[String], listed_none: bool) -> PathNotes {
    let positions = files.iter().enumerate();
    let missing = positions
        .clone()
        .filter(|(_, file)| {
            sources::is_absent(code_root, file) || is_through_symlink(code_root, file)
        })
        .map(|(position, _)| position);
    let below = positions.filter_map(|(position, file)| {
        let decisions = state.decisions.values();
        let under = decisions.filter(|decision| {
            let mut anchors = decision.anchors.iter();
            anchors.any(|anchor| anchor.is_under(file))
        });
        let decisions = under.count();
        (decisions > 0).then_some(Below {
            position,
            decisions,
        })
    });
    let project_wide = state.decisions_of(PROJECT_COMPONENT).len();
    PathNotes {
        missing: missing.collect(),
        below: below.collect(),
        project_wide: (listed_none && project_wide > 0).then_some(project_wide),
    }
}

/// The decisions with an anchor that reaches one of `files`, each with
/// the anchor that reaches one nearest.
fn on_files(state: &ProjectState, files: &[String], depth: Depth) -> Vec<BriefItem> {
    let reached = state.decisions_on(files);
    let items = reached.iter().map(|reached| {
        let matched = Matched {
            path: reached.path.to_owned(),
            anchor: reached.anchor.to_string(),
        };
        BriefItem::new(reached.name, reached.decision, reached.asks_first, depth).matched(matched)
    });
    items.collect()
}

/// The decisions of `component`, those that ask the owner first first,
/// then by name: the order of a brief of files, which no reach orders here.
fn of_component(state: &ProjectState, component: &str, depth: Depth) -> Outcome<Vec<BriefItem>> {
    let decisions = state.decisions_of(component);
    let known = component == PROJECT_COMPONENT || state.components.contains_key(component);
    if decisions.is_empty() && !known {
        let message = format!(
            "no component is named `{component}`: a name is a file stem of \
             .trurlic/components/, or `project`"
        );
        return Err(ToolError::invalid("component", message));
    }
    let mut ranked: Vec<_> = decisions
        .into_iter()
        .map(|(name, decision)| (state.asks_first(decision), name, decision))
        .collect();
    // Stable: the decisions come by name.
    ranked.sort_by_key(|&(asks_first, ..)| !asks_first);
    let items = ranked
        .into_iter()
        .map(|(asks_first, name, decision)| BriefItem::new(name, decision, asks_first, depth));
    Ok(items.collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::*;
    use crate::budget::MAX_TOOL_RESULT_BYTES;
    use crate::store::corpus::Corpus;
    use crate::store::testing::{anchored, empty_state, sample_component, wide};
    use crate::tools::result::ToolResult;
    use crate::tools::spec::{parsed, to_value};

    /// The answer to `arguments` on `state`, as its payload: the page's, or
    /// the refusal's.
    fn answer(state: &ProjectState, arguments: &Value) -> Outcome<Value> {
        let store = Store::at("/nonexistent/.trurlic".into());
        let arguments = parsed::<BriefArgs>(arguments.as_object().unwrap())?;
        brief(&store, state, arguments).map(|page| to_value(&page))
    }

    fn refused(state: &ProjectState, arguments: &Value) -> Value {
        let refusal = answer(state, arguments).err().unwrap();
        serde_json::to_value(&refusal).unwrap()
    }

    #[test]
    fn a_call_naming_neither_or_both_selectors_or_no_file_is_refused_naming_files() {
        let state = empty_state();
        for arguments in [
            json!({}),
            json!({ "files": ["src/a.rs"], "component": "project" }),
            json!({ "files": [] }),
        ] {
            let payload = refused(&state, &arguments);
            assert_eq!(
                [&payload["kind"], &payload["field"]],
                ["invalid_argument", "files"],
                "{arguments}"
            );
        }
    }

    #[test]
    fn a_path_that_could_leave_the_code_root_is_refused_naming_its_item() {
        let state = empty_state();
        for path in ["../x", "/etc/passwd", "src\\x.rs", "", "./"] {
            let payload = refused(&state, &json!({ "files": ["src/a.rs", path] }));
            assert_eq!(payload["field"], "files[1]", "{path:?}: {payload}");
        }
    }

    #[test]
    fn a_component_no_file_and_no_decision_names_is_refused_but_project_and_an_empty_one_are_not() {
        let mut state = empty_state();
        state.components.insert("empty".into(), sample_component());
        state
            .decisions
            .insert("ghost-rule".into(), anchored("ghost", &[]));

        let payload = refused(&state, &json!({ "component": "nope" }));
        assert_eq!(payload["field"], "component", "{payload}");
        for (component, total) in [("project", 0), ("empty", 0), ("ghost", 1)] {
            let page = answer(&state, &json!({ "component": component })).unwrap();
            assert_eq!(page["total"], total, "{component}");
        }
    }

    /// The answer to `arguments` on `state` read for the code root `root`.
    fn answer_in(root: &Path, state: &ProjectState, arguments: &Value) -> Value {
        let store = Store::at(root.join(".trurlic"));
        let arguments = parsed::<BriefArgs>(arguments.as_object().unwrap()).unwrap();
        to_value(&brief(&store, state, arguments).unwrap())
    }

    /// The names a page lists, in its order.
    fn names(page: &Value) -> Vec<&str> {
        let decisions = page["decisions"].as_array().unwrap().iter();
        decisions
            .map(|item| item["decision"].as_str().unwrap())
            .collect()
    }

    /// `src/a.rs::f`, an anchor as every command prints it, is a brief of
    /// `src/a.rs`: the decisions at the file and above it, each matched
    /// at the file.
    #[test]
    fn a_path_spelt_with_a_symbol_is_a_brief_of_its_file() {
        let mut state = empty_state();
        state
            .decisions
            .insert("above".into(), anchored("store", &["src"]));
        let on_file = anchored("store", &["src/a.rs"]);
        state.decisions.insert("on-file".into(), on_file);

        let page = answer(&state, &json!({ "files": ["src/a.rs::f"] })).unwrap();

        assert_eq!(names(&page), ["on-file", "above"]);
        assert_eq!(page["decisions"][1]["matched"]["path"], "src/a.rs");
    }

    /// A path with decisions anchored below it, a directory, counts them by
    /// its position; one with none below has no count.
    #[test]
    fn a_path_counts_the_decisions_anchored_below_it() {
        let mut state = empty_state();
        for (name, file) in [
            ("at-tools", "src/tools"),
            ("in-tools", "src/tools/a.rs"),
            ("deep-in-tools", "src/tools/x/b.rs"),
            ("in-store", "src/store/c.rs"),
        ] {
            state
                .decisions
                .insert(name.into(), anchored("store", &[file]));
        }

        let page = answer(
            &state,
            &json!({ "files": ["src/store/c.rs", "src/tools", "src"] }),
        )
        .unwrap();

        let below = json!([
            { "position": 1, "decisions": 2 },
            { "position": 2, "decisions": 4 },
        ]);
        assert_eq!(page["below"], below, "{page}");
    }

    /// The code root, `.`, is briefed as a directory: no decision is at
    /// it, and each decision with an anchor lies below it.
    #[test]
    fn the_code_root_is_briefed_as_a_directory() {
        let mut state = empty_state();
        for (name, file) in [("in-src", "src/a.rs"), ("at-docs", "docs")] {
            state
                .decisions
                .insert(name.into(), anchored("store", &[file]));
        }
        state
            .decisions
            .insert("unanchored".into(), anchored("store", &[]));

        let page = answer(&state, &json!({ "files": ["."] })).unwrap();

        assert_eq!(names(&page), Vec::<&str>::new());
        assert_eq!(page["below"], json!([{ "position": 0, "decisions": 2 }]));
    }

    /// A path that names nothing under the code root, a file not yet
    /// written or a misspelt one, is flagged by its position; a file and a
    /// directory that exist are not.
    #[test]
    fn a_path_that_does_not_exist_is_flagged() {
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir(tmp.path().join("src")).unwrap();
        std::fs::write(tmp.path().join("src/a.rs"), "").unwrap();
        let files = ["src/a.rs", "SRC/a.rs", "src", "src/b.rs", "src/a.rs::f"];

        let page = answer_in(tmp.path(), &empty_state(), &json!({ "files": files }));

        assert_eq!(page["missing"], json!([1, 3]), "{page}");
    }

    /// The walk follows no symlink, so no anchor lies through one: a path
    /// through a symlinked directory, or at a symlink, is flagged.
    #[cfg(unix)]
    #[test]
    fn a_path_through_a_symlink_is_flagged() {
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir(tmp.path().join("src")).unwrap();
        std::fs::write(tmp.path().join("src/a.rs"), "").unwrap();
        std::os::unix::fs::symlink("src", tmp.path().join("srclink")).unwrap();
        std::os::unix::fs::symlink("a.rs", tmp.path().join("src/linked.rs")).unwrap();
        let files = ["src/a.rs", "srclink/a.rs", "src/linked.rs"];

        let page = answer_in(tmp.path(), &empty_state(), &json!({ "files": files }));

        assert_eq!(page["missing"], json!([1, 2]), "{page}");
    }

    /// A brief of files that lists nothing counts the project-wide
    /// decisions, which no file's brief lists; one that lists a decision,
    /// or a graph with none, does not.
    #[test]
    fn an_empty_brief_counts_the_project_wide_decisions() {
        let mut state = empty_state();
        let docs = anchored(PROJECT_COMPONENT, &["docs"]);
        state.decisions.insert("project-rule".into(), docs);

        let empty = answer(&state, &json!({ "files": ["src/a.rs"] })).unwrap();
        let listed = answer(&state, &json!({ "files": ["docs/x.md"] })).unwrap();
        let none = answer(&empty_state(), &json!({ "files": ["src/a.rs"] })).unwrap();

        assert_eq!(empty["project_wide"], 1, "{empty}");
        assert_eq!(listed.get("project_wide"), None, "{listed}");
        assert_eq!(none.get("project_wide"), None, "{none}");
    }

    /// A decision whose anchors alone pass a page is named all the same,
    /// with its status and its choice, beside a narrow one, by files and
    /// by component, at both depths: no decision is left unnamed. Of its
    /// 101 anchors it keeps the matched one alone, none of a component's.
    #[test]
    fn a_decision_of_anchors_past_a_page_is_named_with_its_choice() {
        let mut state = empty_state();
        state.components.insert("store".into(), sample_component());
        state.decisions.insert("wide".into(), wide());
        let narrow = anchored("store", &["src/lib.rs"]);
        state.decisions.insert("narrow".into(), narrow);
        let selections = [
            (json!({ "files": ["src/lib.rs"] }), 100),
            (json!({ "component": "store" }), 101),
        ];
        for (selection, omitted) in selections {
            for depth in depth_names() {
                let mut arguments = selection.clone();
                arguments["depth"] = depth.into();

                let (names, pages) = walk(&state, &arguments);

                assert_eq!(
                    (names, pages),
                    (vec!["narrow".to_owned(), "wide".to_owned()], 1)
                );
                let page = answer(&state, &arguments).unwrap();
                let wide = &page["decisions"][1];
                assert_eq!(wide["anchors_omitted"], omitted, "{arguments}");
                assert_eq!(wide["choice"], "Choice of the sample", "{arguments}");
            }
        }
    }

    /// The decisions every page of `arguments` lists, from the first page
    /// to the last, each page's text within the budget and uncut, and how
    /// many pages list them.
    fn walk(state: &ProjectState, arguments: &Value) -> (Vec<String>, usize) {
        let mut walked = Vec::new();
        let mut arguments = arguments.clone();
        for pages in 1.. {
            let page = answer(state, &arguments).unwrap();
            let text = ToolResult::structured(page.clone()).text().to_owned();
            assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
            assert!(page.get("truncated").is_none(), "{arguments}");
            let listed = page["decisions"].as_array().unwrap().iter();
            walked.extend(listed.map(|item| item["decision"].as_str().unwrap().to_owned()));
            match page.get("next") {
                Some(next) => arguments["from_position"] = next.clone(),
                None => return (walked, pages),
            }
        }
        unreachable!("a walk ends at a page with no `next`")
    }

    /// On each corpus graph, the walk of every component's brief at both
    /// depths, and of one component's anchored files and their
    /// directories, lists each decision selected once, in the order
    /// selected; some walk takes more than one page.
    #[test]
    fn walking_the_pages_of_a_corpus_brief_lists_each_decision_once() {
        let mut most_pages = 0;
        for size in Corpus::SIZES {
            let tmp = TempDir::new().unwrap();
            let store = Corpus::new(size).write(tmp.path()).unwrap();
            let state = store.load_state().unwrap();
            let mut walks: Vec<(Value, Vec<String>)> = Vec::new();
            let components = state.components.keys().map(String::as_str);
            for component in components.chain([PROJECT_COMPONENT]) {
                let names = state.decisions_of(component).into_iter();
                let expected: Vec<String> = names.map(|(name, _)| name.to_owned()).collect();
                for depth in depth_names() {
                    let arguments = json!({ "component": component, "depth": depth });
                    walks.push((arguments, expected.clone()));
                }
            }
            let paths = anchored_paths(&state);
            let reached = state.decisions_on(&paths);
            let expected = reached.iter().map(|reached| reached.name.to_owned());
            walks.push((
                json!({ "files": paths, "depth": "full" }),
                expected.collect(),
            ));
            for (arguments, expected) in walks {
                let (walked, pages) = walk(&state, &arguments);
                assert_eq!(walked, expected, "{size}: {arguments}");
                most_pages = most_pages.max(pages);
            }
        }
        assert!(most_pages > 1, "every walk took one page");
    }

    /// The anchored files of the first component and their directories,
    /// as many as one call names.
    fn anchored_paths(state: &ProjectState) -> Vec<String> {
        let component = state.components.keys().next().unwrap();
        let files = state
            .decisions_of(component)
            .into_iter()
            .flat_map(|(_, decision)| &decision.anchors)
            .map(|anchor| anchor.file());
        let paths: BTreeSet<&str> = files
            .flat_map(|file| [file, file.rsplit_once('/').map_or(file, |(dir, _)| dir)])
            .collect();
        paths
            .into_iter()
            .take(MAX_FILES)
            .map(str::to_owned)
            .collect()
    }
}
