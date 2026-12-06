//! The command line: the clap definitions of every command and their
//! dispatch to `commands`, a file a family: the tool twins (`tool.rs`),
//! the commands on the project's `.trurlic/` (`project.rs`), `install`
//! (`install.rs`), and the parse of the whole line with the exit status
//! (`entry.rs`), which words a twin's refusal in its flags (`spoken.rs`).

mod entry;
mod install;
mod project;
mod spoken;
mod tool;

pub use entry::main;
