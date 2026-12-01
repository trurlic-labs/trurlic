//! A section's items: before the budget cuts them ([`Listed`]), and
//! those that fit, as the report shows them ([`Part`]).

use crate::tools::spec::output::{Count, Items, Nested, Str, Texts};
use crate::tools::spec::{Output, Shown};

/// A section's items before the budget cuts them, out of `total`: every
/// item but a ranked section's, which holds only the best a result can.
pub(super) struct Listed<T> {
    pub(super) total: usize,
    pub(super) items: Vec<T>,
}

impl<T> Listed<T> {
    pub(super) fn all(items: impl IntoIterator<Item = T>) -> Self {
        let items: Vec<T> = items.into_iter().collect();
        Self {
            total: items.len(),
            items,
        }
    }

    /// The first `items` of `total`.
    pub(super) fn of(total: usize, items: impl IntoIterator<Item = T>) -> Self {
        Self {
            total,
            items: items.into_iter().collect(),
        }
    }

    /// The section of the first `keep` items, every one when `None`, with
    /// the count of the rest and `more`, where they are, when it leaves
    /// any out.
    pub(super) fn cut(self, keep: Option<usize>, more: &'static str) -> Part<T> {
        let Self { total, mut items } = self;
        if let Some(keep) = keep {
            items.truncate(keep);
        }
        let omitted = total.saturating_sub(items.len());
        Part {
            total,
            items,
            omitted,
            more: (omitted > 0).then_some(more),
        }
    }

    /// The section with none of its items shown: what a report measures
    /// before it is filled.
    pub(super) const fn frame(&self) -> Part<T> {
        Part {
            total: self.total,
            items: Vec::new(),
            omitted: 0,
            more: None,
        }
    }
}

/// The items of a section that fit, out of `total`.
pub(crate) struct Part<T> {
    pub(crate) total: usize,
    pub(crate) items: Vec<T>,
    pub(crate) omitted: usize,
    pub(crate) more: Option<&'static str>,
}

/// A section of names.
impl Output for Part<String> {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("total", "Every one.", &Count, |part| &part.total);
        fields.required("items", "Those that fit, in order.", &Texts, |part| {
            &part.items
        });
        declare_cut(fields);
    }
}

/// The fields of a [`Part`] that say what it left out and where.
fn declare_cut<T>(fields: &mut Shown<'_, Part<T>>) {
    fields.optional("omitted", "The items left out.", &Count, |part| {
        (part.omitted > 0).then_some(&part.omitted)
    });
    fields.optional("more", "Where the items left out are.", &Str, |part| {
        part.more
    });
}

impl<T: Output> Output for Part<T> {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("total", "The section's items.", &Count, |part| &part.total);
        let items = Items {
            item: Nested::<T>::new(),
        };
        fields.required("items", "The items that fit, in order.", &items, |part| {
            &part.items
        });
        declare_cut(fields);
    }
}
