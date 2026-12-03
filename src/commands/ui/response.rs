//! A response of the UI's server and the one function that writes every
//! response, so each carries the same headers: its length and type, no
//! caching, no sniffing, a content security policy that admits scripts,
//! styles and fetches from the server's own origin alone, and the close
//! of the connection. No header admits another origin.

use std::borrow::Cow;
use std::io::{self, ErrorKind, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// How long the server may take to write a response: a browser on this
/// machine reads it as it comes, so a client still not reading after this
/// is slow on purpose or gone, and holds a connection the page needs.
pub(super) const WRITE_TIME_BOUND: Duration = Duration::from_secs(5);

/// What a page served from the server may load and do: scripts, styles
/// and fetches from its own origin, and nothing else, no inline script or
/// style among it; no `<base>`, no form, no frame around it.
const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
     connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The type of a command's JSON.
const JSON: &str = "application/json";

/// The type of a message the server writes itself.
const TEXT: &str = "text/plain; charset=utf-8";

/// The element of the page's document that the server serves with its
/// token as the content.
pub(super) const TOKEN_SLOT: &str = "<meta name=\"trurlic-token\" content=\"\">";

/// The element of the page's document that the server serves with the
/// name of the graph it serves as the content.
pub(super) const GRAPH_SLOT: &str = "<meta name=\"trurlic-graph\" content=\"\">";

/// The method of every path but the answers'.
const GET: &str = "GET";

/// The method of the answers' path.
const POST: &str = "POST";

/// The statuses the server answers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    /// A page's file, or a command's result.
    Ok,
    /// A head or a query that breaks the grammar, or answers whose body is
    /// not one the server reads.
    BadRequest,
    /// A `Host` that names another server, a request another site sent,
    /// or answers from another origin or without the server's token.
    Forbidden,
    /// A path that is no route and no file of the page.
    NotFound,
    /// A method the path is not served by.
    MethodNotAllowed,
    /// A command's refusal, its JSON the body.
    UnprocessableContent,
    /// A panic while the request was answered.
    InternalError,
    /// Every connection the server holds at once is taken.
    Unavailable,
}

impl Status {
    const fn line(self) -> &'static str {
        match self {
            Self::Ok => "200 OK",
            Self::BadRequest => "400 Bad Request",
            Self::Forbidden => "403 Forbidden",
            Self::NotFound => "404 Not Found",
            Self::MethodNotAllowed => "405 Method Not Allowed",
            Self::UnprocessableContent => "422 Unprocessable Content",
            Self::InternalError => "500 Internal Server Error",
            Self::Unavailable => "503 Service Unavailable",
        }
    }
}

/// A response: its status, the type of its body and the body, and on a
/// 405 the methods the path is served by.
pub(super) struct Response {
    status: Status,
    content_type: &'static str,
    body: Cow<'static, [u8]>,
    allow: &'static str,
}

impl Response {
    /// A file of the page, compiled into the binary.
    pub(super) const fn file(content_type: &'static str, bytes: &'static [u8]) -> Self {
        Self {
            status: Status::Ok,
            content_type,
            body: Cow::Borrowed(bytes),
            allow: GET,
        }
    }

    /// The page's document, [`TOKEN_SLOT`] holding `token` and
    /// [`GRAPH_SLOT`] `graph`, each hexadecimal digits, which no markup can
    /// be made of.
    pub(super) fn document(
        content_type: &'static str,
        bytes: &'static [u8],
        token: &str,
        graph: &str,
    ) -> Self {
        let token = format!("<meta name=\"trurlic-token\" content=\"{token}\">");
        let graph = format!("<meta name=\"trurlic-graph\" content=\"{graph}\">");
        let text = String::from_utf8_lossy(bytes)
            .replacen(TOKEN_SLOT, &token, 1)
            .replacen(GRAPH_SLOT, &graph, 1);
        Self {
            status: Status::Ok,
            content_type,
            body: Cow::Owned(text.into_bytes()),
            allow: GET,
        }
    }

    /// A command's JSON: a result, or a refusal.
    pub(super) fn json(status: Status, text: String) -> Self {
        Self {
            status,
            content_type: JSON,
            body: Cow::Owned(text.into_bytes()),
            allow: GET,
        }
    }

    /// A refusal the server makes itself, as a command's is written:
    /// `{"error": {"kind", "message"}}`.
    pub(super) fn refusal(status: Status, kind: &str, message: &str) -> Self {
        let error = serde_json::json!({ "error": { "kind": kind, "message": message } });
        Self::json(status, error.to_string())
    }

    /// A line the server writes itself, of why it answers `status`.
    pub(super) fn text(status: Status, message: String) -> Self {
        Self {
            status,
            content_type: TEXT,
            body: Cow::Owned(message.into_bytes()),
            allow: GET,
        }
    }

    /// The 405 of the path served by `POST` alone, of why.
    pub(super) fn not_allowed_but_post(message: String) -> Self {
        Self {
            allow: POST,
            ..Self::text(Status::MethodNotAllowed, message)
        }
    }

    /// The body.
    #[cfg(test)]
    pub(super) fn body(&self) -> &[u8] {
        &self.body
    }

    /// Write this response to `stream` within [`WRITE_TIME_BOUND`], then
    /// close its writing half.
    pub(super) fn write(&self, stream: &mut TcpStream) -> io::Result<()> {
        let deadline = Instant::now() + WRITE_TIME_BOUND;
        let mut rest = &self.bytes()[..];
        while !rest.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            stream.set_write_timeout(Some(left))?;
            match stream.write(rest) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(written) => rest = rest.get(written..).unwrap_or_default(),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        stream.shutdown(std::net::Shutdown::Write)
    }

    /// The response as it goes on the wire: its status line, every header,
    /// `Allow` on a 405, which must name the methods allowed, the blank
    /// line and the body.
    fn bytes(&self) -> Vec<u8> {
        let allow = match self.status {
            Status::MethodNotAllowed => format!("Allow: {}\r\n", self.allow),
            // Every other status names no method.
            Status::Ok
            | Status::BadRequest
            | Status::Forbidden
            | Status::NotFound
            | Status::UnprocessableContent
            | Status::InternalError
            | Status::Unavailable => String::new(),
        };
        let head = format!(
            "HTTP/1.1 {}\r\n\
             Content-Type: {}\r\n\
             Content-Length: {}\r\n\
             Cache-Control: no-store\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Content-Security-Policy: {CONTENT_SECURITY_POLICY}\r\n\
             {allow}\
             Connection: close\r\n\r\n",
            self.status.line(),
            self.content_type,
            self.body.len(),
        );
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}
