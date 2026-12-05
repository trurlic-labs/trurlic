//! The graph as files: where each one lives ([`Store`]), the one canonical
//! text each is written in, how each is read as its type, where the format
//! `project.toml` states stands against the current one, and the registry
//! of steps from an older format. Nothing here takes the lock. Whoever
//! reads or writes through this module holds it, but for
//! [`Store::stated_placement`], which reads `project.toml` without it: a
//! commit replaces the file by a rename, so the read sees it whole; and
//! [`Store::graph_files`], a listing read only to tell whether a file
//! moved.

mod canonical;
mod key;
mod layout;
mod load;
pub(in crate::store) mod migration;
mod regular;
mod standing;

#[cfg(test)]
pub(in crate::store) use canonical::is_canonical;
pub(in crate::store) use canonical::{Canonical, canonical};
pub(crate) use key::TextKey;
pub use layout::Store;
pub(crate) use layout::StorePathFault;
pub(in crate::store) use layout::{is_dir_at, make_dir};
pub(in crate::store) use load::{FileHashes, list_toml_stems};
pub(crate) use load::{Overlay, parse_decision};
pub(in crate::store) use load::{read_dir_if_present, read_table};
pub(crate) use migration::PlacementDoubt;
pub(crate) use migration::{
    Fact, Loss, MigrationReport, PatternRecord, PlacementBasis, PlacementSource,
};
pub(crate) use regular::{ReadFailure, open_nofollow, read_regular, read_regular_nofollow};
pub(in crate::store) use standing::{Standing, standing};
