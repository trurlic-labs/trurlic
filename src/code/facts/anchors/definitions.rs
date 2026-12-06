//! The definitions of the one path a symbol names: what an anchor that
//! resolves to them carries.

use std::fmt;

use crate::code::index::{Definition, DefinitionKind, Role, Segment, Span, SpanHash, TestMark};

/// The definitions of one path, one at least. It holds the path, each
/// one's span, kind and role in file order; a span two share counts once
/// for its lines. Its one hash is over the
/// members' hashes in their own order ([`SpanHash::of_members`]), so twins
/// that swap places move nothing. The cfg twins of an item, a field and
/// its getter, a key an array's elements each hold: each is one thing an
/// anchor names, whose every span a change may touch. Kind plays no part
/// in what is one thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Definitions {
    /// By span, then kind, then role; none twice. One at least.
    members: Vec<Member>,
    hash: SpanHash,
    /// The path, spelled as a symbol: its segments as the index spells
    /// them, outermost first, joined by `::`.
    path: String,
}

/// One definition of a [`Definitions`]: where it is, what it is, whether
/// it is test code, by its own mark or its file's, and whether it is
/// itself a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Member {
    pub(crate) span: Span,
    pub(crate) kind: DefinitionKind,
    pub(crate) role: Role,
    pub(crate) test: TestMark,
}

/// The path whose segments, from its last, are `from_end`, spelled as a
/// symbol: its segments as the index spells them, outermost first, joined
/// by `::`.
pub(super) fn spelled<'a>(from_end: impl Iterator<Item = &'a Segment>) -> String {
    let mut segments: Vec<String> = from_end.map(ToString::to_string).collect();
    segments.reverse();
    segments.join("::")
}

impl Definitions {
    /// The set of `first` and `rest`, definitions of the path whose
    /// segments, from its last, are `from_end`, in a file whose role is
    /// `file_role`.
    pub(super) fn of(
        from_end: &[&Segment],
        first: &Definition,
        rest: &[&Definition],
        file_role: Role,
    ) -> Self {
        let mut members: Vec<Member> = std::iter::once(first)
            .chain(rest.iter().copied())
            .map(|d| Member {
                span: d.span,
                kind: d.kind,
                role: d.role.or(file_role),
                test: d.test,
            })
            .collect();
        members.sort_unstable();
        members.dedup();
        let mut hashes: Vec<(Span, SpanHash)> = std::iter::once(first)
            .chain(rest.iter().copied())
            .map(|d| (d.span, d.hash))
            .collect();
        hashes.sort_unstable_by_key(|(span, _)| *span);
        hashes.dedup_by_key(|(span, _)| *span);
        let mut hashes: Vec<SpanHash> = hashes.into_iter().map(|(_, hash)| hash).collect();
        hashes.sort_unstable();
        Self {
            members,
            hash: SpanHash::of_members(&hashes),
            path: spelled(from_end.iter().copied()),
        }
    }

    /// The path, spelled as a symbol: what an anchor that names these
    /// definitions by their whole path writes after its file.
    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    /// The hash of the set: one definition's own, or that of several.
    pub(crate) const fn hash(&self) -> SpanHash {
        self.hash
    }

    /// Each definition, in file order.
    pub(crate) fn members(&self) -> &[Member] {
        &self.members
    }

    /// Each span, in file order, one two definitions share once.
    pub(crate) fn spans(&self) -> impl Iterator<Item = &Span> {
        let mut last: Option<&Span> = None;
        self.members
            .iter()
            .map(|member| &member.span)
            .filter(move |span| {
                let new = last != Some(*span);
                last = Some(span);
                new
            })
    }

    /// The first and the last line of each span, in file order.
    #[cfg(test)]
    pub(crate) fn lines(&self) -> Vec<(usize, usize)> {
        self.spans()
            .map(|span| (span.first_line, span.last_line))
            .collect()
    }
}

/// One definition as its span and hash; several as their count, the
/// first span and the hash, so a set of thousands prints one line.
impl fmt::Display for Definitions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut spans = self.spans();
        let first = spans.next();
        match (first, spans.count()) {
            (Some(first), 0) => write!(f, "{first}, {}", self.hash),
            (Some(first), more) => {
                write!(f, "{} definitions: {first}, {}", more + 1, self.hash)
            }
            (None, _) => write!(f, "{}", self.hash),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::index::ScopeId;

    fn definition(at: usize, kind: DefinitionKind, hash: &str) -> Definition {
        Definition {
            scope: ScopeId::of(0).unwrap(),
            kind,
            span: Span {
                start: at,
                end: at + 1,
                first_line: at + 1,
                last_line: at + 1,
            },
            hash: SpanHash::of_text(hash),
            role: Role::Code,
            visibility: None,
            doc: None,
            self_type: None,
            test: TestMark::NotTest,
        }
    }

    #[test]
    fn a_set_prints_its_count_first_span_and_hash_however_many_it_holds() {
        let members: Vec<Definition> = (0..20_000)
            .map(|at| definition(at, DefinitionKind::Key, &at.to_string()))
            .collect();
        let rest: Vec<&Definition> = members.iter().skip(1).collect();
        let set = Definitions::of(&[], &members[0], &rest, Role::Code);
        let printed = set.to_string();

        assert_eq!(set.spans().count(), 20_000);
        assert!(
            printed.starts_with("20000 definitions: lines 1-1 (bytes 0..1), t1:"),
            "{printed}"
        );
        assert!(printed.len() < 200);
    }

    #[test]
    fn a_sets_hash_is_of_its_members_whatever_their_order() {
        let field = definition(10, DefinitionKind::Field, "a");
        let getter = definition(20, DefinitionKind::Method, "b");
        let swapped_field = definition(20, DefinitionKind::Field, "a");
        let swapped_getter = definition(10, DefinitionKind::Method, "b");
        let set = Definitions::of(&[], &field, &[&getter], Role::Code);
        let swapped = Definitions::of(&[], &swapped_getter, &[&swapped_field], Role::Code);
        let shared_span = Definitions::of(&[], &field, &[&field], Role::Code);

        assert_eq!(
            set.hash(),
            swapped.hash(),
            "twins that swap places move nothing"
        );
        assert_eq!(shared_span.spans().count(), 1);
        assert_eq!(shared_span.hash(), field.hash);
        assert_eq!(set.to_string().lines().count(), 1);
    }
}
