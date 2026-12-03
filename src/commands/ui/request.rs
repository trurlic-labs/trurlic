//! A request as the UI's server reads it: its head, read within a bound of
//! bytes for the request line and for the header block and one bound of
//! time for the whole request, then parsed into the path and the decoded
//! query of a `GET`, or the body of the one `POST`, from a browser on this
//! machine.
//!
//! HTTP/1.1 alone, one request a connection. A `GET` has no body: one that
//! states one, by `Content-Length` other than 0 or by `Transfer-Encoding`,
//! is malformed, as is every line that breaks the grammar, so nothing the
//! server reads is guessed at. `Host` must be the loopback name the server
//! is reached by, with its port: a page another site serves cannot reach
//! the server through a name of its own that resolves to this machine. A
//! request whose browser says another site sent it, by `Sec-Fetch-Site`,
//! is refused before it costs a route's work.
//!
//! The token the server made at its start is printed in its
//! [`Server::launch_address`] alone, and a request proves it or gets
//! nothing of the graph: the document by the launch address's query or by
//! the cookie it was served with, every other path by `X-Trurlic-Token`,
//! which the page sends with every request and no request a browser makes
//! by itself carries. A `GET` that proves nothing is [`Request::Unproven`].
//!
//! The one `POST`, at [`ANSWERS_PATH`], carries the owner's answers. It
//! must carry the token in `X-Trurlic-Token`; its `Origin` must be
//! `http://` and the `Host` it names, so a page of another origin, a name
//! rebound to this machine's address among them, cannot post; and its body
//! is JSON of at most [`MAX_ANSWERS_BODY_BYTES`], by `Content-Length` in
//! digits alone, read within the same bound of time as the head. `Origin`
//! and `X-Trurlic-Token` given twice, as `Host`, are malformed.

use std::fmt;
use std::io::{ErrorKind, Read};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// The path of the one `POST`: the owner's answers.
pub(super) const ANSWERS_PATH: &str = "/api/accept";

/// The path of the page's document, which holds the token and the name of
/// the graph: served to a request that proves the token alone.
pub(super) const DOCUMENT_PATH: &str = "/";

/// The key of the launch address's query that carries the token.
const TOKEN_KEY: &str = "token";

/// The most bytes of a request line, its line break apart: the longest
/// path a file system names, 4,096 bytes, percent-encoded at three bytes
/// each, with room for the other arguments a query carries.
pub(super) const MAX_REQUEST_LINE_BYTES: usize = 16 * 1024;

/// The most bytes of the header block, its closing blank line included: a
/// browser's headers on a loopback name run to a few KiB, cookies other
/// local servers set for the name included, which no port separates.
pub(super) const MAX_HEADER_BYTES: usize = 32 * 1024;

/// How long a client may take to send the whole head of its request: a
/// browser on this machine sends it at once, so a client still sending
/// after this is slow on purpose or gone, and holds a connection the
/// page needs.
pub(super) const READ_TIME_BOUND: Duration = Duration::from_secs(5);

/// The most bytes of the body of the owner's answers: two hundred answers
/// of a name, a key and an answer, with room to spare.
pub(super) const MAX_ANSWERS_BODY_BYTES: usize = 64 * 1024;

/// The one version the server reads.
const VERSION: &str = "HTTP/1.1";

/// The loopback names a request may name the server by: the address it
/// binds, and the name every system resolves to it.
const HOSTS: [&str; 2] = ["127.0.0.1", "localhost"];

/// A request the server answers: the path of its target and its query,
/// or the owner's answers.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Request {
    /// A `GET` that proves the token.
    Get {
        path: String,
        /// Each pair of the query, decoded, in order; a key given twice is
        /// the route's to judge, as only an array's may be.
        query: Vec<(String, String)>,
    },
    /// A `GET` that proves no token: answered with a file of the page that
    /// is not the document, or refused as [`Refused::Token`].
    Unproven { path: String },
    /// The `POST` of the owner's answers, its body of this many bytes yet
    /// to read.
    Answers { length: usize },
}

/// The head of a request and the bytes read past it, with the time by
/// which the whole request must have arrived.
pub(super) struct Incoming {
    pub(super) head: Vec<u8>,
    rest: Vec<u8>,
    deadline: Instant,
}

/// Why a whole head is refused, each with the status that answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Refused {
    /// The head breaks the grammar: answered 400.
    Malformed(Malformed),
    /// `Host` names another server: answered 403.
    Host,
    /// The browser says another site sent it: answered 403.
    CrossSite,
    /// A method other than `GET`, or `POST` at another path than
    /// [`ANSWERS_PATH`]: answered 405.
    Method,
    /// A `GET` at [`ANSWERS_PATH`]: answered 405.
    PostOnly,
    /// The answers' `Origin` is absent or not the server's own: answered
    /// 403.
    Origin,
    /// A request for the graph proves no token, or another than the
    /// server's: answered 403, alike for every path.
    Token,
    /// The answers' body is not JSON of a stated length within its bound:
    /// answered 400.
    Body,
}

/// What breaks the grammar of a head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Malformed {
    /// Not a method, a target and `HTTP/1.1` parted by one space each, in
    /// visible ASCII, ended by CR LF.
    RequestLine,
    /// A target that is no path from `/`.
    Target,
    /// A header line that is no name, a colon and a value ended by CR LF.
    Header,
    /// No `Host`, or two.
    Host,
    /// A header the server reads once given twice: `Origin` or
    /// `X-Trurlic-Token`.
    Twice(&'static str),
    /// A body is stated.
    Body,
    /// The query does not decode.
    Query(QueryFault),
}

/// Why a query does not decode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum QueryFault {
    /// A pair with no `=`, or an empty key.
    Pair,
    /// A `%` not followed by two hex digits.
    Escape,
    /// Its decoded bytes are not UTF-8.
    NotUtf8,
    /// A NUL byte.
    Nul,
}

/// What a 400 says of the fault.
impl fmt::Display for Malformed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RequestLine => f.write_str("the request line is not `GET <target> HTTP/1.1`"),
            Self::Target => f.write_str("the target is no path from `/`"),
            Self::Header => f.write_str("a header line is not `<name>: <value>`"),
            Self::Host => f.write_str("a request names one `Host`"),
            Self::Twice(name) => write!(f, "a request names one `{name}`"),
            Self::Body => f.write_str("a request has no body"),
            Self::Query(QueryFault::Pair) => f.write_str("a pair of the query is not `<key>=`"),
            Self::Query(QueryFault::Escape) => {
                f.write_str("a `%` of the query is not followed by two hex digits")
            }
            Self::Query(QueryFault::NotUtf8) => f.write_str("the query decodes to no UTF-8"),
            Self::Query(QueryFault::Nul) => f.write_str("the query holds a NUL byte"),
        }
    }
}

/// Read the head of the request on `stream`, within the bounds above: its
/// bytes to the blank line that ends it, or to a line feed with no
/// carriage return before it, which [`parse`] refuses, with what was read
/// past it. `None` when the client passes a bound, closes the connection
/// first, or the read fails: the connection is closed with no answer.
pub(super) fn read_head(stream: &mut TcpStream) -> Option<Incoming> {
    let deadline = Instant::now() + READ_TIME_BOUND;
    let mut head = Vec::new();
    let mut scan = Scan::default();
    loop {
        match scan.next(&head) {
            Scanned::Ends(end) => {
                let rest = head.split_off(end);
                return Some(Incoming {
                    head,
                    rest,
                    deadline,
                });
            }
            Scanned::Past => return None,
            Scanned::Partial => {}
        }
        if !read_more(stream, &mut head, deadline)? {
            return None;
        }
    }
}

/// The body of `length` bytes that follows `incoming`'s head on `stream`,
/// read by the request's deadline; `None` when the client sends less or
/// more by then, closes first, or the read fails.
pub(super) fn read_body(
    stream: &mut TcpStream,
    incoming: Incoming,
    length: usize,
) -> Option<Vec<u8>> {
    let Incoming {
        rest: mut body,
        deadline,
        ..
    } = incoming;
    while body.len() < length {
        if !read_more(stream, &mut body, deadline)? {
            return None;
        }
    }
    (body.len() == length).then_some(body)
}

/// Read what `stream` gives by `deadline` onto `bytes`: `Some(false)` when
/// the client closed, `None` past the deadline or when the read fails.
fn read_more(stream: &mut TcpStream, bytes: &mut Vec<u8>, deadline: Instant) -> Option<bool> {
    let mut chunk = [0; 4096];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        stream.set_read_timeout(Some(left)).ok()?;
        match stream.read(&mut chunk) {
            Ok(0) => return Some(false),
            Ok(read) => {
                bytes.extend(chunk.iter().take(read));
                return Some(true);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            // Past the deadline, or a read that failed.
            Err(_) => return None,
        }
    }
}

/// How far the bytes of a head read so far go.
#[derive(Debug, PartialEq, Eq)]
enum Scanned {
    /// The head may still end within the bounds.
    Partial,
    /// It ends at this offset.
    Ends(usize),
    /// It passed a bound of bytes.
    Past,
}

/// A head's bytes looked at as they arrive, each once: the next to look
/// at, and where the request line ends once a line feed was met.
#[derive(Debug, Default)]
struct Scan {
    at: usize,
    line_end: Option<usize>,
}

impl Scan {
    /// How far `bytes`, the head read so far, goes, looking at the bytes
    /// after those looked at before. A head ends after its blank line, or
    /// after a line feed with no carriage return before it.
    fn next(&mut self, bytes: &[u8]) -> Scanned {
        while let Some(&byte) = bytes.get(self.at) {
            let at = self.at;
            self.at += 1;
            if byte != b'\n' {
                continue;
            }
            let crlf_at = at
                .checked_sub(1)
                .filter(|&cr| bytes.get(cr) == Some(&b'\r'));
            let Some(crlf_at) = crlf_at else {
                return Scanned::Ends(at + 1);
            };
            match self.line_end {
                None if crlf_at > MAX_REQUEST_LINE_BYTES => return Scanned::Past,
                None => self.line_end = Some(crlf_at),
                Some(line_end) if at >= 3 && bytes.get(at - 3..at - 1) == Some(b"\r\n") => {
                    let block = at + 1 - (line_end + 2);
                    return match block > MAX_HEADER_BYTES {
                        true => Scanned::Past,
                        false => Scanned::Ends(at + 1),
                    };
                }
                Some(_) => {}
            }
        }
        match self.line_end {
            None if bytes.len() > MAX_REQUEST_LINE_BYTES + 1 => Scanned::Past,
            Some(line_end) if bytes.len() - (line_end + 2) > MAX_HEADER_BYTES => Scanned::Past,
            None | Some(_) => Scanned::Partial,
        }
    }
}

/// The server a request must reach: the port it is bound to, and the
/// token it made at its start, which a request for the graph must prove.
#[derive(Debug, Clone, Copy)]
pub(super) struct Server<'s> {
    pub(super) port: u16,
    pub(super) token: &'s str,
}

impl Server<'_> {
    /// The address `trurlic ui` prints: the document's, its query the
    /// token, the one target that carries the token.
    pub(super) fn launch_address(self) -> String {
        format!(
            "http://127.0.0.1:{}{DOCUMENT_PATH}?{TOKEN_KEY}={}",
            self.port, self.token
        )
    }

    /// The name of the cookie the document is served with and opened
    /// again by. A browser sends every cookie of a host to each of its
    /// ports, so the port is in the name, and the servers of two ports
    /// keep a cookie each.
    pub(super) fn cookie_name(self) -> String {
        format!("trurlic-token-{}", self.port)
    }

    /// Whether the server admits a `GET` of `path` with `query` and
    /// `headers` as proving its token: the document by the launch
    /// address's query or by the cookie, every other path by
    /// `X-Trurlic-Token` alone, each value compared by [`same`].
    fn admits(self, path: &str, query: &[(String, String)], headers: &Headers) -> bool {
        let token = self.token.as_bytes();
        if path != DOCUMENT_PATH {
            let given = headers.token.as_deref().unwrap_or_default();
            return same(given.as_bytes(), token);
        }
        let launched = query
            .iter()
            .any(|(key, value)| key == TOKEN_KEY && same(value.as_bytes(), token));
        let name = self.cookie_name();
        let pairs = headers.cookies.iter().flat_map(|line| line.split(';'));
        let kept = pairs
            .filter_map(|pair| pair.trim().split_once('='))
            .any(|(key, value)| key == name && same(value.as_bytes(), token));
        launched || kept
    }
}

/// The request `head` holds, a head [`read_head`] read, for `server`: the
/// grammar first, then `Host` and the site the browser says sent it, then
/// the method and the path, then the token; for the answers, then
/// `Origin` and the body's framing.
pub(super) fn parse(head: &[u8], server: Server<'_>) -> Result<Request, Refused> {
    let malformed = |fault| Refused::Malformed(fault);
    let head = head.strip_suffix(b"\r\n").unwrap_or(head);
    let mut lines = head.split_inclusive(|&byte| byte == b'\n');
    let line = lines.next().unwrap_or_default();
    let (method, target) = request_line(line).ok_or(malformed(Malformed::RequestLine))?;
    let headers = headers(lines).map_err(malformed)?;
    if !names_server(&headers.host, server.port) {
        return Err(Refused::Host);
    }
    if headers.from_another_site {
        return Err(Refused::CrossSite);
    }
    match method {
        "GET" => {}
        "POST" if target == ANSWERS_PATH => return answers(&headers, server.token),
        _ => return Err(Refused::Method),
    }
    if headers.body.is_some() {
        return Err(malformed(Malformed::Body));
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if !path.starts_with('/') || target.contains('#') {
        return Err(malformed(Malformed::Target));
    }
    if path == ANSWERS_PATH {
        return Err(Refused::PostOnly);
    }
    let query = decoded_query(query).map_err(|fault| malformed(Malformed::Query(fault)))?;
    let path = path.to_owned();
    Ok(match server.admits(&path, &query, &headers) {
        true => Request::Get { path, query },
        false => Request::Unproven { path },
    })
}

/// The `POST` of the owner's answers `headers` frame, for a server whose
/// token is `token`: its token the server's, its `Origin` the server's
/// own, its body JSON of a length within its bound.
fn answers(headers: &Headers, token: &str) -> Result<Request, Refused> {
    let given = headers.token.as_deref().unwrap_or_default();
    if !same(given.as_bytes(), token.as_bytes()) {
        return Err(Refused::Token);
    }
    let own = format!("http://{}", headers.host);
    if headers.origin.as_deref() != Some(own.as_str()) {
        return Err(Refused::Origin);
    }
    let json = headers.content_type.as_deref().is_some_and(|kind| {
        let kind = kind.split(';').next().unwrap_or_default();
        kind.trim().eq_ignore_ascii_case("application/json")
    });
    match headers.body {
        Some(Body::Length(length)) if json && length <= MAX_ANSWERS_BODY_BYTES => {
            Ok(Request::Answers { length })
        }
        Some(Body::Length(_) | Body::Other) | None => Err(Refused::Body),
    }
}

/// Whether `given` and `own` are equal, compared to the end whatever
/// differs, so the time taken says nothing of where they part.
fn same(given: &[u8], own: &[u8]) -> bool {
    let differ = given
        .iter()
        .zip(own)
        .fold(0, |differ, (a, b)| differ | (a ^ b));
    given.len() == own.len() && differ == 0
}

/// The method and the target of a request line, `line` with its line
/// break; `None` when it breaks the grammar. The version must be HTTP/1.1.
fn request_line(line: &[u8]) -> Option<(&str, &str)> {
    let line = std::str::from_utf8(line.strip_suffix(b"\r\n")?).ok()?;
    if !line
        .bytes()
        .all(|byte| byte.is_ascii_graphic() || byte == b' ')
    {
        return None;
    }
    let mut parts = line.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || !is_token(method) || target.is_empty() || version != VERSION {
        return None;
    }
    Some((method, target))
}

/// The headers of a request the server reads.
#[derive(Default)]
struct Headers {
    host: String,
    /// Whether `Sec-Fetch-Site` says another site sent the request:
    /// `cross-site`, or `same-site`, another port of this machine's name.
    from_another_site: bool,
    origin: Option<String>,
    /// `X-Trurlic-Token`.
    token: Option<String>,
    /// The value of each `Cookie` line, in order.
    cookies: Vec<String>,
    content_type: Option<String>,
    /// The body stated; none for no body, `Content-Length: 0` among it.
    body: Option<Body>,
}

/// A body a head states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Body {
    /// By `Content-Length`, once.
    Length(usize),
    /// By `Transfer-Encoding`, by two lengths or by one that is not
    /// digits alone.
    Other,
}

/// The headers of a head's header `lines`, each with its line break:
/// refused when a line is no header, when no `Host` or two are given, or
/// when `Origin` or `X-Trurlic-Token` is given twice.
fn headers<'h>(lines: impl Iterator<Item = &'h [u8]>) -> Result<Headers, Malformed> {
    let mut host = None;
    let mut headers = Headers::default();
    for line in lines {
        let line = line.strip_suffix(b"\r\n").ok_or(Malformed::Header)?;
        let (name, value) = header(line).ok_or(Malformed::Header)?;
        let is = |known: &str| name.eq_ignore_ascii_case(known);
        if is("host") {
            if host.replace(value).is_some() {
                return Err(Malformed::Host);
            }
        } else if is("sec-fetch-site") {
            headers.from_another_site |= ["cross-site", "same-site"].contains(&value.as_str());
        } else if is("origin") {
            once(&mut headers.origin, value, "Origin")?;
        } else if is("x-trurlic-token") {
            once(&mut headers.token, value, "X-Trurlic-Token")?;
        } else if is("cookie") {
            headers.cookies.push(value);
        } else if is("content-type") {
            headers.content_type = Some(value);
        } else if is("transfer-encoding") {
            headers.body = Some(Body::Other);
        } else if is("content-length") {
            let digits = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
            let length = value.parse::<usize>().ok().filter(|_| digits);
            headers.body = match (headers.body, length) {
                (None, Some(0)) => None,
                (None, Some(length)) => Some(Body::Length(length)),
                // A second length, a length beside an encoding, or no number.
                (_, _) => Some(Body::Other),
            };
        }
    }
    headers.host = host.ok_or(Malformed::Host)?;
    Ok(headers)
}

/// `value` the one of the header `name`, held in `slot`; refused when the
/// slot holds one already.
fn once(slot: &mut Option<String>, value: String, name: &'static str) -> Result<(), Malformed> {
    match slot.replace(value) {
        Some(_) => Err(Malformed::Twice(name)),
        None => Ok(()),
    }
}

/// The name and the value of a header `line`: a token, a colon, then the
/// value with no control character but a tab, its blanks around it cut.
/// Bytes past ASCII are read as Latin-1, as a header's obsolete text is.
fn header(line: &[u8]) -> Option<(&str, String)> {
    let colon = line.iter().position(|&byte| byte == b':')?;
    let name = std::str::from_utf8(line.get(..colon)?).ok()?;
    let value = line.get(colon + 1..)?;
    let control = |byte: &u8| byte.is_ascii_control() && *byte != b'\t';
    if !is_token(name) || value.iter().any(control) {
        return None;
    }
    let value: String = value.iter().map(|&byte| char::from(byte)).collect();
    Some((name, value.trim_matches([' ', '\t']).to_owned()))
}

/// Whether `text` is an HTTP token: a method or a header's name.
fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

/// Whether `host`, a request's `Host`, names the server bound to `port`:
/// a loopback name of [`HOSTS`] with the port, which a browser leaves out
/// for port 80 alone.
fn names_server(host: &str, port: u16) -> bool {
    let (name, given) = match host.rsplit_once(':') {
        Some((name, given)) => (name, given.parse::<u16>().ok()),
        None => (host, (port == 80).then_some(80)),
    };
    given == Some(port)
        && HOSTS
            .iter()
            .any(|loopback| name.eq_ignore_ascii_case(loopback))
}

/// The pairs of `query`, each `key=value` and parted by `&`, decoded as a
/// form encodes them: `+` a space, `%` and two hex digits a byte.
fn decoded_query(query: &str) -> Result<Vec<(String, String)>, QueryFault> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    if query.is_empty() {
        return Ok(pairs);
    }
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').ok_or(QueryFault::Pair)?;
        let key = decoded(key)?;
        if key.is_empty() {
            return Err(QueryFault::Pair);
        }
        pairs.push((key, decoded(value)?));
    }
    Ok(pairs)
}

/// `text`, a key or a value of a query, decoded.
fn decoded(text: &str) -> Result<String, QueryFault> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'+' => b' ',
            b'%' => {
                let high = rest.next().and_then(hex).ok_or(QueryFault::Escape)?;
                let low = rest.next().and_then(hex).ok_or(QueryFault::Escape)?;
                high << 4 | low
            }
            byte => byte,
        });
    }
    if bytes.contains(&0) {
        return Err(QueryFault::Nul);
    }
    String::from_utf8(bytes).or(Err(QueryFault::NotUtf8))
}

/// The value of a hex digit.
fn hex(digit: u8) -> Option<u8> {
    char::from(digit)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORT: u16 = 7000;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    const SERVER: Server<'static> = Server {
        port: PORT,
        token: TOKEN,
    };

    /// The path and the query of a `GET`.
    fn got(request: Result<Request, Refused>) -> (String, Vec<(String, String)>) {
        match request {
            Ok(Request::Get { path, query }) => (path, query),
            other => panic!("{other:?}"),
        }
    }

    fn head(request_line: &str, headers: &[&str]) -> Vec<u8> {
        let mut text = format!("{request_line}\r\n");
        for header in headers {
            text.push_str(header);
            text.push_str("\r\n");
        }
        text.push_str("\r\n");
        text.into_bytes()
    }

    /// `X-Trurlic-Token` with the server's token.
    const TOKEN_HEADER: &str = "X-Trurlic-Token: 0123456789abcdef0123456789abcdef";

    /// The cookie of the server's document with its token.
    const COOKIE: &str = "Cookie: trurlic-token-7000=0123456789abcdef0123456789abcdef";

    /// A `GET` of `target` that proves the token whatever its path.
    fn get(target: &str) -> Result<Request, Refused> {
        let headers = ["Host: 127.0.0.1:7000", TOKEN_HEADER, COOKIE];
        parse(&head(&format!("GET {target} HTTP/1.1"), &headers), SERVER)
    }

    /// Whether a `GET` of `target` with `headers` beside its `Host` proves
    /// the token.
    fn proven(target: &str, headers: &[&str]) -> bool {
        let headers = [&["Host: 127.0.0.1:7000"], headers].concat();
        match parse(&head(&format!("GET {target} HTTP/1.1"), &headers), SERVER) {
            Ok(Request::Get { .. }) => true,
            Ok(Request::Unproven { path }) => {
                assert_eq!(path, target.split('?').next().unwrap());
                false
            }
            other => panic!("{target}: {other:?}"),
        }
    }

    #[test]
    fn a_route_proves_the_token_by_x_trurlic_token_alone() {
        let earlier = "X-Trurlic-Token: 1123456789abcdef0123456789abcdef";
        let short = "X-Trurlic-Token: 0123456789abcdef0123456789abcde";
        let query = format!("/api/status?token={TOKEN}");

        assert!(proven("/api/status", &[TOKEN_HEADER]));
        assert!(proven("/api/nowhere", &[TOKEN_HEADER]));
        assert!(!proven("/api/status", &[]));
        assert!(!proven("/api/status", &[earlier]));
        assert!(!proven("/api/status", &[short]));
        assert!(!proven("/api/status", &[COOKIE]));
        assert!(!proven(&query, &[]));
    }

    /// The query of the launch address or the cookie of this port, among
    /// others and on any line, opens the document; the header, a cookie of
    /// another port and one of another token do not.
    #[test]
    fn the_document_proves_the_token_by_the_launch_query_or_the_cookie_of_its_port() {
        let launch = SERVER.launch_address();
        let launch = launch.strip_prefix("http://127.0.0.1:7000").unwrap();
        let among = format!("Cookie: a=b; trurlic-token-7000={TOKEN}; c=d");
        let other_port = format!("Cookie: trurlic-token-7001={TOKEN}");
        let other_token = "Cookie: trurlic-token-7000=1123456789abcdef0123456789abcdef";

        assert!(proven(launch, &[]));
        assert!(proven("/", &[COOKIE]));
        assert!(proven("/", &[&among]));
        assert!(proven("/", &["Cookie: a=b", other_token, COOKIE]));
        assert!(!proven("/", &[]));
        assert!(!proven("/?token=0123", &[]));
        assert!(!proven("/", &[TOKEN_HEADER]));
        assert!(!proven("/", &[&other_port]));
        assert!(!proven("/", &[other_token]));
    }

    #[test]
    fn a_get_by_a_loopback_name_with_the_port_is_read_with_its_decoded_query() {
        for host in ["127.0.0.1:7000", "localhost:7000", "LocalHost:7000"] {
            let header = format!("Host: {host}");
            let head = head(
                "GET /api/status?name=a+b%2Fc&from=%C3%A9 HTTP/1.1",
                &[&header, TOKEN_HEADER],
            );

            let (path, query_read) = got(parse(&head, SERVER));

            assert_eq!(path, "/api/status");
            let query = [("name", "a b/c"), ("from", "\u{e9}")]
                .map(|(key, value)| (key.to_owned(), value.to_owned()));
            assert_eq!(query_read, query);
        }
    }

    #[test]
    fn a_host_that_is_not_a_loopback_name_with_the_port_is_refused() {
        for host in [
            "evil.example:7000",
            "127.0.0.1",
            "127.0.0.1:7001",
            "[::1]:7000",
            "127.0.0.1.evil.example:7000",
            "localhost:7000:7000",
        ] {
            let header = format!("Host: {host}");
            let refused = parse(&head("GET / HTTP/1.1", &[&header]), SERVER);

            assert_eq!(refused, Err(Refused::Host), "{host}");
        }
        let at_80 = Server { port: 80, ..SERVER };
        let at_80 = parse(&head("GET / HTTP/1.1", &["Host: localhost"]), at_80);
        assert_eq!(at_80, Ok(Request::Unproven { path: "/".into() }));
    }

    /// The headers of the owner's answers as the page sends them, with
    /// `others` after.
    fn answers(others: &[&str]) -> Vec<u8> {
        let mut headers = vec![
            "Host: localhost:7000",
            "Origin: http://localhost:7000",
            "Content-Type: application/json",
            "Content-Length: 12",
        ];
        let token = format!("X-Trurlic-Token: {TOKEN}");
        headers.push(&token);
        headers.extend(others);
        head("POST /api/accept HTTP/1.1", &headers)
    }

    #[test]
    fn the_answers_from_the_server_s_own_origin_with_its_token_are_read_by_their_length() {
        assert_eq!(
            parse(&answers(&[]), SERVER),
            Ok(Request::Answers { length: 12 })
        );
    }

    /// Each header of the answers that is missing or not the server's
    /// refuses them, the token before the origin, the origin before the
    /// body; a `GET` of their path is refused as no `GET` route.
    #[test]
    fn answers_from_another_origin_without_the_token_or_with_another_body_are_refused() {
        let replace = |name: &str, value: Option<&str>| {
            let text = String::from_utf8(answers(&[])).unwrap();
            let kept: Vec<&str> = text
                .split("\r\n")
                .skip(1)
                .filter(|line| !line.is_empty() && !line.starts_with(name))
                .collect();
            let mut lines: Vec<String> = kept.into_iter().map(str::to_owned).collect();
            if let Some(value) = value {
                lines.push(format!("{name}: {value}"));
            }
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            parse(&head("POST /api/accept HTTP/1.1", &lines), SERVER)
        };
        let past = (MAX_ANSWERS_BODY_BYTES + 1).to_string();
        let other_token = "1".repeat(TOKEN.len());
        let cases: [(&str, Option<&str>, Refused); 10] = [
            ("Origin", None, Refused::Origin),
            ("Origin", Some("http://evil.example"), Refused::Origin),
            ("Origin", Some("http://127.0.0.1:7000"), Refused::Origin),
            ("Origin", Some("null"), Refused::Origin),
            ("X-Trurlic-Token", None, Refused::Token),
            ("X-Trurlic-Token", Some(&other_token), Refused::Token),
            ("X-Trurlic-Token", Some("0123"), Refused::Token),
            ("Content-Type", Some("text/plain"), Refused::Body),
            ("Content-Length", None, Refused::Body),
            ("Content-Length", Some(&past), Refused::Body),
        ];
        for (name, value, refused) in cases {
            assert_eq!(replace(name, value), Err(refused), "{name}: {value:?}");
        }
        let stranger = [
            "Host: localhost:7000",
            "Origin: http://evil.example",
            "Content-Type: application/json",
            "Content-Length: 12",
        ];
        let stranger = parse(&head("POST /api/accept HTTP/1.1", &stranger), SERVER);
        assert_eq!(stranger, Err(Refused::Token));
        let chunked = parse(&answers(&["Transfer-Encoding: chunked"]), SERVER);
        assert_eq!(chunked, Err(Refused::Body));
        let get = parse(
            &head("GET /api/accept HTTP/1.1", &["Host: localhost:7000"]),
            SERVER,
        );
        assert_eq!(get, Err(Refused::PostOnly));
        let elsewhere = parse(
            &head("POST /api/status HTTP/1.1", &["Host: localhost:7000"]),
            SERVER,
        );
        assert_eq!(elsewhere, Err(Refused::Method));
    }

    /// `Origin` or the token given twice is malformed, whichever value
    /// comes last, as `Host` given twice is; a length with a sign or a
    /// blank inside is no length.
    #[test]
    fn answers_with_a_header_given_twice_or_a_length_not_digits_alone_are_refused() {
        let token = format!("X-Trurlic-Token: {TOKEN}");
        for (twice, name) in [
            ("Origin: http://evil.example", "Origin"),
            ("Origin: http://localhost:7000", "Origin"),
            (token.as_str(), "X-Trurlic-Token"),
        ] {
            let refused = parse(&answers(&[twice]), SERVER);

            assert_eq!(
                refused,
                Err(Refused::Malformed(Malformed::Twice(name))),
                "{twice}"
            );
        }
        for length in ["+12", "1 2", "0x0c", ""] {
            let text = String::from_utf8(answers(&[])).unwrap();
            let line = format!("Content-Length: {length}");
            let text = text.replace("Content-Length: 12", &line);

            assert_eq!(
                parse(text.as_bytes(), SERVER),
                Err(Refused::Body),
                "{length:?}"
            );
        }
    }

    #[test]
    fn a_method_other_than_get_is_refused_after_the_host() {
        for method in ["POST", "HEAD", "OPTIONS", "PUT"] {
            let line = format!("{method} / HTTP/1.1");
            let ours = parse(&head(&line, &["Host: 127.0.0.1:7000"]), SERVER);
            let foreign = parse(&head(&line, &["Host: evil.example:7000"]), SERVER);

            assert_eq!(ours, Err(Refused::Method), "{method}");
            assert_eq!(foreign, Err(Refused::Host), "{method}");
        }
    }

    #[test]
    fn a_request_line_that_breaks_the_grammar_is_malformed() {
        for line in [
            "GET / HTTP/1.0",
            "GET / HTTP/2",
            "GET /",
            "GET  / HTTP/1.1",
            "GET / HTTP/1.1 extra",
            "G(T / HTTP/1.1",
            "GET /\u{e9} HTTP/1.1",
            "GET /\t HTTP/1.1",
            "",
            "\u{0}\u{1}\u{2}",
        ] {
            let refused = parse(&head(line, &["Host: 127.0.0.1:7000"]), SERVER);

            let expected = Err(Refused::Malformed(Malformed::RequestLine));
            assert_eq!(refused, expected, "{line:?}");
        }
    }

    #[test]
    fn a_header_block_that_breaks_the_grammar_or_states_a_body_is_malformed() {
        let cases: [(&[&str], Malformed); 8] = [
            (&[], Malformed::Host),
            (
                &["Host: 127.0.0.1:7000", "Host: 127.0.0.1:7000"],
                Malformed::Host,
            ),
            (&["Host: 127.0.0.1:7000", "no colon"], Malformed::Header),
            (
                &["Host: 127.0.0.1:7000", " folded: value"],
                Malformed::Header,
            ),
            (&["Host: 127.0.0.1:7000", "X: a\u{1}b"], Malformed::Header),
            (
                &["Host: 127.0.0.1:7000", "Content-Length: 5"],
                Malformed::Body,
            ),
            (
                &["Host: 127.0.0.1:7000", "Transfer-Encoding: chunked"],
                Malformed::Body,
            ),
            (&["Host: 127.0.0.1:7000", "Bad Name: x"], Malformed::Header),
        ];
        for (headers, fault) in cases {
            let refused = parse(&head("GET / HTTP/1.1", headers), SERVER);

            assert_eq!(refused, Err(Refused::Malformed(fault)), "{headers:?}");
        }
        let empty_body = head(
            "GET / HTTP/1.1",
            &["Host: 127.0.0.1:7000", "Content-Length: 0"],
        );
        let unproven = Ok(Request::Unproven { path: "/".into() });
        assert_eq!(parse(&empty_body, SERVER), unproven);
    }

    #[test]
    fn a_request_the_browser_says_another_site_sent_is_refused_after_the_host() {
        let host = "Host: 127.0.0.1:7000";
        for (site, refused) in [
            ("cross-site", true),
            ("same-site", true),
            ("same-origin", false),
            ("none", false),
        ] {
            let header = format!("Sec-Fetch-Site: {site}");
            let ours = parse(&head("GET / HTTP/1.1", &[host, &header]), SERVER);
            let foreign = parse(
                &head("GET / HTTP/1.1", &["Host: evil:7000", &header]),
                SERVER,
            );

            assert_eq!(ours.err() == Some(Refused::CrossSite), refused, "{site}");
            assert_eq!(foreign, Err(Refused::Host), "{site}");
        }
    }

    #[test]
    fn a_line_ended_by_a_bare_line_feed_is_malformed() {
        let head = b"GET / HTTP/1.1\nHost: 127.0.0.1:7000\r\n\r\n";

        let refused = parse(head, SERVER);

        assert_eq!(refused, Err(Refused::Malformed(Malformed::RequestLine)));
    }

    #[test]
    fn a_target_that_is_no_path_is_malformed() {
        for target in ["*", "http://127.0.0.1:7000/", "api", "/a#b"] {
            assert_eq!(
                get(target),
                Err(Refused::Malformed(Malformed::Target)),
                "{target}"
            );
        }
    }

    #[test]
    fn a_query_that_does_not_decode_is_malformed_naming_why() {
        let cases = [
            ("/?a", QueryFault::Pair),
            ("/?=1", QueryFault::Pair),
            ("/?a=1&&b=2", QueryFault::Pair),
            ("/?a=1&", QueryFault::Pair),
            ("/?a=%", QueryFault::Escape),
            ("/?a=%4", QueryFault::Escape),
            ("/?a=%zz", QueryFault::Escape),
            ("/?a=%00", QueryFault::Nul),
            ("/?a=%C3", QueryFault::NotUtf8),
            ("/?a=x%FF", QueryFault::NotUtf8),
        ];
        for (target, fault) in cases {
            assert_eq!(
                get(target),
                Err(Refused::Malformed(Malformed::Query(fault))),
                "{target}"
            );
        }
        assert_eq!(got(get("/?")).1, []);
        assert_eq!(got(get("/?a=")).1, [("a".into(), String::new())]);
        let twice = [("a".into(), "1".into()), ("a".into(), "2".into())];
        assert_eq!(got(get("/?%61=1&a=2")).1, twice);
    }

    /// How far `bytes` go, read at once.
    fn scanned(bytes: &[u8]) -> Scanned {
        Scan::default().next(bytes)
    }

    /// How far `bytes` go, read a byte at a time: the scan looks at each
    /// byte once and resumes where it stopped.
    fn trickled(bytes: &[u8]) -> Scanned {
        let mut scan = Scan::default();
        for end in 0..=bytes.len() {
            match scan.next(&bytes[..end]) {
                Scanned::Partial => {}
                done => return done,
            }
        }
        Scanned::Partial
    }

    #[test]
    fn a_head_ends_at_its_blank_line_or_at_a_bare_line_feed_read_at_once_or_a_byte_at_a_time() {
        let whole = head("GET / HTTP/1.1", &["Host: 127.0.0.1:7000"]);
        let mut with_body = whole.clone();
        with_body.extend_from_slice(b"body");
        let cases: [(&[u8], Scanned); 6] = [
            (&whole, Scanned::Ends(whole.len())),
            (&with_body, Scanned::Ends(whole.len())),
            (&whole[..whole.len() - 1], Scanned::Partial),
            (b"GET / HTTP/1.1\r\n\r\n", Scanned::Ends(18)),
            (b"GET / HTTP/1.1\nHost: x\r\n\r\n", Scanned::Ends(15)),
            (b"GET / HTTP/1.1\r\nHost: x\n\r\n", Scanned::Ends(24)),
        ];
        for (bytes, expected) in cases {
            assert_eq!(scanned(bytes), expected, "{bytes:?}");
            assert_eq!(trickled(bytes), expected, "{bytes:?}");
        }
        assert_eq!(scanned(b""), Scanned::Partial);
    }

    #[test]
    fn a_request_line_or_header_block_past_its_bound_is_past_at_the_bound() {
        let line = |bytes: usize| format!("GET /{} HTTP/1.1", "a".repeat(bytes - 14));
        let at_bound = head(&line(MAX_REQUEST_LINE_BYTES), &["Host: x"]);
        let past = format!("{}\r\n", line(MAX_REQUEST_LINE_BYTES + 1));

        assert!(matches!(scanned(&at_bound), Scanned::Ends(_)));
        assert_eq!(scanned(past.as_bytes()), Scanned::Past);
        assert_eq!(scanned(&[b'a'; MAX_REQUEST_LINE_BYTES + 2]), Scanned::Past);
        assert_eq!(
            scanned(&[b'a'; MAX_REQUEST_LINE_BYTES + 1]),
            Scanned::Partial
        );

        let header = |bytes: usize| format!("X: {}", "b".repeat(bytes - 7));
        let fits = head("GET / HTTP/1.1", &[&header(MAX_HEADER_BYTES)]);
        let over = head("GET / HTTP/1.1", &[&header(MAX_HEADER_BYTES + 1)]);
        assert!(matches!(scanned(&fits), Scanned::Ends(_)));
        assert_eq!(scanned(&over), Scanned::Past);
        let mut endless = b"GET / HTTP/1.1\r\n".to_vec();
        endless.resize(endless.len() + MAX_HEADER_BYTES + 1, b'c');
        assert_eq!(scanned(&endless), Scanned::Past);
    }

    /// Bytes of every value, none a valid head, scanned and parsed: each is
    /// refused or still incomplete, and none panics.
    #[test]
    fn hostile_bytes_are_refused_or_incomplete_and_never_panic() {
        let mut seed: u64 = 0x5eed;
        for _ in 0..2_000 {
            let length = usize::try_from(seed % 600).unwrap();
            let bytes: Vec<u8> = (0..length)
                .map(|_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    let pick = seed >> 56;
                    b"GET /?%a=+&\r\n: Host127.0.1HTP\x00\xff"[usize::try_from(pick).unwrap() % 31]
                })
                .collect();
            if let Scanned::Ends(end) = scanned(&bytes) {
                let parsed = parse(&bytes[..end], SERVER);
                assert!(parsed.is_err(), "{bytes:?}: {parsed:?}");
            }
        }
    }
}
