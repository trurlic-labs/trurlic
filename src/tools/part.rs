//! A section's items: before the budget cuts them ([`Listed`]), and
//! those that fit, as the report shows them ([`Part`]). A section paged by
//! decision, the queue and the rules, lists its items from a page's first
//! while they fit, and names in its counts' `next` the decision of the
//! first it leaves out ([`Listed::page`]).

use serde_json::Value;

use crate::budget::{self, Shrinkable};
use crate::tools::paging::fill;
use crate::tools::spec::output::{Count, Items, Nested, Str, Texts};
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::json_len;

/// A section's items before the budget cuts them, out of `total`: every
/// item but a ranked section's, which holds only the best a result can.
pub(crate) struct Listed<T> {
    pub(crate) total: usize,
    pub(crate) items: Vec<T>,
}

impl<T> Listed<T> {
    pub(crate) fn all(items: impl IntoIterator<Item = T>) -> Self {
        let items: Vec<T> = items.into_iter().collect();
        Self {
            total: items.len(),
            items,
        }
    }

    /// The first `items` of `total`.
    pub(crate) fn of(total: usize, items: impl IntoIterator<Item = T>) -> Self {
        Self {
            total,
            items: items.into_iter().collect(),
        }
    }

    /// The section of the first `keep` items, every one when `None`, with
    /// the count of the rest and `more`, where they are, when it leaves
    /// any out.
    pub(crate) fn cut(self, keep: Option<usize>, more: &'static str) -> Part<T> {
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
    pub(crate) const fn frame(&self) -> Part<T> {
        Part {
            total: self.total,
            items: Vec::new(),
            omitted: 0,
            more: None,
        }
    }

    /// The bytes the counts of a page of a section paged by decision may
    /// grow by beside its items: its `next`, the longest `decision` of an
    /// item.
    pub(crate) fn next_reserve(&self, decision: impl Fn(&T) -> &str) -> usize {
        next_bytes(self.items.iter().map(decision))
    }

    /// The page of a section paged by decision, its items from the first
    /// on while they fit `room`, each as `fitted` makes it fit and as
    /// `bytes` measures it after the item listed before it; and the first
    /// item it leaves out, whose decision the next page starts at.
    pub(crate) fn page(
        self,
        room: usize,
        more: &'static str,
        fitted: impl Fn(T, usize) -> Option<T>,
        bytes: impl Fn(&T, Option<&T>) -> usize,
    ) -> (Part<T>, Option<T>) {
        let count = self.items.len();
        let pending = self.items.into_iter().map(|item| (item, room));
        let filled = fill(pending, fitted, bytes);
        let omitted = count - filled.listed.len() - filled.too_large;
        let part = Part {
            total: self.total,
            items: filled.listed,
            omitted,
            more: (omitted > 0).then_some(more),
        };
        (part, filled.left)
    }
}

/// The bytes a page's `next` takes beside its counts where it names the
/// longest of `names`: `,"next":` and the name as JSON.
pub(crate) fn next_bytes<'n>(names: impl Iterator<Item = &'n str>) -> usize {
    let longest = names.map(|name| json_len(&Value::from(name))).max();
    r#","next":"#.len() + longest.unwrap_or(0)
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

/// The bytes of the note of what a part leaves out, its `more` being
/// `more`: `,"omitted":N,"more":"..."`, N at most 20 digits.
pub(crate) fn note(more: &str) -> usize {
    41 + more.len()
}

/// The sizes of a section's items as JSON, the section keyed by `K`: what
/// [`budget::level`] cuts.
pub(crate) struct Sizes<K> {
    key: K,
    /// Where the items the section leaves out are.
    more: &'static str,
    /// The bytes of the first `k + 1` items with the commas between them.
    ends: Vec<usize>,
    /// Whether the section has items beyond those given, so that even
    /// whole it carries the note of what it leaves out.
    beyond: bool,
}

impl<K: Copy + Eq> Sizes<K> {
    /// The sizes of `listed`, the items of the section `key`, whose items
    /// left out are where `more` says.
    pub(crate) fn of<T: Output>(key: K, more: &'static str, listed: &Listed<T>) -> Self {
        let mut ends = Vec::with_capacity(listed.items.len());
        let mut end = 0usize;
        for (index, item) in listed.items.iter().enumerate() {
            end = end
                .saturating_add(usize::from(index > 0))
                .saturating_add(json_len(&to_value(item)));
            ends.push(end);
        }
        Self {
            key,
            more,
            ends,
            beyond: listed.total > listed.items.len(),
        }
    }

    /// The items of `key` kept at `level`, with the count of the rest.
    pub(crate) fn part<T>(all: &[Self], key: K, listed: Listed<T>, level: usize) -> Part<T> {
        let sizes = all.iter().find(|sizes| sizes.key == key);
        let kept = sizes
            .and_then(|sizes| budget::limit(sizes, level).map(|limit| sizes.count_within(limit)));
        let more = sizes.map_or("", |sizes| sizes.more);
        listed.cut(kept, more)
    }

    fn count_within(&self, limit: usize) -> usize {
        self.ends.partition_point(|&end| end <= limit)
    }
}

impl<K> Shrinkable for Sizes<K> {
    fn full(&self) -> usize {
        let items = self.ends.last().copied().unwrap_or(0);
        if self.beyond {
            items.saturating_add(self.note())
        } else {
            items
        }
    }

    fn note(&self) -> usize {
        note(self.more)
    }

    fn kept(&self, limit: usize) -> usize {
        self.ends
            .partition_point(|&end| end <= limit)
            .checked_sub(1)
            .and_then(|last| self.ends.get(last))
            .copied()
            .unwrap_or(0)
    }
}
