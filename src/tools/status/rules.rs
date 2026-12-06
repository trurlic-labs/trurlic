//! The `rules` section of `status`: each decision under the call's origin
//! that holds a rule, by name with its choice. It gives what the rule that
//! governs it finds in the calling tree and, on a revision that proposes
//! another rule, what that one finds, apart. Each judgment carries the
//! severity `check` gives what it comes to, and a decision broken carries
//! the prompt that has an agent fix the code (`fix.rs`). The decisions are
//! counted by the governing rule's result. The project's git is asked
//! nothing but what the walk passes over. The `decision` section gives one
//! decision's item in the same shape.
//!
//! A page lists the decisions from `from` on, those named it or after,
//! while they fit the budget, and names in `next` the first it leaves
//! out. An item lists at most [`MAX_LISTED`] offences, as many unresolved
//! entries and as many undecided names of each rule, each list counting
//! the rest apart; one past the room of a page has its longest paths cut
//! until it fits, its fix prompt, bounded by construction (`fix.rs`),
//! never cut.

use crate::lint::Severity;
use crate::lint::rules::{
    Breach, DecisionRules, RuleFinding, RuleJudgment, RuleResult, Undecided, holds_rule,
};
use crate::sources;
use crate::store::{Decision, ProjectState, Store};
use crate::tools::paging::cut_to_fit;
use crate::tools::spec::output::{Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::{Output, Shown, to_value};
use crate::tools::truncate::json_len;

use super::SEVERITY;
use super::fix::fix_prompt;
use super::lint::is_under;
use super::section::Section;
use crate::tools::part::{Listed, Part};

/// The offences, the unresolved entries and the undecided names an item
/// lists of one rule, each.
const MAX_LISTED: usize = 10;

/// A decision that holds a rule, as the section lists it.
pub(crate) struct RulesItem {
    pub(crate) decision: String,
    pub(crate) choice: String,
    /// What the rule that governs it finds; absent where only a revision's
    /// rule is.
    pub(crate) governing: Option<JudgmentItem>,
    /// What the rule its revision proposes finds, where that is not the
    /// governing one.
    pub(crate) revised: Option<JudgmentItem>,
    /// The text that has an agent fix the code, where the decision is
    /// broken ([`RuleJudgment::breaks`]).
    pub(crate) fix_prompt: Option<String>,
}

/// What a rule finds, as an item lists it.
pub(crate) struct JudgmentItem {
    pub(crate) result: RuleResult,
    /// The severity `check` gives what it comes to; `None` where it holds.
    pub(crate) severity: Option<Severity>,
    /// The first offences, sorted.
    pub(crate) offences: Vec<Breach>,
    pub(crate) offences_omitted: usize,
    /// The first entries that hold no file the walk takes, sorted.
    pub(crate) unresolved_entries: Vec<String>,
    pub(crate) unresolved_entries_omitted: usize,
    /// The first names the rule cannot judge, sorted.
    pub(crate) undecided: Vec<Undecided>,
    pub(crate) undecided_omitted: usize,
}

/// The decisions that hold a rule by the result of the rule that governs
/// each, every one counted whatever the page lists.
#[derive(Default)]
pub(crate) struct RuleCounts {
    pub(crate) held: usize,
    pub(crate) broken: usize,
    pub(crate) undecided: usize,
    pub(crate) unresolved_entry: usize,
    /// The first decision after the page; `None` when none is.
    pub(crate) next: Option<String>,
}

/// The rules section of `state`'s decisions whose origin is `origin`, or
/// of every one, from the first named `from` or after, before the budget
/// cuts it, and its counts.
pub(super) fn rules(
    store: &Store,
    state: &ProjectState,
    origin: Option<&str>,
    from: Option<&str>,
) -> (Listed<RulesItem>, RuleCounts) {
    let decisions: Vec<_> = state
        .decisions
        .iter()
        .filter(|(_, d)| is_under(origin, d) && holds_rule(d))
        .collect();
    // One judgment each, in the order given, as each holds a rule.
    let judged = sources::tree_rules(store, decisions.iter().copied());
    let mut counts = RuleCounts::default();
    for governing in judged.iter().filter_map(|rules| rules.governing.as_ref()) {
        let count = match governing.result() {
            RuleResult::Broken => &mut counts.broken,
            RuleResult::UnresolvedEntry => &mut counts.unresolved_entry,
            RuleResult::Undecided => &mut counts.undecided,
            RuleResult::Held => &mut counts.held,
        };
        *count += 1;
    }
    let total = judged.len();
    let start = from.map_or(0, |from| {
        judged.partition_point(|rules| rules.decision < from)
    });
    let items = judged.into_iter().skip(start).filter_map(|rules| {
        let decision = state.decisions.get(rules.decision)?;
        Some(RulesItem::of(rules, decision))
    });
    (Listed::of(total, items), counts)
}

/// The page of `rules` whose items take at most `room` bytes, with the
/// decision after it put in `counts`.
pub(super) fn page(
    rules: Listed<RulesItem>,
    room: usize,
    counts: Option<&mut RuleCounts>,
) -> Part<RulesItem> {
    let fitted = |item, room| Some(cut_to_fit(item, room, RulesItem::paths, RulesItem::bytes));
    let bytes = |item: &RulesItem, previous: Option<&RulesItem>| {
        item.bytes() + usize::from(previous.is_some())
    };
    let (part, next) = rules.page(room, Section::Rules.more(), fitted, bytes);
    if let Some(counts) = counts {
        counts.next = next.map(|item| item.decision);
    }
    part
}

impl RulesItem {
    /// The item of `rules`, of `decision`.
    pub(in crate::tools) fn of(rules: DecisionRules<'_>, decision: &Decision) -> Self {
        let breaks = rules.governing.as_ref().is_some_and(RuleJudgment::breaks);
        let governing = rules.governing.map(JudgmentItem::of);
        let broken = governing.as_ref().filter(|_| breaks);
        let fix_prompt = broken.map(|judged| {
            fix_prompt(
                rules.decision,
                decision,
                &judged.offences,
                judged.offences_omitted,
            )
        });
        Self {
            decision: rules.decision.to_owned(),
            // clone: the item outlives the state it reads.
            choice: decision.choice.clone(),
            governing,
            revised: rules.revision.map(JudgmentItem::of),
            fix_prompt,
        }
    }

    /// The bytes it takes on a page.
    pub(in crate::tools) fn bytes(&self) -> usize {
        json_len(&to_value(self))
    }

    /// The texts it lists, which a page may cut: its choice, and each
    /// path of an offence, each unresolved entry and each path and name of an
    /// undecided name, of both rules; never its fix prompt, which its own
    /// bound holds.
    pub(in crate::tools) fn paths(&mut self) -> Vec<&mut String> {
        let judged = [self.governing.as_mut(), self.revised.as_mut()];
        let judged = judged.into_iter().flatten();
        let paths = judged.flat_map(|judged| {
            let offences = judged.offences.iter_mut();
            let offences = offences.flat_map(|o| [&mut o.node, &mut o.file, &mut o.named]);
            let undecided = judged.undecided.iter_mut().flat_map(|undecided| {
                let name = undecided.written.as_mut().map(|written| &mut written.name);
                [Some(&mut undecided.node), Some(&mut undecided.file), name]
            });
            let undecided = undecided.flatten();
            offences
                .chain(judged.unresolved_entries.iter_mut())
                .chain(undecided)
        });
        std::iter::once(&mut self.choice).chain(paths).collect()
    }
}

impl JudgmentItem {
    fn of(judgment: RuleJudgment) -> Self {
        let mut item = Self {
            result: judgment.result(),
            severity: judgment.result_severity(),
            offences: Vec::new(),
            offences_omitted: 0,
            unresolved_entries: Vec::new(),
            unresolved_entries_omitted: 0,
            undecided: Vec::new(),
            undecided_omitted: 0,
        };
        for finding in judgment.findings {
            match finding {
                RuleFinding::Broken(breach) => {
                    listed(&mut item.offences, &mut item.offences_omitted, breach);
                }
                RuleFinding::UnresolvedEntry(entry) => {
                    listed(
                        &mut item.unresolved_entries,
                        &mut item.unresolved_entries_omitted,
                        entry,
                    );
                }
                RuleFinding::Undecided(undecided) => {
                    listed(&mut item.undecided, &mut item.undecided_omitted, undecided);
                }
            }
        }
        item
    }
}

/// Add `entry` to `list` while it holds fewer than [`MAX_LISTED`], else
/// count it in `omitted`.
fn listed<T>(list: &mut Vec<T>, omitted: &mut usize, entry: T) {
    match list.len() < MAX_LISTED {
        true => list.push(entry),
        false => *omitted += 1,
    }
}

/// The results of a rule, in their one order.
const RESULT: Tag<RuleResult> = Tag {
    all: &RuleResult::ALL,
    name: RuleResult::as_str,
};

impl Output for RulesItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The decision.", &Str, |item| &item.decision);
        fields.required("choice", "Its choice.", &Str, |item| &item.choice);
        let kind = Nested::<JudgmentItem>::new();
        let governing = "What the rule that governs the decision finds: its own, or on a \
                         revision of an accepted decision the accepted one. Absent where only \
                         a revision holds a rule.";
        fields.optional("governing", governing, &kind, |item| {
            item.governing.as_ref()
        });
        let revised = "On a revision of an accepted decision that proposes another rule: what \
                       that rule finds, which binds once the owner accepts it.";
        fields.optional("revised", revised, &kind, |item| item.revised.as_ref());
        let fix_prompt = "Present exactly when the decision is broken: ever accepted, and a name \
                          breaks the rule that governs it, which `trurlic check` fails on. The \
                          text to give an agent so it changes the code, never the decision: \
                          the choice the owner accepted, the first offending names with their \
                          files, lines and nodes, each path and name a JSON string, the rest \
                          counted, then `trurlic check` to run. Never cut: at most 6144 bytes.";
        fields.optional("fix_prompt", fix_prompt, &Str, |item| {
            item.fix_prompt.as_deref()
        });
    }
}

impl Output for JudgmentItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let result = "The first of `broken`, a name its code writes outside what the rule \
                      allows; `unresolved_entry`, an entry that holds no file the walk takes; \
                      `undecided`, a name whose node the index cannot tell; else `held`.";
        fields.required("result", result, &RESULT, |item| &item.result);
        let severity = "How `trurlic check` reports `result`: `error`, which fails it, \
                        `warning` or `note`. Absent where the rule holds.";
        fields.optional("severity", severity, &SEVERITY, |item| {
            item.severity.as_ref()
        });
        let offences = "The first offending names, by judged node, file, line and node named.";
        let kind = Items {
            item: Nested::<Breach>::new(),
        };
        fields.required("offences", offences, &kind, |item| &item.offences);
        let omitted = "The offending names left out of `offences`: `trurlic check` lists every \
                       one.";
        fields.optional("offences_omitted", omitted, &Count, |item| {
            (item.offences_omitted > 0).then_some(&item.offences_omitted)
        });
        let unresolved = "The first entries of the rule that hold no file the walk takes, sorted.";
        fields.required("unresolved_entries", unresolved, &Texts, |item| {
            &item.unresolved_entries
        });
        let omitted =
            "The entries left out of `unresolved_entries`: `trurlic check` lists every one.";
        fields.optional("unresolved_entries_omitted", omitted, &Count, |item| {
            (item.unresolved_entries_omitted > 0).then_some(&item.unresolved_entries_omitted)
        });
        let undecided = "The first names under the judged nodes the rule cannot judge, and \
                         files whose names are all so, by judged node, file, line and name.";
        let kind = Items {
            item: Nested::<Undecided>::new(),
        };
        fields.required("undecided", undecided, &kind, |item| &item.undecided);
        let omitted = "The names left out of `undecided`: `trurlic check` lists every one.";
        fields.optional("undecided_omitted", omitted, &Count, |item| {
            (item.undecided_omitted > 0).then_some(&item.undecided_omitted)
        });
    }
}

impl Output for Breach {
    fn declare(fields: &mut Shown<'_, Self>) {
        let node = "The judged node whose code writes the name, by its address.";
        fields.required("node", node, &Str, |breach| &breach.node);
        let file = "The file that writes it, by its path from the code root.";
        fields.required("file", file, &Str, |breach| &breach.file);
        let line = "The line that writes it: an import's last segment, a dependency's key.";
        fields.required("line", line, &Count, |breach| &breach.line);
        let named = "The node it names, by its address: the module file its steps reach \
                     before a re-export, or a crate's directory.";
        fields.required("named", named, &Str, |breach| &breach.named);
    }
}

impl Output for Undecided {
    fn declare(fields: &mut Shown<'_, Self>) {
        let node = "The judged node whose code writes the name, by its address.";
        fields.required("node", node, &Str, |undecided| &undecided.node);
        let file = "The file that writes it, by its path from the code root.";
        fields.required("file", file, &Str, |undecided| &undecided.file);
        let line = "The line that writes it: an import's last segment, a dependency's key. \
                    Absent, with `name`, for a file whose names are all unknown.";
        fields.optional("line", line, &Count, |undecided| {
            undecided.written.as_ref().map(|written| &written.line)
        });
        let name = "The name as the file spells it: a path's segments joined by `::`, a \
                    macro invoked by its name alone with its `!`, a dependency's key.";
        fields.optional("name", name, &Str, |undecided| {
            undecided
                .written
                .as_ref()
                .map(|written| written.name.as_str())
        });
        let cause = "`unknown_name`, a path whose named node the resolver cannot tell, or a \
                     name of one of several files (`cfg` twins, a macro several files define) \
                     of which the rule allows some alone; `refused_file`, a source file the index refused; \
                     `unread_language`, a source file of a language whose imports the index \
                     does not read; `unknown_crate`, a crate whose manifest is unread or a \
                     dependency's crate the walk does not hold.";
        fields.required("cause", cause, &Str, |undecided| undecided.cause);
    }
}

impl Output for RuleCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        let broken = "The decisions whose governing rule's `result` is `broken`.";
        fields.required("broken", broken, &Count, |c| &c.broken);
        let unresolved = "The decisions whose governing rule's `result` is `unresolved_entry`.";
        fields.required("unresolved_entry", unresolved, &Count, |c| {
            &c.unresolved_entry
        });
        let undecided = "The decisions whose governing rule's `result` is `undecided`.";
        fields.required("undecided", undecided, &Count, |c| &c.undecided);
        let held = "The decisions whose governing rule's `result` is `held`.";
        fields.required("held", held, &Count, |c| &c.held);
        let next = "The first decision after the page: `from` lists from it.";
        fields.optional("next", next, &Str, |c| c.next.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::testing::facts;
    use crate::code::{CodeTree, Judge};
    use crate::lint::rules::judged;
    use crate::store::testing::{rule, sample_decision};

    #[test]
    fn an_item_counts_the_offences_and_the_undecided_names_it_leaves_out_apart() {
        let paths: String = (0..MAX_LISTED + 2)
            .map(|n| format!("        crate::$m::f{n}();\n"))
            .collect();
        let a = format!(
            "use crate::b::f;\nmacro_rules! each {{\n    ($m:ident) => {{\n{paths}    }};\n}}\n"
        );
        let files = [
            ("Cargo.toml", "[package]\nname = \"p\"\n"),
            ("src/lib.rs", "mod a;\nmod b;\n"),
            ("src/a.rs", a.as_str()),
            ("src/b.rs", "pub fn f() {}\n"),
        ];
        let facts = facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let mut decision = sample_decision("project");
        decision.proof = Some(rule(&["src/a.rs"], &[]));
        let [rules] =
            <[DecisionRules<'_>; 1]>::try_from(judged(&[("d", &decision)], &mut Judge::of(&tree)))
                .unwrap();

        let item = RulesItem::of(rules, &decision);

        let governing = item.governing.unwrap();
        let listed = (governing.offences.len(), governing.undecided.len());
        let omitted = (governing.offences_omitted, governing.undecided_omitted);
        assert_eq!((listed, omitted), ((1, MAX_LISTED), (0, 2)));
    }

    /// An item whose paths pass a page's room alone is listed with its
    /// longest paths cut until it fits, each ending in the count of the
    /// bytes it left out, and the page names no decision after it.
    #[test]
    fn an_item_past_a_page_s_room_is_listed_with_its_paths_cut() {
        let long = format!("src/{}.rs", "d/".repeat(1500));
        let breach = Breach {
            node: long.clone(),
            file: long.clone(),
            line: 1,
            named: "src/b.rs".to_owned(),
        };
        let item = RulesItem {
            decision: "d".to_owned(),
            choice: "c".to_owned(),
            governing: Some(JudgmentItem {
                result: RuleResult::Broken,
                severity: Some(Severity::Error),
                offences: vec![breach; MAX_LISTED],
                offences_omitted: 0,
                unresolved_entries: Vec::new(),
                unresolved_entries_omitted: 0,
                undecided: Vec::new(),
                undecided_omitted: 0,
            }),
            revised: None,
            fix_prompt: None,
        };
        let room = 20 * 1024;
        assert!(item.bytes() > room);
        let mut counts = RuleCounts::default();

        let part = page(Listed::all([item]), room, Some(&mut counts));

        let [listed] = part.items.as_slice() else {
            panic!("one item listed: {}", part.items.len());
        };
        assert!(listed.bytes() <= room, "{}", listed.bytes());
        let offences = listed.governing.iter().flat_map(|judged| &judged.offences);
        let cut = offences.filter(|breach| breach.file.ends_with(" bytes cut]"));
        assert!(cut.count() > 0);
        assert_eq!((part.omitted, counts.next), (0, None));
    }
}
