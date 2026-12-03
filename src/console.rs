//! Terminal I/O: command output on stdout and diagnostics on stderr.
//!
//! Apart from the MCP transport, which owns stdout under `serve`, these
//! functions are the only code that touches the standard streams: lints
//! refuse `print!`-family macros and `std::io::{stdout, stderr}` elsewhere,
//! because one stray line on stdout corrupts the JSON-RPC stream.

use std::fmt;
#[cfg(not(test))]
use std::io::{self, Write};

#[cfg(not(test))]
use crate::Error;
use crate::Result;

/// Write `line` and a newline to stdout. Unlike `println!`, a closed stdout,
/// such as a pipe whose reader exited, is an error, not a panic.
#[cfg(not(test))]
pub(crate) fn write_out(line: fmt::Arguments<'_>) -> Result<()> {
    writeln!(stdout().lock(), "{line}").map_err(Error::system("write to stdout"))
}

/// Write `line` and a newline to stderr. A failed write is dropped: stderr
/// is where its failure would be reported.
#[cfg(not(test))]
pub(crate) fn write_diag(line: fmt::Arguments<'_>) {
    let _ = writeln!(stderr().lock(), "{line}");
}

// The test harness captures `print!`-family output per test, but not writes
// to the stream handles, so unit tests print through the macros.

#[cfg(test)]
#[expect(clippy::print_stdout, reason = "the test harness captures it")]
pub(crate) fn write_out(line: fmt::Arguments<'_>) -> Result<()> {
    println!("{line}");
    Ok(())
}

#[cfg(test)]
#[expect(clippy::print_stderr, reason = "the test harness captures it")]
pub(crate) fn write_diag(line: fmt::Arguments<'_>) {
    eprintln!("{line}");
}

#[cfg(not(test))]
#[expect(clippy::disallowed_methods, reason = "this module owns stdout")]
fn stdout() -> io::Stdout {
    io::stdout()
}

#[cfg(not(test))]
#[expect(clippy::disallowed_methods, reason = "this module owns stderr")]
fn stderr() -> io::Stderr {
    io::stderr()
}

/// Whether stdin and stdout are both terminals, so a person at one reads
/// what a command prints and types what it reads.
#[expect(clippy::disallowed_methods, reason = "this module owns stdout")]
pub(crate) fn is_interactive() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// `println!` for command output, returning `crate::Result<()>`.
macro_rules! out {
    () => {
        $crate::console::write_out(format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::console::write_out(format_args!($($arg)*))
    };
}

/// `eprintln!` for diagnostics.
macro_rules! diag {
    ($($arg:tt)*) => {
        $crate::console::write_diag(format_args!($($arg)*))
    };
}

pub(crate) use {diag, out};
