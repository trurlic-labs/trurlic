//! What the UI's server answers for a request's path: a file of the page,
//! or the JSON of a route, each from one closed table, and 404 for any
//! other path. A request that proved no token is answered with a file of
//! the page other than the document alone.
//!
//! A route is a command's JSON for the same arguments, through the
//! function its `--json` prints, or one of the two results the page alone
//! reads: the change stamp and a file's text. Its query is its arguments,
//! each key the argument's name and each value its text, typed as the
//! route's input schema states, so the spec that parses a call's
//! arguments parses them, and an unknown or malformed one is the
//! command's own refusal. A result is answered 200, a refusal 422, each
//! with the JSON `--json` prints. The owner's answers are the one route
//! taken by `POST`, its body the arguments, written by the write every
//! answer ends in, as given through the page.

use std::path::Path;

use serde_json::{Map, Value};

use crate::discovery::discover;
use crate::git::{self, DotGit};
use crate::tools::check::{CheckArgs, DecisionArgs};
use crate::tools::{
    DECISIONS, FRAME, GitFacts, GivenArgs, MAP, REVIEW, ResultKind, SEARCH, STATUS, Stamp,
    StampArgs, TEXT, Tool, ToolError, ToolResult, Via, given, input_schema, parsed, stamp,
};

use super::super::check::{decision_json, json_page};
use super::super::fitted;
use super::request::{ANSWERS_PATH, DOCUMENT_PATH, Server};
use super::response::{Response, Status};

/// The type of the page's scripts, native ES modules.
const SCRIPT: &str = "text/javascript; charset=utf-8";

/// The page's files, by the path each is served at, with its type: the
/// files of `ui/` and of `ui/logic/`, compiled into the binary as they
/// are, so nothing is read from disk for them and no build step stands
/// between.
const PAGE: [(&str, &str, &[u8]); 30] = [
    (
        DOCUMENT_PATH,
        "text/html; charset=utf-8",
        include_bytes!("../../../ui/index.html"),
    ),
    (
        "/page.css",
        "text/css; charset=utf-8",
        include_bytes!("../../../ui/page.css"),
    ),
    (
        "/answers.js",
        SCRIPT,
        include_bytes!("../../../ui/answers.js"),
    ),
    ("/api.js", SCRIPT, include_bytes!("../../../ui/api.js")),
    (
        "/change.js",
        SCRIPT,
        include_bytes!("../../../ui/change.js"),
    ),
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
        "/logic/fold.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/fold.js"),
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
        "/logic/marks.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/marks.js"),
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
        "/logic/rules.js",
        SCRIPT,
        include_bytes!("../../../ui/logic/rules.js"),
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
    /// `trurlic review --json`: by default the work tree against where its
    /// branch forked from the main work tree's.
    Review,
    /// The change stamp.
    Stamp,
    /// A file's text by a window of lines.
    Text,
    /// The owner's answers, by `POST`.
    Accept,
}

impl Route {
    pub(super) const ALL: [Self; 11] = [
        Self::Status,
        Self::Check,
        Self::CheckDecision,
        Self::Map,
        Self::Decisions,
        Self::Frame,
        Self::Search,
        Self::Review,
        Self::Stamp,
        Self::Text,
        Self::Accept,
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
            Self::Review => "/api/review",
            Self::Stamp => "/api/stamp",
            Self::Text => "/api/text",
            Self::Accept => ANSWERS_PATH,
        }
    }

    /// The JSON Schema of the route's arguments.
    pub(super) fn input_schema(self) -> Value {
        match self {
            Self::Status => Value::Object(STATUS.input_schema()),
            Self::Check => Value::Object(input_schema::<CheckArgs>()),
            Self::CheckDecision => Value::Object(input_schema::<DecisionArgs>()),
            Self::Map => Value::Object(MAP.input_schema()),
            Self::Decisions => Value::Object(DECISIONS.input_schema()),
            Self::Frame => Value::Object(FRAME.input_schema()),
            Self::Search => Value::Object(SEARCH.input_schema()),
            Self::Review => Value::Object(REVIEW.input_schema()),
            Self::Stamp => Value::Object(input_schema::<StampArgs>()),
            Self::Text => Value::Object(TEXT.input_schema()),
            Self::Accept => Value::Object(input_schema::<GivenArgs>()),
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
            Self::Review => fitted(&REVIEW.run(cwd, arguments)),
            Self::Stamp => fitted(&stamp_of(cwd, arguments)),
            Self::Text => fitted(&TEXT.run(cwd, arguments)),
            Self::Accept => fitted(&given(cwd, arguments, Via::Ui)),
        }
    }
}

/// The name the page keeps the owner's marks under: 32 hexadecimal digits
/// of BLAKE3 over the canonical path of the graph found from `cwd`, or of
/// `cwd` where none is found. Nothing secret, and the same for every
/// server of one graph, so marks made for one graph are never read, or
/// sent, by the page of another served on the same port.
fn graph_of(cwd: &Path) -> String {
    let dir = discover(cwd).map_or_else(|_| cwd.to_path_buf(), |store| store.root().to_path_buf());
    let dir = dir.canonicalize().unwrap_or(dir);
    let hash = blake3::hash(dir.as_os_str().as_encoded_bytes());
    hash.as_bytes()[..GRAPH_NAME_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The bytes of the hash that name a graph: 128 bits, as a key's.
const GRAPH_NAME_BYTES: usize = 16;

/// The file of the page at `path`, unless it is the document: what a
/// request that proves no token is answered with, none of it the graph's.
pub(super) fn file(path: &str) -> Option<Response> {
    if path == DOCUMENT_PATH {
        return None;
    }
    let &(_, content_type, bytes) = PAGE.iter().find(|(served, ..)| *served == path)?;
    Some(Response::file(content_type, bytes))
}

/// The answer to a `GET` of `path` with `query` that proved the token of
/// `server`, found from `cwd`; the document is served with the token and
/// the name of the graph it serves.
pub(super) fn answer(
    cwd: &Path,
    path: &str,
    query: &[(String, String)],
    server: Server<'_>,
) -> Response {
    if let Some(&(served, content_type, bytes)) = PAGE.iter().find(|(served, ..)| *served == path) {
        return match served {
            DOCUMENT_PATH => Response::document(content_type, bytes, server, &graph_of(cwd)),
            _ => Response::file(content_type, bytes),
        };
    }
    // The answers are no `GET`'s, whatever reached here.
    let mut routes = Route::ALL
        .into_iter()
        .filter(|&route| route != Route::Accept);
    let Some(route) = routes.find(|route| route.path() == path) else {
        let message = format!("`{path}` is no route and no file of the page");
        return Response::text(Status::NotFound, message);
    };
    match arguments(query, &route.input_schema()) {
        Ok(arguments) => json(route.answer(cwd, &arguments)),
        Err(key) => {
            let message = format!("the query gives `{key}` twice, which is no array");
            Response::text(Status::BadRequest, message)
        }
    }
}

/// The answer to the owner's answers, `body` the JSON of their arguments,
/// found from `cwd`.
pub(super) fn answers(cwd: &Path, body: &[u8]) -> Response {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(arguments)) => json(Route::Accept.answer(cwd, &arguments)),
        // Any other text, or JSON that is no object.
        _ => Response::refusal(
            Status::BadRequest,
            "body",
            "the answers' body is a JSON object of their arguments",
        ),
    }
}

/// The response of a route's `result`: 200 with a result, 422 with a
/// refusal.
fn json(result: ToolResult) -> Response {
    let (text, kind) = result.into_parts();
    let status = match kind {
        ResultKind::Structured(_) => Status::Ok,
        ResultKind::Refusal => Status::UnprocessableContent,
    };
    Response::json(status, text)
}

/// The arguments `query` gives, each typed as `schema` declares it: an
/// integer or a boolean where the text is one, an array of the texts of
/// every pair that names it, in order, and else the text; a value of
/// another type is the spec's to refuse. `Err` names a key given twice
/// that the schema declares no array.
fn arguments<'q>(
    query: &'q [(String, String)],
    schema: &Value,
) -> Result<Map<String, Value>, &'q str> {
    let mut arguments = Map::new();
    for (key, text) in query {
        let declared = schema
            .get("properties")
            .and_then(|properties| properties.get(key))
            .and_then(|field| field.get("type"))
            .and_then(Value::as_str);
        if declared != Some("array") && arguments.contains_key(key) {
            return Err(key);
        }
        let value = match (declared, text.as_str()) {
            (Some("integer"), _) => text
                .parse::<u64>()
                .map_or_else(|_| Value::from(text.as_str()), Value::from),
            (Some("boolean"), "true") => Value::Bool(true),
            (Some("boolean"), "false") => Value::Bool(false),
            (Some("array"), _) => {
                let mut items = match arguments.remove(key) {
                    Some(Value::Array(items)) => items,
                    Some(_) | None => Vec::new(),
                };
                items.push(Value::from(text.as_str()));
                Value::Array(items)
            }
            _ => Value::from(text.as_str()),
        };
        // clone: the arguments own their keys, the request keeps its query.
        arguments.insert(key.clone(), value);
    }
    Ok(arguments)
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
    use std::fs;

    use tempfile::TempDir;

    use super::super::response::{GRAPH_SLOT, TOKEN_SLOT};
    use super::*;
    use crate::store::testing::shared_store;
    use crate::tools::check::{CheckPage, DecisionCheck};
    use crate::tools::testing::assert_golden;
    use crate::tools::{Accepted, result_schema};

    /// A query's booleans and integers are typed as the schema declares
    /// them, and every pair of an array's key is one of its items, in
    /// order; a text of another type stays text, for the spec to refuse.
    #[test]
    fn a_query_is_typed_as_the_route_s_schema_declares_each_argument() {
        let query = [
            ("staged", "true"),
            ("paths", "src/a.rs"),
            ("from_position", "3"),
            ("paths", "src/b.rs"),
            ("base", "HEAD~1"),
        ];
        let query: Vec<(String, String)> = query
            .map(|(key, text)| (key.to_owned(), text.to_owned()))
            .to_vec();

        let typed = arguments_of(&query);

        let expected = serde_json::json!({
            "staged": true,
            "paths": ["src/a.rs", "src/b.rs"],
            "from_position": 3,
            "base": "HEAD~1",
        });
        assert_eq!(Value::Object(typed), expected);
        let odd = [("staged".to_owned(), "yes".to_owned())];
        let odd = arguments_of(&odd);
        assert_eq!(odd.get("staged"), Some(&Value::from("yes")));
        let twice = [("base", "a"), ("base", "b")].map(|(k, t)| (k.to_owned(), t.to_owned()));
        assert_eq!(
            arguments(&twice, &Route::Review.input_schema()),
            Err("base")
        );
    }

    fn arguments_of(query: &[(String, String)]) -> Map<String, Value> {
        arguments(query, &Route::Review.input_schema()).unwrap()
    }

    /// The schemas of every route, by path: what the page's types are
    /// generated from, and the routes an integration test asks, each
    /// beside the command whose `--json` it equals.
    #[test]
    fn the_routes_and_their_schemas_match_golden() {
        let routes: Map<String, Value> = Route::ALL
            .into_iter()
            .map(|route| {
                let output = Value::Object(match route {
                    Route::Status => STATUS.output_schema(),
                    Route::Check => result_schema::<CheckPage>(),
                    Route::CheckDecision => result_schema::<DecisionCheck>(),
                    Route::Map => MAP.output_schema(),
                    Route::Decisions => DECISIONS.output_schema(),
                    Route::Frame => FRAME.output_schema(),
                    Route::Search => SEARCH.output_schema(),
                    Route::Review => REVIEW.output_schema(),
                    Route::Stamp => result_schema::<Stamp>(),
                    Route::Text => TEXT.output_schema(),
                    Route::Accept => result_schema::<Accepted>(),
                });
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

    /// The document holds the elements its token and its graph's name are
    /// served in once each, and each is served in its own; no other file
    /// holds them.
    #[test]
    fn the_document_is_served_with_the_token_and_the_graph_in_their_one_slots() {
        let token = "0123456789abcdef0123456789abcdef";
        for (path, _, bytes) in PAGE {
            let text = std::str::from_utf8(bytes).unwrap();
            for slot in [TOKEN_SLOT, GRAPH_SLOT] {
                assert_eq!(
                    text.matches(slot).count(),
                    usize::from(path == "/"),
                    "{path}"
                );
            }
        }

        let server = Server { port: 7000, token };
        let document = answer(Path::new("."), "/", &[], server);

        let text = String::from_utf8(document.body().to_vec()).unwrap();
        assert!(text.contains(&format!(
            "<meta name=\"trurlic-token\" content=\"{token}\">"
        )));
        let graph = graph_of(Path::new("."));
        assert!(text.contains(&format!(
            "<meta name=\"trurlic-graph\" content=\"{graph}\">"
        )));
    }

    /// A graph is named alike from any directory of its project and apart
    /// from another graph's, so marks follow the graph and not the port.
    #[test]
    fn a_graph_is_named_alike_from_its_tree_and_apart_from_another() {
        let (one, other) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        for tmp in [&one, &other] {
            shared_store(tmp.path());
            fs::create_dir(tmp.path().join("src")).unwrap();
        }

        let named = graph_of(one.path());

        assert_eq!(named.len(), 32);
        assert!(named.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(graph_of(&one.path().join("src")), named);
        assert_ne!(graph_of(other.path()), named);
    }

    #[test]
    fn a_query_value_is_an_integer_where_the_schema_declares_one_and_the_text_is_one() {
        let schema = Route::Frame.input_schema();
        let query = [("file", "12"), ("from_position", "3")]
            .map(|(key, value)| (key.to_owned(), value.to_owned()));
        let not_a_number = [("from_position".to_owned(), "three".to_owned())];

        let typed = arguments(&query, &schema).unwrap();
        let untyped = arguments(&not_a_number, &schema).unwrap();

        assert_eq!(typed["file"], "12");
        assert_eq!(typed["from_position"], 3);
        assert_eq!(untyped["from_position"], "three");
    }
}
