//! The `queue` section of `status`: the proposed decisions in the one
//! order the owner reads them, each with what ranks it, and the totals a
//! page of the queue shows beside its items. Pure over the graph: it
//! reads no file of the tree and asks git nothing.
//!
//! The order: the decisions that ask the owner first
//! ([`ProjectState::asks_first`]), then the revisions of accepted
//! decisions, then by how many decisions name each in `depends_on`, the
//! most first, then the oldest `created` first, then by name. Dependents
//! are counted directly, the count a decision's own list of dependents
//! shows; a revision keeps the `created` of its first record, the one
//! time its file holds.
//!
//! A page lists the queue from `from` on while it fits the budget, and
//! names in `next` the first decision it leaves out. Beside its items it
//! counts every proposed decision of each `origin` its items carry, so the
//! counts grow with the page and never with the graph's origins. A page
//! holds its first item: an item past the room has its texts cut, the
//! longest first, and the count of a cut origin is listed under the origin
//! as the item shows it, with the whole queue's total of the origin as
//! recorded, so each count matches its items. Each page is read from the
//! files as they are
//! at its call: a walk from `next` to `next` lists each decision once
//! over a graph no write changed between its calls.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::store::{Decision, ProjectState, Status, Timestamp};
use crate::tools::paging::{cut, fill};
use crate::tools::result::ToolError;
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str};
use crate::tools::spec::tool::Outcome;
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::json_len;

use super::lint::is_under;
use super::part::Part;
use super::section::Section;

/// A proposed decision as the queue lists it.
pub(crate) struct QueueItem {
    pub(crate) decision: String,
    pub(crate) component: String,
    /// The proposed choice.
    pub(crate) choice: String,
    /// The choice the owner accepted, on a revision alone.
    pub(crate) accepted_choice: Option<String>,
    pub(crate) origin: Option<String>,
    pub(crate) asks_first: bool,
    pub(crate) revised: bool,
    pub(crate) dependent_count: usize,
    pub(crate) created: String,
}

/// The queue's totals under each flag, every proposed decision counted
/// whatever the page lists, beside how many are accepted.
pub(crate) struct QueueCounts {
    pub(crate) accepted: usize,
    pub(crate) asks_first: usize,
    pub(crate) revised: usize,
    /// Each `origin` of the page's items, by origin, the decisions under
    /// none first.
    pub(crate) origins: Vec<OriginCount>,
    /// The first decision after the page; `None` when none is.
    pub(crate) next: Option<String>,
}

/// The proposed decisions whose origin is one `origin`, or that have none.
pub(crate) struct OriginCount {
    pub(crate) origin: Option<String>,
    pub(crate) proposed: usize,
}

/// The queue from a page's first decision on, before the budget cuts it.
pub(super) struct Queue {
    /// The items from the page's first on.
    items: Vec<QueueItem>,
    /// The whole queue.
    total: usize,
    /// The whole queue's decisions by origin.
    origins: BTreeMap<Option<String>, usize>,
}

/// An item as a page takes it.
struct Entry {
    item: QueueItem,
    /// The whole queue's decisions under its origin, as recorded.
    proposed: usize,
    /// Whether the page's counts list its origin for it: none taken
    /// before it on the page shows its origin as it does.
    opens: bool,
}

/// How the queue ranks a decision: the smallest first.
type Rank<'s> = (
    Reverse<bool>,
    Reverse<bool>,
    Reverse<usize>,
    Timestamp,
    &'s str,
);

/// The queue of `state`'s proposed decisions whose origin is `origin`, or
/// of every one, from the decision named `from` on, and its counts.
/// Refused when `from` names no decision of the queue.
pub(super) fn queue(
    state: &ProjectState,
    origin: Option<&str>,
    from: Option<&str>,
) -> Outcome<(Queue, QueueCounts)> {
    let dependents = state.dependents();
    let count = |name: &str| dependents.get(name).map_or(0, Vec::len);
    let mut ranked: Vec<(Rank<'_>, QueueItem)> = Vec::new();
    let mut accepted = 0;
    for (name, decision) in state.decisions.iter().filter(|(_, d)| is_under(origin, d)) {
        let accepted_choice = match &decision.status {
            Status::Accepted { .. } => {
                accepted += 1;
                continue;
            }
            Status::Proposed { accepted_text } => accepted_text.as_ref().map(|text| &text.choice),
        };
        let item = item(state, name, decision, accepted_choice, count(name));
        let rank = (
            Reverse(item.asks_first),
            Reverse(item.revised),
            Reverse(item.dependent_count),
            decision.created,
            name.as_str(),
        );
        ranked.push((rank, item));
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    let items: Vec<QueueItem> = ranked.into_iter().map(|(_, item)| item).collect();
    let counts = QueueCounts {
        accepted,
        asks_first: items.iter().filter(|item| item.asks_first).count(),
        revised: items.iter().filter(|item| item.revised).count(),
        origins: Vec::new(),
        next: None,
    };
    let start = start(&items, from)?;
    Ok((Queue::of(items, start), counts))
}

/// `decision`, named `name`, as the queue lists it.
fn item(
    state: &ProjectState,
    name: &str,
    decision: &Decision,
    accepted_choice: Option<&String>,
    dependent_count: usize,
) -> QueueItem {
    // clone: the report outlives the state it reads.
    QueueItem {
        decision: name.to_owned(),
        component: decision.component.clone(),
        choice: decision.choice.clone(),
        accepted_choice: accepted_choice.cloned(),
        origin: decision.origin.clone(),
        asks_first: state.asks_first(decision),
        revised: decision.status.is_revision(),
        dependent_count,
        created: decision.created.to_string(),
    }
}

/// The place in `items` of the decision named `from`; the first's without
/// it.
fn start(items: &[QueueItem], from: Option<&str>) -> Outcome<usize> {
    let Some(from) = from else {
        return Ok(0);
    };
    let at = items.iter().position(|item| item.decision == from);
    at.ok_or_else(|| {
        let message = format!(
            "`{from}` is no proposed decision of the queue: the graph changed since the page \
             that named it, so read the queue again from its start, without `from`"
        );
        ToolError::invalid("from", message)
    })
}

impl Queue {
    /// The queue `items` from the one at `start` on.
    fn of(items: Vec<QueueItem>, start: usize) -> Self {
        let mut origins: BTreeMap<Option<String>, usize> = BTreeMap::new();
        for item in &items {
            // clone: the totals outlive the items a page cuts.
            *origins.entry(item.origin.clone()).or_default() += 1;
        }
        Self {
            total: items.len(),
            items: items.into_iter().skip(start).collect(),
            origins,
        }
    }

    /// The section with none of its items shown, out of the whole queue.
    pub(super) const fn frame(&self) -> Part<QueueItem> {
        Part {
            total: self.total,
            items: Vec::new(),
            omitted: 0,
            more: None,
        }
    }

    /// The bytes the counts of a page may grow by beside its items: its
    /// `next`, the longest name it can be.
    pub(super) fn reserve(&self) -> usize {
        let names = self.items.iter();
        let longest = names.map(|item| json_len(&Value::from(item.decision.as_str())));
        r#","next":"#.len() + longest.max().unwrap_or(0)
    }

    /// The page of the queue whose items and their origins' counts take at
    /// most `room` bytes, out of the whole queue, with those counts and the
    /// decision after the page put in `counts`.
    pub(super) fn page(self, room: usize, counts: Option<&mut QueueCounts>) -> Part<QueueItem> {
        let Self {
            items,
            total,
            origins,
        } = self;
        let entry = |item: QueueItem| {
            let proposed = origins.get(&item.origin).copied().unwrap_or(0);
            let entry = Entry {
                item,
                proposed,
                opens: false,
            };
            (entry, room)
        };
        let mut pending: Vec<(Entry, usize)> = items.into_iter().rev().map(entry).collect();
        // The origins the items taken so far show, each counted once.
        let counted: RefCell<BTreeSet<Option<String>>> = RefCell::default();
        let fit = |mut entry: Entry, room| {
            entry.opens = !counted.borrow().contains(&entry.item.origin);
            let entry = fitted(entry, room)?;
            // clone: an origin the page's counts list.
            counted.borrow_mut().insert(entry.item.origin.clone());
            Some(entry)
        };
        let filled = fill(&mut pending, fit, |entry, previous| {
            entry.bytes() + usize::from(previous.is_some())
        });
        let omitted = pending.len();
        if let Some(counts) = counts {
            let mut listed: BTreeMap<Option<String>, usize> = BTreeMap::new();
            for entry in filled.listed.iter().filter(|entry| entry.opens) {
                // clone: a count is keyed by the origin as its items show it.
                *listed.entry(entry.item.origin.clone()).or_default() += entry.proposed;
            }
            counts.origins = listed
                .into_iter()
                .map(|(origin, proposed)| OriginCount { origin, proposed })
                .collect();
            counts.next = pending.pop().map(|(entry, _)| entry.item.decision);
        }
        Part {
            total,
            items: filled.listed.into_iter().map(|entry| entry.item).collect(),
            omitted,
            more: (omitted > 0).then(|| Section::Queue.more()),
        }
    }
}

impl Entry {
    /// The bytes the entry takes on a page: its item, and the count of its
    /// origin with the comma before it when it opens one.
    fn bytes(&self) -> usize {
        let item = json_len(&to_value(&self.item));
        if !self.opens {
            return item;
        }
        let count = OriginCount {
            // clone: a count measured, as the page's counts list it.
            origin: self.item.origin.clone(),
            proposed: self.proposed,
        };
        item + 1 + json_len(&to_value(&count))
    }
}

/// A text of a queue item no limit bounds, which a page may cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Text {
    Choice,
    AcceptedChoice,
    Origin,
    Component,
}

impl Text {
    fn of(self, item: &mut QueueItem) -> Option<&mut String> {
        match self {
            Self::Choice => Some(&mut item.choice),
            Self::AcceptedChoice => item.accepted_choice.as_mut(),
            Self::Origin => item.origin.as_mut(),
            Self::Component => Some(&mut item.component),
        }
    }
}

/// `entry` within `room` bytes: whole, or its texts cut, the longest
/// first, each once. A cut origin is shown as no other item shows it, so
/// the page's counts list it for this item. `None` when it passes `room`
/// with every text cut.
fn fitted(mut entry: Entry, room: usize) -> Option<Entry> {
    let mut uncut = vec![
        Text::Choice,
        Text::AcceptedChoice,
        Text::Origin,
        Text::Component,
    ];
    loop {
        let over = entry.bytes().saturating_sub(room);
        if over == 0 {
            return Some(entry);
        }
        let length = |text: Text, item: &mut QueueItem| text.of(item).map_or(0, |text| text.len());
        let longest = uncut
            .iter()
            .copied()
            .max_by_key(|text| length(*text, &mut entry.item));
        let text = longest?;
        uncut.retain(|other| *other != text);
        let over = match text {
            // A cut origin opens a count of its own, beside the item, which
            // takes its bytes again: half the excess cut from it frees all.
            Text::Origin => {
                entry.opens = true;
                over.div_ceil(2)
            }
            _ => over,
        };
        if let Some(text) = text.of(&mut entry.item) {
            cut(text, over);
        }
    }
}

impl Output for QueueItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The decision.", &Str, |item| &item.decision);
        let component = "Its component, or `project`.";
        fields.required("component", component, &Str, |item| &item.component);
        fields.required("choice", "The proposed choice.", &Str, |item| &item.choice);
        let accepted = "On a revision of an accepted decision: the choice the owner accepted, \
                        kept beside the proposed one until the owner answers.";
        fields.optional("accepted_choice", accepted, &Str, |item| {
            item.accepted_choice.as_deref()
        });
        let origin = "The change that last wrote its text, as `apply` was given it.";
        fields.optional("origin", origin, &Str, |item| item.origin.as_deref());
        let asks_first = "Whether it asks the owner first: its component is one `[ownership] \
                          ask_first` lists.";
        fields.required("asks_first", asks_first, &Bool, |item| &item.asks_first);
        let revised = "Whether it is a revision of an accepted decision.";
        fields.required("revised", revised, &Bool, |item| &item.revised);
        let dependents = "How many decisions name it in `depends_on`, directly.";
        fields.required("dependent_count", dependents, &Count, |item| {
            &item.dependent_count
        });
        let created = "When it was first recorded, RFC 3339 in UTC; a revision keeps it.";
        fields.required("created", created, &Str, |item| &item.created);
    }
}

impl Output for QueueCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        let accepted = "Of `counts.decisions`, the accepted: the rest is the queue.";
        fields.required("accepted", accepted, &Count, |c| &c.accepted);
        let asks_first = "Of the queue, those that ask the owner first.";
        fields.required("asks_first", asks_first, &Count, |c| &c.asks_first);
        let revised = "Of the queue, the revisions of accepted decisions; one that also asks \
                       first is counted under each.";
        fields.required("revised", revised, &Count, |c| &c.revised);
        let origins = "Each `origin` the page's items carry, by origin, those under none \
                       first, with the whole queue's decisions whose origin it is.";
        let kind = Items {
            item: Nested::<OriginCount>::new(),
        };
        fields.required("origins", origins, &kind, |c| &c.origins);
        let next = "The first decision after the page: `from` lists from it.";
        fields.optional("next", next, &Str, |c| c.next.as_deref());
    }
}

impl Output for OriginCount {
    fn declare(fields: &mut Shown<'_, Self>) {
        let origin = "The origin; absent for the decisions that have none.";
        fields.optional("origin", origin, &Str, |count| count.origin.as_deref());
        let proposed = "The queue's decisions whose origin it is.";
        fields.required("proposed", proposed, &Count, |count| &count.proposed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::AcceptedText;
    use crate::store::testing::{empty_state, sample_decision};

    fn proposed(component: &str, created: &str) -> Decision {
        let mut decision = sample_decision(component);
        decision.status = Status::Proposed {
            accepted_text: None,
        };
        decision.created = created.parse().unwrap();
        decision
    }

    fn revision(component: &str, created: &str) -> Decision {
        let mut decision = proposed(component, created);
        decision.status = Status::Proposed {
            accepted_text: Some(AcceptedText {
                choice: "Accepted choice".into(),
                reason: "Accepted reason".into(),
                alternatives: Vec::new(),
                via: None,
            }),
        };
        decision
    }

    /// Six proposed decisions, each ranked after the one before by one
    /// rule of the order, every rule before it tied and the rule after it
    /// pointing the other way: `a` asks first, `b` is a revision; `c` has
    /// a dependent; `e` is older than `d`; `d` and `f` differ by name
    /// alone.
    fn ranked_once() -> ProjectState {
        let mut state = empty_state();
        let old = "2026-01-01T00:00:00Z";
        let new = "2026-06-01T00:00:00Z";
        state.decisions.insert("a".into(), proposed("project", new));
        state.decisions.insert("b".into(), revision("store", new));
        state.decisions.insert("c".into(), proposed("store", new));
        state.decisions.insert("d".into(), proposed("store", new));
        state.decisions.insert("e".into(), proposed("store", old));
        state.decisions.insert("f".into(), proposed("store", new));
        let mut user = sample_decision("store");
        user.depends_on.insert("c".into());
        state.decisions.insert("user".into(), user);
        state
    }

    fn order(state: &ProjectState) -> Vec<String> {
        let (queue, _) = queue(state, None, None).unwrap();
        queue.items.into_iter().map(|item| item.decision).collect()
    }

    #[test]
    fn each_rule_of_the_order_ranks_one_decision_before_the_next() {
        let state = ranked_once();

        assert_eq!(order(&state), ["a", "b", "c", "e", "d", "f"]);
    }

    #[test]
    fn a_decision_under_both_flags_counts_under_each_and_the_accepted_are_counted() {
        let mut state = ranked_once();
        state
            .decisions
            .insert("both".into(), revision("project", "2026-01-01T00:00:00Z"));

        let (_, counts) = queue(&state, None, None).unwrap();

        let flags = (counts.asks_first, counts.revised);
        assert_eq!((flags, counts.accepted), ((2, 2), 1));
    }

    #[test]
    fn a_dependent_counts_once_however_many_decisions_depend_on_it_in_turn() {
        let mut state = ranked_once();
        let mut second = sample_decision("store");
        second.depends_on.insert("user".into());
        state.decisions.insert("second".into(), second);

        let (queue, _) = queue(&state, None, None).unwrap();

        let c = queue.items.iter().find(|item| item.decision == "c");
        assert_eq!(c.map(|item| item.dependent_count), Some(1));
    }

    /// `d` and `e` share an origin past a page beside its count. Each page
    /// holds one of them, its choice and origin cut to fit, and counts the
    /// origin as its item shows it, with the queue's two decisions of it.
    #[test]
    fn a_cut_origin_is_counted_as_its_item_shows_it_with_the_whole_total() {
        let mut state = empty_state();
        let origin = "o".repeat(20_000);
        for name in ["d", "e"] {
            let mut decision = proposed("store", "2026-01-01T00:00:00Z");
            decision.origin = Some(origin.clone());
            decision.choice = "c".repeat(30_000);
            state.decisions.insert(name.into(), decision);
        }
        let room = 24_000;

        for (from, next) in [(None, Some("e")), (Some("e"), None)] {
            let (queue, mut counts) = queue(&state, None, from).unwrap();
            let part = queue.page(room, Some(&mut counts));

            let [item] = part.items.as_slice() else {
                panic!("{} items", part.items.len());
            };
            assert_eq!(counts.next.as_deref(), next);
            let shown = item.origin.as_deref().unwrap();
            assert!(
                shown.ends_with(" bytes cut]"),
                "{}",
                &shown[shown.len() - 40..]
            );
            assert!(item.choice.ends_with(" bytes cut]"));
            let counted: Vec<_> = counts
                .origins
                .iter()
                .map(|count| (count.origin.as_deref(), count.proposed))
                .collect();
            assert_eq!(counted, [(Some(shown), 2)]);
            let bytes = json_len(&to_value(item)) + json_len(&to_value(&counts.origins[0]));
            assert!(bytes <= room, "{bytes}");
        }
    }

    #[test]
    fn a_page_from_a_decision_outside_the_queue_is_refused_naming_it() {
        let refused = queue(&ranked_once(), None, Some("user")).err().unwrap();

        let payload = serde_json::to_value(&refused).unwrap();
        assert_eq!(payload["field"], "from");
        assert!(
            payload["message"].as_str().unwrap().contains("`user`"),
            "{payload}"
        );
    }
}
