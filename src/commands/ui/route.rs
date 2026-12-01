//! What the UI's server answers for a request's path: a file of the page,
//! or the JSON of a route, each from one closed table, and 404 for any
//! other path.
//!
//! A route is a command's JSON for the same arguments, through the
//! function its `--json` prints, or one of the two results the page alone
//! reads: the change stamp and a file's text. Its query is its arguments,
//! each key the argument's name and each value its text, typed as the
//! route's input schema states, so the spec that parses a call's
//! arguments parses them, and an unknown or malformed one is the
//! command's own refusal. A result is answered 200, a refusal 422, each
//! with the JSON `--json` prints.

use std::path::Path;

use serde_json::{Map, Value};

use crate::discovery::discover;
use crate::git::{self, DotGit};
use crate::tools::check::{CheckArgs, DecisionArgs};
use crate::tools::{
    DECISIONS, FRAME, GitFacts, MAP, ResultKind, SEARCH, STATUS, Stamp, StampArgs, TEXT, Tool,
    ToolError, ToolResult, input_schema, parsed, stamp,
};

use super::super::check::{decision_json, json_page};
use super::super::fitted;
use super::request::Request;
use super::response::{Response, Status};

/// The type of the page's scripts, native ES modules.
const SCRIPT: &str = "text/javascript; charset=utf-8";

/// The page's files, by the path each is served at, with its type: the
/// files of `ui/` and of `ui/logic/`, compiled into the binary as they
/// are, so nothing is read from disk for them and no build step stands
/// between.
const PAGE: [(&str, &str, &[u8]); 25] = [
    (
        "/",
        "text/html; charset=utf-8",
        include_bytes!("../../../ui/index.html"),
    ),
    (
        "/page.css",
        "text/css; charset=utf-8",
        include_bytes!("../../../ui/page.css"),
    ),
    ("/api.js", SCRIPT, include_bytes!("../../../ui/api.js")),
    (
        "/decision.js",
        SCRIPT,
        include_bytes!("../../../ui/decision.js"),
    ),
    ("/dom.js", SCRIPT, include_bytes!("../../../ui/dom.js")),
    ("/file.js", SCRIPT, include_bytes!("../../../ui/file.js")),
    ("/glyph.js", SCRIPT, include_bytes!("../../../ui/glyph.js")),
    ("/goto.js", SCRIPT, include_bytes!("../../../ui/goto.js")),
    ("/main.js", SCRIPT, include_bytes!("../../../ui/main.js")),
    ("/pages.js", SCRIPT, include_bytes!("../../../ui/pages.js")),
    (
        "/review.js",
        SCRIPT,
        include_bytes!("../../../ui/review.js"),
    ),
    ("/shell.js", SCRIPT, include_bytes!("../../../ui/shell.js")),
    (
        "/system.js",
        SCRIPT,
        include_bytes!("../../../ui/system.js"),
    ),
    ("/tree.js", SCRIPT, include_bytes!("../../../ui/tree.js")),
    (
        "/logic/address.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/address.js"),
    ),
    (
        "/logic/diff.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/diff.js"),
    ),
    (
        "/logic/edges.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/edges.js"),
    ),
    (
        "/logic/layout.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/layout.js"),
    ),
    (
        "/logic/lex.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/lex.js"),
    ),
    (
        "/logic/lines.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/lines.js"),
    ),
    (
        "/logic/margin.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/margin.js"),
    ),
    (
        "/logic/names.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/names.js"),
    ),
    (
        "/logic/query.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/query.js"),
    ),
    (
        "/logic/route.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/route.js"),
    ),
    (
        "/logic/state.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/state.js"),
    ),
];

/// A route: the JSON of a command, or of a result the page alone reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Route {
    /// `trurlic status --json`, every section.
    Status,
    /// `trurlic check --json`.
    Check,
    /// `trurlic check --json --decision`.
    CheckDecision,
    /// `trurlic map --json`, a level.
    Map,
    /// `trurlic map --decisions --json`.
    Decisions,
    /// `trurlic map --frame --json`.
    Frame,
    /// `trurlic map --search --json`.
    Search,
    /// The change stamp.
    Stamp,
    /// A file's text by a window of lines.
    Text,
}

impl Route {
    pub(super) const ALL: [Self; 9] = [
        Self::Status,
        Self::Check,
        Self::CheckDecision,
        Self::Map,
        Self::Decisions,
        Self::Frame,
        Self::Search,
        Self::Stamp,
        Self::Text,
    ];

    pub(super) const fn path(self) -> &'static str {
        match self {
            Self::Status => "/api/status",
            Self::Check => "/api/check",
            Self::CheckDecision => "/api/check/decision",
            Self::Map => "/api/map",
            Self::Decisions => "/api/map/decisions",
            Self::Frame => "/api/map/frame",
            Self::Search => "/api/map/search",
            Self::Stamp => "/api/stamp",
            Self::Text => "/api/text",
        }
    }

    /// The JSON Schema of the route's arguments.
    pub(super) fn input_schema(self) -> Value {
        match self {
            Self::Status => Tool::Spec(&STATUS).input_schema(),
            Self::Check => Value::Object(input_schema::<CheckArgs>()),
            Self::CheckDecision => Value::Object(input_schema::<DecisionArgs>()),
            Self::Map => Tool::Spec(&MAP).input_schema(),
            Self::Decisions => Tool::Spec(&DECISIONS).input_schema(),
            Self::Frame => Tool::Spec(&FRAME).input_schema(),
            Self::Search => Tool::Spec(&SEARCH).input_schema(),
            Self::Stamp => Value::Object(input_schema::<StampArgs>()),
            Self::Text => Tool::Spec(&TEXT).input_schema(),
        }
    }

    /// The route's JSON for `arguments`, found from `cwd`: what the
    /// command's `--json` prints for the same arguments.
    fn answer(self, cwd: &Path, arguments: &Map<String, Value>) -> ToolResult {
        match self {
            Self::Status => fitted(&STATUS.run(cwd, arguments)),
            Self::Check => fitted(&json_page(cwd, arguments)),
            Self::CheckDecision => fitted(&decision_json(cwd, arguments)),
            Self::Map => fitted(&MAP.run(cwd, arguments)),
            Self::Decisions => fitted(&DECISIONS.run(cwd, arguments)),
            Self::Frame => fitted(&FRAME.run(cwd, arguments)),
            Self::Search => fitted(&SEARCH.run(cwd, arguments)),
            Self::Stamp => fitted(&stamp_of(cwd, arguments)),
            Self::Text => fitted(&TEXT.run(cwd, arguments)),
        }
    }
}

/// The answer to `request`, a `GET` the server read, found from `cwd`.
pub(super) fn answer(cwd: &Path, request: &Request) -> Response {
    let path = request.path.as_str();
    if let Some((_, content_type, bytes)) = PAGE.iter().find(|(served, ..)| *served == path) {
        return Response::file(content_type, bytes);
    }
    let Some(route) = Route::ALL.into_iter().find(|route| route.path() == path) else {
        let message = format!("`{path}` is no route and no file of the page");
        return Response::text(Status::NotFound, message);
    };
    let arguments = arguments(&request.query, &route.input_schema());
    let (text, kind) = route.answer(cwd, &arguments).into_parts();
    let status = match kind {
        ResultKind::Structured(_) | ResultKind::Unstructured => Status::Ok,
        ResultKind::Refusal => Status::UnprocessableContent,
    };
    Response::json(status, text)
}

/// The arguments `query` gives, each value a string but where `schema`
/// declares an integer and the text is one: a value of another type is
/// the spec's to refuse.
fn arguments(query: &[(String, String)], schema: &Value) -> Map<String, Value> {
    let typed = |(key, text): &(String, String)| {
        let declared = schema
            .get("properties")
            .and_then(|properties| properties.get(key));
        let integer = declared.and_then(|field| field.get("type")) == Some(&Value::from("integer"));
        let number = integer.then(|| text.parse::<u64>().ok()).flatten();
        // clone: the arguments own their keys, the request keeps its query.
        let value = number.map_or_else(|| Value::from(text.clone()), Value::from);
        // clone: as the value, the key is the arguments' own.
        (key.clone(), value)
    };
    query.iter().map(typed).collect()
}

/// The change stamp of the graph found from `cwd` and of its project's
/// git, which this command reads as the store never does: one child, none
/// where no `.git` is above the code root. No repository, a branch with no
/// commit yet and a git that fails or is absent are each a value the stamp
/// folds, so the stamp moves when that changes and is never refused for it.
fn stamp_of(cwd: &Path, arguments: &Map<String, Value>) -> Result<Stamp, ToolError> {
    let store = discover(cwd)?;
    let StampArgs = parsed(arguments)?;
    let root = store.code_root();
    let asked = git::dot_git(root).and_then(|dot_git| match dot_git {
        DotGit::Absent => Ok(None),
        DotGit::Directory | DotGit::File => git::head_and_index(root).map(Some),
    });
    let (head, index) = match &asked {
        Ok(Some(found)) => {
            let head = found.head.as_deref().unwrap_or("no commit yet");
            (head.to_owned(), Some(found.index.as_path()))
        }
        Ok(None) => ("no repository".to_owned(), None),
        Err(failure) => (failure.to_string(), None),
    };
    stamp(&store, &GitFacts { head: &head, index })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::check::{CheckPage, DecisionCheck};
    use crate::tools::result_schema;
    use crate::tools::testing::assert_golden;

    /// The schemas of every route, by path: what the page's types are
    /// generated from, and the routes an integration test asks, each
    /// beside the command whose `--json` it equals.
    #[test]
    fn the_routes_and_their_schemas_match_golden() {
        let routes: Map<String, Value> = Route::ALL
            .into_iter()
            .map(|route| {
                let output = match route {
                    Route::Status => Tool::Spec(&STATUS).output_schema(),
                    Route::Check => Some(Value::Object(result_schema::<CheckPage>())),
                    Route::CheckDecision => Some(Value::Object(result_schema::<DecisionCheck>())),
                    Route::Map => Tool::Spec(&MAP).output_schema(),
                    Route::Decisions => Tool::Spec(&DECISIONS).output_schema(),
                    Route::Frame => Tool::Spec(&FRAME).output_schema(),
                    Route::Search => Tool::Spec(&SEARCH).output_schema(),
                    Route::Stamp => Some(Value::Object(result_schema::<Stamp>())),
                    Route::Text => Tool::Spec(&TEXT).output_schema(),
                };
                let schemas = serde_json::json!({
                    "inputSchema": route.input_schema(),
                    "outputSchema": output,
                });
                (route.path().to_owned(), schemas)
            })
            .collect();

        let actual = serde_json::to_string_pretty(&routes).unwrap() + "\n";
        assert_golden("ui_routes.json", &actual);
    }

    /// A file added to `ui/` or `ui/logic/` without its row, or a row
    /// whose file is gone, fails here; `index.html` is served at `/`.
    #[test]
    fn the_page_table_serves_each_html_css_and_js_file_of_ui_and_its_logic() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
        let on_disk: std::collections::BTreeSet<String> = ["", "logic/"]
            .into_iter()
            .flat_map(|directory| {
                let names = std::fs::read_dir(ui.join(directory)).unwrap();
                names.map(move |entry| {
                    let name = entry.unwrap().file_name().into_string().unwrap();
                    format!("{directory}{name}")
                })
            })
            .filter(|name| {
                [".html", ".css", ".js"]
                    .iter()
                    .any(|kind| name.ends_with(kind))
            })
            .map(|name| match name.as_str() {
                "index.html" => "/".to_owned(),
                _ => format!("/{name}"),
            })
            .collect();

        let served: std::collections::BTreeSet<String> =
            PAGE.iter().map(|(path, ..)| (*path).to_owned()).collect();

        assert_eq!(served, on_disk);
    }

    /// Each form no file of the page holds, by the rule it would break:
    /// a style of its own, markup written from text, text run as code, a
    /// module loaded but by a static import of the table, another origin.
    /// SVG's namespace is a name, never fetched.
    const REFUSED: [(&str, &str); 14] = [
        ("<style", "a style element"),
        (" style=", "a style attribute"),
        ("url(", "a resource a stylesheet loads"),
        ("innerHTML", "markup from text"),
        ("outerHTML", "markup from text"),
        ("insertAdjacentHTML", "markup from text"),
        ("document.write", "markup from text"),
        ("eval(", "text run as code"),
        ("Function(", "text run as code"),
        ("import(", "a module loaded at run time"),
        ("http:", "another origin"),
        ("https:", "another origin"),
        ("\"//", "another origin, its scheme left out"),
        ("'//", "another origin, its scheme left out"),
    ];

    /// The path each static `import` of `module`, served at `path`, names:
    /// its specifier, read from the line that opens it or for one over
    /// several lines from the line that closes it, `} from '...'`, beside
    /// `path`. A specifier that leaves the module's directory and a line
    /// that re-exports another module are refused.
    fn imports(path: &str, module: &str) -> Vec<String> {
        let directory = &path[..path.rfind('/').unwrap_or(0)];
        let lines = module.lines().map(str::trim_start);
        let statements = lines.filter(|line| {
            assert!(
                !(line.starts_with("export ") && line.contains(" from ")),
                "{path}: a module re-exported: {line}"
            );
            line.starts_with("} from ") || (line.starts_with("import ") && line.contains('\''))
        });
        let specifiers = statements.map(|line| {
            let quoted = line.split('\'').nth(1);
            let specifier = quoted
                .unwrap_or_else(|| panic!("{path}: an import with no quoted specifier: {line}"));
            let relative = specifier.strip_prefix("./");
            let relative = relative
                .unwrap_or_else(|| panic!("{path}: an import from outside its directory: {line}"));
            format!("{directory}/{relative}")
        });
        specifiers.collect()
    }

    #[test]
    fn an_import_over_several_lines_is_read_from_the_line_that_closes_it() {
        let module = "import { a } from './a.js';\nimport {\n  b,\n  c,\n} from './b.js';\n";

        assert_eq!(imports("/m.js", module), ["/a.js", "/b.js"]);
    }

    #[test]
    fn an_import_of_a_module_under_logic_names_the_file_beside_it() {
        let module = "import { a } from './a.js';\n";

        assert_eq!(imports("/logic/m.js", module), ["/logic/a.js"]);
    }

    #[test]
    fn no_file_of_the_page_holds_a_refused_form_and_every_import_is_a_row_of_the_table() {
        let served: std::collections::BTreeSet<&str> =
            PAGE.iter().map(|(path, ..)| *path).collect();
        for (path, _, bytes) in PAGE {
            let text = std::str::from_utf8(bytes).unwrap();
            let text = text.replace("http://www.w3.org/2000/svg", "");

            for (form, rule) in REFUSED {
                assert!(!text.contains(form), "{path} holds `{form}`: {rule}");
            }
            let stylesheet = path.ends_with(".css");
            assert!(
                !(stylesheet && text.contains("@import")),
                "{path} imports a stylesheet"
            );
            if path.ends_with(".js") {
                for import in imports(path, &text) {
                    assert!(
                        served.contains(import.as_str()),
                        "{path} imports {import}, no row"
                    );
                }
            }
        }
    }

    #[test]
    fn a_query_value_is_an_integer_where_the_schema_declares_one_and_the_text_is_one() {
        let schema = Route::Frame.input_schema();
        let query = [("file", "12"), ("from_position", "3")]
            .map(|(key, value)| (key.to_owned(), value.to_owned()));
        let not_a_number = [("from_position".to_owned(), "three".to_owned())];

        let typed = arguments(&query, &schema);
        let untyped = arguments(&not_a_number, &schema);

        assert_eq!(typed["file"], "12");
        assert_eq!(typed["from_position"], 3);
        assert_eq!(untyped["from_position"], "three");
    }
}
