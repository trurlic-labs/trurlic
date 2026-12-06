//! Trurlic as a library: the binary's entry [`main`], the graph format
//! the binary writes ([`FORMAT_VERSION`], which integration tests name)
//! and, with the `bench` feature, the module `bench`. No module is public,
//! so the compiler reports what nothing in the crate uses.

#[cfg(feature = "bench")]
pub mod bench;
pub(crate) mod budget;
pub(crate) mod cli;
pub(crate) mod code;
pub(crate) mod commands;
pub(crate) mod console;
pub(crate) mod discovery;
pub(crate) mod error;
pub(crate) mod failpoint;
pub(crate) mod git;
pub(crate) mod lint;
pub(crate) mod mcp;
#[cfg(test)]
mod purity;
pub(crate) mod review;
pub(crate) mod sources;
pub(crate) mod store;
pub(crate) mod tools;

pub use cli::main;
pub(crate) use error::{Error, Result};
pub use store::FORMAT_VERSION;

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use crate::code::tests::{CODE, LAYERS, facts};
    use crate::code::{CodeTree, Judge};
    use crate::lint::rules::{RuleFinding, RuleJudgment, judged};
    use crate::purity::Crate;
    use crate::store::{Decision, ProjectState, Proof};
    use crate::{sources, store};

    /// Each test in a module's root that holds the module to a stricter
    /// rule of its own, by the module's name: `code` and `lint` to their
    /// allow lists, the parts of `code`, of its facts, of `sources` and of
    /// `store` to one order. A test is named by its path, so one deleted
    /// fails to compile here.
    const HELD: [(&str, fn()); 7] = [
        (
            "code",
            crate::code::tests::the_index_names_nothing_but_what_its_allow_list_holds,
        ),
        (
            "code",
            crate::code::tests::facts::each_part_of_the_code_facts_names_only_the_parts_before_it,
        ),
        (
            "code",
            crate::code::tests::each_sub_module_names_no_module_above_it,
        ),
        (
            "lint",
            crate::lint::tests::the_lint_module_names_nothing_but_what_its_allow_list_holds,
        ),
        (
            "review",
            crate::review::tests::the_review_module_names_nothing_but_what_its_allow_list_holds,
        ),
        (
            "sources",
            crate::sources::tests::each_part_of_sources_names_only_the_parts_before_it,
        ),
        (
            "store",
            crate::store::tests::each_part_of_the_store_names_only_the_parts_before_it,
        ),
    ];

    /// Each module of the module map in `CLAUDE.md`, and what its non-test
    /// code may name in the crate besides itself: the modules its arrow
    /// reaches, of `mcp` only `run_server` for `commands`, and `Error`,
    /// `Result`, `console` and `failpoint` where the map says it uses them.
    const MAP: [(&str, &[&str]); 16] = [
        ("store", &["git", "Error", "Result", "console", "failpoint"]),
        ("code", &["store"]),
        ("lint", &["store", "code"]),
        ("review", &["store", "code"]),
        (
            "tools",
            &[
                "store",
                "lint",
                "sources",
                "review",
                "budget",
                "discovery",
                "Error",
                "console",
                "failpoint",
            ],
        ),
        (
            "mcp",
            &["tools", "budget", "Result", "console", "failpoint"],
        ),
        (
            "commands",
            &[
                "store",
                "tools",
                "mcp::run_server",
                "sources",
                "git",
                "discovery",
                "budget",
                "Error",
                "Result",
                "console",
            ],
        ),
        (
            "cli",
            &["commands", "store", "tools", "Error", "Result", "console"],
        ),
        ("discovery", &["store", "git", "Error", "Result"]),
        (
            "sources",
            &[
                "code", "lint", "review", "store", "git", "Error", "Result", "console",
            ],
        ),
        ("git", &["Error", "Result"]),
        ("budget", &[]),
        ("error", &["store"]),
        ("console", &["Error", "Result"]),
        ("failpoint", &["console"]),
        ("bench", &["mcp", "store", "sources", "code", "lint"]),
    ];

    /// A module added to the crate, in a file or inline in this one, fails
    /// here until a row of [`HELD`] or of [`MAP`] holds it.
    #[test]
    fn every_module_is_held_by_a_test_of_its_own_or_a_row_of_the_map() {
        let source = Crate::read(Path::new(env!("CARGO_MANIFEST_DIR")));
        let rows = MAP.iter().map(|(module, _)| *module);

        let held: BTreeSet<&str> = HELD.iter().map(|(module, _)| *module).chain(rows).collect();

        assert_eq!(source.root_modules(), held);
    }

    /// Every path the non-test code of a module of [`MAP`] names into the
    /// crate goes into its row, however it is spelled; `crate::purity`
    /// states what the check cannot see.
    #[test]
    fn each_module_of_the_map_names_only_what_its_arrow_reaches() {
        let source = Crate::read(Path::new(env!("CARGO_MANIFEST_DIR")));
        for (module, named) in MAP {
            let within: Vec<&str> = std::iter::once(module)
                .chain(named.iter().copied())
                .collect();

            let found = source.places_beyond(module, &within);

            assert_eq!(found, Vec::<String>::new(), "{module}");
        }
    }

    /// The module of the crate root an item of a row of [`MAP`] is in:
    /// `Error` and `Result` are `error`'s, `run_server` is `mcp`'s.
    fn module_of(item: &str) -> &str {
        match item {
            "Error" | "Result" => "error",
            item => item.split("::").next().unwrap_or(item),
        }
    }

    /// The edges between the modules of `src` that its non-test code's
    /// imports and re-exports make, as the code index resolves them over
    /// this repository's tree, are the arrows of [`MAP`], no more and no
    /// fewer; the root, which re-exports from its modules, is no module of
    /// the map. Where purity holds each path to its row, this holds what
    /// the index resolves, re-exports followed.
    #[test]
    fn the_imports_between_the_modules_of_src_are_the_arrows_of_the_map() {
        let (facts, _) = crate::sources::testing::this_repository();
        let tree = CodeTree::of(facts, []);

        let (imported, _) = tree.code_imports("src");

        let arrows: BTreeSet<(&str, &str)> = MAP
            .iter()
            .flat_map(|(module, items)| items.iter().map(|item| (*module, module_of(item))))
            .filter(|arrow| arrow.0 != arrow.1)
            .collect();
        let unused: Vec<_> = arrows.difference(&imported).collect();
        let unmapped: Vec<_> = imported.difference(&arrows).collect();
        assert!(
            unused.is_empty() && unmapped.is_empty(),
            "arrows no import makes: {unused:?}\nimports no arrow holds: {unmapped:?}"
        );
    }

    /// Every import under `src`, of test code or not, resolves: the one
    /// claim over this repository that the index alone can state, as no
    /// boundary test resolves a path through re-exports.
    #[test]
    fn every_import_under_src_resolves() {
        let (facts, _) = crate::sources::testing::this_repository();
        let tree = CodeTree::of(facts, []);

        let (_, unresolved) = tree.code_imports("src");

        assert_eq!(unresolved, 0);
    }

    /// What a rule of the graph allows the nodes it judges: its list, and
    /// whether each may name the judged nodes before it.
    #[derive(Debug, PartialEq, Eq)]
    struct Allowed {
        names_only: BTreeSet<String>,
        ordered: bool,
    }

    /// Each rule a decision of `state` holds, by the decision's name and
    /// which rule of it it is: the one that governs it, and on a revision of
    /// an accepted decision the one it proposes, as `Decision::proofs`
    /// tells them apart.
    fn rules(state: &ProjectState) -> impl Iterator<Item = (&str, &'static str, &Proof)> {
        state.decisions.iter().flat_map(|(name, decision)| {
            let proofs = decision.proofs();
            let governing = proofs
                .governing
                .map(|proof| (name.as_str(), "governing", proof));
            let proposed = proofs
                .proposed
                .map(|proof| (name.as_str(), "proposed", proof));
            governing.into_iter().chain(proposed)
        })
    }

    /// The node of `module`, a path from the crate root (`store`,
    /// `store::model`): its directory, or its file where it has none.
    fn node_of(module: &str) -> String {
        let path = format!("src/{}", module.replace("::", "/"));
        match Path::new(env!("CARGO_MANIFEST_DIR")).join(&path).is_dir() {
            true => path,
            false => format!("{path}.rs"),
        }
    }

    /// The entry of a rule that `name` of [`MAP`] stands for, as the code
    /// writes the name: a module's node, `code::index`'s too; an item's the
    /// file of the module that binds it, `src/<m>.rs` or else
    /// `src/<m>/mod.rs`, and the root file for the root's `Error` and
    /// `Result`, written `crate::Error`.
    fn entry_of(name: &str) -> String {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let node = node_of(name);
        match name.rsplit_once("::") {
            None if matches!(name, "Error" | "Result") => "src/lib.rs".to_owned(),
            Some((module, _)) if !root.join(&node).exists() => {
                let path = format!("src/{}", module.replace("::", "/"));
                let file = format!("{path}.rs");
                match root.join(&file).is_file() {
                    true => file,
                    false => format!("{path}/mod.rs"),
                }
            }
            None | Some(_) => node,
        }
    }

    /// The node of each of `crates`, dependencies an allow list holds by
    /// the name the code writes, that `Cargo.toml` gives a path: the
    /// directory of its manifest. A registry crate is no node.
    fn path_dependencies(crates: &[&str]) -> BTreeSet<String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        let manifest: toml::Table = toml::from_str(&manifest).unwrap();
        let dependencies = manifest["dependencies"].as_table().unwrap();
        let listed = dependencies
            .iter()
            .filter(|(key, _)| crates.contains(&key.replace('-', "_").as_str()));
        let paths = listed.filter_map(|(_, dependency)| dependency.get("path")?.as_str());
        paths.map(str::to_owned).collect()
    }

    /// The rules the module map in the code states, by the nodes each
    /// judges: one a row of [`MAP`]; the order of the parts of the store,
    /// of `sources` and of the code facts, each with what its parts may
    /// name outside it
    /// ([`parts`]); and the order of the code index's layers, with the
    /// store items and the path dependencies of their rows. A row grants no
    /// dependency: of the allow lists, only `code`'s grants a path
    /// dependency, so a rule that lets another module name one is a
    /// difference.
    fn mapped() -> BTreeMap<Vec<String>, Allowed> {
        let rows = MAP.iter().map(|&(module, names)| {
            let crates: &[&str] = match module {
                "code" => CODE.crates,
                _ => &[],
            };
            let names = names.iter().map(|name| entry_of(name));
            let names_only = names.chain(path_dependencies(crates)).collect();
            let ordered = false;
            (
                vec![node_of(module)],
                Allowed {
                    names_only,
                    ordered,
                },
            )
        });
        let store = parts("store", &store::tests::PARTS, &store::tests::OUTSIDE);
        let sources = parts("sources", &sources::tests::PARTS, &sources::tests::OUTSIDE);
        let facts = parts("code::facts", &facts::PARTS, &facts::OUTSIDE);
        let layers = LAYERS.iter().map(|(layer, _, _)| node_of(layer)).collect();
        let crates: Vec<&str> = LAYERS.iter().flat_map(|row| row.2).copied().collect();
        let items = CODE
            .store_items
            .iter()
            .map(|item| entry_of(&format!("store::{item}")));
        let names_only = items.chain(path_dependencies(&crates)).collect();
        let layers = (
            layers,
            Allowed {
                names_only,
                ordered: true,
            },
        );
        rows.chain([store, sources, facts, layers]).collect()
    }

    /// The rule the order of `module`'s `parts` states, by the nodes it
    /// judges: each part may name the parts before it and `outside`.
    fn parts(module: &str, parts: &[&str], outside: &[&str]) -> (Vec<String>, Allowed) {
        let nodes = parts
            .iter()
            .map(|part| node_of(&format!("{module}::{part}")));
        let names_only = outside.iter().map(|name| entry_of(name)).collect();
        let ordered = true;
        (
            nodes.collect(),
            Allowed {
                names_only,
                ordered,
            },
        )
    }

    /// The rules of this repository's graph that judge a node under `src/`
    /// state the module map in the code and no more, both ways: each row of
    /// [`MAP`] and each order of the parts of the store, of `sources`, of
    /// the code facts and of the code index's layers is a rule of one
    /// decision, allowing exactly the nodes its names stand for
    /// ([`entry_of`]). A revision's proposed rule is held
    /// to the map as its governing rule is, so neither may differ from it.
    /// A rule over other nodes is left alone.
    #[test]
    fn the_graph_s_rules_are_the_module_map_and_the_orders_of_its_parts() {
        let (state, _) = crate::sources::testing::this_graph();
        let mapped = mapped();
        let mut differences = Vec::new();
        let mut held: BTreeMap<Vec<String>, &str> = BTreeMap::new();
        for (decision, which, proof) in rules(state) {
            let Some(rule) = proof.rule() else { continue };
            let nodes: Vec<String> = rule.nodes().map(str::to_owned).collect();
            if !nodes.iter().any(|node| node.starts_with("src/")) {
                continue;
            }
            if let Some(other) = held.insert(nodes.clone(), decision)
                && other != decision
            {
                differences.push(format!("{other} and {decision} judge {nodes:?}"));
            }
            let Some(map) = mapped.get(&nodes) else {
                differences.push(format!("{decision} ({which}) judges {nodes:?}, no row"));
                continue;
            };
            let names_only: BTreeSet<String> = rule.names_only().map(str::to_owned).collect();
            let wider = names_only.difference(&map.names_only);
            differences.extend(
                wider.map(|entry| format!("{decision} ({which}) allows {entry}, the map does not")),
            );
            let narrower = map.names_only.difference(&names_only);
            differences.extend(
                narrower
                    .map(|entry| format!("the map allows {entry}, {decision} ({which}) does not")),
            );
            if rule.is_ordered() != map.ordered {
                differences.push(format!(
                    "{decision} ({which}) differs from the map in order"
                ));
            }
        }
        let unruled = mapped.keys().filter(|nodes| !held.contains_key(*nodes));
        differences.extend(unruled.map(|nodes| format!("no rule judges {nodes:?}")));
        assert_eq!(differences, Vec::<String>::new());
    }

    /// Each row of `LAYERS` reaches only layers at or before it, so the
    /// order the layers' rule states is the order `LAYERS` holds: an order
    /// states no peers, and a row may reach only down it.
    #[test]
    fn each_layer_of_the_code_index_reaches_only_layers_before_it() {
        for (index, (layer, reached, _)) in LAYERS.iter().enumerate() {
            let before: Vec<&str> = LAYERS[..=index].iter().map(|row| row.0).collect();
            let after: Vec<&&str> = reached
                .iter()
                .filter(|module| !before.contains(module))
                .collect();

            assert_eq!(after, Vec::<&&str>::new(), "{layer}");
        }
    }

    /// For each decision whose rule holds a part of the module map, one
    /// import its rule forbids and no other rule judges: the file it is
    /// written at the end of, the path it names and the node that path
    /// names.
    const SEEDS: [(&str, &str, &str, &str); 20] = [
        (
            "the-store-names-only-git-the-console-the-failpoints-and-the-error",
            "src/store/mod.rs",
            "crate::budget::MAX_TOOL_RESULT_BYTES",
            "src/budget.rs",
        ),
        (
            "the-store-s-parts-depend-one-way",
            "src/store/model/mod.rs",
            "crate::store::graph::ProjectState",
            "src/store/graph/mod.rs",
        ),
        (
            "code-is-pure-and-sources-is-its-shell",
            "src/code/dispatch.rs",
            "crate::lint::Severity",
            "src/lint/mod.rs",
        ),
        (
            "the-code-index-s-sub-modules-depend-one-way-values-below-resolvers-above-dispatch-on-top",
            "src/code/index/mod.rs",
            "crate::code::facts::CodeTree",
            "src/code/facts/mod.rs",
        ),
        (
            "lint-is-a-pure-module-of-findings-no-rule-refuses",
            "src/lint/mod.rs",
            "crate::sources::checked_tree",
            "src/sources/mod.rs",
        ),
        (
            "review-judges-a-change-in-a-pure-module-over-what-a-shell-hands-it",
            "src/review/mod.rs",
            "crate::lint::Severity",
            "src/lint/mod.rs",
        ),
        (
            "tools-knows-no-surface-and-mcp-is-the-transport-above-it",
            "src/tools/mod.rs",
            "crate::commands::check",
            "src/commands/mod.rs",
        ),
        (
            "the-mcp-server-names-tools-budget-the-console-and-the-failpoints-and-holds-no-graph",
            "src/mcp/mod.rs",
            "crate::store::Store",
            "src/store/mod.rs",
        ),
        (
            "commands-names-of-mcp-only-its-root-beside-the-store-tools-sources-and-git",
            "src/commands/mod.rs",
            "crate::code::INDEX_FORMAT",
            "src/code/mod.rs",
        ),
        (
            "cli-names-commands-the-store-tools-the-console-and-the-root-s-error-and-gathers-no-facts",
            "src/cli/mod.rs",
            "crate::mcp::run_server",
            "src/mcp/mod.rs",
        ),
        (
            "discovery-names-only-the-store-and-git-under-every-call-it-starts",
            "src/discovery.rs",
            "crate::sources::tree_sources",
            "src/sources/mod.rs",
        ),
        (
            "the-parts-of-sources-depend-one-way-read-anchors-map-then-diff",
            "src/sources/read/mod.rs",
            "crate::sources::anchors::checked_tree",
            "src/sources/anchors/mod.rs",
        ),
        (
            "the-parts-of-the-code-facts-depend-one-way",
            "src/code/facts/crates/mod.rs",
            "crate::code::facts::tree::CodeTree",
            "src/code/facts/tree/mod.rs",
        ),
        (
            "sources-names-the-code-index-lint-review-the-store-git-and-the-console-and-no-tool",
            "src/sources/mod.rs",
            "crate::tools::ToolError",
            "src/tools/mod.rs",
        ),
        (
            "the-git-module-is-a-leaf-that-runs-the-git-cli",
            "src/git/mod.rs",
            "crate::store::Store",
            "src/store/mod.rs",
        ),
        (
            "budget-names-nothing-of-the-crate",
            "src/budget.rs",
            "crate::Error",
            "src/lib.rs",
        ),
        (
            "error-names-only-the-store-s-values-its-variants-carry",
            "src/error.rs",
            "crate::tools::ToolError",
            "src/tools/mod.rs",
        ),
        (
            "console-names-nothing-of-the-crate-but-the-root-s-error-and-result",
            "src/console.rs",
            "crate::failpoint::Site",
            "src/failpoint.rs",
        ),
        (
            "failpoint-names-only-the-console",
            "src/failpoint.rs",
            "crate::Error",
            "src/lib.rs",
        ),
        (
            "benches-drive-the-mcp-server-in-process-under-the-bench-feature",
            "src/bench.rs",
            "crate::commands::check",
            "src/commands/mod.rs",
        ),
    ];

    /// Each finding of `judgment`, a broken name as its file, line and the
    /// node it names.
    fn spelled(judgment: RuleJudgment) -> Vec<String> {
        let findings = judgment.findings.into_iter();
        let findings = findings.map(|finding| match finding {
            RuleFinding::Broken(breach) => {
                format!("{}:{} -> {}", breach.file, breach.line, breach.named)
            }
            RuleFinding::UnknownNode(entry) => format!("unknown {entry}"),
            RuleFinding::Undecided(causes) => format!("undecided {causes:?}"),
        });
        findings.collect()
    }

    /// Each rule of this repository's graph, as `check` judges it, catches
    /// the import of [`SEEDS`] it forbids, written into this tree's `src/`
    /// as the walk reads it, at that import's file and line and naming its
    /// node, and finds nothing more: no other rule moves.
    #[test]
    fn an_import_a_rule_forbids_seeded_into_this_tree_breaks_that_rule_alone_at_its_line() {
        let (state, _) = crate::sources::testing::this_graph();
        let (_, walked) = crate::sources::testing::this_repository();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut seeded: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let judged_files = walked.iter().filter(|path| {
            path.starts_with("src/") && path.ends_with(".rs") || path.ends_with("Cargo.toml")
        });
        let files: Vec<(&str, String)> = judged_files
            .map(|path| {
                let mut text = std::fs::read_to_string(root.join(path)).unwrap();
                for (decision, _, written, node) in SEEDS.iter().filter(|seed| seed.1 == path) {
                    let line = text.lines().count() + 1;
                    let caught = format!("{path}:{line} -> {node}");
                    seeded.entry(decision).or_default().push(caught);
                    text.push_str(&format!("use {written};\n"));
                }
                (path.as_str(), text)
            })
            .collect();
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (*path, text.as_str()))
            .collect();
        let facts = crate::code::testing::facts(&files, &[]);
        let tree = CodeTree::of(&facts, []);
        let decisions: Vec<(&str, &Decision)> = state
            .decisions
            .iter()
            .map(|(name, decision)| (name.as_str(), decision))
            .collect();

        let found: BTreeMap<(&str, &str), Vec<String>> = judged(&decisions, &mut Judge::of(&tree))
            .into_iter()
            .flat_map(|rules| {
                let governing = rules.governing.map(|rule| ("governing", rule));
                let revision = rules.revision.map(|rule| ("revision", rule));
                let each = governing.into_iter().chain(revision);
                each.map(move |(which, rule)| ((rules.decision, which), spelled(rule)))
            })
            .collect();
        let mut expected: BTreeMap<(&str, &str), Vec<String>> = found
            .keys()
            .map(|&key| (key, seeded.get(key.0).cloned().unwrap_or_default()))
            .collect();
        let unruled = seeded
            .iter()
            .filter(|(decision, _)| !found.keys().any(|key| key.0 == **decision));
        expected
            .extend(unruled.map(|(decision, caught)| ((*decision, "governing"), caught.clone())));
        assert_eq!(found, expected);
    }

    /// Whether `name` is spelled as a module of the crate root is.
    fn is_module_name(name: &str) -> bool {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '_')
    }

    /// The modules `arrow`, the targets of `module`'s line joined by
    /// spaces, names: each target a module's name, once, separated by
    /// commas, an annotation in parentheses after it left unread; an em
    /// dash (U+2014) alone names none. Any other shape panics.
    fn arrow_targets(module: &str, arrow: &str) -> BTreeSet<String> {
        if arrow == "\u{2014}" {
            return BTreeSet::new();
        }
        let mut targets = BTreeSet::new();
        for target in arrow.split(", ") {
            let name = match target.split_once(" (") {
                Some((name, note)) if note.ends_with(')') => name,
                Some(_) | None => target,
            };
            assert!(is_module_name(name), "{module}: `{target}`");
            assert!(targets.insert(name.to_owned()), "{module}: {name} twice");
        }
        targets
    }

    /// The modules of the code block under "### Modules" in `text`, each
    /// with the modules its arrow names ([`arrow_targets`]), every one a
    /// module of the block. A line at the margin is a module: its name, the
    /// arrow (U+2192) and its targets, which end at the first run of two
    /// spaces. Targets that end in `,` continue with the first field of the
    /// next line, which is indented; any other indented line is a
    /// description's and is not read. Any other shape panics, naming its
    /// line or module.
    fn module_block(text: &str) -> BTreeMap<&str, BTreeSet<String>> {
        let (_, section) = text.split_once("\n### Modules\n").unwrap();
        let block = section.split("```\n").nth(1).unwrap();
        let first_field = |line: &str| line.trim_start().split("  ").next().unwrap().to_owned();
        let mut lines = block.lines();
        let mut modules = BTreeMap::new();
        while let Some(line) = lines.next() {
            if line.starts_with(' ') {
                continue;
            }
            let (name, rest) = line.split_once(" \u{2192} ").expect(line);
            let name = name.trim_end();
            let mut arrow = first_field(rest);
            while arrow.ends_with(',') {
                let next = lines.next().filter(|next| next.starts_with(' '));
                arrow = format!("{arrow} {}", first_field(next.expect(name)));
            }
            assert!(is_module_name(name), "`{name}`");
            let targets = arrow_targets(name, &arrow);
            assert!(modules.insert(name, targets).is_none(), "{name} twice");
        }
        for (name, targets) in &modules {
            for target in targets {
                assert!(modules.contains_key(target.as_str()), "{name}: {target}");
            }
        }
        modules
    }

    /// `CLAUDE.md`'s module map lists each module of [`MAP`] once, its
    /// arrow naming the modules of its row's items ([`module_of`]) and no
    /// other, and beside them the modules `lib.rs` declares for tests
    /// alone, whose arrows no table holds. The block's order is its
    /// reader's, and so are the annotations after targets: neither is
    /// compared.
    #[test]
    fn claude_md_s_module_map_is_the_map() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let claude_md = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap();
        let lib = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
        let lines: Vec<&str> = lib.lines().collect();
        let for_tests: BTreeSet<&str> = lines
            .windows(2)
            .filter(|pair| pair[0] == "#[cfg(test)]")
            .filter_map(|pair| pair[1].strip_prefix("mod ")?.strip_suffix(';'))
            .collect();
        let map: BTreeMap<&str, BTreeSet<String>> = MAP
            .iter()
            .map(|(module, items)| {
                let targets = items.iter().map(|item| module_of(item).to_owned());
                (*module, targets.collect())
            })
            .collect();

        let (listed_for_tests, listed): (BTreeMap<_, _>, BTreeMap<_, _>) = module_block(&claude_md)
            .into_iter()
            .partition(|(module, _)| for_tests.contains(module));

        assert_eq!(
            listed_for_tests.into_keys().collect::<BTreeSet<_>>(),
            for_tests
        );
        let modules: BTreeSet<&str> = listed.keys().chain(map.keys()).copied().collect();
        let differences: Vec<String> = modules
            .into_iter()
            .filter(|module| listed.get(module) != map.get(module))
            .map(|module| {
                let (block, row) = (listed.get(module), map.get(module));
                format!("{module}: CLAUDE.md {block:?}, MAP {row:?}")
            })
            .collect();
        assert_eq!(differences, Vec::<String>::new());
    }

    /// Five of the tools 0.3 listed that 0.4 removed: two reads `brief`
    /// replaced, two writes and the workflow engine's `get_step_prompt`.
    const REMOVED_TOOLS: [&str; 5] = [
        "get_context",
        "get_decisions_for_file",
        "get_step_prompt",
        "record_decision",
        "update_decision",
    ];

    /// The README, `CLAUDE.md`, the texts `install` writes and each tool's
    /// title, description and schemas name none of [`REMOVED_TOOLS`]. The
    /// graph, the format fixtures and the changelog name them as history.
    #[test]
    fn the_readme_claude_md_install_s_texts_and_the_tools_name_no_removed_tool() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = ["README.md", "CLAUDE.md"].map(|file| {
            (
                file.to_owned(),
                std::fs::read_to_string(root.join(file)).unwrap(),
            )
        });
        let written = crate::commands::written_texts()
            .map(|text| ("a text install writes".to_owned(), text.to_owned()));
        let tools = crate::tools::TOOLS.iter().map(|tool| {
            let [input, output] =
                [tool.input_schema(), tool.output_schema()].map(serde_json::Value::Object);
            let text = format!("{} {} {input} {output}", tool.title(), tool.description());
            (format!("the tool {}", tool.name()), text)
        });
        let mut found = Vec::new();

        for (source, text) in files.into_iter().chain(written).chain(tools) {
            let named = REMOVED_TOOLS.iter().filter(|name| text.contains(*name));
            found.extend(named.map(|name| format!("{source} names {name}")));
        }

        assert_eq!(found, Vec::<String>::new());
    }

    /// No module re-exports an item of another, so a caller names each
    /// item through its own module, which the caller's row must reach.
    /// `bench` alone may: it is the crate's surface for `benches/`, and
    /// no row reaches it. `crate::purity` states what the check cannot see.
    #[test]
    fn no_module_re_exports_an_item_of_another() {
        let source = Crate::read(Path::new(env!("CARGO_MANIFEST_DIR")));
        for module in source.root_modules() {
            if module == "bench" {
                continue;
            }

            let found = source.re_exports_beyond(module);

            assert_eq!(found, Vec::<String>::new(), "{module}");
        }
    }
}
