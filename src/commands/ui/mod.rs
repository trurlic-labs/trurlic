//! `trurlic ui`: a server on the loopback interface of the page and the
//! JSON it renders, for a browser on this machine. HTTP/1.1 written over
//! `std::net`: one request a connection, `GET` alone, no body, each
//! response closing its connection.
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
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::console::{diag, out};
use crate::{Error, Result};

use request::{Refused, read_head};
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

/// `trurlic ui`: print the server's address, then serve on 127.0.0.1 at
/// `port`, 0 for one the system picks, until the process is stopped.
/// Refused, naming the port, when another server holds it.
pub(crate) fn ui(cwd: &Path, port: u16) -> Result<()> {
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
    out!("http://127.0.0.1:{port}/")?;
    let live = Arc::new(AtomicUsize::new(0));
    let mut failing = false;
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                failing = false;
                accept(stream, cwd, port, &live);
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

/// Serve `stream` on a thread of its own, or answer it 503 when
/// [`MAX_CONNECTIONS`] are served already. `live` counts them; only this
/// loop adds to it.
fn accept(mut stream: TcpStream, cwd: &Path, port: u16, live: &Arc<AtomicUsize>) {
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
        serve(stream, &cwd, port);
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
/// request [`read_head`] drops is closed with no answer.
fn serve(mut stream: TcpStream, cwd: &Path, port: u16) {
    let Some(head) = read_head(&mut stream) else {
        return;
    };
    let response = panic::catch_unwind(AssertUnwindSafe(|| respond(&head, cwd, port)))
        .unwrap_or_else(|payload| Response::text(Status::InternalError, panicked(&*payload)));
    // A write that fails is a client gone or stalled past the bound: the
    // connection is closed, and no one is left to tell.
    let _ = response.write(&mut stream);
}

/// The response to the request `head` holds.
fn respond(head: &[u8], cwd: &Path, port: u16) -> Response {
    match request::parse(head, port) {
        Ok(request) => route::answer(cwd, &request),
        Err(Refused::Malformed(fault)) => Response::text(Status::BadRequest, fault.to_string()),
        Err(Refused::Host) => Response::text(
            Status::Forbidden,
            format!("`Host` must be 127.0.0.1:{port} or localhost:{port}"),
        ),
        Err(Refused::CrossSite) => Response::text(
            Status::Forbidden,
            "the server answers no request another site sent".into(),
        ),
        Err(Refused::Method) => Response::text(
            Status::MethodNotAllowed,
            "the server answers GET alone".into(),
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
