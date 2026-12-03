//! `trurlic ui`: the built binary serving on a port the system picks,
//! asked over a raw `TcpStream`. Every command route answers what its
//! command prints under `--json` for the same arguments; every refusal and
//! every bound is met at its stated status; every response carries the
//! same headers; the change stamp moves with the files and the commit,
//! and not with the index's cache. Nothing of the graph is answered to a
//! client that does not prove the token printed in the server's address.
//! The owner's answers are taken by `POST` from the server's own origin
//! with the token, and written as given through the page.

use std::collections::BTreeSet;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::harness::{Project, anchored, decision, git, read_lines, trurlic};

/// How long a client may take to send its head, and the server to write
/// its response, before the server closes the connection.
const TIME_BOUND: Duration = Duration::from_secs(5);

/// The connections the server serves at once.
const MAX_CONNECTIONS: usize = 8;

/// The most bytes of a request line and of a header block.
const MAX_REQUEST_LINE_BYTES: usize = 16 * 1024;
const MAX_HEADER_BYTES: usize = 32 * 1024;

/// The policy every response carries.
const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
     connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// How long a test waits for any answer before it fails.
const PATIENCE: Duration = Duration::from_secs(60);

/// `trurlic ui --port 0` running in a directory, stopped when dropped,
/// with the port and the token of the address it printed.
struct Ui {
    child: Child,
    port: u16,
    token: String,
    /// The address it printed, the first line of its output.
    address: String,
    /// Its output after the address.
    output: Receiver<String>,
    /// Its diagnostics.
    log: Receiver<String>,
}

impl Ui {
    fn start(dir: &Path, vars: &[(&str, &str)]) -> Self {
        let mut child = trurlic(dir)
            .envs(vars.iter().copied())
            .args(["ui", "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = read_lines(child.stdout.take().unwrap());
        let log = read_lines(child.stderr.take().unwrap());
        let address = output.recv_timeout(PATIENCE).unwrap();
        let (port, token) = address
            .strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.split_once("/?token="))
            .and_then(|(port, token)| Some((port.parse().ok()?, token.to_owned())))
            .unwrap_or_else(|| panic!("not the server's address: {address}"));
        Self {
            child,
            port,
            token,
            address,
            output,
            log,
        }
    }

    /// The headers that prove the token, as the page's requests carry
    /// them: the header every route takes, and the cookie the document is
    /// opened again by.
    fn proof(&self) -> String {
        format!(
            "X-Trurlic-Token: {}\r\nCookie: trurlic-token-{}={}\r\n",
            self.token, self.port, self.token
        )
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream
    }

    /// The server's answer to the bytes of `request`, read to its close.
    fn send(&self, request: &[u8]) -> Vec<u8> {
        let mut stream = self.connect();
        // A server that drops a request past its bound may close before
        // the rest is written; what it answered, if anything, is read.
        let _ = stream.write_all(request);
        read_to_close(&mut stream)
    }

    /// The answer to `GET target` with the server's own `Host` and the
    /// proof of the token.
    fn get(&self, target: &str) -> Answer {
        self.get_with(target, &self.proof())
    }

    /// The answer to `GET target` with the server's own `Host` and
    /// `headers`, each line ended by CR LF.
    fn get_with(&self, target: &str, headers: &str) -> Answer {
        let request = format!(
            "GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{headers}\r\n",
            self.port
        );
        Answer::of(&self.send(request.as_bytes()))
    }

    /// Stop the server: what it printed after its address, and its
    /// diagnostics.
    fn stop(mut self) -> (Vec<String>, Vec<String>) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        (self.output.iter().collect(), self.log.iter().collect())
    }

    /// The answer to the owner's answers `body` posted with `headers`, the
    /// server's `Host` and the body's length.
    fn post(&self, headers: &[String], body: &str) -> Answer {
        let mut request = format!(
            "POST /api/accept HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: {}\r\n",
            self.port,
            body.len()
        );
        for header in headers {
            request.push_str(header);
            request.push_str("\r\n");
        }
        request.push_str("\r\n");
        request.push_str(body);
        Answer::of(&self.send(request.as_bytes()))
    }

    /// The headers the page posts the answers with, its token `token`.
    fn page_headers(&self, token: &str) -> Vec<String> {
        vec![
            format!("Origin: http://127.0.0.1:{}", self.port),
            "Content-Type: application/json".to_owned(),
            format!("X-Trurlic-Token: {token}"),
        ]
    }

    /// The JSON of the route at `target`, which must answer 200.
    fn json(&self, target: &str) -> Value {
        let answer = self.get(target);
        assert_eq!(answer.status, 200, "{target}: {}", answer.body);
        serde_json::from_str(&answer.body).unwrap()
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What `stream` holds until the server closes it: none when it closed
/// with no answer, a reset among them.
fn read_to_close(stream: &mut TcpStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    match stream.read_to_end(&mut bytes) {
        Ok(_) => bytes,
        Err(e) if e.kind() == ErrorKind::ConnectionReset => bytes,
        Err(e) => panic!("the server neither answered nor closed: {e}"),
    }
}

/// A response as the test reads it.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn of(bytes: &[u8]) -> Self {
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        let (head, body) = text
            .split_once("\r\n\r\n")
            .unwrap_or_else(|| panic!("no response: {text:?}"));
        let mut lines = head.split("\r\n");
        let status = lines.next().unwrap()["HTTP/1.1 ".len()..][..3]
            .parse()
            .unwrap();
        let headers = lines
            .map(|line| {
                let (name, value) = line.split_once(": ").unwrap();
                (name.to_owned(), value.to_owned())
            })
            .collect();
        Self {
            status,
            headers,
            body: body.to_owned(),
        }
    }

    fn header(&self, name: &str) -> Option<&str> {
        let mut found = self.headers.iter().filter(|(given, _)| given == name);
        let value = found.next().map(|(_, value)| value.as_str());
        assert!(found.next().is_none(), "{name} twice");
        value
    }

    /// Assert every header every response carries.
    fn assert_headers(&self) {
        assert_eq!(
            self.header("Content-Length"),
            Some(&*self.body.len().to_string())
        );
        assert!(self.header("Content-Type").is_some());
        assert_eq!(self.header("Cache-Control"), Some("no-store"));
        assert_eq!(self.header("X-Content-Type-Options"), Some("nosniff"));
        assert_eq!(self.header("Referrer-Policy"), Some("no-referrer"));
        assert_eq!(
            self.header("Content-Security-Policy"),
            Some(CONTENT_SECURITY_POLICY)
        );
        assert_eq!(self.header("Connection"), Some("close"));
        let cross_origin = self
            .headers
            .iter()
            .find(|(name, _)| name.to_ascii_lowercase().starts_with("access-control-"));
        assert_eq!(cross_origin, None);
        let allow = self.header("Allow");
        match self.status {
            405 => assert!(matches!(allow, Some("GET" | "POST")), "{allow:?}"),
            _ => assert_eq!(allow, None, "{}", self.status),
        }
    }
}

/// A tracked project with a crate, decisions anchored in it, one revised
/// and one on a name two files define, and a stale anchor; an accepted
/// rule its `cli` breaks, and one that leaves a script undecided and has
/// an entry that names no node: every route has something to say of it.
fn project() -> Project {
    let project = Project::init();
    project.source("Cargo.toml", "[package]\nname = \"app\"\n");
    project.source(
        "src/lib.rs",
        "//! The app.\npub mod store;\nmod cli;\npub fn run() {}\n",
    );
    project.source("src/store.rs", "pub fn keep() {}\npub fn run() {}\n");
    project.source("src/cli.rs", "use crate::store::keep;\n");
    project.source("scripts/tool.py", "import os\n");
    anchored(&project, "keep-store", &["src/store.rs::keep"], "accepted");
    anchored(
        &project,
        "run-app",
        &["src/lib.rs::run", "src/gone.rs"],
        "proposed",
    );
    for (name, rule) in [
        ("cli-names-nothing", r#"nodes = ["src/cli.rs"]"#),
        (
            "scripts-name-the-store",
            r#"nodes = ["scripts"], names_only = ["src/store.rs", "src/nowhere"]"#,
        ),
    ] {
        let lines =
            format!("anchors = [{{ file = \"src/lib.rs\" }}]\nproof = {{ rule = {{ {rule} }} }}\n");
        project.write(
            &format!("decisions/{name}.toml"),
            &decision("project", &format!("Rule {name}"), &lines),
        );
    }
    project.run_ok(&["fmt"]);
    git(project.path(), &["add", "--all"]);
    git(
        project.path(),
        &["commit", "--quiet", "--no-verify", "-m", "code"],
    );
    project
}

/// The routes of the server, by path, as `ui_routes.json` pins them.
fn routes() -> BTreeSet<String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/integration/golden/ui_routes.json");
    let pinned: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    pinned.as_object().unwrap().keys().cloned().collect()
}

/// The sections `status` takes, as the route's input schema names them.
fn sections() -> Vec<String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/integration/golden/ui_routes.json");
    let pinned: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let names = &pinned["/api/status"]["inputSchema"]["properties"]["section"]["enum"];
    let names = names.as_array().unwrap().iter();
    names
        .map(|name| name.as_str().unwrap().to_owned())
        .collect()
}

/// Each command route asked with a query, beside the command line that
/// prints its JSON for the same arguments.
fn command_rows() -> Vec<(String, Vec<String>)> {
    let by_section = sections()
        .into_iter()
        .map(|section| match section.as_str() {
            "decision" => (
                format!("/api/status?section={section}&name=run-app"),
                vec![
                    "status".into(),
                    "--section".into(),
                    section,
                    "--name".into(),
                    "run-app".into(),
                ],
            ),
            _ => (
                format!("/api/status?section={section}"),
                vec!["status".into(), "--section".into(), section],
            ),
        });
    let given: [(&str, &[&str]); 20] = [
        ("/api/status", &["status"]),
        ("/api/status?origin=none", &["status", "--origin", "none"]),
        (
            "/api/status?section=queue&from=run-app",
            &["status", "--section", "queue", "--from", "run-app"],
        ),
        (
            "/api/status?section=decision&name=nope",
            &["status", "--section", "decision", "--name", "nope"],
        ),
        ("/api/check", &["check"]),
        (
            "/api/check?from_position=1",
            &["check", "--from-position", "1"],
        ),
        (
            "/api/check?from_position=99",
            &["check", "--from-position", "99"],
        ),
        (
            "/api/check/decision?decision=run-app",
            &["check", "--decision", "run-app"],
        ),
        (
            "/api/check/decision?decision=nope",
            &["check", "--decision", "nope"],
        ),
        ("/api/map", &["map"]),
        ("/api/map?node=src", &["map", "src"]),
        ("/api/map?node=nowhere", &["map", "nowhere"]),
        ("/api/map/decisions", &["map", "--decisions"]),
        (
            "/api/map/decisions?node=src&from_position=1",
            &["map", "src", "--decisions", "--from-position", "1"],
        ),
        (
            "/api/map/frame?file=src/lib.rs",
            &["map", "--frame", "src/lib.rs"],
        ),
        (
            "/api/map/frame?file=src/store.rs&from_position=1",
            &["map", "--frame", "src/store.rs", "--from-position", "1"],
        ),
        ("/api/map/search?query=run", &["map", "--search", "run"]),
        ("/api/review", &["review"]),
        (
            "/api/review?section=touched&from_position=0",
            &["review", "--section", "touched", "--from-position", "0"],
        ),
        (
            "/api/map/search?query=run&from_position=1",
            &["map", "--search", "run", "--from-position", "1"],
        ),
    ];
    let given = given.into_iter().map(|(target, args)| {
        let args = args.iter().map(|&arg| arg.to_owned()).collect();
        (target.to_owned(), args)
    });
    let mut rows: Vec<(String, Vec<String>)> = by_section.chain(given).collect();
    for (_, args) in &mut rows {
        args.push("--json".into());
    }
    rows
}

/// The routes the page alone reads, which no command prints.
const PAGE_ONLY: [&str; 3] = ["/api/accept", "/api/stamp", "/api/text"];

/// The path of a row's target.
fn path_of(target: &str) -> &str {
    target.split_once('?').map_or(target, |(path, _)| path)
}

/// Every route is a row of the table or one the page alone reads, so a
/// route added without its row fails here.
#[test]
fn every_route_is_a_command_of_the_table_or_one_the_page_alone_reads() {
    let rows = command_rows();
    let asked: BTreeSet<String> = rows
        .iter()
        .map(|(target, _)| path_of(target).to_owned())
        .chain(PAGE_ONLY.map(str::to_owned))
        .collect();

    assert_eq!(asked, routes());
}

#[test]
fn every_command_route_answers_the_json_its_command_prints_for_the_same_arguments() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    for (target, args) in command_rows() {
        let printed = project.command().args(&args).output().unwrap();

        let answer = ui.get(&target);

        let stdout = String::from_utf8(printed.stdout).unwrap();
        assert_eq!(answer.body, stdout.trim_end_matches('\n'), "{target}");
        let json: Value = serde_json::from_str(&answer.body).unwrap();
        let refused = json.get("error").is_some();
        assert_eq!(answer.status, if refused { 422 } else { 200 }, "{target}");
        assert_eq!(answer.header("Content-Type"), Some("application/json"));
    }
}

#[test]
fn where_no_graph_is_every_route_says_so_naming_init_and_the_page_is_served() {
    let dir = Project::without_store();
    let ui = Ui::start(dir.path(), &[]);
    for route in routes() {
        let answer = match route.as_str() {
            "/api/accept" => ui.post(&ui.page_headers(&ui.token), r#"{"answers":[]}"#),
            _ => ui.get(&route),
        };

        assert_eq!(answer.status, 422, "{route}");
        let refusal: Value = serde_json::from_str(&answer.body).unwrap();
        assert_eq!(refusal["error"]["kind"], "no_project", "{route}");
        let message = refusal["error"]["message"].as_str().unwrap();
        assert!(message.contains("trurlic init"), "{route}: {message}");
    }
    for (target, args) in command_rows() {
        let printed = dir.command().args(&args).output().unwrap();
        let stdout = String::from_utf8(printed.stdout).unwrap();
        assert_eq!(
            ui.get(&target).body,
            stdout.trim_end_matches('\n'),
            "{target}"
        );
    }
    let page = ui.get("/");
    assert_eq!(page.status, 200);
    assert!(page.body.starts_with("<!doctype html>"), "{}", page.body);
}

#[test]
fn every_response_carries_its_length_its_type_and_the_fixed_headers() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let host = format!("Host: 127.0.0.1:{}", ui.port);
    let proof = ui.proof();
    let requests = [
        (format!("GET / HTTP/1.1\r\n{host}\r\n{proof}\r\n"), 200),
        (
            format!("GET /api/stamp HTTP/1.1\r\n{host}\r\n{proof}\r\n"),
            200,
        ),
        (
            format!("GET /api/status?section=nope HTTP/1.1\r\n{host}\r\n{proof}\r\n"),
            422,
        ),
        (
            format!("GET /api/nope HTTP/1.1\r\n{host}\r\n{proof}\r\n"),
            404,
        ),
        (format!("GET /api/stamp HTTP/1.1\r\n{host}\r\n\r\n"), 403),
        (format!("GET /main.js HTTP/1.1\r\n{host}\r\n\r\n"), 200),
        (format!("GET /?a=%zz HTTP/1.1\r\n{host}\r\n\r\n"), 400),
        (format!("POST / HTTP/1.1\r\n{host}\r\n\r\n"), 405),
        (format!("GET /api/accept HTTP/1.1\r\n{host}\r\n\r\n"), 405),
        (
            format!("POST /api/accept HTTP/1.1\r\n{host}\r\nContent-Length: 2\r\n\r\n{{}}"),
            403,
        ),
        (
            "GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n".to_owned(),
            403,
        ),
    ];
    for (request, status) in requests {
        let answer = Answer::of(&ui.send(request.as_bytes()));

        assert_eq!(answer.status, status, "{request:?}: {}", answer.body);
        answer.assert_headers();
    }
}

#[test]
fn a_host_that_is_not_the_loopback_name_with_the_bound_port_is_refused() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let port = ui.port;
    for host in [
        "evil.example".to_owned(),
        format!("evil.example:{port}"),
        format!("[::1]:{port}"),
        format!("localhost:{}", port.wrapping_add(1)),
    ] {
        let request = format!("GET /api/status HTTP/1.1\r\nHost: {host}\r\n\r\n");

        let answer = Answer::of(&ui.send(request.as_bytes()));

        assert_eq!(answer.status, 403, "{host}");
    }
    let proof = ui.proof();
    let by_name = format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\n{proof}\r\n");
    assert_eq!(Answer::of(&ui.send(by_name.as_bytes())).status, 200);
}

#[test]
fn a_method_other_than_get_a_body_or_another_version_is_refused() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let host = format!("Host: 127.0.0.1:{}", ui.port);
    for (request, status) in [
        (format!("POST /api/status HTTP/1.1\r\n{host}\r\n\r\n"), 405),
        (format!("HEAD / HTTP/1.1\r\n{host}\r\n\r\n"), 405),
        (
            format!("GET / HTTP/1.1\r\n{host}\r\nContent-Length: 5\r\n\r\n"),
            400,
        ),
        (
            format!("GET / HTTP/1.1\r\n{host}\r\nTransfer-Encoding: chunked\r\n\r\n"),
            400,
        ),
        (format!("GET / HTTP/1.0\r\n{host}\r\n\r\n"), 400),
        ("\u{1}\u{2} garbage\r\n\r\n".to_owned(), 400),
    ] {
        let answer = Answer::of(&ui.send(request.as_bytes()));

        assert_eq!(answer.status, status, "{request:?}");
    }
}

#[test]
fn a_request_line_or_header_block_past_its_bound_is_dropped_with_no_answer() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let host = format!("Host: 127.0.0.1:{}", ui.port);
    let long_line = format!(
        "GET /{} HTTP/1.1\r\n{host}\r\n\r\n",
        "a".repeat(MAX_REQUEST_LINE_BYTES)
    );
    let long_headers = format!(
        "GET / HTTP/1.1\r\n{host}\r\nX: {}\r\n\r\n",
        "b".repeat(MAX_HEADER_BYTES)
    );

    assert_eq!(ui.send(long_line.as_bytes()), b"");
    assert_eq!(ui.send(long_headers.as_bytes()), b"");
}

#[test]
fn a_silent_client_and_a_slow_one_are_closed_at_the_time_bound_of_the_whole_head() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let started = Instant::now();
    let mut silent = ui.connect();
    let mut slow = ui.connect();
    // A scope joins the trickle before a panic leaves it, so it never
    // outlives the server it writes to.
    let (silent_after, mut slow) = thread::scope(|scope| {
        let trickle = scope.spawn(move || {
            for byte in b"GET / HTTP/1.1\r\nX-Slow: abcdefghijklmnopqrstuvwxyz" {
                if slow.write_all(&[*byte]).is_err() {
                    return slow;
                }
                thread::sleep(Duration::from_millis(200));
            }
            slow
        });
        assert_eq!(read_to_close(&mut silent), b"");
        (started.elapsed(), trickle.join().unwrap())
    });
    assert_eq!(read_to_close(&mut slow), b"");
    let slow_after = started.elapsed();

    for after in [silent_after, slow_after] {
        assert!(after >= TIME_BOUND, "closed after {after:?}");
        assert!(after < TIME_BOUND * 3, "closed after {after:?}");
    }
}

#[test]
fn a_connection_past_the_bound_is_answered_503_at_once() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let held: Vec<TcpStream> = (0..MAX_CONNECTIONS).map(|_| ui.connect()).collect();
    let started = Instant::now();

    let answer = Answer::of(&read_to_close(&mut ui.connect()));

    assert_eq!(answer.status, 503, "{}", answer.body);
    assert!(started.elapsed() < TIME_BOUND, "{:?}", started.elapsed());
    answer.assert_headers();
    drop(held);
}

#[test]
fn a_head_with_a_bare_line_feed_is_answered_400_at_once() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let started = Instant::now();

    let request = format!("GET / HTTP/1.1\nHost: 127.0.0.1:{}\n\n", ui.port);
    let answer = Answer::of(&ui.send(request.as_bytes()));

    assert_eq!(answer.status, 400, "{}", answer.body);
    assert!(started.elapsed() < TIME_BOUND, "{:?}", started.elapsed());
}

#[test]
fn a_request_the_browser_says_another_site_sent_is_refused_before_its_route() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    for (site, status) in [
        ("cross-site", 403),
        ("same-site", 403),
        ("same-origin", 200),
    ] {
        let headers = format!("{}Sec-Fetch-Site: {site}\r\n", ui.proof());

        let answer = ui.get_with("/api/check", &headers);

        assert_eq!(answer.status, status, "{site}: {}", answer.body);
    }
}

#[test]
fn a_file_s_text_is_given_by_window_and_a_file_the_walk_skips_or_outside_the_root_is_refused() {
    let project = project();
    let outside = tempfile::TempDir::new().unwrap();
    std::fs::write(outside.path().join("secret.rs"), "fn secret() {}\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        outside.path().join("secret.rs"),
        project.path().join("src/linked.rs"),
    )
    .unwrap();
    let hidden = [".env", ".git/config", ".ssh/id_rsa", "node_modules/lib.js"];
    for path in hidden {
        project.source(path, "kept from the page\n");
    }
    let anchors = [&["src/linked.rs", "notes.txt"][..], &hidden].concat();
    anchored(&project, "linked", &anchors, "proposed");
    project.source("notes.txt", "one\r\ntwo\n");
    project.source("skipped.txt", "not anchored\n");
    let ui = Ui::start(project.path(), &[]);

    let window = ui.json("/api/text?file=src/store.rs&from_position=1");
    let anchored_text = ui.json("/api/text?file=notes.txt");

    assert_eq!(window["lines"], serde_json::json!(["pub fn run() {}"]));
    assert_eq!([&window["line_count"], &window["first_line"]], [2, 2]);
    assert_eq!(anchored_text["lines"], serde_json::json!(["one", "two"]));
    let mut refused = vec![
        "skipped.txt",
        "../outside.rs",
        "/etc/passwd",
        ".trurlic/project.toml",
        "src",
        "file:src/lib.rs",
        ".env",
        ".git/config",
        ".ssh/id_rsa",
        "node_modules/lib.js",
    ];
    if cfg!(unix) {
        refused.push("src/linked.rs");
    }
    for file in refused {
        let answer = ui.get(&format!("/api/text?file={file}"));

        assert_eq!(answer.status, 422, "{file}: {}", answer.body);
        let refusal: Value = serde_json::from_str(&answer.body).unwrap();
        assert_eq!(refusal["error"]["field"], "file", "{file}");
    }
}

#[test]
fn an_anchored_private_key_is_refused_as_a_place_the_walk_does_not_reach() {
    let project = project();
    let paths = ["deploy/id_ed25519", ".env"];
    for path in paths {
        project.source(path, "kept from the page\n");
    }
    anchored(&project, "keys", &paths, "proposed");
    let ui = Ui::start(project.path(), &[]);
    let refusal = |path: &str| {
        let answer = ui.get(&format!("/api/text?file={path}"));
        assert_eq!(answer.status, 422, "{path}: {}", answer.body);
        let refusal: Value = serde_json::from_str(&answer.body).unwrap();
        refusal["error"].to_string().replace(path, "<path>")
    };

    assert_eq!(refusal("deploy/id_ed25519"), refusal(".env"));
}

/// A server that waits on the FIFO answers past the client's patience,
/// which fails the test.
#[cfg(unix)]
#[test]
fn a_fifo_at_an_anchored_path_is_refused_as_no_regular_file_at_once() {
    let project = project();
    let made = std::process::Command::new("mkfifo")
        .arg(project.path().join("pipe.txt"))
        .status()
        .unwrap();
    assert!(made.success());
    anchored(&project, "piped", &["pipe.txt"], "proposed");
    let ui = Ui::start(project.path(), &[]);

    let answer = ui.get("/api/text?file=pipe.txt");

    assert_eq!(answer.status, 422, "{}", answer.body);
    let refusal: Value = serde_json::from_str(&answer.body).unwrap();
    let message = refusal["error"]["message"].as_str().unwrap();
    assert!(message.contains("is not a regular file"), "{message}");
}

#[test]
fn a_hand_edit_of_a_decision_and_a_commit_each_move_the_stamp_and_the_index_cache_does_not() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let stamp = || ui.json("/api/stamp")["stamp"].as_str().unwrap().to_owned();
    let symbols = project.node(".state/symbols");
    std::fs::remove_dir_all(&symbols).unwrap_or(());
    let first = stamp();

    ui.json("/api/map/frame?file=src/lib.rs");
    let cached = std::fs::read_dir(&symbols).map_or(0, Iterator::count);
    let after_cache = stamp();
    let text = project.read("decisions/keep-store.toml");
    project.write("decisions/keep-store.toml", &text.replace("Rule", "A rule"));
    let after_edit = stamp();
    git(
        project.path(),
        &[
            "commit",
            "--quiet",
            "--allow-empty",
            "--no-verify",
            "-m",
            "next",
        ],
    );
    let after_commit = stamp();

    assert!(cached > 0, "the read wrote no cache entry");
    assert_eq!(after_cache, first);
    assert_ne!(after_edit, after_cache);
    assert_ne!(after_commit, after_edit);
}

#[test]
fn a_port_in_use_is_refused_naming_it() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let port = ui.port.to_string();

    let refused = project.run_refused(&["ui", "--port", &port]);

    assert!(refused.contains(&format!("port {port}")), "{refused}");
}

/// A panic while a request is answered is answered 500 with every header,
/// and the next request is served.
#[cfg(feature = "failpoints")]
#[test]
fn a_panic_in_a_request_is_answered_500_and_the_next_request_is_served() {
    let project = project();
    let ui = Ui::start(project.path(), &[("TRURLIC_FAILPOINT", "graph.loaded:1")]);

    let panicked = ui.get("/api/status");
    let next = ui.get("/api/status");

    assert_eq!(panicked.status, 500, "{}", panicked.body);
    panicked.assert_headers();
    assert!(panicked.body.contains("panicked"), "{}", panicked.body);
    assert_eq!(next.status, 200, "{}", next.body);
}

/// The paths a page's file refers to: in the document, each `src` and
/// `href` but a fragment; in a module, the specifier of each `import`
/// statement, resolved against the module's own directory.
fn references(path: &str, body: &str) -> Vec<String> {
    let quoted = |marker: &str| -> Vec<String> {
        let found = body.match_indices(marker).map(|(at, _)| {
            let rest = &body[at + marker.len()..];
            let end = rest
                .find('"')
                .unwrap_or_else(|| panic!("{path}: {marker} unclosed"));
            rest[..end].to_owned()
        });
        found.filter(|target| !target.starts_with('#')).collect()
    };
    if path == "/" {
        return [quoted(" src=\""), quoted(" href=\"")].concat();
    }
    let statements = body.lines().filter(|line| {
        line.starts_with("} from ") || (line.starts_with("import ") && line.contains('\''))
    });
    let directory = &path[..path.rfind('/').unwrap_or(0)];
    let specifiers = statements.map(|line| match line.split('\'').nth(1) {
        Some(specifier) => format!("{directory}/{}", specifier.trim_start_matches("./")),
        None => panic!("{path}: an import with no quoted specifier: {line}"),
    });
    specifiers.collect()
}

/// From the document, every file it and its modules refer to is served
/// with its type from the server's own origin, and the document holds no
/// script of its own; the forms no file holds are checked over the table
/// itself, in `commands/ui/route.rs`.
#[test]
fn the_page_refers_only_to_files_the_server_serves_and_holds_nothing_inline() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let (mut pending, mut seen) = (vec!["/".to_owned()], BTreeSet::new());
    while let Some(path) = pending.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }

        let answer = ui.get(&path);

        assert_eq!(answer.status, 200, "{path}");
        let kind = match path.rsplit_once('.').map(|(_, suffix)| suffix) {
            None => "text/html; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some(_) => "text/javascript; charset=utf-8",
        };
        assert_eq!(answer.header("Content-Type"), Some(kind), "{path}");
        let body = &answer.body;
        assert!(
            path != "/"
                || body.matches("<script").count()
                    == body.matches("<script type=\"module\" src=\"/").count(),
            "a script of the document's own"
        );
        for target in references(&path, body) {
            assert!(
                target.starts_with('/') && !target.starts_with("//"),
                "{path}: {target}"
            );
            pending.push(target);
        }
    }
    let modules = seen.iter().filter(|path| path.ends_with(".js")).count();
    assert!(modules > 10, "{seen:?}");
}

/// The kind of the refusal `answer` carries as JSON.
fn refused_kind(answer: &Answer) -> String {
    let body: Value = serde_json::from_str(&answer.body)
        .unwrap_or_else(|_| panic!("no JSON refusal: {}", answer.body));
    body["error"]["kind"].as_str().unwrap().to_owned()
}

/// Answers with no token, with the token of an earlier start of the
/// server, or from another origin are refused 403, each by a JSON refusal
/// naming why, and write nothing; each start makes another token.
#[test]
fn answers_without_the_token_with_an_earlier_one_or_from_another_origin_are_refused() {
    let project = project();
    let earlier = Ui::start(project.path(), &[]).token.clone();
    let ui = Ui::start(project.path(), &[]);
    let token = ui.token.clone();
    let body = r#"{"answers":[{"name":"run-app","key":"00000000000000000000000000000000","answer":"reject"}]}"#;
    let headers = ui.page_headers(&token);
    let without = |name: &str| -> Vec<String> {
        let kept = headers.iter().filter(|header| !header.starts_with(name));
        kept.cloned().collect()
    };
    let with = |name: &str, value: &str| -> Vec<String> {
        let mut changed = without(name);
        changed.push(format!("{name}: {value}"));
        changed
    };

    assert_eq!(token.len(), 32, "{token}");
    assert_ne!(token, earlier);
    for (headers, kind) in [
        (without("X-Trurlic-Token"), "token"),
        (with("X-Trurlic-Token", &earlier), "token"),
        (without("Origin"), "origin"),
        (with("Origin", "http://evil.example"), "origin"),
        (
            with("Origin", &format!("http://localhost:{}", ui.port)),
            "origin",
        ),
    ] {
        let answer = ui.post(&headers, body);

        assert_eq!(answer.status, 403, "{headers:?}: {}", answer.body);
        answer.assert_headers();
        assert_eq!(refused_kind(&answer), kind, "{headers:?}");
    }
    assert!(
        project
            .read("decisions/run-app.toml")
            .contains("status = \"proposed\"")
    );
}

/// The target of the address `ui` printed, its path and query.
fn launch_target(ui: &Ui) -> String {
    let origin = format!("http://127.0.0.1:{}", ui.port);
    ui.address.strip_prefix(&origin).unwrap().to_owned()
}

/// A client that proves no token, as a process of another account of this
/// machine is, gets one refusal from the document, from every route by its
/// method, from a path that is no route, with the token of an earlier
/// start, and with the token in a form its path does not take: the same
/// bytes a server of no graph answers, so they name nothing of the
/// project. It writes nothing; the page's other files, which hold nothing
/// of the graph, are served to it.
#[test]
fn a_client_without_the_token_gets_one_refusal_from_the_document_and_every_route() {
    let project = project();
    let earlier = Ui::start(project.path(), &[]).token.clone();
    let ui = Ui::start(project.path(), &[]);
    let elsewhere = Project::without_store();
    let refusal = Ui::start(elsewhere.path(), &[]).get_with("/", "");
    let port = ui.port;
    let body = r#"{"answers":[{"name":"run-app","key":"00000000000000000000000000000000","answer":"reject"}]}"#;
    let origin_only = [
        format!("Origin: http://127.0.0.1:{port}"),
        "Content-Type: application/json".to_owned(),
    ];
    let cookie_only = format!("Cookie: trurlic-token-{port}={}\r\n", ui.token);
    let header_only = format!("X-Trurlic-Token: {}\r\n", ui.token);
    let earlier_cookie = format!("Cookie: trurlic-token-{port}={earlier}\r\n");
    let earlier_header = format!("X-Trurlic-Token: {earlier}\r\n");
    let earlier_launch = format!("/?token={earlier}");
    let strangers: [(&str, &str); 7] = [
        ("/", ""),
        (&earlier_launch, ""),
        ("/", &earlier_cookie),
        ("/", &header_only),
        ("/api/status", &cookie_only),
        ("/api/status", &earlier_header),
        ("/nowhere", ""),
    ];

    let by_route: Vec<(String, Answer)> = routes()
        .into_iter()
        .map(|route| {
            let answer = match route.as_str() {
                "/api/accept" => ui.post(&origin_only, body),
                _ => ui.get_with(&route, ""),
            };
            (route, answer)
        })
        .collect();
    let by_stranger = strangers.map(|(target, headers)| {
        let answer = ui.get_with(target, headers);
        (format!("{target} {headers:?}"), answer)
    });

    assert_eq!(refusal.status, 403, "{}", refusal.body);
    assert_eq!(refused_kind(&refusal), "token");
    assert!(refusal.body.contains("trurlic ui"), "{}", refusal.body);
    for (asked, answer) in by_route.into_iter().chain(by_stranger) {
        assert_eq!(answer.status, 403, "{asked}: {}", answer.body);
        assert_eq!(answer.body, refusal.body, "{asked}");
        answer.assert_headers();
    }
    let script = ui.get_with("/main.js", "");
    assert_eq!(script.status, 200, "{}", script.body);
    assert!(
        project
            .read("decisions/run-app.toml")
            .contains("status = \"proposed\"")
    );
}

/// The address the server prints opens the document, which sets the
/// cookie that opens it again with no token in the address: read by no
/// script, sent with no request another site starts. No other response
/// sets it.
#[test]
fn the_printed_address_opens_the_document_and_its_cookie_opens_it_again() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let cookie = format!("trurlic-token-{}={}", ui.port, ui.token);

    let opened = ui.get_with(&launch_target(&ui), "");
    let again = ui.get_with("/", &format!("Cookie: {cookie}\r\n"));

    assert_eq!(opened.status, 200, "{}", opened.body);
    opened.assert_headers();
    let set = format!("{cookie}; HttpOnly; SameSite=Strict; Path=/");
    assert_eq!(opened.header("Set-Cookie"), Some(set.as_str()));
    assert_eq!(again.status, 200, "{}", again.body);
    assert_eq!(again.body, opened.body);
    assert_eq!(ui.get("/api/stamp").header("Set-Cookie"), None);
}

/// The token is printed once, in the address, and is in no diagnostic and
/// in no response but the document's: its element for the page and its
/// cookie. Not in a route's result or refusal, a file of the page, or a
/// refusal of the server, asked with the token or without it.
#[test]
fn the_token_is_printed_in_the_address_alone_and_answered_in_the_document_alone() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let token = ui.token.clone();
    let launch = launch_target(&ui);
    let mut targets: Vec<String> = routes()
        .into_iter()
        .filter(|route| route != "/api/accept")
        .collect();
    targets.extend(["/main.js", "/nowhere", "/?a=%zz"].map(str::to_owned));
    let mut answers: Vec<(String, Answer)> = Vec::new();
    for target in &targets {
        answers.push((format!("{target} proven"), ui.get(target)));
        answers.push((format!("{target} unproven"), ui.get_with(target, "")));
    }
    for headers in [ui.page_headers(&token), ui.page_headers("0")] {
        answers.push((
            format!("{headers:?}"),
            ui.post(&headers, r#"{"answers":[]}"#),
        ));
    }

    let document = ui.get_with(&launch, "");

    for (asked, answer) in &answers {
        assert!(!answer.body.contains(&token), "{asked}: {}", answer.body);
        for (name, value) in &answer.headers {
            assert!(!value.contains(&token), "{asked}: {name}");
        }
    }
    assert_eq!(document.body.matches(&token).count(), 1);
    let (_, rest) = document.body.split_once(&token).unwrap();
    assert!(rest.starts_with("\">"), "the token outside its element");
    let cookie = document.header("Set-Cookie").unwrap_or_default();
    assert!(cookie.contains(&token), "{cookie}");
    let (output, log) = ui.stop();
    assert_eq!(output, Vec::<String>::new());
    assert!(log.iter().all(|line| !line.contains(&token)), "{log:?}");
}

/// A body past its bound, of another type, or that is no JSON object is
/// refused 400 by a JSON refusal, and so is one that arrives short.
#[test]
fn answers_whose_body_is_past_its_bound_or_no_json_object_are_refused_400() {
    let project = project();
    let ui = Ui::start(project.path(), &[]);
    let headers = ui.page_headers(&ui.token);
    let past = format!("{{\"answers\":\"{}\"}}", "a".repeat(64 * 1024));
    let mut plain = headers.clone();
    plain.retain(|header| !header.starts_with("Content-Type"));
    plain.push("Content-Type: text/plain".to_owned());

    for (headers, body) in [
        (&headers, past.as_str()),
        (&headers, "[]"),
        (&headers, "{not json"),
        (&plain, "{}"),
    ] {
        let answer = ui.post(headers, body);

        assert_eq!(answer.status, 400, "{body:.40}: {}", answer.body);
        assert_eq!(refused_kind(&answer), "body");
    }
}

/// Answers the page posts with its token, each by the key `status` gave,
/// are written as given through the page: an accept records `ui`, an
/// accept of a decision whose anchor names a file not written is refused
/// as planned, an answer by a key its text no longer has as changed.
#[test]
fn answers_posted_with_the_token_are_written_as_given_through_the_page() {
    let project = project();
    anchored(&project, "keep-run", &["src/store.rs::run"], "proposed");
    anchored(&project, "keep-moved", &["src/store.rs::keep"], "proposed");
    project.run_ok(&["fmt"]);
    let ui = Ui::start(project.path(), &[]);
    let queue = ui.json("/api/status?section=queue");
    let key = |name: &str| -> String {
        let items = queue["queue"]["items"].as_array().unwrap();
        let item = items.iter().find(|item| item["decision"] == name).unwrap();
        item["key"].as_str().unwrap().to_owned()
    };
    let moved = project.read("decisions/keep-moved.toml");
    project.write(
        "decisions/keep-moved.toml",
        &moved.replace("Rule keep-moved", "Rule keep-moved, reworded"),
    );
    let body = serde_json::json!({ "answers": [
        { "name": "keep-run", "key": key("keep-run"), "answer": "accept" },
        { "name": "run-app", "key": key("run-app"), "answer": "accept" },
        { "name": "keep-moved", "key": key("keep-moved"), "answer": "accept" },
    ]});

    let answer = ui.post(&ui.page_headers(&ui.token), &body.to_string());

    assert_eq!(answer.status, 200, "{}", answer.body);
    let result: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(
        result["answered"],
        serde_json::json!([{ "decision": "keep-run", "outcome": "accepted" }])
    );
    let mut refused: Vec<(String, String)> = result["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["decision"].as_str().unwrap().to_owned(),
                item["kind"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    refused.sort();
    assert_eq!(
        refused,
        [
            ("keep-moved".to_owned(), "changed".to_owned()),
            ("run-app".to_owned(), "planned".to_owned())
        ]
    );
    let written = project.read("decisions/keep-run.toml");
    assert!(written.contains("accepted_via = \"ui\""), "{written}");
}
