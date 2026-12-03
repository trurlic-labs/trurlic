//! The `brief` tool: its spec, its arguments, and the handler that
//! selects the decisions a call names, by files or by component.

use crate::store::limits::MAX_LISTED_NAME_BYTES;
use crate::store::{PROJECT_COMPONENT, ProjectState, Store};
use crate::tools::paging::{DecisionsPage, decisions_page};
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{AnchorPath, Choice, List, Position, Text};
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields};

use super::page::{BriefItem, Depth, Matched};

pub(crate) static BRIEF: ToolSpec<BriefArgs, DecisionsPage<BriefItem>> = ToolSpec {
    name: "brief",
    title: "Brief",
    description: DESCRIPTION,
    destructive: Destructive::No,
    access: Access::Read(brief),
};

const DESCRIPTION: &str = "The decisions that bind the files you will read or edit, or those \
of one component, each with its choice, status and anchors. Give `files` or `component`, \
not both. A path is relative to the code root and need not exist: it gets the decisions \
anchored at a symbol in it, at it, and at each directory above it, so a file not yet written \
gets those of its directories. Project-wide rules anchored nowhere in the files are not \
listed: `component: \"project\"` lists them. The order: the decisions that ask the owner \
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
            item: AnchorPath,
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
                 root, `/`-separated, which need not exist. A leading `./` is dropped; `..`, a \
                 backslash and an absolute path are refused.",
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

/// The page of the decisions `arguments` select from `from_position` on.
/// Refused: neither or both of `files` and `component`, no file, and a
/// component that is neither `project`, nor a component of the graph, nor
/// one a decision names.
fn brief(
    _: &Store,
    state: &ProjectState,
    arguments: BriefArgs,
) -> Outcome<DecisionsPage<BriefItem>> {
    let depth = arguments.depth.unwrap_or(Depth::Choices);
    let items = match (arguments.files, arguments.component) {
        (Some(files), None) => on_files(state, &files, depth),
        (None, Some(component)) => of_component(state, &component, depth)?,
        (Some(_), Some(_)) | (None, None) => {
            let message = "give `files` or `component`, exactly one of them";
            return Err(ToolError::invalid("files", message));
        }
    };
    decisions_page(items, arguments.from_position)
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
