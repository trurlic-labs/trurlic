//! The sections of `status` asked for alone that serve the owner's review:
//! the queue of proposed decisions, its pages, and its goldens.

use std::path::Path;

use serde_json::Value;

use crate::golden::assert_golden;
use crate::harness::{Project, trurlic_ok};

/// The result budget of a tool call, `budget::MAX_TOOL_RESULT_BYTES`.
const MAX_RESULT_BYTES: usize = 24 * 1024;

/// A project named `review` whose graph holds `store`, and a decision file
/// for each of `decisions`: name, component, status, created, origin and
/// the lines after them.
fn review(decisions: &[(&str, &str, &str, &str, &str, &str)]) -> Project {
    let project = Project::init();
    let toml = project.read("project.toml");
    let named = toml
        .lines()
        .map(|line| match line.starts_with("name = ") {
            true => "name = \"review\"",
            false => line,
        })
        .collect::<Vec<_>>()
        .join("\n");
    project.write("project.toml", &format!("{named}\n"));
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
/// `c` has a dependent; `e` is older than `d`; `d` and `f` differ by name
/// alone.
fn ranked_once() -> Project {
    review(&[
        ("a", "project", "proposed", NEW, "change one", ""),
        ("b", "store", "proposed", NEW, "change two", REVISED),
        ("c", "store", "proposed", NEW, "change one", ""),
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
/// fits the budget uncut, counts the decisions after it and counts the
/// origin of each item as the item shows it. The names the pages list, in
/// order.
fn walk(dir: &Path) -> Vec<String> {
    let mut listed: Vec<String> = Vec::new();
    let mut from: Option<String> = None;
    loop {
        let (bytes, page) = page(dir, from.as_deref());
        assert!(bytes <= MAX_RESULT_BYTES, "{bytes}");
        assert_eq!(page.get("truncated"), None);
        let section = &page["queue"];
        let items = section["items"].as_array().unwrap();
        assert!(!items.is_empty(), "{page}");
        listed.extend(
            items
                .iter()
                .map(|item| item["decision"].as_str().unwrap().into()),
        );
        let total = section["total"].as_u64().unwrap();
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

    assert_eq!(listed, ["a", "b", "c", "d", "e", "f"]);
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

#[test]
fn on_this_repository_the_queue_lists_every_proposed_decision_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut proposed: Vec<String> = std::fs::read_dir(root.join(".trurlic/decisions"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let text = std::fs::read_to_string(path).unwrap();
            text.lines().any(|line| line == "status = \"proposed\"")
        })
        .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect();
    proposed.sort();

    let mut listed = walk(root);

    listed.sort();
    assert_eq!(listed, proposed);
}
