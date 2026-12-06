//! The `queue` section of `status`: what waits for the owner's answer in
//! the one order the owner reads it, each item with what ranks it and the
//! key of the text it shows, and the totals a page of the queue shows
//! beside its items. An item is a proposed decision, a proposed revision
//! of an accepted one, or the removal or merge of an accepted one, which
//! the answer is about where a revision waits too; a removal's origin is
//! the change that proposed it. Pure over the graph: it reads no file of
//! the tree and asks git nothing.
//!
//! The order: by [`Group`], then each group by how many decisions name an
//! item in `depends_on`, the most first, then the oldest `created` first,
//! then by name. The rest is gathered by origin,
//! each origin at the rank of its first decision, so a reader that groups
//! runs of one origin shows the queue in its order. Dependents are counted
//! directly, the count a decision's own list of dependents shows; a
//! revision keeps the `created` of its first record, the one time its file
//! holds.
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

use crate::review::Fields;
use crate::store::{
    ASKS_FIRST, Decision, HELD_BY, ProjectState, Proof, ProofKind, Removal, Timestamp, Waiting,
    Waits,
};
use crate::tools::message::Message;
use crate::tools::paging::cut;
use crate::tools::result::ToolError;
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::tool::Outcome;
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::json_len;

use super::section::Section;
use crate::tools::part::{Listed, Part};

/// What waits for the owner's answer, as the queue lists it.
pub(crate) struct QueueItem {
    pub(crate) decision: String,
    /// The key of the text the item shows, which the owner's answer
    /// names.
    pub(crate) key: String,
    pub(crate) component: String,
    /// The proposed choice.
    pub(crate) choice: String,
    /// The choice the owner accepted, on a revision that changes it.
    pub(crate) accepted_choice: Option<String>,
    /// The fields a revision changes of the accepted text, by name.
    pub(crate) changed: Vec<String>,
    pub(crate) origin: Option<String>,
    pub(crate) asks_first: bool,
    pub(crate) revised: bool,
    /// The group of the queue it ranks in, the first rule of the order.
    pub(crate) group: Group,
    /// What holds it beyond its text, its label's.
    pub(crate) held_by: Option<ProofKind>,
    /// The removal or merge the owner's answer is about.
    pub(crate) removal: Option<Removal>,
    pub(crate) dependent_count: usize,
    pub(crate) created: String,
}

/// The groups of the queue, in its order: an item is in the first whose
/// rule it meets, and [`GroupCounts`] counts each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    /// The decisions that ask the owner first
    /// ([`ProjectState::asks_first`]) but those whose removal waits.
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

    const fn as_str(self) -> &'static str {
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
    /// The queue `items` counted by group.
    pub(in crate::tools) fn of(items: &[QueueItem]) -> Self {
        let mut counts = Self::default();
        for item in items {
            let count = match item.group {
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

/// The queue's totals of each group, beside how many decisions are
/// accepted with nothing waiting.
pub(crate) struct QueueCounts {
    pub(crate) accepted: usize,
    pub(crate) groups: GroupCounts,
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
    /// The items from the page's first on, out of the whole queue.
    listed: Listed<QueueItem>,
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
type Rank<'s> = (Group, Reverse<usize>, Timestamp, &'s str);

/// The queue of what in `state` waits for the owner whose origin is
/// `origin`, or of all of it, from the decision named `from` on, and its
/// counts. Refused when `from` names no decision of the queue.
pub(super) fn queue(
    state: &ProjectState,
    origin: Option<&str>,
    from: Option<&str>,
) -> Outcome<(Queue, QueueCounts)> {
    let (items, accepted) = ranked(state, origin);
    let counts = QueueCounts {
        accepted,
        groups: GroupCounts::of(&items),
        origins: Vec::new(),
        next: None,
    };
    let start = start(&items, from)?;
    Ok((Queue::of(items, start), counts))
}

/// What in `state` waits for the owner whose origin is `origin`, or all
/// of it, in the queue's order, and how many of its decisions are
/// accepted with nothing waiting: the one order every reader of the
/// queue, `accept` among them, takes.
pub(in crate::tools) fn ranked(
    state: &ProjectState,
    origin: Option<&str>,
) -> (Vec<QueueItem>, usize) {
    let dependents = state.dependents();
    let count = |name: &str| dependents.get(name).map_or(0, Vec::len);
    let mut ranked: Vec<(Rank<'_>, Option<&str>, QueueItem)> = Vec::new();
    let mut accepted = 0;
    for (name, decision) in state.decision_files() {
        let waiting = state.waiting(decision);
        // An accepted decision with nothing waiting is under its own origin.
        let under = waiting.map_or(decision.origin.as_deref(), |waiting| waiting.origin);
        if origin.is_some_and(|origin| under != Some(origin)) {
            continue;
        }
        let Some(waiting) = waiting else {
            accepted += 1;
            continue;
        };
        let item = item(state, name, decision, waiting, count(name));
        let rank = (
            item.group,
            Reverse(item.dependent_count),
            decision.created,
            name.as_str(),
        );
        ranked.push((rank, waiting.origin, item));
    }
    ranked.sort_by_key(|(rank, ..)| *rank);
    by_origin(&mut ranked);
    (
        ranked.into_iter().map(|(.., item)| item).collect(),
        accepted,
    )
}

/// Gather [`Group::Proposal`] of `ranked`, in rank, by origin: each
/// origin at the rank of its first decision, its own decisions in their
/// ranks.
fn by_origin(ranked: &mut [(Rank<'_>, Option<&str>, QueueItem)]) {
    let start = ranked.partition_point(|(.., item)| item.group != Group::Proposal);
    let Some(rest) = ranked.get_mut(start..) else {
        return;
    };
    let mut first: BTreeMap<Option<&str>, usize> = BTreeMap::new();
    for (at, (_, origin, _)) in rest.iter().enumerate() {
        first.entry(*origin).or_insert(at);
    }
    rest.sort_by_key(|(_, origin, _)| first.get(origin).copied());
}

/// `decision`, named `name`, as the queue lists what of it is `waiting`.
fn item(
    state: &ProjectState,
    name: &str,
    decision: &Decision,
    waiting: Waiting<'_>,
    dependent_count: usize,
) -> QueueItem {
    let (revised, removal) = match waiting.waits {
        Waits::Proposal => (None, None),
        Waits::Revision(accepted) => (Some(Fields::revised(accepted, decision)), None),
        Waits::Removal(removal) => (None, Some(removal)),
    };
    let group = match (&removal, waiting.asks_first, &revised) {
        (Some(_), ..) => Group::Removal,
        (None, true, _) => Group::AsksFirst,
        (None, false, Some(_)) => Group::Revision,
        (None, false, None) => Group::Proposal,
    };
    let accepted_choice = revised.as_ref().and_then(|fields| fields.choice);
    // clone: the report outlives the state it reads.
    QueueItem {
        decision: name.to_owned(),
        key: state.text_key(name, decision).to_string(),
        component: decision.component.clone(),
        choice: decision.choice.clone(),
        accepted_choice: accepted_choice.map(|[accepted, _]| accepted.to_owned()),
        changed: revised.as_ref().map_or_else(Vec::new, |fields| {
            fields.names().into_iter().map(str::to_owned).collect()
        }),
        origin: waiting.origin.map(str::to_owned),
        asks_first: waiting.asks_first,
        revised: revised.is_some(),
        group,
        held_by: decision.proofs().governing.map(Proof::kind),
        // clone: the report outlives the state; the origin is the item's,
        // which a page may cut.
        removal: removal.map(|removal| Removal {
            origin: None,
            stopped: removal.stopped,
            kind: removal.kind.clone(),
        }),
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
        let message = Message::from(format!("`{from}` names no decision of the queue: "))
            .argument("from")
            .text(" takes a page's `next`, and without it the queue is read from its start");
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
            listed: Listed::of(items.len(), items.into_iter().skip(start)),
            origins,
        }
    }

    /// The section with none of its items shown, out of the whole queue.
    pub(super) const fn frame(&self) -> Part<QueueItem> {
        self.listed.frame()
    }

    /// The bytes the counts of a page may grow by beside its items.
    pub(super) fn reserve(&self) -> usize {
        self.listed.next_reserve(|item| &item.decision)
    }

    /// The page of the queue whose items and their origins' counts take at
    /// most `room` bytes, out of the whole queue, with those counts and the
    /// decision after the page put in `counts`.
    pub(super) fn page(self, room: usize, counts: Option<&mut QueueCounts>) -> Part<QueueItem> {
        let Self { listed, origins } = self;
        let entry = |item: QueueItem| {
            let proposed = origins.get(&item.origin).copied().unwrap_or(0);
            Entry {
                item,
                proposed,
                opens: false,
            }
        };
        let entries = Listed::of(listed.total, listed.items.into_iter().map(entry));
        // The origins the items taken so far show, each counted once.
        let counted: RefCell<BTreeSet<Option<String>>> = RefCell::default();
        let fit = |mut entry: Entry, room| {
            entry.opens = !counted.borrow().contains(&entry.item.origin);
            let entry = fitted(entry, room)?;
            // clone: an origin the page's counts list.
            counted.borrow_mut().insert(entry.item.origin.clone());
            Some(entry)
        };
        let (part, next) = entries.page(room, Section::Queue.more(), fit, |entry, previous| {
            entry.bytes() + usize::from(previous.is_some())
        });
        if let Some(counts) = counts {
            let mut listed: BTreeMap<Option<String>, usize> = BTreeMap::new();
            for entry in part.items.iter().filter(|entry| entry.opens) {
                // clone: a count is keyed by the origin as its items show it.
                *listed.entry(entry.item.origin.clone()).or_default() += entry.proposed;
            }
            counts.origins = listed
                .into_iter()
                .map(|(origin, proposed)| OriginCount { origin, proposed })
                .collect();
            counts.next = next.map(|entry| entry.item.decision);
        }
        Part {
            total: part.total,
            items: part.items.into_iter().map(|entry| entry.item).collect(),
            omitted: part.omitted,
            more: part.more,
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

/// What `changed` holds wherever a result carries it: of a queue item, and
/// of an accepted decision a change revised.
pub(in crate::tools) const CHANGED: &str = "On a revision: the fields it changes of the \
                                            accepted text, each as a decision file keys it, \
                                            `choice`, `reason`, `alternatives` or `proof`.";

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
        let key = "The key of the text the item shows: the owner's answer names it, and is \
                   refused once the text changed.";
        fields.required("key", key, &Str, |item| &item.key);
        let component = "Its component, or `project`.";
        fields.required("component", component, &Str, |item| &item.component);
        fields.required("choice", "The proposed choice.", &Str, |item| &item.choice);
        let accepted = "On a revision of an accepted decision that changes its choice: the \
                        choice the owner accepted, kept beside the proposed one until the owner \
                        answers.";
        fields.optional("accepted_choice", accepted, &Str, |item| {
            item.accepted_choice.as_deref()
        });
        fields.optional("changed", CHANGED, &Texts, |item| {
            (!item.changed.is_empty()).then_some(&item.changed)
        });
        let origin = "The change that put it in the queue, as `apply` was given it: the one \
                      that proposed its removal, else the one that last wrote its text.";
        fields.optional("origin", origin, &Str, |item| item.origin.as_deref());
        declare_group(fields);
        let removal = "The removal or merge of an accepted decision that waits for the owner: \
                       an answer that accepts it confirms it, one that rejects it keeps the \
                       decision. Unless `stopped`, the decision governs until then. Its \
                       origin is the item's `origin`.";
        let kind = Nested::<Removal>::new();
        fields.optional("removal", removal, &kind, |item| item.removal.as_ref());
        let held_by = Tag {
            all: &ProofKind::ALL,
            name: ProofKind::as_str,
        };
        fields.optional("held_by", HELD_BY, &held_by, |item| item.held_by.as_ref());
        let dependents = "How many decisions name it in `depends_on`, directly.";
        fields.required("dependent_count", dependents, &Count, |item| {
            &item.dependent_count
        });
        let created = "When it was first recorded, RFC 3339 in UTC; a revision keeps it.";
        fields.required("created", created, &Str, |item| &item.created);
    }
}

/// What puts a [`QueueItem`] in its group of the queue, and the group.
fn declare_group(fields: &mut Shown<'_, QueueItem>) {
    fields.required("asks_first", ASKS_FIRST, &Bool, |item| &item.asks_first);
    let revised = "Whether it is a revision of an accepted decision, with no removal waiting.";
    fields.required("revised", revised, &Bool, |item| &item.revised);
    let group = "The group of the queue it ranks in, the first rule of its order: \
                 `asks_first` but a removal, then `revision`, then `removal`, then `proposal`, \
                 the rest, gathered by origin. `counts.queue.groups` counts each.";
    let groups = Tag {
        all: &Group::ALL,
        name: Group::as_str,
    };
    fields.required("group", group, &groups, |item| &item.group);
}

impl Output for QueueCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        let accepted = "The accepted decisions with nothing waiting for the owner: every other \
                        decision file is in the queue.";
        fields.required("accepted", accepted, &Count, |c| &c.accepted);
        let groups = "The queue's items by the `group` each ranks in, every item counted \
                      whatever the page lists: together they are `waiting` and the section's `total`.";
        let kind = Nested::<GroupCounts>::new();
        fields.required("groups", groups, &kind, |c| &c.groups);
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

impl Output for GroupCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        for group in Group::ALL {
            fields.required(group.as_str(), group.counted(), &Count, move |counts| {
                counts.count(group)
            });
        }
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
    use crate::store::testing::{empty_state, sample_decision};
    use crate::store::{AcceptedText, RemovalKind, Status};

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
                proof: None,
            }),
        };
        decision
    }

    /// Seven decisions that wait, each ranked after the one before by one
    /// rule of the order, every rule before it tied and the rule after it
    /// pointing the other way: `a` asks first, `b` is a revision, `r` an
    /// accepted decision whose removal waits; `c` has a dependent; `e` is
    /// older than `d`; `d` and `f` differ by name alone.
    fn ranked_once() -> ProjectState {
        let mut state = empty_state();
        let old = "2026-01-01T00:00:00Z";
        let new = "2026-06-01T00:00:00Z";
        state.decisions.insert("a".into(), proposed("project", new));
        state.decisions.insert("b".into(), revision("store", new));
        let mut removed = sample_decision("store");
        removed.created = new.parse().unwrap();
        removed.removal = Some(Removal {
            origin: None,
            stopped: false,
            kind: RemovalKind::Remove { repoint_to: None },
        });
        state.decisions.insert("r".into(), removed);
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
        queue
            .listed
            .items
            .into_iter()
            .map(|item| item.decision)
            .collect()
    }

    #[test]
    fn each_rule_of_the_order_ranks_one_decision_before_the_next() {
        let state = ranked_once();

        assert_eq!(order(&state), ["a", "b", "r", "c", "e", "d", "f"]);
    }

    /// Past the flags the queue comes by origin: `a`, `b`, `c`, `d` and `e`
    /// rank by name alone, and each origin stands at the rank of its first
    /// decision, its own decisions in their ranks.
    #[test]
    fn the_rest_comes_by_origin_at_the_rank_of_its_first_decision() {
        let mut state = empty_state();
        let origins = [
            ("a", Some("one")),
            ("b", None),
            ("c", Some("two")),
            ("d", Some("one")),
            ("e", None),
        ];
        for (name, origin) in origins {
            let mut decision = proposed("store", "2026-01-01T00:00:00Z");
            decision.origin = origin.map(str::to_owned);
            state.decisions.insert(name.into(), decision);
        }

        assert_eq!(order(&state), ["a", "d", "b", "e", "c"]);
    }

    /// A removal that asks first ranks among the removals, where Review
    /// draws every removal, and not before the revisions.
    #[test]
    fn a_removal_that_asks_first_ranks_among_the_removals() {
        let mut state = ranked_once();
        let mut removed = sample_decision("project");
        removed.created = "2026-06-01T00:00:00Z".parse().unwrap();
        removed.removal = Some(Removal {
            origin: None,
            stopped: false,
            kind: RemovalKind::Remove { repoint_to: None },
        });
        state.decisions.insert("q".into(), removed);

        assert_eq!(order(&state), ["a", "b", "q", "r", "c", "e", "d", "f"]);
    }

    /// `both` is a revision that asks first and `q` a removal that asks
    /// first: each counts once, in the group it ranks in.
    #[test]
    fn each_item_counts_in_the_one_group_it_ranks_in_and_the_accepted_are_counted() {
        let mut state = ranked_once();
        state
            .decisions
            .insert("both".into(), revision("project", "2026-01-01T00:00:00Z"));
        let mut removed = sample_decision("project");
        removed.removal = Some(Removal {
            origin: None,
            stopped: false,
            kind: RemovalKind::Remove { repoint_to: None },
        });
        state.decisions.insert("q".into(), removed);

        let (_, counts) = queue(&state, None, None).unwrap();

        let groups = Group::ALL.map(|group| *counts.groups.count(group));
        assert_eq!((groups, counts.accepted), ([2, 1, 2, 4], 1));
    }

    #[test]
    fn a_dependent_counts_once_however_many_decisions_depend_on_it_in_turn() {
        let mut state = ranked_once();
        let mut second = sample_decision("store");
        second.depends_on.insert("user".into());
        state.decisions.insert("second".into(), second);

        let (queue, _) = queue(&state, None, None).unwrap();

        let c = queue.listed.items.iter().find(|item| item.decision == "c");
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

    /// The refusal says what is so of `from`: it names no decision of the
    /// queue.
    #[test]
    fn a_page_from_a_decision_outside_the_queue_is_refused_naming_it() {
        let refused = queue(&ranked_once(), None, Some("user")).err().unwrap();

        let payload = serde_json::to_value(&refused).unwrap();
        assert_eq!(payload["field"], "from");
        let message = payload["message"].as_str().unwrap();
        assert!(
            message.starts_with("`user` names no decision of the queue"),
            "{message}"
        );
    }
}
