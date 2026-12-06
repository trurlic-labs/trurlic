//! The `mod` walk from the root of each target of a tree's packages, and
//! what it places: each file's crate and module, and which files are test
//! code whole.

mod places;
mod roles;
mod walk;

pub(crate) use places::{Module, Unresolved};
pub(in crate::code::facts) use places::{ModulePath, ModulePaths, Place, inline_modules, places};
pub(in crate::code::facts) use roles::test_files;
pub(in crate::code::facts) use walk::{Declared, Reach, children_directory, walk};
