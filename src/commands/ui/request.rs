//! A request as the UI's server reads it: its head alone, read within a
//! bound of bytes for the request line and for the header block and one
//! bound of time for the whole head, then parsed into the path and the
//! decoded query of a `GET` from a browser on this machine.
//!
//! HTTP/1.1 alone, one request a connection, no body: a request that
//! states one, by `Content-Length` other than 0 or by `Transfer-Encoding`,
//! is malformed, as is every line that breaks the grammar, so nothing the
//! server reads is guessed at. `Host` must be the loopback name the server
//! is reached by, with its port: a page another site serves cannot reach
//! the server through a name of its own that resolves to this machine. A
//! request whose browser says another site sent it, by `Sec-Fetch-Site`,
//! is refused before it costs a route's work.

use std::fmt;
use std::io::{ErrorKind, Read};
use std::net::TcpStream;
use std::time::{Duration, Instant};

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

/// The one version the server reads.
const VERSION: &str = "HTTP/1.1";

/// The loopback names a request may name the server by: the address it
/// binds, and the name every system resolves to it.
const HOSTS: [&str; 2] = ["127.0.0.1", "localhost"];

/// A request the server answers: the path of its target and its query.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Request {
    pub(super) path: String,
    /// Each pair of the query, decoded, in order; no key twice.
    pub(super) query: Vec<(String, String)>,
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
    /// A method other than `GET`: answered 405.
    Method,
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
    /// A key given twice.
    Twice,
}

/// What a 400 says of the fault.
impl fmt::Display for Malformed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RequestLine => f.write_str("the request line is not `GET <target> HTTP/1.1`"),
            Self::Target => f.write_str("the target is no path from `/`"),
            Self::Header => f.write_str("a header line is not `<name>: <value>`"),
            Self::Host => f.write_str("a request names one `Host`"),
            Self::Body => f.write_str("a request has no body"),
            Self::Query(QueryFault::Pair) => f.write_str("a pair of the query is not `<key>=`"),
            Self::Query(QueryFault::Escape) => {
                f.write_str("a `%` of the query is not followed by two hex digits")
            }
            Self::Query(QueryFault::NotUtf8) => f.write_str("the query decodes to no UTF-8"),
            Self::Query(QueryFault::Nul) => f.write_str("the query holds a NUL byte"),
            Self::Query(QueryFault::Twice) => f.write_str("the query gives a key twice"),
        }
    }
}

/// Read the head of the request on `stream`, within the bounds above: its
/// bytes to the blank line that ends it, or to a line feed with no
/// carriage return before it, which [`parse`] refuses. What follows is not
/// read. `None` when the client passes a bound, closes the connection
/// first, or the read fails: the connection is closed with no answer.
pub(super) fn read_head(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let deadline = Instant::now() + READ_TIME_BOUND;
    let mut head = Vec::new();
    let mut scan = Scan::default();
    let mut chunk = [0; 4096];
    loop {
        match scan.next(&head) {
            Scanned::Ends(end) => {
                head.truncate(end);
                return Some(head);
            }
            Scanned::Past => return None,
            Scanned::Partial => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        stream.set_read_timeout(Some(left)).ok()?;
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(read) => head.extend(chunk.iter().take(read)),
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

/// The request `head` holds, a head [`read_head`] read, for the server
/// bound to `port`: the grammar first, then `Host` and the site the
/// browser says sent it, then the method.
pub(super) fn parse(head: &[u8], port: u16) -> Result<Request, Refused> {
    let malformed = |fault| Refused::Malformed(fault);
    let head = head.strip_suffix(b"\r\n").unwrap_or(head);
    let mut lines = head.split_inclusive(|&byte| byte == b'\n');
    let line = lines.next().unwrap_or_default();
    let (method, target) = request_line(line).ok_or(malformed(Malformed::RequestLine))?;
    let headers = headers(lines).map_err(malformed)?;
    if !names_server(&headers.host, port) {
        return Err(Refused::Host);
    }
    if headers.from_another_site {
        return Err(Refused::CrossSite);
    }
    if method != "GET" {
        return Err(Refused::Method);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if !path.starts_with('/') || target.contains('#') {
        return Err(malformed(Malformed::Target));
    }
    let query = decoded_query(query).map_err(|fault| malformed(Malformed::Query(fault)))?;
    Ok(Request {
        path: path.to_owned(),
        query,
    })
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
struct Headers {
    host: String,
    /// Whether `Sec-Fetch-Site` says another site sent the request:
    /// `cross-site`, or `same-site`, another port of this machine's name.
    from_another_site: bool,
}

/// The headers of a head's header `lines`, each with its line break:
/// refused when a line is no header, when no `Host` or two are given, or
/// when a body is stated.
fn headers<'h>(lines: impl Iterator<Item = &'h [u8]>) -> Result<Headers, Malformed> {
    let mut host = None;
    let mut from_another_site = false;
    for line in lines {
        let line = line.strip_suffix(b"\r\n").ok_or(Malformed::Header)?;
        let (name, value) = header(line).ok_or(Malformed::Header)?;
        if name.eq_ignore_ascii_case("host") {
            if host.replace(value).is_some() {
                return Err(Malformed::Host);
            }
        } else if name.eq_ignore_ascii_case("sec-fetch-site") {
            from_another_site |= ["cross-site", "same-site"].contains(&value.as_str());
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || (name.eq_ignore_ascii_case("content-length") && value != "0")
        {
            return Err(Malformed::Body);
        }
    }
    let host = host.ok_or(Malformed::Host)?;
    Ok(Headers {
        host,
        from_another_site,
    })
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
        if pairs.iter().any(|(given, _)| *given == key) {
            return Err(QueryFault::Twice);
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

    fn head(request_line: &str, headers: &[&str]) -> Vec<u8> {
        let mut text = format!("{request_line}\r\n");
        for header in headers {
            text.push_str(header);
            text.push_str("\r\n");
        }
        text.push_str("\r\n");
        text.into_bytes()
    }

    fn get(target: &str) -> Result<Request, Refused> {
        parse(
            &head(&format!("GET {target} HTTP/1.1"), &["Host: 127.0.0.1:7000"]),
            PORT,
        )
    }

    #[test]
    fn a_get_by_a_loopback_name_with_the_port_is_read_with_its_decoded_query() {
        for host in ["127.0.0.1:7000", "localhost:7000", "LocalHost:7000"] {
            let header = format!("Host: {host}");
            let head = head(
                "GET /api/status?name=a+b%2Fc&from=%C3%A9 HTTP/1.1",
                &[&header],
            );

            let request = parse(&head, PORT).unwrap();

            assert_eq!(request.path, "/api/status");
            let query = [("name", "a b/c"), ("from", "\u{e9}")]
                .map(|(key, value)| (key.to_owned(), value.to_owned()));
            assert_eq!(request.query, query);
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
            let refused = parse(&head("GET / HTTP/1.1", &[&header]), PORT);

            assert_eq!(refused, Err(Refused::Host), "{host}");
        }
        let at_80 = parse(&head("GET / HTTP/1.1", &["Host: localhost"]), 80);
        assert!(at_80.is_ok());
    }

    #[test]
    fn a_method_other_than_get_is_refused_after_the_host() {
        for method in ["POST", "HEAD", "OPTIONS", "PUT"] {
            let line = format!("{method} / HTTP/1.1");
            let ours = parse(&head(&line, &["Host: 127.0.0.1:7000"]), PORT);
            let foreign = parse(&head(&line, &["Host: evil.example:7000"]), PORT);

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
            let refused = parse(&head(line, &["Host: 127.0.0.1:7000"]), PORT);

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
            let refused = parse(&head("GET / HTTP/1.1", headers), PORT);

            assert_eq!(refused, Err(Refused::Malformed(fault)), "{headers:?}");
        }
        let empty_body = head(
            "GET / HTTP/1.1",
            &["Host: 127.0.0.1:7000", "Content-Length: 0"],
        );
        assert!(parse(&empty_body, PORT).is_ok());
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
            let ours = parse(&head("GET / HTTP/1.1", &[host, &header]), PORT);
            let foreign = parse(&head("GET / HTTP/1.1", &["Host: evil:7000", &header]), PORT);

            assert_eq!(ours.err() == Some(Refused::CrossSite), refused, "{site}");
            assert_eq!(foreign, Err(Refused::Host), "{site}");
        }
    }

    #[test]
    fn a_line_ended_by_a_bare_line_feed_is_malformed() {
        let head = b"GET / HTTP/1.1\nHost: 127.0.0.1:7000\r\n\r\n";

        let refused = parse(head, PORT);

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
            ("/?a=1&a=2", QueryFault::Twice),
            ("/?%61=1&a=2", QueryFault::Twice),
        ];
        for (target, fault) in cases {
            assert_eq!(
                get(target),
                Err(Refused::Malformed(Malformed::Query(fault))),
                "{target}"
            );
        }
        assert_eq!(get("/?").unwrap().query, []);
        assert_eq!(get("/?a=").unwrap().query, [("a".into(), String::new())]);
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
                let _ = parse(&bytes[..end], PORT);
            }
        }
    }
}
