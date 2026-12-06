## Trurlic

Architecture layer for AI-assisted codebases: a typed decision graph in `.trurlic/` (one TOML file per node), served to coding agents over MCP. No LLM calls.

The detail of every rule is in the decision graph (`.trurlic/decisions/`, one component per module) and in the module docs. This file is the map and the rules no tool enforces.

### Modules

Single crate (`src/lib.rs`). `pub` only on `main` (the CLI entry), `FORMAT_VERSION` and, with the `bench` feature, `bench`; everything else `pub(crate)`.

```
store      → git, error, console,        graph files: schema, canonical form, validation, text and
             failpoint                   quality rules, apply, commit/journal/recovery, lock,
                                         migrations, a shared graph's history, the read of a file
                                         by a name another process could replace, a file outside
                                         the graph replaced by stage and rename
tools      → store, lint, sources,       the tools, known to no surface: specs (schema = parser),
             review, budget, discovery,  `brief`, `apply`, `accept`, `status`, `review`, `map`
             error, console, failpoint   (listed by no MCP client), registry, result cap; the
                                         owner a tool asks, a seam each surface fills; `check`'s
                                         verdict, a result no tool returns; the commit gate
mcp        → tools, budget, error,       JSON-RPC stdio server: protocol, client, envelope,
             console, failpoint          `tools/list`, the owner's forms (elicitation)
commands   → store, tools, mcp (serve),  init, apply, accept, status, map, brief, check, fmt,
             git, discovery, budget,     migrate, install, serve, ui, review, the hook
             sources, error, console     `pre-commit` runs
cli        → commands, store, tools,     clap definitions and dispatch
             error, console
discovery  → store, git, error           graph and code root from the calling directory
lint       → store, code                 pure findings over the graph that refuse nothing: likely
                                         duplicate decisions, the bar a stored decision breaks,
                                         decisions with file anchors only, anchor findings and
                                         their repairs, what the decisions' rules find and
                                         which rule governs; the severity `check` gives each
review     → store, code                 pure: what a change did to the decisions, from its changed
                                         paths, its graph's two sides and the code of both sides:
                                         the decisions touched and how, those nearby and depending,
                                         the interdiff, the changed definitions no anchor covers
sources    → code, lint, review, store,  the shell, in parts one way: code-root walk, bounded reads,
             git, error, console         index cache, git's blobs (`read/`); the anchor findings of
                                         `check` and `status`, in other worktrees and history too,
                                         their repairs, the rules judged for `check` and `status`
                                         from the anchors' read (`anchors/`); a level of the code
                                         tree, a file's frame, a search and one decision's anchors
                                         as the calling tree reads them (`map/`); a change's facts,
                                         graph sides and code of both sides, the rules and the
                                         coverage judged on its side after, and for a commit in
                                         the code tree of the staged side (`diff/`)
code       → store (values)              pure code index: its values (`index/`), resolvers (`parse/`,
                                         `lexical/`) and the one reader of Rust paths, facts over a
                                         whole tree (`facts/`), in parts one way: crates, places,
                                         anchors' resolution, imports and what a path names, the
                                         code tree (a level and a node's address, a file's frame,
                                         a search) and a rule over the edges judged
git        → error                       `git` as a child process; `git::graph` = the graph's own repo
budget     → —                           a tool call's and a form's byte limits, fitting output
                                         into a byte budget
error      → store (types)               `Error`, `Result`
console    → error                       `out!` (stdout), `diag!` (stderr)
failpoint  → console                     the named sites a test aborts, pauses, fails or panics at
                                         (`failpoints` feature): store, `apply`, the MCP server
bench      → mcp, store, sources,        what `benches/` drive (`bench` feature, `bench.rs`)
             code, lint
purity     → code (tests only)           what a module's non-test code may name: `code`'s and `lint`'s
                                         allow lists, the order of `code`'s, `sources`' and `store`'s
                                         parts, every module's arrow and re-exports (`lib.rs`), read
                                         through `code`'s one reader of Rust paths; the macros
                                         non-test code may define
```

An arrow names the modules the module's non-test code may name, as `MAP` in `lib.rs` holds them, and a test of `lib.rs` holds this block equal to `MAP`. Words in parentheses narrow an arrow and are not compared; `purity`, test code alone, has no row of `MAP`.

### Where things are

| Topic | Home |
|---|---|
| Node types, `FORMAT_VERSION` (0.6.0) | `store/model/schema.rs` |
| Text rules / write-only quality bar | `store/model/text.rs` / `store/quality/` |
| Canonical serializer (the only one) | `store/format/canonical.rs` |
| The one write: ops, cascades, undo | `store/apply/` |
| A remove or merge and the `[removal]` that waits for the owner / the owner's answers, the one write that accepts / the key of the text answered | `store/apply/removal.rs` / `store/apply/answer.rs` / `store/format/key.rs` |
| Commit, journal, recovery | `store/write/commit.rs`, `journal.rs`, `recovery.rs` |
| The lock / the order its waiters take it in, a ticket each | `store/write/lock.rs` / `store/write/waiters.rs` |
| Shared-graph history / its past as a review reads it: since a commit, of an origin, after the last accept, else its first commit / each accepted text a hand edit of it wrote, walked step by step, and where its restore takes the file from / which decision a step of it moved to another name, as that walk and a review's renames read it / judged by `check`, the gate and `accept` | `store/write/history.rs`, `git/graph/` / `store/write/past.rs` (`GraphRange`), `git/graph/log.rs` / `store/write/past.rs` (`Walk`, `ByHand`) / `store/write/moves.rs` (`moved`, `Renames`) / `tools/review/tool.rs` (`accepted_by_hand`), `tools/accept/question.rs` (`check_acceptances`) |
| Format version check / migration registry / carrying one out, its backup beside the graph included | `store/format/standing.rs` / `store/format/migration/` / `store/write/migrate.rs` |
| Size and count limits | `store/model/limits.rs` |
| A file's read by a name another process could replace, judged on its handle (all but `git`'s `info/attributes` and `apply`'s batch file): no FIFO waited on, and no symlink followed at its name (`libc`'s flags on Unix) but for a file of the code tree and the ignore file `init` appends to / a directory of the graph (`components/`, `decisions/`, `.state/`, its `tmp/` and its cache) judged at its name, a symlink there refused | `store/format/regular.rs` / `store/format/layout.rs` (`is_dir_at`, `make_dir`) |
| A decision's proof: its forms and their read / which proof governs / the path grammar an anchor and a rule entry share | `store/model/proof.rs` / `Decision::proofs` in `store/model/schema.rs` / `store/model/path.rs` |
| `[ownership] ask_first` / whether a decision asks the owner first / what of a decision waits for the owner | `store/model/ownership.rs` / `store/graph/ownership.rs` / `store/graph/waiting.rs` |
| Tool specs (schema = parser) | `tools/spec/` |
| Refusal JSON, its message as text and the arguments it names, result fitting | `tools/result.rs`, `tools/message.rs`, `tools/truncate.rs` |
| A path, name or revision in a command printed for the user to run, as one shell word | `tools/shell.rs` |
| A code path a command is given, read from the working directory, and the run of its tool under the code root / an absolute path under the code root, as a tool and a twin read it | `from_cwd` in `commands/mod.rs`, `ToolSpec::run_under` in `tools/spec/tool.rs` / `below_code_root` in `tools/spec/kinds.rs` |
| A tool twin's refusal as its line spells the arguments its message names, in the command's flags | `cli/spoken.rs`, `worded` in `cli/entry.rs` |
| `accept`: the owner as a surface reaches them / the questions and their forms / the asking and the one write / the form as an MCP client gets it / on a terminal / the answers a surface gives as data, the page's | `tools/accept/owner.rs` / `tools/accept/question.rs`, `form.rs` / `tools/accept/answer.rs` / `mcp/form.rs` / `commands/accept.rs` / `tools/accept/given.rs` |
| Tool registry (`brief`, `apply`, `accept`, `status`, `review`) / its MCP listing and result envelope | `tools/registry.rs` / `mcp/listing.rs`, `mcp/envelope.rs` |
| The decisions on a set of paths, in the order a brief lists them / `brief`'s arguments, labels and pages | `store/graph/query.rs` (`decisions_on`), `Anchor::reach` in `store/model/anchor.rs` / `tools/brief/` |
| The code tree a level at a time: its nodes and a node's address / a level's files, sums, edges and anchors / its values with the decisions, what a node is / `map`'s pages and `trurlic map --json` | `code/facts/tree/code_tree.rs` / `code/facts/tree/level.rs` / `sources/map/level.rs`, `roles.rs` / `tools/map/`, `commands/map.rs` |
| A decision as a list of a node or a file shows it / the decisions at and under a node | `sources/map/listed.rs` / `tools/map/decisions.rs` |
| A file's frame: its definitions and impls by name / where anchors lie in its lines / its imports that resolve to no file / its values with the decisions / its pages | `code/facts/tree/frame.rs` / `code/facts/tree/coverage.rs` / `code/facts/tree/unresolved.rs` / `sources/map/frame.rs` / `tools/map/frame.rs` |
| A search of the tree's paths: the one rank / the query / its pages | `code/facts/tree/search.rs` / `sources/map/search.rs` / `tools/map/search.rs` |
| Placement vs git (`check`) | `commands/placement.rs` |
| The variables every git the crate runs clears, and the harness's too | `git/cleared.txt`, `CLEARED` in `git/process.rs` |
| A change of a range, the index or the work tree against a base, by default where the branch forked: its facts, one plumbing diff, the settings pinned / its output read as git prints it, its bounds / what a side holds in place of the disk / a file taken out of the index that git would stage again as `HEAD` holds it / the change gathered, its graph's two sides and its side after judged / the side before's code / what it did to the decisions (touched, nearby, dependents, interdiff, accepted changes, coverage) / the `review` tool, its sections and pages, an accepted change's restore / its twin's text | `git/diff.rs` (`DiffFacts`, `Base`, `PINNED`) / `git/patch.rs` (`MAX_DIFF_FILES`, `MAX_DIFF_HUNKS`) / `git/held.rs`, `sources/diff/held.rs` / `git/restored.rs` / `sources/diff/change.rs` / `sources/diff/sides.rs` / `review/` (`accepted.rs`) / `tools/review/` (`items.rs`) / `commands/review/` |
| A held side: the index a `pre-commit` hook names, where the disk cannot stand for the index or a commit / a held side's walk, the staged one a commit is judged in | `git/held.rs` / `sources/diff/held.rs` (`side_facts`), `sources/read/reads.rs` (`Reads::stage`) |
| The commit gate: what it judges of the staged side and what refuses / `check`'s verdict of a side, judged as `check` judges the tree / `[hooks] commit` / the stricter of `HEAD`'s and the commit's `project.toml`, which judges it / the hidden `trurlic hook pre-commit`, its output and exit / the hooks `install --git-hook` writes and where git runs them | `tools/gate.rs` / `commit_verdict` in `tools/check/verdict.rs`, `ChangeSources::checked` in `sources/diff/change.rs` / `store/model/hooks.rs` / `store/graph/strictness.rs`, `GraphFiles::hold` in `sources/diff/graph_files.rs` / `commands/hook.rs` / `commands/install/hook.rs`, `git::hooks_dir` in `git/layout.rs`, `replace_program` in `store/write/durable.rs` |
| The protocol `install` writes: its one text, and the design skill's / the skills and the marker / the instruction file's block / the MCP entry / the profile, the skill files and the user scope's order | `commands/install/protocol.md`, `design.md` / `commands/install/protocol.rs` / `commands/install/block.rs` / `commands/install/claude.rs` / `commands/install/user.rs` |
| The UI's server (`trurlic ui`): HTTP, routes, the token of its printed address that every request for the graph proves, and the one `POST`, the owner's answers / the change stamp, a file's text / the page's files, the marks in `ui/answers.js` and `ui/logic/marks.js` | `commands/ui/` / `tools/stamp.rs`, `tools/text.rs`, `sources/read/text.rs` / `ui/` |
| The page: a module per place and per shared piece, its stylesheet / its pure logic, checked without the DOM / its routes' JSON types and their generator / its unit tests | `ui/*.js`, `ui/page.css` / `ui/logic/` / `ui/types/routes.d.ts`, `ui/tools/types.js` / `ui/test/` |
| `check`'s verdict, gathered once, its repair prompt / its JSON pages / one decision's anchor findings (`--decision`) / one order of items paged from a position | `tools/check/verdict.rs` / `tools/check/page.rs` / `tools/check/decision.rs` / `tools/paging.rs` |
| Index work budgets / cache encoding | `code/index/work.rs` / `code/index/encoding/` |
| Rust tokens no span hash holds (rustfmt's commas and braces) | `code/parse/rust/silent.rs` |
| What the walk takes, and the files it reaches besides, which `map` and the change stamp alone list / what it passes over: what git ignores, asked once a walk; dot names, tool-filled and marked directories, symlinks; a file named as a private key | `sources/read/walk.rs` (`reached_files`), `sources/read/reads.rs` (`Reads::of_map`) / `sources/read/walk.rs`, `git/files.rs` (`ignored_places`) |
| The threads files are indexed on (pool, stack, bytes at once) | `sources/read/indexer.rs` |
| The tree-sitter runtime and the patch that bounds a parse | `vendor/tree-sitter/`, `vendor/tree-sitter-0.27.2-bounds.patch` |
| Likely duplicates (scoring, pair index) / which `status` call compares them | `lint/duplicates/` / `tools/status/lint/pairs.rs` |
| A batch's collisions in `apply`'s result: accepted decisions revised, shared anchors, likely duplicates, anchors on paths git ignores / the anchors the batch gave each decision, its end's less its start's | `tools/apply/collisions.rs` / `Applied::given` in `store/apply/applied.rs`, `Edit::given_anchors` in `store/apply/edit.rs` |
| Anchor findings: kinds and verdicts / the spellings a cause offers in place of an anchor / gathering / `status` section | `lint/anchors/finding.rs`, `lint/anchors/judge.rs`, `lint/anchors/trees.rs` / `code/facts/anchors/spellings.rs` / `sources/anchors/findings.rs`, `sources/anchors/worktrees.rs` / `tools/status/anchors.rs` |
| A test as a decision's proof: each definition's test mark, per language / the anchors and the proof's test a decision names, judged alike / `[quality] expect_proof` | `code/index/kinds.rs` (`TestMark`), `code/parse/language/row.rs` (`Language::test_mark`), `code/parse/rust/marks.rs` / `lint/anchors/trees.rs` (`named`), `lint/anchors/judge.rs` / `Bar::expects_proof` in `store/quality/bar.rs`, `lint/quality.rs` (`unproved`), `store/apply/warning.rs` |
| Anchor repairs: rules / git's renames and history / the op / `apply`'s read | `lint/anchors/repair.rs` / `sources/anchors/repair/`, `git/renames.rs` / `store/apply/repair.rs` / `tools/apply/repairs.rs` |
| Quality findings, the `status` lint section | `lint/quality.rs`, `store/quality/audit.rs`, `tools/status/lint/` |
| The owner's queue of proposed decisions, its order and pages (`status` section `queue`) / the group each item ranks in, and each group's count / one decision whole (`decision`) and its anchors in this tree | `tools/status/queue.rs` / `tools/status/group.rs` / `tools/status/decision.rs`, `sources/map/anchored.rs` |
| A `[quality]` pattern's engine, its caches, the bytes it charges / what compiling it folds | `store/quality/pattern.rs` / `store/quality/folding.rs` |
| A language beyond Rust: grammar, query, test places, pre-parse bounds | `code/parse/language/row.rs`, `code/parse/language/<name>.scm`, `code/parse/language/<name>.rs` |
| C and C++ macros blanked before the parse: the per-file pass / the sets / the headers gathered and the passes cached | `code/parse/language/c_family/define.rs`, `blank.rs` / `c_family/set.rs` / `sources/read/reads.rs`, `sources/read/lexical.rs` |
| Span-hash units and hashing | `code/parse/units/` |
| The one reader of Rust paths / a file's paths into and out of its crate in its index, what leads each, where a child module's name may be bound anew and what each block and item binds / their resolution, each path's target, the modules by directory and by target, and what each module's holders define and bind / the reading of a path's first name, once, in rustc's order, what globs bring it, what the file of a module several files hold sees, and what a crate's edition reads apart and how each first name it reads leads / the links a level's edges are made of | `code/parse/rust/reading.rs`, `paths.rs` / `code/parse/rust/imports.rs`, `leads.rs`, `rebinding.rs`, `locals.rs`, `code/index/import.rs` / `code/facts/imports/resolver.rs`, `modules.rs`, `held.rs` / `code/facts/imports/reading.rs`, `extern_prelude.rs`, `globs.rs`, `twins.rs`, `editions.rs` / `code/facts/tree/links.rs` |
| A rule over the edges of the code tree: what each file's code names, a manifest's dependencies and names into other crates included / the macros each crate defines and the file an invocation of one or a macro's path names / the macros a file invokes by name alone that none of its own reaches / the crates a name may lead out with / the files each rule reads, once a tree / the pure judge and its judgment | `code/facts/rules/names.rs` / `code/facts/imports/macros.rs` / `code/parse/rust/invocations.rs` / `code/facts/crates/packages.rs` / `code/facts/rules/judge.rs` / `code/facts/rules/rule.rs` |
| The rules the decisions hold: each judged, which governs, the severity of a finding / judged in the code tree of the walk, for `check` from its anchors' read / `check`'s rule items / the `rules` section, its pages, its text / the fix prompt of a broken decision / what the rules that bind find, as `map` shows it: broken decisions, unresolved entries (those that hold no file the walk takes), forbidden names on a level's edges and at either end, undecided nodes | `lint/rules.rs`, `lint/severity.rs` / `sources/anchors/findings.rs` (`checked_tree`, `tree_rules`) / `tools/check/rules.rs` / `tools/status/rules.rs`, `commands/status/rules.rs` / `tools/status/fix.rs` / `sources/map/ruled.rs`, `sources/map/level.rs` |
| A section's parts, cut at one level or paged by decision (the queue, the rules) / an item's texts cut to fit a page | `tools/part.rs` (`Sizes`, `Listed::page`) / `tools/paging.rs` (`cut_to_fit`) |
| What a Cargo manifest states, in a TOML index / read by | `code/index/manifest.rs` / `code/lexical/manifest.rs` |
| The `mod` walk / the roots of a package's targets, as its manifest and cargo's discovery give them / a file's place / the crates, their edges and standing / the code tree / a node's roles | `code/facts/modules/walk.rs` / `code/facts/crates/targets.rs` / `code/facts/modules/places.rs` / `code/facts/crates/crate_graph.rs` / `code/facts/tree/code_tree.rs` / `code/facts/tree/node.rs` |
| A Rust doc's first paragraph / a file's line count, and where a read takes it | `code/parse/rust/docs.rs` / `code/index/span.rs` (`line_count`), `sources/read/source.rs` |
| Query contract / general resolver | `code/parse/query/` / `code/parse/general/` |
| Failpoint sites | `failpoint.rs` |
| The module map as the graph's rules, a decision an arrow or an order / the order of `code`'s facts' parts / the test that holds the rules over `src/` equal to the tables `MAP`, `PARTS` and `LAYERS`, which `purity` reads / the test that seeds an import each rule refuses / the test that holds this file's module block equal to `MAP` | `.trurlic/decisions/` / `code/facts/mod.rs` (`PARTS`) / `lib.rs` (`the_graph_s_rules_are_the_module_map_and_the_orders_of_its_parts`) / `lib.rs` (`an_import_a_rule_forbids_seeded_into_this_tree_breaks_that_rule_alone_at_its_line`) / `lib.rs` (`claude_md_s_module_map_is_the_map`) |

### Invariants

1. `unsafe_code = "forbid"`.
2. Lints are the rules (`Cargo.toml [lints]`, `clippy.toml`; `tests/lints.rs` seeds a violation of each): no `unwrap`/`expect`/`panic!`/`todo!`/`unimplemented!`/`dbg!` outside tests; no `HashMap`/`HashSet`; stdout/stderr only via `console`; clock only via `Timestamp::now`. Exceptions: `#[expect(lint, reason = "...")]`; `#[allow]` is refused.
3. Every graph write goes through a `Writer` (`Store::begin_write`), which owns the exclusive lock and the graph loaded under it. `init` and `migrate` take the lock themselves. `tools` and `mcp` never write directly.
4. A write adds no validation issue; a batch is one commit or nothing.
5. Commit order: canonical text read back → staged temp files, a rename proven into each directory the commit changes → (shared) blobs and the history commit, built on `.state/index` → each file the commit names read again, refused (`ChangedSinceLoad`) unless it holds the bytes the caller loaded → journal = commit point → renames → (shared) `.git/index` replaced, `HEAD` moved to that commit → journal deleted. Recovery rolls forward under the exclusive lock, and only where each file holds the bytes the journal records the writer read or staged, else `BadJournal` with nothing done; after the commit point a failure is `WritePending`, never a rollback.
6. `shared`: one commit per write in `.trurlic/.git`, after one `hand edit` commit, fixed identity, no user/system git config; of the history commit only the move of `HEAD` takes a lock in `.git`, and a finished write then runs `gc --auto` in the foreground. `tracked`: trurlic never commits.
7. No state between calls: each call discovers and loads the store from disk.
8. Node files: read as their types (`deny_unknown_fields`, 1 MiB cap), written only in canonical form. Types derive `Deserialize`, never `Serialize`.
9. A load fails only on an unreadable file; everything else is a validation issue (`check` fails, reads still answer).
10. Every tool result fits 24 KiB (`budget::MAX_TOOL_RESULT_BYTES`) as valid JSON; cuts are named in `truncated`. Every refusal is an `isError` result `{"error": {"kind", ...}}`; JSON-RPC errors only for malformed messages, unknown methods/tools, panics.
11. A panic in a request is answered, `-32603` by the MCP server and 500 by the UI's, and the server keeps serving (`panic = "unwind"`, one `catch_unwind` per request, in `mcp::Server::answer` and in `commands/ui`'s `serve`).
12. Every module's non-test code names only what its arrow of the module map reaches and re-exports nothing of another module, `code` and `lint` only what their allow lists hold; it defines no `macro_rules!` but those `purity` lists, each with its reason (`purity/`, read by the tests of `lib.rs`, `code`, `code::facts`, `lint`, `sources` and `store`; `purity/mod.rs` states what they cannot see). Each arrow, and the orders of `store`'s, `sources`' and `code`'s facts' parts and of `code`'s layers, is also a decision whose rule `check` judges, and a test of `lib.rs` holds those rules equal to the tables `MAP` (`lib.rs`), `PARTS` (`store`, `sources`, `code::facts`) and `LAYERS` (`code`), which `purity` reads. `code`'s cache (`.state/symbols/`) is never authoritative; a bad entry is a miss.
13. A change to what an index holds raises `code::INDEX_FORMAT` (the fingerprint test says when).
14. The store asks git nothing about the project's repository; `commands` gathers those facts and passes them as data.
15. Every dependency justified; no runtime proc macros.
16. A `[quality]` pattern compiles within `MAX_PATTERN_FOLDED_CODE_POINTS` and `MAX_PATTERN_COMPILED_BYTES`, before a write takes its lock, and runs on the lazy DFA alone, charging its bytes against `MAX_WRITE_PATTERN_BYTES` or `MAX_REPORT_PATTERN_BYTES` before it reads them, its cache giving up rather than outgrow `MAX_PATTERN_CACHE_BYTES`, and the caches of a call growing against `MAX_PATTERN_CACHE_TOTAL_BYTES` together (`store/model/limits.rs`). Past any of them a write is refused and a report reads no further.
17. `vendor/tree-sitter/` is upstream's crate but for `vendor/tree-sitter-0.27.2-bounds.patch`: a change to the runtime is a change to that patch, regenerated, and raises `code::INDEX_FORMAT`.

### Working with the graph

- The protocol is the block at the end of this file, written by `trurlic install claude-code --project` and held to the binary's by a test.
- Design tasks: every choice, not only one that asks first, is put to the owner first as a question with options and a recommendation; record each one agreed.
- The owner accepts a decision through `accept` alone: the MCP tool's form, `trurlic accept` in a terminal, or the page `trurlic ui` serves; no agent edits a `status`.

### Testing

| Command | Runs |
|---|---|
| `make check` | fmt, clippy (default and all features), `-D warnings`; the pre-commit hook |
| `make test` | unit + integration, with `failpoints` |
| `make ci` | check, test, page, msrv (`cargo check` on `rust-version`'s toolchain), audit (`cargo deny`), links: exactly the targets the jobs of `ci.yml` run, one a job (`tests/ci.rs`) |
| `make bench` | criterion over the seeded corpus; local only |
| `make page` | the page's types equal to the schemas, `tsc` strict, `node --test`; needs Node, which `cargo build` does not |
| `make links` | lychee over the README, `CONTRIBUTING.md` and `SECURITY.md`, `#fragments` included; needs lychee and the network |

- Unit tests sit in the file they test; integration tests (`tests/integration/`) drive the built binary through `harness`.
- Goldens: `tests/integration/golden/`, rewritten with `TRURLIC_UPDATE_GOLDEN=1`.
- Failpoints: `TRURLIC_FAILPOINT=<site>:<n>` (`TRURLIC_FAILPOINT_PAUSE` to pause instead of abort).
- Format fixtures: `tests/fixtures/formats/<version>/`, each migrated, loaded and checked.
- Code fixtures: `tests/fixtures/code/`; manifests are named `Cargo.toml.fixture`.
- Places fixture: `tests/fixtures/places.txt`, each Rust file of this repository's crates (`src/`, `benches/`, `tests/` but `tests/fixtures/`, and the vendored ones under `vendor/`) with its crate and module, checked by hand: a Rust file added or moved there changes it.
- Prose fixture: `tests/fixtures/prose/`, fixed English decision text the `[quality]` caches are sized on.
- Seeded corpus (`store::corpus`, `store::corpus::seeded`) feeds property tests and benches.
- No test for coverage: each asserts a property someone could break.

### Skills

- `trurlic`: before any task.
- `rust`: before any implementation.
- `ui`: before any change of the page (`ui/`) or of a JSON shape it reads.
- `review`: after any implementation.
<!-- trurlic-protocol begin: generated by trurlic install, which replaces this block; edit outside it -->

## Architecture decisions (Trurlic)

This project records its architecture decisions in `.trurlic/`, one TOML file per decision under `.trurlic/decisions/`. Each states a choice, its reason, the alternatives it rejected and the code it is anchored to, and binds every change to that code.

### Read

- Before a design, or before you edit files whose decisions you have not read, run `brief` with those files, as the MCP tool or as `trurlic brief --json <file>...`. It lists the decisions anchored on each file and on the directories above it.
- Otherwise read the decision files under `.trurlic/decisions/` themselves.
- A decision binds whether it is proposed or accepted. Where a decision and the code disagree, the code is wrong until the decision is revised.

### Record

- Record a choice that shapes a contract, such as an interface, a file or wire format, a boundary between modules or a rule other code relies on, with the alternatives it rejected and why. Never record a small implementation choice.
- A ruling that something stays as it is, with its reason, is a decision too; its rejected alternative is the change that was refused.
- Where a test of the project holds the choice, name it as the decision's proof, `proof = {test = {file, symbol}}`; trurlic checks that it names a test and never runs it. Where neither a test nor a rule can hold the choice, say so in its reason.
- Every change of a decision's text is one batch through `apply`, the MCP tool or `trurlic apply <file>`, with an origin that names the change in words. A decision your change makes wrong or stale is revised, renamed or removed in the same batch.
- A decision that `brief` marks as asking first is an architecture choice. Put it to the owner as a question with its options and your recommendation before you build on it, and record the answer.
- Only the owner accepts a decision, through `accept`: call it with the decisions' names, or with the origin of your change, and the owner answers each form it shows. Without a form in your client it is refused: ask the owner to run `trurlic accept --origin <origin>` in a terminal. Never set `status = "accepted"` in a decision's file yourself.
- An alternative the owner prefers comes back from `accept` with a prompt: revise the decision to it through `apply`, then put it to the owner again.

### Before your last message

Every agent that changed a file does this before it reports, a delegated agent too:

1. Run `trurlic review`. It reviews your work tree against where its branch forked from the main work tree's `HEAD`, your commits included; in the main work tree it reviews against `HEAD`, so pass `--base` there. It lists the decisions your change touched, the rules it breaks and the anchors it leaves stale; `trurlic review --staged` reviews what the index stages.
2. Make the change follow each decision listed, or revise that decision through `apply`.
3. Run `trurlic check` until it passes. It checks the decisions, and no build, lint or test command of the project stands in for it.

When you delegate a change to another agent, write these three steps into its task, and run them yourself once its change is back.

### Where the details are

A tool's arguments and result are in its description and schema (MCP `tools/list`), a command's in its `--help`. The quality bar a decision must meet is `[quality]` in `.trurlic/project.toml`; a node file's keys are in the files under `.trurlic/`.

<!-- trurlic-protocol end -->
