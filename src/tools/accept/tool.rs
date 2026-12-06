//! The `accept` tool: its arguments, and the one handler every surface
//! that asks the owner calls with the owner as it reaches them.

use std::path::Path;

use serde_json::{Map, Value};

use crate::discovery::discover;
use crate::store::Store;
use crate::store::limits::{MAX_LISTED_NAME_BYTES, MAX_ORIGIN_BYTES};
use crate::tools::result::ToolResult;
use crate::tools::spec::kinds::{List, Text};
use crate::tools::spec::output::result_schema;
use crate::tools::spec::tool::{Destructive, Outcome, Tool, parsed};
use crate::tools::spec::{Args, Fields, input_schema, to_value};

use super::answer::{gather, written};
use super::form::forms;
use super::owner::Owner;
use super::question::{Selection, questions};
use super::result::Accepted;

/// The tool as a surface lists and calls it.
pub(crate) static ACCEPT: AcceptTool = AcceptTool;

/// The `accept` tool, which asks the owner as each surface reaches them.
pub(crate) struct AcceptTool;

const DESCRIPTION: &str = "Puts what waits for the owner to the owner, in a form, and writes \
the answers: the one way the tools accept a decision. Give `names`, the decisions to ask \
about, or `origin`, every one the change of that origin put in the queue (`status` section \
`queue`); a selection under which nothing waits, names each unknown or with nothing \
waiting or an origin with nothing in the queue, is refused. Each decision is shown with its \
choice as the recommendation, its alternatives, the start of its reason, what holds it (a rule, a test, or nothing: on trust) and, for a revision, \
the accepted choice; a removal or merge waiting is confirmed or kept. A decision that asks the \
owner first, a revision and a removal are each asked alone, first; under `origin` the other \
proposals are asked together, one answer for all or each alone. The forms are shown with no \
lock held; the answers are then written in one commit, and one whose decision's text changed \
since its form showed it is refused by name (`changed`), the rest written. A decision whose \
anchor or proof's test does not resolve in this tree is not accepted (`unresolved`), and one whose text \
breaks its rule is not shown (`text_fault`). An alternative the owner prefers is written \
nowhere: it comes back in `preferred` with a prompt to revise the decision to it. A declined form leaves its decisions waiting; a cancelled one ends the asking, \
the earlier answers written. Refused as `cannot_ask` when the client takes no form \
(elicitation): the owner answers with `trurlic accept` in a terminal or on the page `trurlic \
ui` serves. Under `shared`, refused as `accepted_by_hand`, before any form and again before the \
write, while the graph holds an accepted text its history tells a hand edit wrote, each named \
with its restore.";

/// The most decisions one call names.
const MAX_NAMES: usize = 100;

/// The arguments of `accept`, and of `trurlic accept`.
#[derive(Debug)]
pub(crate) struct AcceptArgs {
    selection: Selection,
}

impl Args for AcceptArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let names = List {
            item: Text {
                max_bytes: MAX_LISTED_NAME_BYTES,
            },
            min_items: 1,
            max_items: MAX_NAMES,
        };
        let names = fields.optional("names", "The decisions to ask about, by name.", &names);
        let origin = fields.optional(
            "origin",
            "The change whose decisions to ask about: every one waiting under this `origin`.",
            &Text {
                max_bytes: MAX_ORIGIN_BYTES,
            },
        );
        fields.one_of(&["names", "origin"]);
        let selection = match (names, origin) {
            (_, Some(origin)) => Selection::Origin(origin),
            // The schema walk reads neither; a parse with neither is
            // refused by `one_of`.
            (names, None) => Selection::Names(names.unwrap_or_default()),
        };
        Self { selection }
    }
}

/// Ask `owner` what waits of `arguments`' selection in `store`, and write
/// the answers. The graph is read under the shared lock and released
/// before the first form; the write takes the exclusive one.
pub(crate) fn accept(
    store: &Store,
    arguments: &AcceptArgs,
    owner: &mut dyn Owner,
) -> Outcome<Accepted> {
    let state = store.load_state()?;
    let asked = questions(store, &state, &arguments.selection)?;
    drop(state);
    if let Selection::Names(_) = arguments.selection {
        asked.check_waiting()?;
    }
    let together = matches!(arguments.selection, Selection::Origin(_));
    let gathered = gather(&asked.asked, forms(&asked.asked, together), owner)?;
    written(store, &asked.asked, asked.not_asked, gathered, owner.via())
}

impl AcceptTool {
    /// Run the tool with `arguments` on the store found from `cwd`,
    /// asking `owner`: as every surface that asks calls it.
    pub(crate) fn run(
        &self,
        cwd: &Path,
        arguments: &Map<String, Value>,
        owner: &mut dyn Owner,
    ) -> Outcome<Accepted> {
        let store = discover(cwd)?;
        let arguments = parsed::<AcceptArgs>(arguments)?;
        accept(&store, &arguments, owner)
    }
}

impl Tool for AcceptTool {
    fn name(&self) -> &'static str {
        "accept"
    }

    fn title(&self) -> &'static str {
        "Accept"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn destructive(&self) -> Destructive {
        Destructive::Yes
    }

    fn input_schema(&self) -> Map<String, Value> {
        input_schema::<AcceptArgs>()
    }

    fn output_schema(&self) -> Map<String, Value> {
        result_schema::<Accepted>()
    }

    fn call(
        &self,
        cwd: &Path,
        arguments: &Map<String, Value>,
        owner: &mut dyn Owner,
    ) -> ToolResult {
        self.run(cwd, arguments, owner).map_or_else(
            |refused| ToolResult::refusal(&refused),
            |result| ToolResult::structured(to_value(&result)),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::fs;

    use serde_json::json;
    use tempfile::TempDir;

    use super::super::result::RefusedKind;
    use super::*;
    use crate::budget::MAX_FORM_BYTES;
    use crate::store::limits::{MAX_CHOICE_BYTES, MAX_NAME_BYTES};
    use crate::store::testing::{graph_log, shared_store};
    use crate::store::{AcceptedVia, ProjectState, Status};
    use crate::tools::APPLY;
    use crate::tools::accept::{Done, Form, FormAnswer, Reply, Unasked, Via};

    /// The owner of a test: each form recorded, answered by the next of
    /// `replies`, `during` run at each ask with the count of forms asked
    /// before.
    struct Scripted {
        replies: VecDeque<Result<Reply, Unasked>>,
        asked: Vec<Form>,
        during: Box<dyn FnMut(usize)>,
    }

    impl Scripted {
        fn new(replies: impl IntoIterator<Item = Reply>) -> Self {
            Self {
                replies: replies.into_iter().map(Ok).collect(),
                asked: Vec::new(),
                during: Box::new(|_| {}),
            }
        }
    }

    impl Owner for Scripted {
        fn via(&self) -> Via {
            Via::Elicitation
        }

        fn ask(&mut self, form: &Form) -> Result<Reply, Unasked> {
            (self.during)(self.asked.len());
            self.asked.push(form.clone());
            self.replies.pop_front().unwrap()
        }
    }

    /// A shared graph in a temporary project whose code is `src/lib.rs`
    /// declaring `mod a;` and `src/a.rs`, with the component `auth`.
    fn project() -> (TempDir, Store) {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join("src")).unwrap();
        fs::write(tmp.path().join("src/lib.rs"), "mod a;\n").unwrap();
        fs::write(tmp.path().join("src/a.rs"), "pub fn f() {}\n").unwrap();
        let store = shared_store(tmp.path());
        let add = json!({ "op": "add_component", "name": "auth", "description": "Sign-in" });
        apply(&tmp, None, vec![add]);
        (tmp, store)
    }

    /// `ops` applied through the tool under `origin`.
    fn apply(tmp: &TempDir, origin: Option<&str>, ops: Vec<Value>) {
        let mut batch = json!({ "ops": ops });
        if let Some(origin) = origin {
            batch["origin"] = origin.into();
        }
        APPLY.run(tmp.path(), batch.as_object().unwrap()).unwrap();
    }

    /// A `record` of `name` in `auth` with `choice`, one alternative and
    /// an anchor on `src/a.rs`.
    fn record(name: &str, choice: &str) -> Value {
        json!({
            "op": "record", "name": name, "component": "auth", "choice": choice,
            "reason": "Recorded by a test batch", "alternatives": ["No rule: rejected"],
            "anchors": [{ "file": "src/a.rs" }],
        })
    }

    /// `accept` with `arguments`, asking `owner`.
    fn accept(tmp: &TempDir, arguments: Value, owner: &mut Scripted) -> Outcome<Accepted> {
        ACCEPT.run(tmp.path(), arguments.as_object().unwrap(), owner)
    }

    fn state(store: &Store) -> ProjectState {
        store.load_state().unwrap()
    }

    fn proposed(store: &Store, name: &str) -> bool {
        matches!(state(store).decisions[name].status, Status::Proposed { .. })
    }

    fn outcomes(accepted: &Accepted) -> Vec<(&str, Done)> {
        let each = accepted.answered.iter();
        each.map(|item| (item.decision.as_str(), item.outcome))
            .collect()
    }

    /// The place of the choice of `form` that answers `answer`.
    fn place(form: &Form, answer: FormAnswer) -> usize {
        let mut choices = form.choices.iter();
        choices.position(|choice| choice.answer == answer).unwrap()
    }

    /// `p1` and `p2` recorded by `change`, each asked in a form of its
    /// own, accepted and rejected through it, written in one commit as
    /// accepted through a form.
    #[test]
    fn a_proposal_is_accepted_and_another_rejected_through_forms_in_one_commit() {
        let (tmp, store) = project();
        apply(
            &tmp,
            Some("change"),
            vec![record("p1", "One"), record("p2", "Two")],
        );
        let before = graph_log(&store).len();
        let mut owner = Scripted::new([Reply::Chose(0), Reply::Chose(2)]);

        let accepted = accept(&tmp, json!({ "names": ["p1", "p2"] }), &mut owner).unwrap();

        assert_eq!(owner.asked.len(), 2);
        let first = &owner.asked[0];
        assert_eq!(first.recommended, Some(0));
        assert_eq!(first.choices[0].title, "Accept: One");
        assert_eq!(first.choices[1].title, "Prefer: No rule: rejected");
        assert_eq!(place(&owner.asked[1], FormAnswer::Reject), 2);
        let message = &first.message;
        assert!(
            message.contains("`p1` is proposed, proposed by `change`"),
            "{message}"
        );
        assert!(
            message.contains("Why: Recorded by a test batch"),
            "{message}"
        );
        assert!(message.contains("On trust."), "{message}");
        assert_eq!(
            outcomes(&accepted),
            [("p1", Done::Accepted), ("p2", Done::Removed)]
        );
        assert_eq!(accepted.on_trust, ["p1"]);
        let state = state(&store);
        let via = Some(AcceptedVia::Elicitation);
        assert_eq!(state.decisions["p1"].status, Status::Accepted { via });
        assert!(!state.decisions.contains_key("p2"));
        let log = graph_log(&store);
        assert_eq!((log.len(), log[0].as_str()), (before + 1, "accept"));
    }

    /// An alternative picked comes back by name with its text quoted and
    /// a prompt, and nothing is written; a declined form writes nothing
    /// and leaves its decision waiting.
    #[test]
    fn a_picked_alternative_and_a_declined_form_write_nothing() {
        let (tmp, store) = project();
        apply(
            &tmp,
            Some("change"),
            vec![record("p1", "One"), record("p2", "Two")],
        );
        let before = graph_log(&store).len();
        let mut owner = Scripted::new([Reply::Chose(1), Reply::Declined]);

        let accepted = accept(&tmp, json!({ "names": ["p1", "p2"] }), &mut owner).unwrap();

        assert_eq!(accepted.answered.len(), 0);
        let [preferred] = accepted.preferred.as_slice() else {
            panic!("{accepted:?}");
        };
        assert_eq!((preferred.decision.as_str(), preferred.option), ("p1", 1));
        assert_eq!(preferred.text, "No rule: rejected");
        let prompt = &preferred.prompt;
        assert!(
            prompt.contains("option 1 of `p1`") && prompt.contains("\"No rule: rejected\""),
            "{prompt}"
        );
        assert_eq!(accepted.unanswered, ["p2"]);
        assert_eq!(graph_log(&store).len(), before);
        assert!(proposed(&store, "p1") && proposed(&store, "p2"));
    }

    /// A form cancelled after an earlier one was answered: that answer is
    /// written in one commit, the rest listed as unanswered.
    #[test]
    fn a_cancel_writes_the_answers_given_before_it_and_lists_the_rest() {
        let (tmp, store) = project();
        let ops = vec![
            record("p1", "One"),
            record("p2", "Two"),
            record("p3", "Three"),
        ];
        apply(&tmp, Some("change"), ops);
        let before = graph_log(&store).len();
        let mut owner = Scripted::new([Reply::Chose(0), Reply::Cancelled]);

        let names = json!({ "names": ["p1", "p2", "p3"] });
        let accepted = accept(&tmp, names, &mut owner).unwrap();

        assert_eq!(owner.asked.len(), 2);
        assert_eq!(outcomes(&accepted), [("p1", Done::Accepted)]);
        assert_eq!(accepted.unanswered, ["p2", "p3"]);
        assert_eq!(
            accepted.stopped.as_deref(),
            Some("the owner stopped the asking")
        );
        assert_eq!(graph_log(&store).len(), before + 1);
    }

    /// An item revised by another write while a later form is open is
    /// refused by name as changed; the answer to the other is written.
    #[test]
    fn an_item_revised_while_the_forms_were_open_is_refused_and_the_rest_written() {
        let (tmp, store) = project();
        apply(
            &tmp,
            Some("change"),
            vec![record("p1", "One"), record("p2", "Two")],
        );
        let mut owner = Scripted::new([Reply::Chose(0), Reply::Chose(0)]);
        let path = tmp.path().to_owned();
        owner.during = Box::new(move |asked| {
            if asked == 1 {
                let ops = json!({ "ops": [{ "op": "revise", "name": "p1", "choice": "Uno" }] });
                APPLY.run(&path, ops.as_object().unwrap()).unwrap();
            }
        });

        let accepted = accept(&tmp, json!({ "names": ["p1", "p2"] }), &mut owner).unwrap();

        assert_eq!(outcomes(&accepted), [("p2", Done::Accepted)]);
        let [refused] = accepted.refused.as_slice() else {
            panic!("{accepted:?}");
        };
        assert_eq!(refused.decision, "p1");
        assert!(
            refused.message.contains("is not the one"),
            "{}",
            refused.message
        );
        assert!(proposed(&store, "p1"));
        assert_eq!(state(&store).decisions["p1"].choice, "Uno");
    }

    /// An owner the surface cannot reach refuses the call before any
    /// form, naming the terminal command, and writes nothing.
    #[test]
    fn without_a_way_to_ask_the_call_is_refused_and_names_trurlic_accept() {
        let (tmp, store) = project();
        apply(&tmp, Some("change"), vec![record("p1", "One")]);
        let before = graph_log(&store).len();
        let mut owner = Scripted::new([]);
        let why = "the client declared no form elicitation".to_owned();
        owner.replies.push_back(Err(Unasked::NoForm(why)));

        let refused = accept(&tmp, json!({ "names": ["p1"] }), &mut owner).unwrap_err();

        let refused = serde_json::to_value(&refused).unwrap();
        assert_eq!(refused["kind"], "cannot_ask", "{refused}");
        let message = refused["message"].as_str().unwrap();
        assert!(message.contains("`trurlic accept`"), "{message}");
        assert_eq!(graph_log(&store).len(), before);
    }

    /// A decision named twice is refused before any form: the second
    /// answer would refuse what the first wrote.
    #[test]
    fn a_decision_named_twice_is_refused_before_any_form() {
        let (tmp, store) = project();
        apply(&tmp, Some("change"), vec![record("p1", "One")]);
        let mut owner = Scripted::new([Reply::Chose(0)]);

        let refused = accept(&tmp, json!({ "names": ["p1", "p1"] }), &mut owner).unwrap_err();

        let refused = serde_json::to_value(&refused).unwrap();
        assert_eq!(
            [&refused["kind"], &refused["field"]],
            ["invalid_argument", "names"],
            "{refused}"
        );
        assert_eq!(owner.replies.len(), 1, "a form was put");
        assert!(proposed(&store, "p1"));
    }

    /// A revision of the reason alone is asked as a revision, its
    /// rejection restoring the accepted text, in a form that shows the
    /// choice once and names the field the revision changes.
    #[test]
    fn a_revision_of_the_reason_alone_is_asked_as_a_revision_naming_the_reason() {
        let (tmp, _store) = project();
        apply(&tmp, Some("before"), vec![record("kept", "Kept")]);
        let mut first = Scripted::new([Reply::Chose(0)]);
        accept(&tmp, json!({ "names": ["kept"] }), &mut first).unwrap();
        let revise = json!({ "op": "revise", "name": "kept", "reason": "Revised by a test" });
        apply(&tmp, Some("change"), vec![revise]);
        let reject = 2;
        let mut owner = Scripted::new([Reply::Chose(reject)]);

        let accepted = accept(&tmp, json!({ "names": ["kept"] }), &mut owner).unwrap();

        let message = &owner.asked[0].message;
        assert!(message.starts_with("`kept` revises"), "{message}");
        assert!(!message.contains("Accepted choice"), "{message}");
        assert!(message.contains("\nRevised: reason\n"), "{message}");
        assert_eq!(place(&owner.asked[0], FormAnswer::Reject), reject);
        assert_eq!(outcomes(&accepted), [("kept", Done::Restored)]);
    }

    /// Under an origin a decision a rule holds, outside every component
    /// `ask_first` lists, is asked alone, first; then a revision alone;
    /// then the local proposals together. Rejecting all of them restores
    /// the revision and removes the proposals in one commit.
    #[test]
    fn under_an_origin_a_rule_held_decision_and_a_revision_are_asked_alone_first() {
        let (tmp, store) = project();
        apply(&tmp, Some("before"), vec![record("kept", "Kept")]);
        let mut first = Scripted::new([Reply::Chose(0)]);
        accept(&tmp, json!({ "names": ["kept"] }), &mut first).unwrap();
        let mut ruled = record("ruled", "Ruled");
        ruled["proof"] = json!({ "rule": { "nodes": ["src/a.rs"], "names_only": ["src/lib.rs"] } });
        let revise = json!({ "op": "revise", "name": "kept", "choice": "Kept again" });
        let ops = vec![record("p1", "One"), ruled, record("p2", "Two"), revise];
        apply(&tmp, Some("change"), ops);
        let before = graph_log(&store).len();
        let reject_all = 1;
        let replies = [Reply::Chose(2), Reply::Chose(2), Reply::Chose(reject_all)];
        let mut owner = Scripted::new(replies);

        let accepted = accept(&tmp, json!({ "origin": "change" }), &mut owner).unwrap();

        let messages: Vec<&str> = owner
            .asked
            .iter()
            .map(|form| form.message.as_str())
            .collect();
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert!(
            messages[0].starts_with("`ruled` is proposed"),
            "{}",
            messages[0]
        );
        assert!(messages[0].contains("Held by a rule."), "{}", messages[0]);
        assert_eq!(place(&owner.asked[0], FormAnswer::Reject), 2);
        assert!(messages[1].starts_with("`kept` revises"), "{}", messages[1]);
        assert!(messages[1].contains("Accepted choice, which this revises: Kept\n"));
        assert_eq!(place(&owner.asked[1], FormAnswer::Reject), 2);
        assert!(
            messages[2].starts_with("2 proposed decisions"),
            "{}",
            messages[2]
        );
        assert_eq!(place(&owner.asked[2], FormAnswer::RejectAll), reject_all);
        assert_eq!(
            outcomes(&accepted),
            [
                ("ruled", Done::Removed),
                ("kept", Done::Restored),
                ("p1", Done::Removed),
                ("p2", Done::Removed),
            ]
        );
        let state = state(&store);
        assert_eq!(state.decisions["kept"].choice, "Kept");
        assert!(matches!(
            state.decisions["kept"].status,
            Status::Accepted { .. }
        ));
        assert_eq!(state.decisions.len(), 1);
        assert_eq!(graph_log(&store).len(), before + 1);
    }

    /// A proposal whose anchor does not resolve offers no accept alone,
    /// and accepting all of its origin refuses it by name.
    #[test]
    fn a_proposal_with_an_unresolved_anchor_is_not_accepted() {
        let (tmp, store) = project();
        let mut drafted = record("drafted", "Drafted");
        drafted["anchors"] = json!([{ "file": "src/later.rs" }]);
        apply(&tmp, Some("change"), vec![record("p1", "One"), drafted]);
        let mut alone = Scripted::new([Reply::Declined]);
        accept(&tmp, json!({ "names": ["drafted"] }), &mut alone).unwrap();
        let form = &alone.asked[0];
        assert_eq!(form.recommended, None);
        let accepts = form
            .choices
            .iter()
            .any(|choice| choice.answer == FormAnswer::Accept);
        assert!(!accepts, "{form:?}");
        assert!(form.message.contains("Unresolved:"), "{}", form.message);

        let mut owner = Scripted::new([Reply::Chose(0)]);
        let accepted = accept(&tmp, json!({ "origin": "change" }), &mut owner).unwrap();

        assert_eq!(outcomes(&accepted), [("p1", Done::Accepted)]);
        let [refused] = accepted.refused.as_slice() else {
            panic!("{accepted:?}");
        };
        assert_eq!(refused.decision, "drafted");
        assert!(
            refused.message.contains("does not resolve in this tree"),
            "{}",
            refused.message
        );
        assert!(proposed(&store, "drafted"));
    }

    /// A decision written by hand with a text that breaks its rule, here
    /// an escape sequence a terminal would run, is put in no form, by name
    /// or under its origin, and is refused naming `trurlic check`.
    #[test]
    fn a_decision_with_a_text_fault_is_not_shown_and_is_refused_by_name() {
        let (tmp, store) = project();
        apply(&tmp, Some("change"), vec![record("p1", "One")]);
        let file = tmp.path().join(".trurlic/decisions/p1.toml");
        let text = fs::read_to_string(&file).unwrap();
        let escaped = "choice = \"One\\u001B[2J\"";
        fs::write(&file, text.replace("choice = \"One\"", escaped)).unwrap();

        for arguments in [json!({ "names": ["p1"] }), json!({ "origin": "change" })] {
            let mut owner = Scripted::new([Reply::Chose(0)]);
            let accepted = accept(&tmp, arguments, &mut owner).unwrap();

            assert!(owner.asked.is_empty(), "{:?}", owner.asked);
            let [refused] = accepted.refused.as_slice() else {
                panic!("{accepted:?}");
            };
            assert_eq!(refused.kind, RefusedKind::TextFault);
            assert!(refused.message.contains("`trurlic check`"));
        }
        assert!(proposed(&store, "p1"));
    }

    /// A revision of an accepted decision that anchors a file not written
    /// yet is not accepted either: what `check` calls stale on a text once
    /// accepted is no less missing in the text the revision proposes.
    #[test]
    fn a_revision_with_an_anchor_on_a_missing_file_is_not_accepted() {
        let (tmp, store) = project();
        apply(&tmp, Some("before"), vec![record("kept", "Kept")]);
        let mut first = Scripted::new([Reply::Chose(0)]);
        accept(&tmp, json!({ "names": ["kept"] }), &mut first).unwrap();
        let revise = json!({
            "op": "revise", "name": "kept", "choice": "Kept, wider",
            "add_anchors": [{ "file": "src/later.rs" }],
        });
        apply(&tmp, Some("change"), vec![revise]);

        let mut owner = Scripted::new([Reply::Declined]);
        accept(&tmp, json!({ "names": ["kept"] }), &mut owner).unwrap();

        let form = &owner.asked[0];
        assert_eq!(form.recommended, None, "{form:?}");
        assert!(form.message.contains("Unresolved:"), "{}", form.message);
        assert!(proposed(&store, "kept"));
    }

    /// Thirty local proposals at the worst case, names, choices and their
    /// origin at their limits, fit one form that marks each held by
    /// nothing, and one answer accepts them all.
    #[test]
    fn thirty_worst_case_local_proposals_are_accepted_by_one_answer_marked_on_trust() {
        let (tmp, store) = project();
        let origin = "o".repeat(MAX_ORIGIN_BYTES);
        let names: Vec<String> = (0..30)
            .map(|n| format!("{n:0>2}-{}", "n".repeat(MAX_NAME_BYTES - 3)))
            .collect();
        let words = "Choose a long thing. ".repeat(MAX_CHOICE_BYTES);
        let choice = words.get(..MAX_CHOICE_BYTES).unwrap().trim_end();
        let ops = names.iter().map(|name| record(name, choice)).collect();
        apply(&tmp, Some(&origin), ops);
        let mut owner = Scripted::new([Reply::Chose(0)]);

        let accepted = accept(&tmp, json!({ "origin": origin }), &mut owner).unwrap();

        let [form] = owner.asked.as_slice() else {
            panic!("{} forms", owner.asked.len());
        };
        assert!(form.bytes() <= MAX_FORM_BYTES, "{} bytes", form.bytes());
        let lines: Vec<&str> = form.message.lines().skip(1).collect();
        assert_eq!(lines.len(), 30);
        assert!(
            lines.iter().all(|line| line.contains("[on trust]")),
            "{lines:?}"
        );
        assert_eq!(accepted.answered.len(), 30);
        assert_eq!(accepted.on_trust.len(), 30);
        let state = state(&store);
        let via = Some(AcceptedVia::Elicitation);
        let mut local = state.decisions.values().filter(|d| d.component == "auth");
        assert!(local.all(|decision| decision.status == Status::Accepted { via }));
    }
}
