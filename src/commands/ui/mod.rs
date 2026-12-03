//! `trurlic ui`: a server on the loopback interface of the page and the
//! JSON it renders, for a browser on this machine, and of the one `POST`
//! that carries the owner's answers. HTTP/1.1 written over `std::net`: one
//! request a connection, each response closing its connection.
//!
//! At its start the server makes a token of [`TOKEN_BYTES`] random bytes,
//! held in memory alone and printed once, in the address that opens the
//! page, and answers nothing of the graph to a request that does not prove
//! it (`request.rs`): neither a page of another origin nor a process of
//! another account of this machine reads or writes the graph through it
//! without that address, and a page from before a restart is told to open
//! the address printed anew.
//!
//! The server holds the directory it was started in and no graph: every
//! request finds the store from there and loads what it reads, as a tool
//! call does, so a request answers from the files on disk, and one made
//! where no graph is says so and names `trurlic init`. Each connection is
//! served on a thread of its own, at most [`MAX_CONNECTIONS`] at once;
//! one past them is answered 503 at once. A request that passes a bound
//! of its head (`request.rs`) is closed with no answer. A panic while a
//! request is answered is caught at the one boundary of [`serve`],
//! answered 500, and the server serves on: nothing outlives a request but
//! the count of connections, which its guard keeps on unwinding. An accept
//! that fails waits [`ACCEPT_BACKOFF`] before the next, and a run of
//! failures is reported once.
//!
//! The head is read and parsed in `request.rs`, the response written in
//! `response.rs`, and what a path is answered with is `route.rs`'s.

mod request;
mod response;
mod route;

use std::any::Any;
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::console::{diag, out};
use crate::{Error, Result};

use request::{
    ANSWERS_PATH, MAX_ANSWERS_BODY_BYTES, Refused, Request, Server, read_body, read_head,
};
use response::{Response, Status};

/// The port `trurlic ui` binds when given none: a fixed one, so the
/// address a browser keeps leads to the page again on the next start.
pub(crate) const DEFAULT_PORT: u16 = 7387;

/// The connections served at once: more than a page asks for together, a
/// browser keeping six to one host, and few enough that a client holding
/// each to its time bound holds no more than these threads.
const MAX_CONNECTIONS: usize = 8;

/// How long the accept loop waits after an accept fails before the next:
/// a failure that lasts, such as no file descriptor left, would otherwise
/// spin a core. Short enough that a page asking again finds it serving.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

/// The random bytes of the server's token: 128 bits, which no client
/// guesses.
const TOKEN_BYTES: usize = 16;

/// `trurlic ui`: print the address that opens the page, its token in it,
/// then serve on 127.0.0.1 at `port`, 0 for one the system picks, until
/// the process is stopped. Refused, naming the port, when another server
/// holds it, and when the system gives no random bytes for its token.
pub(crate) fn ui(cwd: &Path, port: u16) -> Result<()> {
    let token: Arc<str> = token()?.into();
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|source| match source.kind() {
            ErrorKind::AddrInUse => Error::PortInUse { port },
            // Every other failure to bind the address.
            _ => Error::System {
                what: "listen on 127.0.0.1",
                source,
            },
        })?;
    let port = listener
        .local_addr()
        .map_err(Error::system("read the bound address"))?
        .port();
    let launch = Server {
        port,
        token: &token,
    };
    out!("{}", launch.launch_address())?;
    let live = Arc::new(AtomicUsize::new(0));
    let mut failing = false;
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                failing = false;
                let shared = Shared {
                    port,
                    token: Arc::clone(&token),
                };
                accept(stream, cwd, shared, &live);
            }
            Err(e) => {
                if !failing {
                    diag!("trurlic: connections are not accepted: {e}; trying again");
                }
                failing = true;
                thread::sleep(ACCEPT_BACKOFF);
            }
        }
    }
    Ok(())
}

/// The server's token: [`TOKEN_BYTES`] read from the system's random
/// source by `getrandom`, the same call on every platform, in lowercase
/// hexadecimal.
fn token() -> Result<String> {
    let mut bytes = [0; TOKEN_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(io::Error::from)
        .map_err(Error::system("read random bytes for the server's token"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// What every connection is served with: the port the server is bound to
/// and its token.
struct Shared {
    port: u16,
    token: Arc<str>,
}

/// Serve `stream` on a thread of its own, or answer it 503 when
/// [`MAX_CONNECTIONS`] are served already. `live` counts them; only this
/// loop adds to it.
fn accept(mut stream: TcpStream, cwd: &Path, server: Shared, live: &Arc<AtomicUsize>) {
    if live.load(Ordering::Acquire) >= MAX_CONNECTIONS {
        let message = format!("the server serves {MAX_CONNECTIONS} connections at once");
        // A write that fails leaves the client to see the connection close.
        let _ = Response::text(Status::Unavailable, message).write(&mut stream);
        return;
    }
    live.fetch_add(1, Ordering::AcqRel);
    let held = Held(Arc::clone(live));
    let cwd = cwd.to_path_buf();
    let spawned = thread::Builder::new().spawn(move || {
        let _held = held;
        serve(stream, &cwd, &server);
    });
    if let Err(e) = spawned {
        diag!("trurlic: a connection was not served: no thread started: {e}");
    }
}

/// A connection counted in the server's count while it lives; a thread
/// that ends, or never starts, takes it out.
struct Held(Arc<AtomicUsize>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Read the request on `stream` and answer it, a panic included; a
/// request [`read_head`] or [`read_body`] drops is closed with no answer.
fn serve(mut stream: TcpStream, cwd: &Path, shared: &Shared) {
    let Some(incoming) = read_head(&mut stream) else {
        return;
    };
    let server = Server {
        port: shared.port,
        token: &shared.token,
    };
    let response = panic::catch_unwind(AssertUnwindSafe(|| {
        let request = match request::parse(&incoming.head, server) {
            Ok(request) => request,
            Err(refused) => return Some(refusal(refused, server.port)),
        };
        Some(match request {
            Request::Get { path, query } => route::answer(cwd, &path, &query, server),
            Request::Unproven { path } => {
                route::file(&path).unwrap_or_else(|| refusal(Refused::Token, server.port))
            }
            Request::Answers { length } => {
                let body = read_body(&mut stream, incoming, length)?;
                route::answers(cwd, &body)
            }
        })
    }));
    let response = match response {
        Ok(Some(response)) => response,
        // The body did not arrive whole by the request's deadline.
        Ok(None) => return,
        Err(payload) => Response::text(Status::InternalError, panicked(&*payload)),
    };
    // A write that fails is a client gone or stalled past the bound: the
    // connection is closed, and no one is left to tell.
    let _ = response.write(&mut stream);
}

/// The response to a request [`request::parse`] refused, or that proved no
/// token, from a server bound to `port`: the JSON of a refusal for a 403
/// and for what the answers alone are refused for, text for the rest. The
/// refusal of the token is one text for every path and names nothing of
/// the project.
fn refusal(refused: Refused, port: u16) -> Response {
    match refused {
        Refused::Malformed(fault) => Response::text(Status::BadRequest, fault.to_string()),
        Refused::Host => Response::refusal(
            Status::Forbidden,
            "host",
            &format!("`Host` must be 127.0.0.1:{port} or localhost:{port}"),
        ),
        Refused::CrossSite => Response::refusal(
            Status::Forbidden,
            "cross_site",
            "the server answers no request another site sent",
        ),
        Refused::Method => Response::text(
            Status::MethodNotAllowed,
            format!("the server answers GET, and POST at `{ANSWERS_PATH}` alone"),
        ),
        Refused::PostOnly => Response::not_allowed_but_post(format!(
            "`{ANSWERS_PATH}` takes the owner's answers by POST alone"
        )),
        Refused::Origin => Response::refusal(
            Status::Forbidden,
            "origin",
            "the answers are taken from the page this server serves alone: its `Origin` is \
             `http://` and the `Host` it names",
        ),
        Refused::Token => Response::refusal(
            Status::Forbidden,
            "token",
            "the server answers only the page opened by the address `trurlic ui` printed, \
             which a restart changes: open the address it printed last",
        ),
        Refused::Body => Response::refusal(
            Status::BadRequest,
            "body",
            &format!(
                "the answers are a JSON body of at most {MAX_ANSWERS_BODY_BYTES} bytes, by \
                 `Content-Length`, with `Content-Type: application/json`"
            ),
        ),
    }
}

/// The message of a panic whose payload is `payload`.
fn panicked(payload: &(dyn Any + Send)) -> String {
    let detail = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message");
    format!("internal error: the request panicked: {detail}")
}
