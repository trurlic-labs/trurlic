//! The sections of `status` asked for alone that serve the owner's review:
//! the queue of proposed decisions and its pages, and one decision whole,
//! each with its goldens.

use std::path::Path;

use serde_json::Value;

use crate::golden::assert_golden;
use crate::harness::{Project, trurlic_ok, trurlic_refused};

/// The result budget of a tool call, `budget::MAX_TOOL_RESULT_BYTES`.
const MAX_RESULT_BYTES: usize = 24 * 1024;

/// A project named `review` whose graph holds `store`, and a decision file
/// for each of `decisions`: name, component, status, created, origin and
/// the lines after them.
fn review(decisions: &[(&str, &str, &str, &str, &str, &str)]) -> Project {
    let project = Project::init();
    project.name("review");
    project.write("components/store.toml", "description = \"The store\"\n");
    for &(name, component, status, created, origin, extra) in decisions {
        let origin = match origin {
            "" => String::new(),
            origin => format!("origin = \"{origin}\"\n"),
        };
        let text = format!(
            "component = \"{component}\"\nchoice = \"Choice of {name}\"\n\
             reason = \"Reason of {name}\"\nalternatives = [\"Nothing: rejected\"]\n\
             status = \"{status}\"\n{origin}created = \"{created}\"\n{extra}"
        );
        project.write(&format!("decisions/{name}.toml"), &text);
    }
    project.run_ok(&["fmt"]);
    project
}

const OLD: &str = "2026-01-01T00:00:00Z";
const NEW: &str = "2026-06-01T00:00:00Z";

/// The accepted text of a revision.
const REVISED: &str = "[accepted_text]\nchoice = \"The accepted choice\"\n\
                       reason = \"The accepted reason\"\n";

/// Six proposed decisions, each ranked after the one before by one rule of
/// the order, every rule before it tied and the rule after it pointing the
/// other way, and two accepted ones: `a` asks first, `b` is a revision;
/// `c` has a dependent, and a test not yet written holds it; `e` is older
/// than `d`; `f`, of `e`'s origin, comes before `d`, of another, by which
/// origin ranks first.
fn ranked_once() -> Project {
    review(&[
        ("a", "project", "proposed", NEW, "change one", ""),
        ("b", "store", "proposed", NEW, "change two", REVISED),
        (
            "c",
            "store",
            "proposed",
            NEW,
            "change one",
            "proof = { test = { file = \"tests/c.rs\", symbol = \"holds\" } }\n",
        ),
        ("d", "store", "proposed", NEW, "change two", ""),
        ("e", "store", "proposed", OLD, "", ""),
        ("f", "store", "proposed", NEW, "", ""),
        (
            "user",
            "store",
            "accepted",
            OLD,
            "",
            "depends_on = [\"c\"]\n",
        ),
        ("rule", "project", "accepted", OLD, "", ""),
    ])
}

#[test]
fn the_queue_ranks_each_decision_by_one_rule_of_its_order() {
    let project = ranked_once();

    let text = trurlic_ok(project.path(), &["status", "--section", "queue"]);
    let json = trurlic_ok(project.path(), &["status", "--section", "queue", "--json"]);

    assert_golden("status_queue.txt", &text);
    assert_golden("status_queue.json", &json);
}

/// The text lists by component as many components as it counts: the
/// project-wide decisions are on a line of their own, no component.
#[test]
fn the_text_lists_by_component_as_many_components_as_it_counts() {
    let project = ranked_once();

    let text = trurlic_ok(project.path(), &["status"]);

    let lines = || text.lines();
    let counted = lines().find_map(|line| line.strip_prefix("components: "));
    let rows = lines().skip_while(|&line| line != "by component:").skip(1);
    let rows = rows.take_while(|line| line.starts_with("  ")).count();
    assert_eq!(counted, Some(rows.to_string().as_str()), "{text}");
    assert!(
        lines().any(|line| line == "project-wide: 2 (1 proposed)"),
        "{text}"
    );
}

/// The head `by component:` stands over the components it lists, and a
/// graph with none prints no head.
#[test]
fn a_graph_with_no_component_prints_no_by_component_head() {
    let project = Project::init();

    let text = trurlic_ok(project.path(), &["status"]);

    assert!(text.contains("components: 0\n"), "{text}");
    assert!(!text.contains("by component:"), "{text}");
}

/// A revision of an accepted decision's reason alone is listed in the
/// queue by the field it changes, its choice shown once, in the text and
/// in the JSON.
#[test]
fn a_queued_revision_of_the_reason_alone_shows_its_choice_once_and_names_the_reason() {
    const REASONED: &str = "[accepted_text]\nchoice = \"Choice of reasoned\"\n\
                            reason = \"The accepted reason\"\n\
                            alternatives = [\"Nothing: rejected\"]\n";
    let project = review(&[("reasoned", "store", "proposed", NEW, "change", REASONED)]);

    let text = trurlic_ok(project.path(), &["status", "--section", "queue"]);
    let json = trurlic_ok(project.path(), &["status", "--section", "queue", "--json"]);

    assert!(
        text.contains("): Choice of reasoned\n    changed: reason\n    key "),
        "{text}"
    );
    let report: Value = serde_json::from_str(&json).unwrap();
    let item = &report["queue"]["items"][0];
    assert_eq!(item["revised"], true, "{item}");
    assert_eq!(item.get("accepted_choice"), None, "{item}");
    assert_eq!(item["changed"], serde_json::json!(["reason"]), "{item}");
}

/// The removal of `rule`, which asks first, and of `user`, which does
/// not, each wait in the queue with the key of the text it shows and the
/// change that proposed it: `rule` governs until the owner answers, `user`
/// stopped at once, and the counts say what waits of the accepted ones.
#[test]
fn a_removal_of_an_accepted_decision_waits_in_the_queue_with_its_key() {
    let project = ranked_once();
    let batch = serde_json::json!({ "origin": "retire two", "ops": [
        { "op": "remove", "name": "rule" },
        { "op": "remove", "name": "user" },
    ]});
    let output = project.apply(&batch, &["--json"]);
    assert!(output.status.success(), "{output:?}");

    let json = trurlic_ok(project.path(), &["status", "--section", "queue", "--json"]);
    let report: Value = serde_json::from_str(&json).unwrap();
    let whole = |name: &str| {
        let args = ["status", "--section", "decision", "--name", name, "--json"];
        let json: Value = serde_json::from_str(&trurlic_ok(project.path(), &args)).unwrap();
        json["decision"].clone()
    };

    let items = report["queue"]["items"].as_array().unwrap();
    let removals: Vec<(&str, bool, &str)> = items
        .iter()
        .filter(|item| item.get("removal").is_some())
        .map(|item| {
            let name = item["decision"].as_str().unwrap();
            (
                name,
                item["asks_first"].as_bool().unwrap(),
                item["origin"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        removals,
        [("rule", true, "retire two"), ("user", false, "retire two")]
    );
    let counts = &report["counts"];
    assert_eq!(
        (
            counts["queue"]["groups"]["removal"].clone(),
            counts["queue"]["accepted"].clone()
        ),
        (2.into(), 0.into())
    );
    assert_eq!(counts["accepted_changes"]["removed"], 2);
    let (rule, user) = (whole("rule"), whole("user"));
    assert_eq!(
        (rule["governs"].clone(), user["governs"].clone()),
        (true.into(), false.into())
    );
    assert_eq!(user["removal"]["origin"], "retire two");
    let keyed = items
        .iter()
        .find(|item| item["decision"] == "user")
        .unwrap();
    assert_eq!(keyed["key"], user["key"]);
}

/// Over an item of each group, `g` a revision that asks first and `rule`
/// a removal that asks first: the text heads each row with the group its
/// item ranks in and counts the queue by group, the counts adding up to
/// what waits.
#[test]
fn the_queue_s_text_heads_each_row_with_its_group_and_counts_each_group() {
    fn word(group: &str) -> &str {
        match group {
            "asks_first" => "ask first",
            other => other,
        }
    }
    let project = review(&[
        ("a", "project", "proposed", NEW, "", ""),
        ("b", "store", "proposed", NEW, "", REVISED),
        ("g", "project", "proposed", NEW, "", REVISED),
        ("p", "store", "proposed", NEW, "", ""),
        ("rule", "project", "accepted", OLD, "", ""),
        ("user", "store", "accepted", OLD, "", ""),
    ]);
    let batch = serde_json::json!({ "origin": "retire two", "ops": [
        { "op": "remove", "name": "rule" },
        { "op": "remove", "name": "user" },
    ]});
    assert!(project.apply(&batch, &["--json"]).status.success());

    let text = trurlic_ok(project.path(), &["status", "--section", "queue"]);
    let json = trurlic_ok(project.path(), &["status", "--section", "queue", "--json"]);

    let report: Value = serde_json::from_str(&json).unwrap();
    for item in report["queue"]["items"].as_array().unwrap() {
        let name = format!("`{}` (", item["decision"].as_str().unwrap());
        let row = text.lines().find(|line| line.contains(&name)).unwrap();
        let head = format!("  {}", word(item["group"].as_str().unwrap()));
        assert!(row.starts_with(&head), "{row}");
    }
    let groups = &report["counts"]["queue"]["groups"];
    let all = ["asks_first", "revision", "removal", "proposal"];
    let counts = all.map(|group| groups[group].as_u64().unwrap());
    let waiting = report["counts"]["waiting"].as_u64().unwrap();
    assert_eq!(counts.iter().sum::<u64>(), waiting, "{groups}");
    let counted: Vec<String> = (all.iter().zip(counts))
        .map(|(group, count)| format!("{} {count}", word(group)))
        .collect();
    let line = format!("queue: {waiting} waiting ({})", counted.join(", "));
    assert!(text.contains(&line), "{text}");
}

/// The JSON of `trurlic status --section queue` in `dir`, from `from`.
fn page(dir: &Path, from: Option<&str>) -> (usize, Value) {
    let mut args = vec!["status", "--section", "queue", "--json"];
    if let Some(from) = from {
        args.extend(["--from", from]);
    }
    let text = trurlic_ok(dir, &args);
    (text.len(), serde_json::from_str(&text).unwrap())
}

/// Every page of the queue in `dir`, walked from `next` to `next`: each
/// fits the budget uncut, lists an item unless none waits, counts the
/// decisions after it and counts the origin of each item as the item shows
/// it. The names the pages list, in order.
fn walk(dir: &Path) -> Vec<String> {
    let mut listed: Vec<String> = Vec::new();
    let mut from: Option<String> = None;
    loop {
        let (bytes, page) = page(dir, from.as_deref());
        assert!(bytes <= MAX_RESULT_BYTES, "{bytes}");
        assert_eq!(page.get("truncated"), None);
        let section = &page["queue"];
        let items = section["items"].as_array().unwrap();
        let total = section["total"].as_u64().unwrap();
        assert!(!items.is_empty() || total == 0, "{page}");
        listed.extend(
            items
                .iter()
                .map(|item| item["decision"].as_str().unwrap().into()),
        );
        let omitted = section.get("omitted").map_or(0, |n| n.as_u64().unwrap());
        assert_eq!(omitted, total - listed.len() as u64);
        let counts = &page["counts"]["queue"];
        let origins = counts["origins"].as_array().unwrap();
        for item in items {
            let counted = origins
                .iter()
                .filter(|count| count.get("origin") == item.get("origin"));
            assert_eq!(counted.count(), 1, "{item}");
        }
        from = counts.get("next").map(|next| next.as_str().unwrap().into());
        if from.is_none() {
            return listed;
        }
    }
}

/// `count` proposed decisions named by `name`, at the longest choice the
/// bar allows, each under the origin `origin` gives it.
fn proposals(
    project: &Project,
    count: usize,
    name: impl Fn(usize) -> String,
    origin: impl Fn(usize) -> String,
) {
    for i in 0..count {
        let text = format!(
            "component = \"store\"\nchoice = \"{i:03}{}\"\nreason = \"Reason\"\n\
             status = \"proposed\"\norigin = \"{}\"\ncreated = \"{NEW}\"\n",
            "c".repeat(197),
            origin(i),
        );
        project.write(&format!("decisions/{}.toml", name(i)), &text);
    }
}

/// Three hundred proposed decisions at the longest choice and origin the
/// bar allows, each origin its own: the queue takes several pages, each
/// within the budget with its origins' counts, and lists each decision
/// once, in the order of their names, every other rule tied.
#[test]
fn the_queue_pages_to_completion_with_each_decision_once() {
    let project = review(&[]);
    let name = |i: usize| format!("d{i:03}");
    proposals(&project, 300, name, |i| {
        format!("{i:03}{}", "o".repeat(197))
    });

    let listed = walk(project.path());

    let names: Vec<String> = (0..300).map(name).collect();
    assert_eq!(listed, names);
}

/// Names of 250 bytes, past the write's limit, which a load still lists
/// with a validation issue: a page keeps room for its `next`, and `from`
/// takes it.
#[test]
fn the_queue_pages_past_names_longer_than_a_write_allows() {
    let project = review(&[]);
    let name = |i: usize| format!("n{i:04}-{}", "l".repeat(244));
    proposals(&project, 200, name, |i| format!("{i:04}"));

    let listed = walk(project.path());

    let names: Vec<String> = (0..200).map(name).collect();
    assert_eq!(listed, names);
}

/// A page's text names the command that reads on, the call's origin kept.
#[test]
fn the_text_form_reads_on_under_the_call_s_origin() {
    let project = review(&[]);
    proposals(
        &project,
        200,
        |i| format!("d{i:03}"),
        |_| "it's one change".to_owned(),
    );

    let text = trurlic_ok(
        project.path(),
        &[
            "status",
            "--section",
            "queue",
            "--origin",
            "it's one change",
        ],
    );

    let read_on = "--section queue --origin 'it'\\''s one change' --from d";
    assert!(text.contains(read_on), "{text}");
}

/// A choice past a page, as a hand edit can write one, is cut on its page
/// with the marker naming what it left out, and the walk goes on past it.
#[test]
fn a_queued_decision_larger_than_a_page_is_listed_cut_and_the_walk_passes_it() {
    let origin = "o".repeat(20_000);
    let component = "k".repeat(30_000);
    let project = review(&[
        ("a", "store", "proposed", OLD, "", ""),
        ("c", "store", "proposed", NEW, "", ""),
        ("d", "store", "proposed", NEW, &origin, ""),
        ("e", "store", "proposed", NEW, &origin, ""),
        ("f", &component, "proposed", NEW, "", ""),
    ]);
    let huge = "x".repeat(200_000);
    let text = format!(
        "component = \"store\"\nchoice = \"{huge}\"\nreason = \"Reason of b\"\n\
         alternatives = [\"Nothing: rejected\"]\nstatus = \"proposed\"\ncreated = \"{OLD}\"\n"
    );
    project.write("decisions/b.toml", &text);

    let listed = walk(project.path());

    assert_eq!(listed, ["a", "b", "c", "f", "d", "e"]);
    let (_, from_b) = page(project.path(), Some("b"));
    let choice = from_b["queue"]["items"][0]["choice"].as_str().unwrap();
    assert!(
        choice.ends_with(" bytes cut]"),
        "{}",
        &choice[choice.len() - 40..]
    );
    let (_, from_d) = page(project.path(), Some("d"));
    let cut = from_d["queue"]["items"][0]["origin"].as_str().unwrap();
    assert!(cut.ends_with(" bytes cut]"), "{}", &cut[cut.len() - 40..]);
    let counts = &from_d["counts"]["queue"]["origins"];
    let count = counts
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["origin"] == cut);
    assert_eq!(
        count.map(|c| c["proposed"].as_u64()),
        Some(Some(2)),
        "{counts}"
    );
}

/// What waits is a proposed decision, or an accepted one whose removal or
/// merge waits.
#[test]
fn on_this_repository_the_queue_lists_every_waiting_decision_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut waiting: Vec<String> = std::fs::read_dir(root.join(".trurlic/decisions"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let text = std::fs::read_to_string(path).unwrap();
            text.lines()
                .any(|line| line == "status = \"proposed\"" || line == "[removal]")
        })
        .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect();
    waiting.sort();

    let mut listed = walk(root);

    listed.sort();
    assert_eq!(listed, waiting);
}

/// A revision of an accepted decision that added one alternative and
/// dropped one and ordered its rule's nodes, depending on `base` and
/// depended on by `user`, with a resolved, an unresolved and an ambiguous
/// anchor; and `base`, accepted, which a test of `src/lib.rs` holds.
fn revised_whole() -> Project {
    const REVISION: &str = "alternatives = [\"Kept: rejected\", \"Added: rejected\"]\n\
        depends_on = [\"base\"]\n\
        anchors = [{ file = \"src/lib.rs\", symbol = \"alpha\" }, \
        { file = \"src/lib.rs\", symbol = \"gone\" }, \
        { file = \"src/lib.rs\", symbol = \"same\" }]\n\
        proof = { rule = { nodes = [\"src/b\", \"src/a\"], ordered = true } }\n\
        [accepted_text]\nchoice = \"The accepted choice\"\n\
        reason = \"The accepted reason of the rule\"\n\
        alternatives = [\"Kept: rejected\", \"Dropped: rejected\"]\n\
        proof = { rule = { nodes = [\"src/b\", \"src/a\"], names_only = [\"src/lib.rs\"] } }\n";
    let project = review(&[
        (
            "base",
            "store",
            "accepted",
            OLD,
            "",
            "proof = { test = { file = \"src/lib.rs\", symbol = \"tests::holds\" } }\n",
        ),
        (
            "user",
            "store",
            "accepted",
            OLD,
            "",
            "depends_on = [\"rule\"]\n",
        ),
    ]);
    project.source(
        "src/lib.rs",
        "pub fn alpha() {}\nmod a {\n    fn same() {}\n}\nmod b {\n    fn same() {}\n}\n\
         #[cfg(test)]\nmod tests {\n    #[test]\n    fn holds() {}\n}\n",
    );
    let rule = format!(
        "component = \"store\"\nchoice = \"Choice of rule\"\nreason = \"Reason of rule\"\n\
         status = \"proposed\"\norigin = \"change one\"\ncreated = \"{NEW}\"\n{REVISION}"
    );
    project.write("decisions/rule.toml", &rule);
    project.run_ok(&["fmt"]);
    project
}

#[test]
fn a_decision_whole_shows_its_revision_edges_and_anchors() {
    let project = revised_whole();
    let args = ["status", "--section", "decision", "--name", "rule"];

    let text = trurlic_ok(project.path(), &args);
    let json = trurlic_ok(project.path(), &[&args[..], &["--json"]].concat());

    assert_golden("status_decision.txt", &text);
    assert_golden("status_decision.json", &json);
}

/// An accepted decision has no accepted text to lack an alternative, so
/// none is marked added.
#[test]
fn an_accepted_decision_whole_marks_no_alternative_added() {
    let project = revised_whole();
    let args = [
        "status",
        "--section",
        "decision",
        "--name",
        "base",
        "--json",
    ];

    let json = trurlic_ok(project.path(), &args);

    assert_golden("status_decision_accepted.json", &json);
}

#[test]
fn a_decision_no_file_names_is_refused_naming_it() {
    let project = review(&[]);

    let refused = trurlic_refused(
        project.path(),
        &["status", "--section", "decision", "--name", "nowhere"],
    );

    assert!(
        refused.contains("no decision is named `nowhere`"),
        "{refused}"
    );
}

/// A decision at every limit of the format at once, and a hundred that
/// depend on it: the result fits the budget, its choice whole, its longest
/// lists and texts cut and each cut named in `truncated`, its shorter ones
/// whole.
#[test]
fn a_decision_at_every_limit_is_cut_to_the_budget_naming_each_cut() {
    let project = review(&[]);
    let words = |n: usize| "word ".repeat(n).trim_end().to_owned();
    let list = |text: &str| {
        let items: Vec<String> = (0..100).map(|i| format!("\"{i:03}{text}\"")).collect();
        format!("[{}]", items.join(", "))
    };
    let alternative = &"a".repeat(997);
    let path = "d".repeat(496);
    let anchors: Vec<String> = (0..100)
        .map(|i| {
            format!(
                "{{ file = \"{path}{i:03}\", symbol = \"{}\" }}",
                "s".repeat(200)
            )
        })
        .collect();
    let depends_on: Vec<String> = (0..100).map(|i| format!("\"user-{i:03}\"")).collect();
    let big = format!(
        "component = \"store\"\nchoice = \"{}\"\nreason = \"{}\"\nalternatives = {}\n\
         status = \"proposed\"\norigin = \"{}\"\ncreated = \"{NEW}\"\nanchors = [{}]\n\
         depends_on = [{}]\n[accepted_text]\nchoice = \"{}\"\nreason = \"{}\"\n\
         alternatives = {}\n",
        "c".repeat(200),
        words(10_000),
        list(alternative),
        "o".repeat(200),
        anchors.join(", "),
        depends_on.join(", "),
        "x".repeat(200),
        words(10_000),
        list(&"b".repeat(997)),
    );
    project.write("decisions/big.toml", &big);
    for i in 0..100 {
        let user = format!(
            "component = \"store\"\nchoice = \"User\"\nreason = \"Reason\"\n\
             status = \"accepted\"\ncreated = \"{OLD}\"\ndepends_on = [\"big\"]\n"
        );
        project.write(&format!("decisions/user-{i:03}.toml"), &user);
    }

    let text = trurlic_ok(
        project.path(),
        &["status", "--section", "decision", "--name", "big", "--json"],
    );

    assert!(text.len() <= MAX_RESULT_BYTES, "{}", text.len());
    let result: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(result["decision"]["choice"], "c".repeat(200));
    let cuts: Vec<&str> = result["truncated"]
        .as_array()
        .unwrap()
        .iter()
        .map(|cut| cut["at"].as_str().unwrap())
        .collect();
    let longest = [
        "/decision/accepted_text/alternatives",
        "/decision/accepted_text/reason",
        "/decision/alternatives",
        "/decision/anchors",
        "/decision/reason",
    ];
    assert_eq!(cuts, longest);
    let dependents = &result["decision"]["dependents"];
    let listed = dependents["items"].as_array().unwrap().len();
    let omitted = dependents.get("omitted").map_or(0, |n| n.as_u64().unwrap());
    assert_eq!(
        (dependents["total"].as_u64(), listed as u64 + omitted),
        (Some(100), 100)
    );
}

/// Six hundred decisions of 100-byte names that depend on one: the result
/// fits the budget uncut, lists the dependents that fit, and says how many
/// it left out and where they are.
#[test]
fn a_decision_s_dependents_past_its_room_say_where_the_rest_are() {
    let project = review(&[("base", "store", "accepted", OLD, "", "")]);
    for i in 0..600 {
        let user = format!(
            "component = \"store\"\nchoice = \"User\"\nreason = \"Reason\"\n\
             status = \"accepted\"\ncreated = \"{OLD}\"\ndepends_on = [\"base\"]\n"
        );
        project.write(&format!("decisions/u{i:03}-{}.toml", "d".repeat(95)), &user);
    }

    let text = trurlic_ok(
        project.path(),
        &[
            "status",
            "--section",
            "decision",
            "--name",
            "base",
            "--json",
        ],
    );

    assert!(text.len() <= MAX_RESULT_BYTES, "{}", text.len());
    let result: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(result.get("truncated"), None);
    let dependents = &result["decision"]["dependents"];
    let listed = dependents["items"].as_array().unwrap().len() as u64;
    assert!(listed > 0, "{dependents}");
    assert_eq!(dependents["omitted"].as_u64(), Some(600 - listed));
    assert!(dependents["more"].as_str().unwrap().contains("depends_on"));
}
