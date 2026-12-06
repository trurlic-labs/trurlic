//! The groups `status` section `queue` ranks its items in, the first rule
//! of its order, each counted over the queue.

use crate::store::{Waiting, Waits};
use crate::tools::spec::output::Count;
use crate::tools::spec::{Output, Shown};

/// The groups of the queue, in its order: an item is in the first whose
/// rule it meets, and [`GroupCounts`] counts each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    /// The decisions that ask the owner first
    /// ([`crate::store::ProjectState::asks_first`]) but those whose
    /// removal waits.
    AsksFirst,
    /// The revisions of accepted decisions that do not ask first.
    Revision,
    /// The removals and merges of accepted decisions.
    Removal,
    /// The rest, gathered by origin: the proposed decisions that are no
    /// revision and do not ask first.
    Proposal,
}

impl Group {
    pub(crate) const ALL: [Self; 4] = [
        Self::AsksFirst,
        Self::Revision,
        Self::Removal,
        Self::Proposal,
    ];

    /// The group of what is `waiting`.
    pub(super) const fn of(waiting: &Waiting<'_>) -> Self {
        match (&waiting.waits, waiting.asks_first) {
            (Waits::Removal(_), _) => Self::Removal,
            (Waits::Proposal | Waits::Revision(_), true) => Self::AsksFirst,
            (Waits::Revision(_), false) => Self::Revision,
            (Waits::Proposal, false) => Self::Proposal,
        }
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::AsksFirst => "asks_first",
            Self::Revision => "revision",
            Self::Removal => "removal",
            Self::Proposal => "proposal",
        }
    }

    /// What its count in [`GroupCounts`] counts.
    const fn counted(self) -> &'static str {
        match self {
            Self::AsksFirst => "The items that ask the owner first but a removal.",
            Self::Revision => "The revisions of accepted decisions that do not ask first.",
            Self::Removal => "The removals and merges of accepted decisions.",
            Self::Proposal => "The rest: proposed decisions, no revision, that do not ask first.",
        }
    }
}

/// The queue's items in each [`Group`], every item counted whatever a page
/// lists: together they are the queue.
#[derive(Default)]
pub(crate) struct GroupCounts {
    asks_first: usize,
    revision: usize,
    removal: usize,
    proposal: usize,
}

impl GroupCounts {
    /// The queue counted by the group of each item, `groups`.
    pub(in crate::tools) fn of(groups: impl IntoIterator<Item = Group>) -> Self {
        let mut counts = Self::default();
        for group in groups {
            let count = match group {
                Group::AsksFirst => &mut counts.asks_first,
                Group::Revision => &mut counts.revision,
                Group::Removal => &mut counts.removal,
                Group::Proposal => &mut counts.proposal,
            };
            *count += 1;
        }
        counts
    }

    /// The items of `group`.
    pub(crate) const fn count(&self, group: Group) -> &usize {
        match group {
            Group::AsksFirst => &self.asks_first,
            Group::Revision => &self.revision,
            Group::Removal => &self.removal,
            Group::Proposal => &self.proposal,
        }
    }
}

impl Output for GroupCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        for group in Group::ALL {
            fields.required(group.as_str(), group.counted(), &Count, move |counts| {
                counts.count(group)
            });
        }
    }
}
