//! The one-byte codes of an entry's closed sets: a definition's kind, its
//! test mark, its role, its visibility and a trait impl's self type, and a
//! dependency's and a target's kind, each read back by its place in its
//! set, whether a doc is there and whole, and an edition.

use crate::code::index::file::Doc;
use crate::code::index::kinds::{DefinitionKind, Role, SelfType, TestMark, Visibility};
use crate::code::index::manifest::{DependencyKind, Edition, TargetKind};

/// A kind's code: its place in [`DefinitionKind::ALL`], by which a read
/// takes it back.
pub(super) fn kind_code(kind: DefinitionKind) -> u8 {
    place_in(&DefinitionKind::ALL, &kind)
}

/// A definition's kind byte holds its kind's code in five bits and its
/// test mark's in the two above: every code of either fits in its bits.
const _: () = assert!(DefinitionKind::ALL.len() <= 1 << 5 && TestMark::ALL.len() <= 1 << 2);

/// A test mark's code: its place in [`TestMark::ALL`].
pub(super) fn test_mark_code(mark: TestMark) -> u8 {
    place_in(&TestMark::ALL, &mark)
}

/// A dependency kind's code: its place in [`DependencyKind::ALL`].
pub(super) fn dependency_kind_code(kind: DependencyKind) -> u8 {
    place_in(&DependencyKind::ALL, &kind)
}

/// An edition's code: 0 for none, 1 for 2015, 2 for 2018 and later.
pub(super) const fn edition_code(edition: Option<Edition>) -> u8 {
    match edition {
        None => 0,
        Some(Edition::Rust2015) => 1,
        Some(Edition::Rust2018) => 2,
    }
}

/// The code of a package's `edition.workspace = true`, past every
/// edition's.
pub(super) const WORKSPACE_EDITION: u8 = 3;

/// A target kind's code: its place in [`TargetKind::ALL`].
pub(super) fn target_kind_code(kind: TargetKind) -> u8 {
    place_in(&TargetKind::ALL, &kind)
}
/// A definition's marks hold a visibility's code in three bits: every
/// code [`visibility_code`] gives, the one past the set's end for a value
/// it misses among them, fits in them.
const _: () = assert!(Visibility::ALL.len() + 1 < 1 << 3);

/// A visibility's code: 0 for none, else one past its place in
/// [`Visibility::ALL`].
pub(super) fn visibility_code(visibility: Option<Visibility>) -> u8 {
    visibility.map_or(0, |visibility| {
        place_in(&Visibility::ALL, &visibility).saturating_add(1)
    })
}

/// The place of `value` in `all`; past its end, a code no read takes back,
/// when `all` misses it.
fn place_in<T: PartialEq>(all: &[T], value: &T) -> u8 {
    let place = all.iter().position(|each| each == value);
    u8::try_from(place.unwrap_or(all.len())).unwrap_or(u8::MAX)
}

pub(super) const fn role_code(role: Role) -> u8 {
    match role {
        Role::Code => 0,
        Role::Test => 1,
    }
}

/// A self type's code: 0 for none, else one past its place in
/// [`SelfType::ALL`].
pub(super) fn self_type_code(self_type: Option<SelfType>) -> u8 {
    self_type.map_or(0, |self_type| {
        place_in(&SelfType::ALL, &self_type).saturating_add(1)
    })
}

/// A definition's marks hold a self type's code in their two high bits:
/// every code [`self_type_code`] gives, the one past the set's end for a
/// value it misses among them, fits in them.
const _: () = assert!(SelfType::ALL.len() + 1 < 1 << 2);

/// A doc's code: 0 for none, 1 for a whole one, 2 for one cut short; a
/// doc's text follows a code of 1 or 2. It fits the two bits the marks
/// hold it in, below a self type's.
pub(super) const fn doc_code(doc: Option<&Doc>) -> u8 {
    match doc {
        None => 0,
        Some(doc) if doc.is_cut() => 2,
        Some(_) => 1,
    }
}
