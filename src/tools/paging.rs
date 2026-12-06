//! One order of items cut into pages within the result budget: what a page
//! takes of the items from its first on ([`fill`]), where a page that a
//! position names starts ([`position`]), the page of an order from a
//! position ([`page_from`]), and how an item is made to fit a page: its
//! texts cut ([`cut_to_fit`], [`cut`]), its lists shortened first
//! ([`shortened`]). A level of the code tree, a file's frame, a search,
//! `check`'s verdict, `status`'s queue and `review`'s sections page through
//! them. A list of decisions by position, `brief`'s and a node's, is one
//! page of them all ([`decisions_page`]).

use std::cmp::Reverse;

use serde_json::Value;

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::tools::result::ToolError;
use crate::tools::spec::output::{Count, Items, Nested};
use crate::tools::spec::tool::Outcome;
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::{escaped_len, json_len};

/// How a cut text ends: `... [N bytes cut]`, `N` the bytes left out.
const CUT_MARKER: &str = "... [";

/// The most bytes the end of a cut text takes: the marker, a count of 20
/// digits and ` bytes cut]`.
const MAX_CUT_END_BYTES: usize = CUT_MARKER.len() + 20 + " bytes cut]".len();

/// Cut `text` so its JSON takes at least `over` bytes less, ending it in
/// the marker that counts the bytes left out; all of it but the marker
/// when it is too short for that. The bytes cut are counted as JSON
/// escapes them, so a text of escapes keeps what fits.
pub(super) fn cut(text: &mut String, over: usize) {
    let target = over + MAX_CUT_END_BYTES;
    let mut freed = 0;
    let from_end = text.bytes().rev().position(|byte| {
        freed += escaped_len(byte);
        freed >= target
    });
    let mut keep = from_end.map_or(0, |at| text.len() - at - 1);
    while !text.is_char_boundary(keep) {
        keep -= 1;
    }
    let omitted = text.len() - keep;
    text.truncate(keep);
    text.push_str(&format!("{CUT_MARKER}{omitted} bytes cut]"));
}

/// `item` within `room` bytes, as `bytes` measures it: whole, or the
/// texts `texts` gives of it cut, the longest first, each once, until it
/// fits.
pub(super) fn cut_to_fit<T>(
    mut item: T,
    room: usize,
    texts: impl Fn(&mut T) -> Vec<&mut String>,
    bytes: impl Fn(&T) -> usize,
) -> T {
    let mut lengths: Vec<(usize, usize)> = texts(&mut item)
        .iter()
        .map(|text| text.len())
        .enumerate()
        .collect();
    lengths.sort_by_key(|&(_, length)| Reverse(length));
    for (at, _) in lengths {
        let over = bytes(&item).saturating_sub(room);
        if over == 0 {
            break;
        }
        if let Some(text) = texts(&mut item).into_iter().nth(at) {
            cut(text, over);
        }
    }
    item
}

/// A list inside an item that a page may shorten from its end.
pub(super) trait Entries {
    /// The bytes of each of its entries as JSON, in order.
    fn sizes(&self) -> Vec<usize>;

    /// Keep its first `count` entries.
    fn keep(&mut self, count: usize);
}

impl<T: Output> Entries for Vec<T> {
    fn sizes(&self) -> Vec<usize> {
        self.iter()
            .map(|entry| json_len(&to_value(entry)))
            .collect()
    }

    fn keep(&mut self, count: usize) {
        self.truncate(count);
    }
}

impl Entries for Vec<String> {
    fn sizes(&self) -> Vec<usize> {
        let entries = self
            .iter()
            .map(|entry| json_len(&Value::from(entry.as_str())));
        entries.collect()
    }

    fn keep(&mut self, count: usize) {
        self.truncate(count);
    }
}

/// An item whose lists a page shortens from their ends, counting each
/// entry it leaves out, before it cuts the item's texts.
pub(super) trait Shortened {
    /// The lists a page may shorten.
    fn lists(&mut self) -> Vec<&mut dyn Entries>;

    /// The count of the entries left out.
    fn omitted(&mut self) -> &mut usize;

    /// The texts a page may cut; none by default.
    fn texts(&mut self) -> Vec<&mut String> {
        Vec::new()
    }
}

/// `item` cut toward `room` bytes, as `bytes` measures it: whole where it
/// fits; else its lists shortened from their ends, the one with the most
/// bytes left first, each entry left out counted, and then its texts cut
/// as [`cut_to_fit`] cuts them. It may pass `room` still, where what is
/// left is more than that.
pub(super) fn shortened<T: Shortened>(mut item: T, room: usize, bytes: impl Fn(&T) -> usize) -> T {
    if bytes(&item) <= room {
        return item;
    }
    let before = std::mem::replace(item.omitted(), usize::MAX);
    // Measured with the count at its widest, so the count set fits.
    let mut over = bytes(&item).saturating_sub(room);
    let mut sizes: Vec<Vec<usize>> = item.lists().iter().map(|list| list.sizes()).collect();
    let mut totals: Vec<usize> = sizes.iter().map(|list| list.iter().sum()).collect();
    let mut dropped = 0;
    while over > 0 {
        let longest = totals.iter().enumerate().max_by_key(|&(_, total)| *total);
        let Some((at, _)) = longest.filter(|&(_, total)| *total > 0) else {
            break;
        };
        let (Some(list), Some(total)) = (sizes.get_mut(at), totals.get_mut(at)) else {
            break;
        };
        let size = list.pop().unwrap_or(0);
        let freed = size + usize::from(!list.is_empty());
        *total = total.saturating_sub(size);
        over = over.saturating_sub(freed);
        dropped += 1;
    }
    for (list, kept) in item.lists().into_iter().zip(&sizes) {
        list.keep(kept.len());
    }
    *item.omitted() = before.saturating_add(dropped);
    cut_to_fit(item, room, T::texts, bytes)
}

/// What a page lists of the items a walk offers it.
pub(super) struct Filled<T> {
    /// In the walk's order.
    pub(super) listed: Vec<T>,
    /// Those left out, as none fits a page.
    pub(super) too_large: usize,
    /// The first item that did not fit beside those listed, as `fitted`
    /// made it; `None` when the walk ran out first.
    pub(super) left: Option<T>,
}

/// The items `pending` offers in a walk's order, each with the bytes the
/// items of a page that starts at it may take, taken while they fit the
/// room of the first. Each is taken as `fitted` makes it fit its own room,
/// and `bytes` measures it as JSON after the item listed before it, its
/// comma included. One `fitted` gives none for is counted too large. The
/// walk ends at the first item that does not fit, which is `left`, and
/// takes no item after it.
pub(super) fn fill<T>(
    pending: impl IntoIterator<Item = (T, usize)>,
    fitted: impl Fn(T, usize) -> Option<T>,
    bytes: impl Fn(&T, Option<&T>) -> usize,
) -> Filled<T> {
    let mut pending = pending.into_iter().peekable();
    let room = pending.peek().map_or(0, |(_, room)| *room);
    let mut filled = Filled {
        listed: Vec::new(),
        too_large: 0,
        left: None,
    };
    let mut used = 0;
    for (item, own) in pending {
        let Some(item) = fitted(item, own) else {
            filled.too_large += 1;
            continue;
        };
        let taken = bytes(&item, filled.listed.last());
        if used + taken > room {
            filled.left = Some(item);
            break;
        }
        used += taken;
        filled.listed.push(item);
    }
    filled
}

/// Where a page of `total` items in a stated order starts: at `from`, the
/// argument `from_position`, a previous page's `next`, or at the first. A
/// position past the last item is refused, but 0 on an empty order.
pub(super) fn position(from: Option<usize>, total: usize) -> Outcome<usize> {
    match from {
        None | Some(0) => Ok(0),
        Some(at) if at < total => Ok(at),
        Some(at) => {
            let message = format!(
                "{at} is past the {total} items of this result: a page's `next` names where the \
                 next starts"
            );
            Err(ToolError::invalid("from_position", message))
        }
    }
}

/// A page of one order of items, from a position.
pub(super) struct Paged<T> {
    /// Every item of the order, on every page.
    pub(super) total: usize,
    /// The page's, in the order.
    pub(super) listed: Vec<T>,
    /// The items after the page.
    pub(super) after: usize,
    /// The items between the page's first and `next` that no page lists.
    pub(super) too_large: usize,
    /// The position of the first item after the page.
    pub(super) next: Option<usize>,
}

/// The page of `items` from the position `from`, the argument
/// `from_position`, within `room` bytes: the items from there while they
/// fit, each as `fitted` makes it fit the page alone and as `bytes`
/// measures it after the item listed before it, so a walk from `next` to
/// `next` lists each once. A first item that passes the page all the
/// same, `fitted` broken, is counted in `too_large`, so every page that
/// leaves items after it moves past its first.
pub(super) fn page_from<T>(
    items: Vec<T>,
    from: Option<usize>,
    room: usize,
    fitted: impl Fn(T, usize) -> Option<T>,
    bytes: impl Fn(&T, Option<&T>) -> usize,
) -> Outcome<Paged<T>> {
    let total = items.len();
    let start = position(from, total)?;
    let pending = items.into_iter().skip(start).map(|item| (item, room));
    let mut filled = fill(pending, fitted, bytes);
    if filled.listed.is_empty() && filled.too_large == 0 && filled.left.take().is_some() {
        filled.too_large = 1;
    }
    let next = start + filled.listed.len() + filled.too_large;
    Ok(Paged {
        total,
        after: total - next,
        too_large: filled.too_large,
        listed: filled.listed,
        next: (next < total).then_some(next),
    })
}

/// A decision of a list paged by position: what the page says of the
/// list, and how one is made to fit a page.
pub(crate) trait PagedDecision: Output + Sized {
    /// What the page's `total` counts.
    const TOTAL: &'static str;
    /// The page's `decisions`, by their order.
    const ORDER: &'static str;

    /// The decision within `room` bytes; `None` when it passes them even
    /// so, and the page counts it in `too_large`.
    fn fitted(self, room: usize) -> Option<Self>;
}

/// A page of a list of decisions in a stated order, from a position.
pub(crate) struct DecisionsPage<T> {
    /// Every decision of the list, on every page.
    pub(super) total: usize,
    /// The page's, in the list's order.
    pub(super) decisions: Vec<T>,
    /// The decisions after the page.
    pub(super) omitted: usize,
    /// The decisions before `next` that no page lists.
    pub(super) too_large: usize,
    /// The position of the first decision after the page.
    pub(super) next: Option<usize>,
}

/// The page of `listed` from the position `from`, the argument
/// `from_position`: the decisions from there while they fit beside what
/// the page leaves out, each made to fit the page alone, so a walk from
/// `next` to `next` lists each once. A first decision that passes the
/// page all the same, its `fitted` broken, is counted in `too_large`, so
/// every page that leaves decisions after it moves past its first. The
/// room leaves `beside` bytes to the fields a result holds beside the
/// page's own.
pub(super) fn decisions_page<T: PagedDecision>(
    listed: Vec<T>,
    from: Option<usize>,
    beside: usize,
) -> Outcome<DecisionsPage<T>> {
    let empty = DecisionsPage::<T> {
        total: listed.len(),
        decisions: Vec::new(),
        // The widest values, so the room measured holds every page's notes.
        omitted: usize::MAX,
        too_large: usize::MAX,
        next: Some(usize::MAX),
    };
    let room = MAX_TOOL_RESULT_BYTES.saturating_sub(json_len(&to_value(&empty)) + beside);
    let page = page_from(listed, from, room, T::fitted, |item, previous| {
        json_len(&to_value(item)) + usize::from(previous.is_some())
    })?;
    Ok(DecisionsPage {
        total: page.total,
        decisions: page.listed,
        omitted: page.after,
        too_large: page.too_large,
        next: page.next,
    })
}

impl<T: PagedDecision> Output for DecisionsPage<T> {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("total", T::TOTAL, &Count, |page| &page.total);
        let kind = Items {
            item: Nested::<T>::new(),
        };
        fields.required("decisions", T::ORDER, &kind, |page| &page.decisions);
        let omitted = "The decisions after the page, when it leaves any out.";
        fields.optional("omitted", omitted, &Count, |page| {
            (page.omitted > 0).then_some(&page.omitted)
        });
        let too_large = "The decisions between the page's first and `next` that no page lists, \
                         as one passes a page alone.";
        fields.optional("too_large", too_large, &Count, |page| {
            (page.too_large > 0).then_some(&page.too_large)
        });
        let next = "The position of the first decision after the page: `from_position` lists \
                    from it.";
        fields.optional("next", next, &Count, |page| page.next.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::result::ToolResult;
    use crate::tools::spec::output::Str;

    /// A decision whose `fitted` is honest or lies: an honest one is given
    /// back when it fits the room and refused when not, a lying one is
    /// given back whatever its size.
    #[derive(Debug)]
    struct Hostile {
        pad: String,
        honest: bool,
    }

    impl Output for Hostile {
        fn declare(fields: &mut Shown<'_, Self>) {
            fields.required("pad", "Its bytes.", &Str, |item| &item.pad);
        }
    }

    impl PagedDecision for Hostile {
        const TOTAL: &'static str = "All.";
        const ORDER: &'static str = "In order.";

        fn fitted(self, room: usize) -> Option<Self> {
            let fits = json_len(&to_value(&self)) <= room;
            (fits || !self.honest).then_some(self)
        }
    }

    /// Over lists of honest and lying decisions of every size, from none
    /// to past a page, each page fits the budget, every page that leaves
    /// decisions after it names a `next` past its first, and the walk lists
    /// or counts each decision once.
    #[test]
    fn a_walk_of_any_decisions_moves_on_every_page_and_meets_each_once() {
        let mut seed: u64 = 7;
        let mut draw = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            usize::try_from((seed >> 33) % below).unwrap()
        };
        for _ in 0..200 {
            let total = draw(30);
            let sizes: Vec<(usize, bool)> =
                (0..total).map(|_| (draw(40_000), draw(2) == 0)).collect();
            let list = || {
                sizes.iter().map(|&(bytes, honest)| Hostile {
                    pad: "p".repeat(bytes),
                    honest,
                })
            };
            let (mut met, mut from) = (0, None);
            loop {
                let page = decisions_page(list().collect(), from, 0).unwrap();
                let text = ToolResult::structured(to_value(&page)).text().to_owned();
                assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{sizes:?}");
                met += page.decisions.len() + page.too_large;
                let Some(next) = page.next else { break };
                assert!(next > from.unwrap_or(0), "{sizes:?}: stalled at {next}");
                from = Some(next);
            }
            assert_eq!(met, total, "{sizes:?}");
        }
    }

    /// A text of escapes, six bytes of JSON a character, loses the JSON
    /// bytes it is over and its marker's, and less than one character more.
    #[test]
    fn a_cut_removes_the_json_bytes_it_is_over_not_its_raw_bytes() {
        let mut text = "\u{1}".repeat(1000);
        let before = json_len(&Value::from(text.as_str()));
        let over = 3000;

        cut(&mut text, over);

        let freed = before - json_len(&Value::from(text.as_str()));
        assert!(freed >= over, "{freed}");
        assert!(freed < over + MAX_CUT_END_BYTES + 6, "{freed}");
    }

    #[test]
    fn a_position_past_the_last_item_is_refused_naming_from_position_but_0_of_none() {
        let past = position(Some(2), 2).err().unwrap();

        let payload = serde_json::to_value(&past).unwrap();
        assert_eq!(
            [&payload["kind"], &payload["field"]],
            ["invalid_argument", "from_position"]
        );
        assert_eq!(
            [position(Some(1), 2), position(Some(0), 0)].map(Result::ok),
            [Some(1), Some(0)]
        );
    }
}
