//! The `accept` tool: what waits for the owner put to the owner as forms,
//! and the answers written by the store's one write of them, the one way
//! the tools accept a decision. One handler serves every surface that can
//! ask: the surface hands it the owner as it reaches them ([`owner`]), a
//! seam that names no surface. A surface that shows the questions itself
//! gives the answers as data ([`given`]), to the same write. The questions
//! a call asks are [`question`]'s, the forms that ask them [`form`]'s, the
//! asking and the write [`answer`]'s, the result [`result`]'s and the tool
//! [`tool`]'s.

mod answer;
mod form;
mod given;
mod owner;
mod question;
mod result;
mod tool;

pub(crate) use form::Form;
#[cfg(test)]
pub(crate) use form::{Choice, FormAnswer};
pub(crate) use given::{GivenArgs, given};
pub(crate) use owner::{Owner, Reply, Unasked, Via};
pub(crate) use result::{Accepted, Done};
pub(crate) use tool::ACCEPT;
