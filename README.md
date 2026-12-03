<p align="center">
  <img src="./banner.svg" alt="Trurlic — Delegate the code. Own the architecture." width="100%">
</p>

<p align="center">
  <b>The architecture layer for AI-assisted codebases.</b><br>
  <sub>Named after <a href="https://en.wikipedia.org/wiki/Trurl">Trurl</a> from Stanisław Lem's <b><i>The Cyberiad</i></b>, the constructor who thinks deeply about what he builds before building it.</sub>
</p>

<p align="center">
  <a href="https://github.com/trurlic-labs/trurlic/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/trurlic-labs/trurlic/ci.yml?style=flat-square&label=CI" alt="CI"></a>
  <img src="https://img.shields.io/badge/license-Apache--2.0-blue?style=flat-square" alt="License">
  <img src="https://img.shields.io/badge/rust-1.90%2B-orange?style=flat-square" alt="Rust">
  <br>
  <a href="https://trurlic-docs.pages.dev/"><b>Documentation</b></a> · <a href="SECURITY.md">Report a vulnerability</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="CHANGELOG.md">Changelog</a>
</p>

---

AI coding agents ship fast, but each one makes its own architectural choices — silently, differently, every time. The diffs look fine in isolation. Six months later you have a codebase that works but has no coherent design, and no one can explain why anything is the way it is. The system works. **You just don't own it.**

Trurlic makes you the architect again. Architectural decisions live in a typed graph inside your repo, and **every AI agent receives them as hard constraints before generating a single line** — served over the MCP. One decision graph, every agent follows it, nothing slips through.

## MCP-first

Trurlic is an **MCP server**. Your coding agent — Claude Code or any other MCP client — talks to it directly: it pulls the architectural context of a component or a file before implementing, and records what it decides through `apply`, the one write. The graph is the agent's source of truth: one TOML file per decision and per component, which the agent and you read directly.

The `trurlic` CLI exists for the human: initialize the graph, inspect it, write to it with the same `apply` the agent uses, check it and keep its files in canonical form. **The CLI never calls an LLM.** All reasoning runs on your coding agent's own model.

```
        ┌──────────────┐                      ┌──────────────────┐
  You   │     CLI      │                      │  AI coding agent │
 ──────▶│ init·status  │                      │  context·design  │
        │ apply·check  │                      │  implement       │
        └──────┬───────┘                      └────────┬─────────┘
               │ apply                     MCP read,   │ MCP apply
               ▼                                        ▼
        ┌──────────────────────────────────────────────────────┐
        │   .trurlic/  —  decision graph, one TOML file a node │
        └──────────────────────────────────────────────────────┘
```

## What the agent sees

When an AI coding agent calls `brief` with the files it will edit, `{"files": ["src/limiter/window.rs"]}`, Trurlic returns the decisions that bind them, those you answer first at the top, then by how near each anchor is to the file:

```json
{
  "total": 3,
  "decisions": [
    { "decision": "errors-are-app-error", "component": "project", "status": "accepted",
      "asks_first": true, "revised": false,
      "choice": "ALL error handling MUST use Result<T, AppError>",
      "anchors": ["src"], "matched": { "path": "src/limiter/window.rs", "anchor": "src" } },
    { "decision": "sliding-window", "component": "rate-limiter", "status": "accepted",
      "asks_first": false, "revised": false,
      "choice": "Redis sliding window, 60s buckets",
      "anchors": ["src/limiter/window.rs::SlidingWindow"],
      "matched": { "path": "src/limiter/window.rs", "anchor": "src/limiter/window.rs::SlidingWindow" } },
    { "decision": "retry-after", "component": "rate-limiter", "status": "proposed",
      "asks_first": false, "revised": false, "origin": "rate limiting",
      "choice": "429 + retry-after header, RFC 6585 compliant",
      "anchors": ["src/limiter"], "matched": { "path": "src/limiter/window.rs", "anchor": "src/limiter" } }
  ]
}
```

Every decision came from a human decision or an agent proposal marked for review. The agent generates code; the graph constrains it.

## Who decided

Every decision states whether you accepted it.

|  | **`accepted`** | **`proposed`** |
|--|------------|-------------|
| **Recorded when** | You accepted it through `accept`: a form in your agent's session, or `trurlic accept` in a terminal | `apply` records every decision so, the agent's and yours alike |
| **In the brief** | A plain constraint | `"status": "proposed"` until you accept it, with the `origin` that proposed it |

Some decisions are yours to answer before an agent builds on them: those a rule holds (`proof`, below), and those of the components `[ownership] ask_first` in `.trurlic/project.toml` lists, `project` (the project-wide rules) alone when the key is absent, and none when it is `[]`. Edit the list by hand, in the form trurlic writes:

```toml
[ownership]
ask_first = [
    "project",
    "store",
]
```

A name that is neither `project` nor a component fails `trurlic check`. `rename_component` rewrites the component's name in the list, and with it the whole of `project.toml` in canonical form, comments dropped; `remove_component` is refused while the list holds it.

You answer what waits through `accept`, the one way the tools accept. Your agent calls it with the decisions' `names`, or with the `origin` of the change that proposed them, and your client shows you a form for each: the proposed choice as the recommendation, each alternative as an option, the start of the reason, what holds the decision (a rule, a test, or nothing: `on trust`) and, for a revision, the choice you accepted; a removal is confirmed or kept. A decision that asks you first, a revision and a removal are each asked alone, first; under an `origin` the other proposals come in one form, accepted or rejected together or each alone. Rejecting a whole change returns its revisions to the text you accepted and removes what it only proposed, in one commit. An alternative you prefer is written nowhere: the agent gets it back with a prompt to revise the decision to it. A client that shows no form is refused, and you answer with `trurlic accept <name>...` or `trurlic accept --origin <change>` in a terminal, which refuses to run without one so an ordinary call from a script or an agent's shell does not accept by mistake, or on the page `trurlic ui` serves. Neither refusal is a boundary: a process that poses as a client with forms, or opens a pseudo-terminal, answers as you would, and so does a hand edit of the file. A decision whose text changed while its form was open is not answered; one whose anchor or proof's test is not written yet is not accepted. The answer records the surface it came through (`accepted_via = "elicitation"`, `"cli"` or `"ui"`), not who answered. A hand edit of `status` stays legal and checked like any other.

## The files

```toml
# .trurlic/decisions/sign-tokens.toml
component = "auth"
choice = "Sign tokens with Ed25519"
reason = "Verification needs no session store."
alternatives = [
    "HMAC with a shared secret: every verifier could forge tokens",
]
status = "accepted"
created = "2025-06-01T10:30:00Z"
anchors = [
    { file = "src/auth/token.rs", symbol = "sign" },
]
depends_on = [
    "keys-in-the-vault",
]
```

An anchor names a file or directory relative to the project root, and a symbol in it: a `::`-separated path of names from the outermost container, as `Store::open` in Rust or Python, `Config::<Display>::fmt` for a Rust trait impl, `profile::release::panic` for a TOML or JSON key, `Install::From source` for a Markdown heading under its parents, or `ci` for a Makefile target. A bare name such as `sign` is enough when the file defines one thing of that name, and `Store::code_root()` names the function or method alone where a field shares its path. Rust, Python (`.py`, `.pyi`), TypeScript and JavaScript (`.ts`, `.tsx`, `.mts`, `.cts`, `.js`, `.jsx`, `.mjs`, `.cjs`, where a test is named by its `describe` and `it` strings, `Store::opens a file`), C (`.c`) and C++ (`.cc`, `.cpp`, `.cxx`, `.hpp`, `.hh`, and every `.h`), where a symbol is spelled as the source writes it (`Book::operator==`, `Book::~Book`, `Box::get` for a template and its specializations, `Suite::Name` for googletest's `TEST(Suite, Name)`), and those data and prose files are read; a symbol on any other file is reported as one no resolver reads.

The index runs no preprocessor, so it reads every `#if` arm as written. Before a C or C++ file is parsed, the macros the tree's headers define as attributes or specifiers (`LEVELDB_EXPORT`, `FMT_CONSTEXPR`, `CURL_PRINTF(2, 3)`) and as a namespace's opening and closing (`FMT_BEGIN_NAMESPACE`) are blanked, so `class LEVELDB_EXPORT DB {` reads as the class it is; a source file's own such `#define`s are blanked in that file alone. A macro defined as `static` (`#define local static`) is blanked and keeps what it marks private, whatever its length. A `#define` of a keyword or specifier (`#define const`) is never taken for a macro, and a header in a test place (`tests/`, `test/`, `*_test.h`) blanks names in test code alone; any other header's macros reach every C and C++ file of the tree, a vendored library's included. Three things stay unseen: what a function-like macro writes (`BIT(flag);` in a struct defines no field `flag`), a macro defined outside the tree's headers (a system or generated header, or a source file another file includes), which may make the index misread the code around it, and the segments of a namespace a macro opens, which its definitions lack.

The index runs no Rust macro either. A `macro_rules!` macro is a definition, but an item a macro invocation produces is not, whether the macro's body or the invocation's own tokens spell it (`bitflags!`, `proptest!`, `thread_local!`, a crate's own item macros). Anchor such code by an item written outside the invocation (a method in the type's `impl`), by the macro, or by the file. An anchor that names such an item does not resolve.

A decision may state what holds it beyond its text in `proof`, one of two forms. The first is a rule over the code tree's edges: `proof = { rule = { nodes = ["src/store"], names_only = ["src/error.rs"] } }` says the non-test code of each node of `nodes`, judged alone, names outside itself only nodes at or under an entry of `names_only`, and with `ordered = true` each node may also name the nodes before it. An entry is a path from the code root, spelled as an anchor's `file`; a directory holds its subtree and the module file that claims it. A rule reads every `cfg` branch and each target apart; of `cfg` twins, the files of one module, a path reads its own, and a name only another holds is unknown. It misses macro output, `self`/`super` in `macro_rules!`, 2015-edition paths, method calls, fields, the target-to-library link and registry crates, and reads a value a `use` binds out of the crate or in another file as a type, which holds falsely only where a glob of its scope or an outer scope binds its name as a type. It reads past what a glob out of the crate brings and what a `use` among a macro's tokens in a block binds, but the path of each names what rustc reads, so either may break a rule and never hold one. A file of a kind no resolver reads is not judged. An empty `nodes` or a list past 50 entries is refused as `invalid_argument` at that list, and an entry outside an anchor path's grammar or one an ordered `nodes` states twice as `invalid_proof`. `trurlic check` judges every rule ([Rules](#rules)).

The second is a test of the project: `proof = { test = { file = "tests/store.rs", symbol = "a_write_is_one_commit" } }` names it as an anchor names a definition, its symbol required. `check` and `status` judge it as an anchor of the decision, planned while it is not written and stale once a decision ever accepted loses it, and an anchor repair moves it. It must name a test: in Rust a function under `#[test]` or an attribute whose path ends in `test`, in TypeScript, JavaScript and C++ a `test`, `it` or googletest case. One that names code outside test code, or in it a Rust helper of a test module or anything no runner runs, is `not_test`, an error. Every other language also writes tests in forms the index does not read (pytest's names, a Qt Test slot, `Deno.test`), and an attribute the index does not expand (`#[rstest]`) hides what it makes, so any other function, method or class of its test code is `unverified`, a warning. A test in a form that defines nothing the index holds, such as a `Deno.test("name", fn)` call, has no definition for the proof to name: it is judged as a test not yet written, planned, or stale once you accepted the decision. Trurlic never runs the test. An anchor in a test file is no proof.

The file stem is the decision's name. A component file holds its `description`; the decisions name their component. Write them through `apply`, a batch of ops (`record`, `revise`, `remove_proof`, `rename`, `merge`, `remove`, and the component ops) that lands whole in one commit or not at all, with every edge a rename or a merge touches rewritten; a decision it records is `proposed`. A `remove` or `merge` of a decision you once accepted waits for you: its file gains `[removal]`, and where the decision asks you first it governs until you answer, while any other stops governing at once (`stopped = true`). A `revise` that drops an anchor of an accepted decision that asks you first, or moves it out of `ask_first`, is refused: record the narrower decision and remove this one. A hand edit is legal too: every load validates it, `trurlic check` reports what is wrong with the graph, and `trurlic fmt` puts each file in its canonical form (sorted sets, one element per line) so branches merge cleanly.

## Quality rules

`apply` refuses a decision below the bar, naming the field, the rule, the measured value and the limit (`ops[0].reason`: `190 words, over the maximum of 180`). Built in: a choice is one line of at most 200 bytes, a reason is real text of at least 10 bytes, neither holds an invisible, reordering or control character, and a decision has at least one alternative and one anchor. A project adds its own in `.trurlic/project.toml`; every key is optional:

```toml
[quality]
reason_words = { min = 30, max = 180 }   # words of a reason
alternatives_max = 4                      # alternatives of a decision
alternative_words_max = 30                # words of each alternative
anchors_max = 8                           # anchors of a decision
require_origin = true                     # a batch that records a decision, gives a revise a choice, reason, alternatives or proof, or removes a proof names its origin
expect_proof = true                       # warn of a decision anchored at a symbol that no proof holds

[[quality.patterns]]
pattern = '(?i)(?:^|\W)(?:we|our)(?:\W|$)'  # a regular expression (Rust regex syntax)
fields = ["choice", "reason", "alternatives"]  # also anchors, origin
level = "refuse"                          # or "warn": written, with a warning in the result
message = "The subject is a code entity, never \"we\"."
```

A word is a run of text between whitespace. Patterns run on a lazy DFA, compiled before a write takes its lock. A Unicode word boundary (`\b`, `\B`) is refused, so write a whole word as `(?:^|\W)word(?:\W|$)` (or `(?-u:\b)` over ASCII text); so are case-insensitive classes that fold more than 2,097,152 code points (`(?i)[\s\S]` twice) and an automaton that cannot start within its cache (`\w{9}`), each naming the pattern and the rewrite. Each pattern charges the bytes of the texts it reads before it reads them, and builds its automaton in a cache of 320 KiB that gives up when full; a batch past 100 MB is refused at that op as `pattern_work`, one over whose texts a pattern's cache fills as `pattern_gave_up`, and one whose patterns' caches grow past 1.5 MiB together as `pattern_cache_total`, naming the pattern that grew the most; shorten the text, split the batch, or simplify the pattern. An op is held to the bar only in the fields it changes, so a decision migrated or edited below the bar stays revisable, and a field it writes must meet the bar whole. A `warn` pattern warns once per op at its first match: the result lists one warning per op in `warnings`, by argument and rule, a pattern's with its index and byte offset, counts the rest in the op's `more_warnings`, and carries each named pattern's message once in `patterns`; `trurlic apply` prints them on stderr. The bar refuses writes alone: `trurlic check` reports the text rules of every file, not the bar, and fails when a pattern does not compile, which would refuse every write. `trurlic status` counts the rules the table sets and shows, under `lint`, every limit of the bar a stored decision breaks, with the field, the measure and the bound: the graph below its own bar, never an error. `trurlic status --section lint` judges the patterns too, a `warn` pattern's included, over the decisions by name while the bytes they read stay within a bound and the result has room; a pattern whose cache fills, or caches that grow past 1.5 MiB together, end the page before that decision, and one fresh caches cannot judge is listed as `pattern_gave_up` or `pattern_cache_total`. It counts the decisions it left unjudged and names in `next` where the page ended; `--from <name>` reads on from there. It lists there too each decision whose anchors all name a file and no symbol, none of which says what part of its file the decision constrains, and, under `expect_proof`, each decision anchored at a symbol that no proof holds, which `apply` warns of too and never refuses. [`examples/quality.toml`](examples/quality.toml) is a complete bar for decisions that coding agents follow.

A likely duplicate is a warning, never a refusal. Two decisions are likely duplicates when the TF-IDF cosine of their `choice` and `reason` is 0.5 or more: the terms are lowercased runs of ASCII letters and underscores, two characters or more, starting with a letter, less 35 common stop words, weighted by count times ln((1 + n) / (1 + df)) + 1 over the graph's n decisions. `apply` names, in `collisions.likely_duplicates`, each decision whose choice or reason the batch wrote with its three nearest, looked for once the write has released its lock, and `trurlic apply` prints them on stderr. `trurlic status --section lint` ranks the pairs under `lint`: the section lists the best pairs and `counts.lint.duplicates` counts them all; the ones left out rank at or below the last listed, and come into view as the listed ones are settled (merged, or revised apart). A term many decisions hold pairs most of them, so each decision's comparisons are counted as work before they run, and the decisions are compared by name while the work fits a fixed bound; past it `counts.lint.pairs` says how many were compared, and `origin` compares only the pairs of the decisions whose origin it is. The default call, and one with `--from`, compare none. Scores are computed in integers, so every machine reports the same pairs and the same six decimals.

Likely duplicates are one kind of a batch's `collisions` with the graph, which `apply` lists after the write, warnings all. `accepted_changed` names each decision you had accepted whose choice, reason, alternatives or proof the batch changed (`revised`), or that it removed (`removed`) or merged into another (`merged`): the revision, or the removal its file now records, waits for your answer. A decision you never accepted goes at once and is none. `shared_anchors` names each anchor that a decision the batch recorded, revised or merged holds after it and lacked before it, and that another decision holds spelled alike, file and symbol both, with three of those decisions and a count of the rest: two decisions on one anchor may answer one question. Anchors are compared as spelled, never resolved, since a write reads no code: two spellings of one symbol, such as `src/lib.rs::m` and `src/lib.rs::S::m`, are no collision, nor is an anchor that only reaches another, a directory above a file or a file holding a symbol, nor are the decisions one batch anchors together.

## Where the graph lives

`trurlic init --placement tracked` puts `.trurlic/` under the project's git: it is committed with the code, and every worktree and clone carries its own. `--placement shared` keeps it out of git (through `.git/info/exclude`): one graph at the top of the main worktree serves every linked worktree, and a clone or a copy outside the repository reaches it through a symlink named `.trurlic`:

```bash
ln -s /path/to/project/.trurlic .trurlic   # in the clone's root
```

Every command and the MCP server find the graph from the directory they run in, and resolve anchors against that tree, not against the graph's. `trurlic status` names both when they differ. `trurlic check` fails when git contradicts the placement (a tracked graph git does not track or ignores, a shared one git tracks) and when a worktree carries a second graph beside a shared one.

History: a tracked graph's history is the project's git, and trurlic never commits to it. A shared graph is a git repository of its own, `.trurlic/.git`, which `init` makes: every write is one commit there, named after the command, with an `Origin:` trailer when the write has one, and edits made by hand are committed first as `hand edit`. Read it with git:

```bash
git -C .trurlic log --stat
```

`trurlic fmt` commits what you edited by hand; `trurlic check` and `trurlic status` say when the history lacks a file or a stopped git left `.trurlic/.git/index.lock` behind. A shared graph needs `git` on `PATH`.

Many sessions at once. Under `tracked` each worktree and clone writes its own copy of the graph: a revision travels on its branch with its code and is merged with it, and two revisions of one decision meet as a git merge of its file. Under `shared` every session writes the one graph, so the graph can run ahead of what is merged: a revision stands in the graph as soon as its session writes it, before its code reaches your branch. `brief` marks a revision of a decision you accepted as `revised`, with the `origin` that wrote it and the `accepted_choice`; it stays a proposal until you accept it, and where the decision asks you first the accepted text governs until then.

Under either placement, sessions that write one graph (every session of a shared graph, or two in one work tree) write it one batch at a time, under its lock. A `revise`, `merge` or `remove` may state in `expects` the `choice` its session read, as `brief` or the decision's file gives it (on a proposed revision, the proposed choice, not `accepted_choice`; for a merge, `{"survivor", "absorbed"}`, both). When the decision held another choice as the batch began, the batch is refused as `changed_since_read`, naming the decision and the `origin` that last wrote its text; a decision the same batch recorded is refused as `not_read`. Only the choice is compared: a write over a reason or alternatives changed since is not refused, and an op without `expects` writes over what it finds.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/trurlic-labs/trurlic/master/install.sh | bash
```

Or with Rust, from the repository, which holds the patched tree-sitter runtime the index is built on: `cargo install --locked --git https://github.com/trurlic-labs/trurlic` (requires Rust 1.90+).

Pre-built binaries for Linux, macOS, and Windows are on the [Releases](https://github.com/trurlic-labs/trurlic/releases) page.

Every command that reads the project's repository runs `git`, which must be 2.36 or newer. A review and the commit gate compare the disk as `git status` does, so a clean filter, filter process or `core.fsmonitor` your repository configures runs during them; `check` asks the same `core.fsmonitor` and runs no filter.

## Connect your agent

`trurlic install claude-code` registers the MCP server with Claude Code for your user, through `claude mcp add`, and writes the skill `trurlic-protocol`: the protocol your agent follows, what to read before a design, what to record, how to ask you, and how to close a task with `trurlic review` and `trurlic check`. Beside it goes the skill `trurlic-design`, which your agent loads when a task changes a contract: read first, one question per decision, ask you before building, record what you agreed in one batch, resolve that batch's collisions, then put it to you with `accept`. One install serves every project; in a directory with no graph each tool call names `trurlic init`.

```bash
trurlic install claude-code            # the MCP entry and the skills, for your user
trurlic install claude-code --project  # the protocol as a marked block of the project's CLAUDE.md
```

Any other MCP client: add this entry to its MCP config, and write the protocol into the project's `AGENTS.md`, which most coding agents read:

```json
{
  "mcpServers": {
    "trurlic": {
      "command": "trurlic",
      "args": ["serve"]
    }
  }
}
```

```bash
trurlic install --project   # the protocol as a marked block of AGENTS.md at the project's root
```

A second run replaces the block in place and rewrites nothing that is current. `--remove` with the same arguments takes away what they added, the MCP entry and the skills or the block, and nothing else: an instruction file stays, even one install created. A file or an MCP entry of yours where install would write is refused, never replaced.

## Quick start

Two commands set it up; everything else is a conversation with your agent.

```bash
trurlic init --placement tracked   # create the graph in your project root, versioned by its git
trurlic install claude-code        # the MCP server and the protocol and design skills for Claude Code
```

**Designing something new?** Talk it through:

> Let's design the rate limiter, and write each decision we agree on to Trurlic.

The agent reasons it out with you and records each decision you agree on through `apply`, as `proposed`; it then puts them to you with `accept`, and you accept the ones that are yours in the form your client shows, or with `trurlic accept --origin <change>` in a terminal. Then it implements against the constraints it just captured.

**Implementing within what already exists?** Just say what you want:

> Add per-key rate limiting to the auth service.

Before writing a line, the agent pulls the brief of the files it will edit and generates code that respects every decision.

```bash
trurlic brief --json src/lib.rs   # the decisions that bind a file, the same JSON the brief tool returns
trurlic brief --json --component project --depth full  # a component's decisions with reasons and alternatives
trurlic status              # the graph at a glance: counts, issues, history, components, lint
trurlic status --section anchors  # the anchors that do not plainly resolve in this tree
trurlic status --section queue    # the proposed decisions in the order you answer them
trurlic status --section rules    # what each decision's rule finds in this tree
trurlic status --section decision --name <decision>  # one decision whole
trurlic map --json          # the code tree a level at a time: the root's children, then any node's path
trurlic map --json --decisions src          # the decisions at and under a node, with their choice
trurlic map --json --frame src/lib.rs       # one file: definitions, decisions by line range
trurlic map --json --search store           # nodes and definitions by name or path
trurlic apply batch.json    # a batch of ops, the JSON the apply tool takes, all or none
trurlic check               # every issue, anchor and rule finding; fails on an issue, a stale, malformed or ambiguous anchor, a broken rule
trurlic check --json        # the same verdict as JSON: each item by part, the counts, the exit code, the repair prompt
trurlic check --json --decision <decision>  # one decision's anchor findings and the prompt that repairs them, nothing else
trurlic fmt                 # rewrite the files that are not in canonical form
trurlic review              # what the work tree's change did to the decisions, against where its branch forked (HEAD in the main work tree: pass --base)
trurlic review --staged     # the same for what the index stages, against HEAD
trurlic review --range a..b # the same for a range of commits
```

`trurlic review` is the CLI twin of the `review` tool. It reads the change from git, writing no index: the working tree against the merge base of `HEAD` and the main work tree's `HEAD`, and in the main work tree itself against its `HEAD`, where a branch's work is reviewed with `--base <commit>`; files git does not track and does not ignore included; with `--staged` the index against `HEAD`; `--base <commit>` names another base and `--range a..b` two commits; on a branch with no commit, against nothing. A symbol anchor is touched when its definition's code differs between the two sides (comments and layout aside), and a decision whose proof's test is; a symbol that cannot be judged (a link, a submodule, an unmerged file, one neither side defines) is reported with the cause. A decision reached only by a file or directory anchor is listed apart as nearby. The report then gives the rules the side after breaks or cannot decide, the anchors on the changed paths that fail `check`, what the change did to the decisions themselves (added, revised field by field, removed, merged, by origin; `--origin` narrows it; under `shared` read from the graph's own history after the last `accept` or after `--since <commit>`), the accepted decisions it changed or deleted first, each with the command that restores it, the decisions depending on a touched one within two edges, the changed definitions no symbol anchor covers (tests and code the project does not write counted apart), and the queue's counts. Each section lists what fits 24 KiB and names the call for the rest (`--section`, `--from-position`); `--section hunks --path <file>` gives one file's changed lines; `--json --full` prints every item, for a renderer. It exits 0 whatever it finds.

```console
$ trurlic review
Review of the working tree against HEAD: 2 changed paths, 1 decision touched.

sign-tokens (accepted, on trust)
  touched: `src/auth.rs::sign`, its code changed
  choice: Sign tokens with HMAC-SHA256 under one server key
  rejected: Asymmetric keys: rejected because one service signs and verifies
```

A frame lists, for a Rust struct, enum or union, the impls of its name in other files: every inherent impl, and a trait impl whose self type has no path before the name (`T`, `&T`, `T<U>`, `dyn T`, never `std::io::Error` or `crate::x::T`), and none when a type, trait or type alias elsewhere shares the name. A search takes 1 to 256 bytes and matches names and paths with ASCII case aside: an exact name first, then a name's prefix, then a path's substring, the shorter path first, then by path.

## The commit gate

`trurlic install --git-hook` writes the repository's git hooks `pre-commit` and `pre-merge-commit` where git runs them from: the directory `core.hooksPath` names, else the `hooks` every worktree of the repository shares. Each is a short shell script that runs `trurlic hook pre-commit` through the `trurlic` on your `PATH`, in the directory that holds `.trurlic/`, named from the top of the repository, so a graph below the top (`sub/.trurlic`) is gated too; a second graph of the repository installed the same way gets its own line in the same hooks. A graph whose directory holds a character other than a letter, a digit or `. _ - + @ /` gets no hook, as the shell would have to quote it. The gate refuses a commit with status 1 and nothing else does: where no `trurlic` is on your `PATH`, or the one there has no gate (an older build), dies or cannot run, the hook prints one line and lets the commit through. A hook of yours there is refused, never replaced, and the refusal names the line to add to it, `trurlic hook pre-commit; [ $? -ne 1 ] || exit 1` for a graph at the top. `trurlic install --git-hook --remove` takes the graph's line away, and the hooks with the last one, and touches nothing else.

```bash
trurlic install --git-hook            # the commit gate, as the repository's hooks
trurlic install --git-hook --remove   # take them away
```

The gate judges what the commit holds, never the work tree: the index the commit is made from, its code tree and, under `tracked`, the graph as staged. It prints on stderr what `check` would find were that the tree, but the placement and a shared graph's history; each decision that asks you first and waits for your answer whose anchors the commit touches, with the `trurlic accept` that answers it; and, under `tracked`, each change the commit makes to a decision you accepted, a revision, removal or merge waiting for you or a file deleted, with the command that restores it, as `trurlic review` lists them. `[hooks] commit` in `project.toml` says what follows:

```toml
[hooks]
commit = "block"   # "report", the default, prints and lets every commit through
```

Under `block` the commit is refused for an error `check` reports (a broken rule of an accepted decision, a stale, malformed or ambiguous anchor, an issue of the graph), for such a waiting decision, and when the commit cannot be judged. A warning or a note never refuses it: an undecided rule, or a rule of a decision you never accepted, is printed alone. `trurlic review --staged` shows the decisions the commit touches, `trurlic check` the repairs, and `git commit --no-verify` commits without the gate. Where no graph is found the hook prints nothing. A rebase or a cherry-pick runs no hook; the next commit is judged on the whole tree it holds. Git tells the hook nothing of `git commit --amend`: the decisions an amend touches and the accepted decisions it changes are read from its own change against the commit it replaces, while what `check` would find is judged on the whole tree it holds. Two of their steps run `pre-commit` all the same: a commit `git rebase -i` rewords, and the commit `git cherry-pick --continue` makes of a resolved conflict. Under `block` the gate can refuse that commit and stop the rebase or the cherry-pick there: fix what it names, stage it and run `--continue` again, or make the commit with `git commit --no-verify` and then `--continue`.

## Documentation

Full documentation lives at **[trurlic-docs.pages.dev](https://trurlic-docs.pages.dev/)**:

- **[Start here](https://trurlic-docs.pages.dev/)** — overview, setup, and the core concepts
- **[Architecture](https://trurlic-docs.pages.dev/)** — system design and the integrity model
- **[Guides](https://trurlic-docs.pages.dev/)** — the MCP server, configuration, and design workflows
- **[Reference](https://trurlic-docs.pages.dev/)** — full CLI reference, MCP tools, and troubleshooting
- **[Integrations](https://trurlic-docs.pages.dev/)** — connecting Claude Code and other MCP clients

## How the agent works with the graph

Every task starts from the brief of the files it will touch. The agent reads it, implements within it, and writes down any choice the graph does not cover yet.

```
brief({files: [path, ...]})           →  the decisions anchored at those files and the directories above them
brief({component, depth: "full"})     →  a component's decisions, with reasons and alternatives
  … agent implements within the brief …
apply({ops: [{op: "record", ...}]})   →  a choice the graph did not cover yet
trurlic check                         →  no issue
```

## Anchor findings

`trurlic check` resolves every anchor against the tree it runs in and reports each one that does not plainly resolve, with its cause:

| Finding | When | `check` |
|---|---|---|
| `stale` | No file at its path, or no definition its symbol names, on an accepted decision or a proposed revision of one, and no other worktree holds it | error: fails |
| `malformed` | Its symbol is out of the grammar of its file's kind, or on a directory, so it can never resolve as written, whatever the decision's status | error: fails |
| `ambiguous` | Its symbol names definitions of several paths (`pages` with `Book::pages` and `Shelf::pages`), so a reader cannot tell which one the decision means | error: fails |
| `unverified` | Its symbol is on a kind of file no resolver reads, or on a file that cannot be read or indexed: the code may exist, but trurlic cannot say | warning |
| `weak` | Its symbol is one name that 10 or more code files of its kind define, and it is not the whole path of what it names (`run` for `Runner::run`): a module-level item named by its own name never is | warning |
| `pending` | It would be stale, but another worktree of the repository resolves it, one whose work tree differs at the anchor's file from where its line forked from this tree's (committed there, edited and not committed, or a new file not yet added) and where the fork did not resolve it, so code this tree deleted since is never pending. It is named with its branch. Only that file is read there | note |
| `planned` | No file at its path or no definition its symbol names, on a decision never accepted, which may anchor what is not written yet | note |

A worktree whose work tree matches the fork at the anchor's file, such as one of an older branch or of a branch that left the file alone, makes nothing pending, and a worktree git cannot say enough of is a warning. A symbol that names one place's definitions of several kinds, a field and its getter, is no finding. A stale anchor shows its repair only when git's history shows its code itself there: the same tokens, comments and whitespace aside, by span hash, nothing else tolerated, not a changed visibility or attribute. A gone file is followed by its bytes: where the commit that deleted it, or the work tree (`git mv`), gave exactly one other path its unchanged blob, then through every later change of that path, an edit keeping it there, a move of its bytes taking it on, and a deletion ending it whatever fills the path again. A file anchor follows only such a move, into a file that defines an item. A symbol anchor is looked for only in the files the change that lost its code changed: the newest of its file's 8 newest changes, or the work tree's, whose file before wrote the item and after it writes none or was deleted (a side branch's edit that kept it lost nothing, whatever a merge did later). Each such file of the anchor's file kind (`.ts`, `.d.ts` and `.tsx`, with JavaScript, are kinds apart), followed by its bytes to where it is now, that writes the symbol as its whole path now, never a re-export or a `mod` declaration, is a candidate, at most 16 of them (past that, no repair). The repair is the one candidate that, across that change, went from writing no item of the symbol to the same code the anchor's file lost, and that held an item of those kinds after each of its changes since (at most 128 read) and holds one now; none, or two, and no repair. A file git does not track is neither a candidate nor a second one. A namesake the change did not write, in another crate, target or test module, is never one, while a file moved into another crate and edited in the same commit carries the functions it moved unchanged. The history is read in at most eight git processes, the eighth a read of `HEAD` alone when a repair stands and no walk was read or the walk failed, and no further than the oldest of the 10000 newest commits a repair needs; none run when no stale file anchor's file is gone and no stale symbol anchor has another file that writes its symbol now. `apply` with `{"op": "repair_anchors"}` writes every repair `check` shows, or the `repairs` you list, and leaves each decision's status alone; with no `repairs`, each repair is held once more under the write lock to the code it named when the op read it before taking the lock, and left when `HEAD` moved meanwhile, a repair the `[quality]` bar refuses or cannot judge is left, the rule its cause, and the rest are written, while a listed repair a pattern refuses refuses the batch, naming the decision. `status` with `section: "anchors"` asks the project's git nothing, so it reports what this tree alone shows: `unresolved` for an anchor that would be stale or pending, `malformed`, `ambiguous`, `unverified` and `weak`. It computes the section only when asked for it, since it reads every source file of the tree, and `origin` narrows it to the decisions whose origin it is. Every JSON result gives a finding as one object under `finding`: its `kind`, `cause` and `not_resolving`, and from `check --json` its `severity` and `repair`; a list of findings holds `{decision, anchor, finding}`.

## Rules

A rule is the proof of a decision that the code keeps it. In a crate whose `src/lib.rs` declares `mod a; mod b; mod c;`, where `src/a.rs` is `use crate::b::f;` and `src/c.rs` calls `crate::b::f()` on its second line:

```toml
# .trurlic/decisions/c-stands-alone.toml
component = "project"
choice = "c names nothing of the crate"
reason = "c is the module the others lean on, so it leans on none of them."
alternatives = [
    "Let c call b: rejected because b would then have to stay below c",
]
status = "accepted"
created = "2025-06-01T10:30:00Z"
anchors = [
    { file = "src/c.rs" },
]

[proof.rule]
nodes = [
    "src/c.rs",
]
```

```
$ trurlic check
  error: rule of `c-stands-alone` is broken: `src/c.rs:2` names `src/b.rs`, outside what `src/c.rs` may name
error: 1 consistency error(s) found
```

A name is judged on the node its path reaches before any re-export is followed, at the line of its last segment, and a manifest's dependency at its key's line. The nodes are the walked files and the directories above them: an entry a decision's anchor names, and no walked file, is no node of a rule. One item is one offending name. Of the rule that governs a decision ever accepted (on a revision, the rule the owner accepted), a broken rule and an entry that names no node of the code tree (`unknown_node`) are errors, and a rule some of whose names have no node the index can tell (`undecided`, counted by cause: `unknown_name`, `refused_file`, `unread_language`, `unknown_crate`) is a warning. Everything a rule of a decision never accepted finds, and everything the rule a revision proposes finds, is a note. A rule that holds prints nothing. `check --json` lists each item under `rules` as `{decision, rule, finding}`, `rule` being `governing` or `revised` and the finding one object with its `kind` and `severity`, as an anchor's is, and counts `broken_errors` and `unknown_node_errors` among the errors; `--decision` gives anchors alone. `trurlic status --section rules` (`section: "rules"`) asks git nothing and lists each decision that holds a rule, by name, with its choice: the governing rule's `result` (`broken`, `unknown_node`, `undecided` or `held`, the first that applies) and the severity `check` gives it, with its first ten offences and unknown entries, and the revised rule apart, paged by `--from <next>`. A decision broken (ever accepted, its governing rule broken) carries `fix_prompt`, the text that has an agent change the code and not the decision: the choice the owner accepted and the first offences, every path and name a JSON string, the rest counted, then `trurlic check` to run; it never passes 6144 bytes and a page never cuts it. `--section decision` gives the same item for its one decision, whether it is broken, what holds it (`held_by`, as a listed decision gives it) and the proof that governs it (`governing_proof`), whether a revision proposes another (`proposes_other_proof`), and `entries_not_resolving`.

`trurlic map --json` judges the rules that bind (each governing a decision ever accepted) once a call, and none when no such rule is held. A level's edge to a sibling counts in `forbidden_names` the names a rule forbids, on the edge to the child that holds the node each names, whether or not an import resolves there; each child at either end carries `forbidden`: the `names` its files write, the `named` that name a node in it, and the first ten decisions they break with how many more. A page that leaves out a large child's edges keeps those that carry forbidden names first and counts them apart in `omitted_forbidden` when it drops them too. A child counts its broken decisions in `decisions.broken` and is `undecided` when a node a rule judges lies at or under it and its own code leaves the rule undecided. Each listed decision says what holds it in `held_by` (`rule`, absent on trust), whether it is `broken`, and in `entries_not_resolving` the entries of its rule that name no node; `decisions_not_resolving` counts such a decision once. A rule's judge knows only the nodes the walk took a file at or under, so `map`, `check` and `status` find alike. `check` builds the code tree for its rules from the read its anchors take, and only when a decision holds a rule.

## MCP tools

| Tool | Purpose |
|------|---------|
| `brief` | The decisions that bind a set of files, or those of one component: each decision's name, choice, status and anchors, those you answer first at the top, then by how near the anchor is to a file, then by name; with `depth: "full"` its reason and alternatives; paged by `from_position`. A path need not exist: a file not yet written gets the decisions of its directories |
| `apply` | The one write of the agent: a batch of ops applied in order, all or none, in one commit; a refusal names the op, the argument and the rule; held to the [quality rules](#quality-rules) |
| `accept` | Puts what waits for you to you, in a form ([elicitation](https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation)), by `names` or by the change's `origin`, and writes your answers in one commit: the one way the tools accept a decision. Refused as `cannot_ask` when the client shows no form |
| `review` | What a change did to the architecture: the decisions whose code it touched, each with how, its choice and what it rejected, the rules it breaks, the anchors it leaves unresolved, what it did to the decisions themselves, those near it and depending on it, and the changed definitions no decision covers; the work tree against where its branch forked from the main work tree's `HEAD` by default, the index, a `base` or a `range`, a section at a time past 24 KiB |
| `status` | The graph at a glance: counts, the quality rules `[quality]` sets, validation issues, what a shared graph's history lacks, each component's decisions, and under `lint` each rule of the bar a decision breaks and the decisions with only file anchors; asked for, the likely duplicate pairs, the [anchor findings](#anchor-findings), the queue of proposed decisions in the order the owner answers them, paged by `from`, what each decision's [rule](#rules) finds, paged by `from`, and one decision whole by `name` |

Every tool declares an `outputSchema` and returns `structuredContent` with the same JSON as text; each of the five has a CLI twin on the same code (`trurlic brief --json`, `trurlic apply <file>`, `trurlic accept`, `trurlic status`, `trurlic review`, `--json` for the tool's JSON). Every result fits 24 KiB, which Claude Code shows inline. A brief past it is paged: each page states `total` and names in `next` the `from_position` of the next. A `status` section that does not fit says how many items it left out and where they are; any other larger answer keeps its shape: its longest lists and strings lose their tails, and a `truncated` array names each cut with what it omitted.

All tools carry [annotations](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#annotations) (`readOnlyHint`, `destructiveHint`, `openWorldHint`) so MCP clients can reason about each invocation.

## The owner's page

`trurlic ui` prints the address that opens the page, `http://127.0.0.1:7387/?token=<token>`, and serves there, on the loopback interface alone, a page and the JSON it reads; open that address in a browser (a terminal shows it as a link), and Ctrl-C stops the server. `--port <n>` serves on another port, `0` on one the system picks; a port in use is refused naming it. The server writes no graph file but the answers you send from the page, through the one write `accept` makes, and the code index's cache a read fills; it holds nothing between requests but the token it makes at its start.

The page reads, and writes one thing: the answers you mark on it. It has four places, and a key for each move (`?` lists them):

- **Review** (`1`): how many proposals wait, how many errors of the graph's own, names that break a rule, anchors and rule entries `check` fails on, how many proposals ask first and how many are revisions, how many decisions of all you accepted and how many a rule holds against those on trust; then each decision broken, its choice and each name that breaks its rule with the prompt that has an agent fix the code, each list of what `check` finds beyond anchors and rule errors (validation and placement issues, a pattern that does not compile, the graph's history, files not in canonical form, unread worktrees, an undecided rule), each item with its severity, then the anchors and rule entries `check` fails on, with the prompt that has an agent repair the anchors, the proposals that ask you first, the revisions of accepted decisions with their words marked against the accepted choice, and the rest by the change (`origin`) that last wrote their text, each with what holds it, and each accepted decision the change `trurlic review` reports removed, merged away or deleted, struck, with the command that restores it. A removal or merge that waits is drawn as the accepted choice it would take away, struck, with the survivor of a merge and whether the decision still governs, and answered on its Decision place; `Accept all` marks a change's proposals accepted.
- **Decision**: one decision whole: its choice over the alternatives it rejected, a revision marked against its accepted text and the alternatives it drops, each name that breaks its rule with the prompt that fixes the code, why, what it leans on and what leans on it, each anchor as this tree and `check` read it with the prompt that repairs its stale ones, what holds it (its rule's `nodes` and `names_only`, an entry that names no node struck, and its result; or `on trust`), the rule a revision proposes apart, and its nearest likely duplicate. `f` copies the prompt, `j` and `k` walk the queue. A decision that waits is a question: `a` accepts it, or confirms its removal; `r` rejects it, or keeps it; a digit prefers that alternative; `u` takes the mark back.
- **System** (`2`): the code tree, the project's directories and files, beside a level of it, its children as tiles in rows, users above what they use, each marked as a crate's root, a module or a target's root where it is one, and `undecided` where a rule leaves it so; at rest the map draws only the edges that sum names a rule forbids, each with its count; focus on a tile draws its edges and names how many of its names a rule forbids and the decisions they break, what it uses and what uses it, and the nodes outside the level it links to. `d` lists the decisions at and under the node, each with what holds it, `m` returns to the map; a level with no edge shows its decisions.
- **File**: the whole file in one scroll, its code coloured (Rust, Python, TypeScript and JavaScript, C and C++, TOML), a rail beside each run of lines a decision covers and its note in the margin; `n` and `p` step through the notes. The gutter marks the lines that change wrote and, hatched, those no decision covers, and `c` folds all but them; the tree marks each file it touched. A file the index refused is shown unread, with why; a file an anchor names that the walk does not take, as its text with its notes where the text route gives it, else as its notes alone.

Its colours start in the system's colour scheme; Shift+T turns them to the other until a reload. Besides your answers, an action is a prompt or a command you copy. The page asks the server's change stamp every 2 seconds while its tab is shown and reads its place again when the stamp moves; a reload is the refresh. A route's query is its arguments by name; eight routes give a command's `--json` for the same arguments, two only the page reads, and one `POST` takes your answers:

| Route | Command |
|---|---|
| `/api/status?section=&origin=&from=&name=` | `trurlic status --json` |
| `/api/check?from_position=` | `trurlic check --json` |
| `/api/check/decision?decision=` | `trurlic check --json --decision` |
| `/api/map?node=&from=` | `trurlic map --json` |
| `/api/map/decisions?node=&from_position=` | `trurlic map --decisions --json` |
| `/api/map/frame?file=&from_position=` | `trurlic map --frame --json` |
| `/api/map/search?query=&from_position=` | `trurlic map --search --json` |
| `/api/review?section=&base=&range=&staged=&origin=&since=&path=&paths=&from_position=` | `trurlic review --json` |
| `/api/stamp` | none: a value that moves when a file the answers stand on, the commit `HEAD` names or the index moves |
| `/api/text?file=&from_position=` | none: a window of a file's lines, in a place the code tree's walk reaches (no hidden name, no skipped directory) and of a kind it reads or named by an anchor |
| `POST /api/accept` | the write `trurlic accept` makes, of the answers the page gives |

A result is answered 200 and a command's refusal 422, each with the JSON the command prints. The server answers `GET`, and `POST` at `/api/accept` alone (405), to a `Host` of `127.0.0.1` or `localhost` with its port alone and to no request the browser marks `Sec-Fetch-Site: cross-site` or `same-site` (403, a JSON refusal `host` or `cross_site`), closes a request that passes 16 KiB of request line, 32 KiB of headers or 5 seconds, and serves 8 connections at once (503 past them).

Nothing of the graph is answered to a request that does not prove the token the server made at its start and printed in its address, which a restart changes. The page's document is opened by that address, whose token the page takes out of the address bar at once, or by the cookie the document sets (`trurlic-token-<port>`, `HttpOnly`, `SameSite=Strict`), so a reload, a second tab or the bare address opens it again while the browser runs; every route and the answers take the token in `X-Trurlic-Token`, which the page sends with every request and no request another site starts can carry. A request whose head is well formed (else 400) and passes the checks above (405, 403 `host` or `cross_site`) but proves no token is answered 403 with one JSON refusal, `token`, the same on every path, naming the address to open; the page's scripts and stylesheet, alike for every project, are served to anyone. So the boundary is who has the printed address: a process of any account of this machine reaches the port and gets nothing of the graph without it. A browser sends a host's cookies to each of its ports, so a server another account runs on another port of `127.0.0.1` learns the token if this browser opens one of its pages.

A mark is an answer chosen and not yet written, shown in a dashed ring: `✓`, `×` or the preferred option's number. `⇧↵` sends the marks as one batch, `POST /api/accept`, each with the key of the text the page read, written as one commit as `accept` writes, `accepted_via = "ui"`. A decision whose text changed since the page read it comes back under Changed since you read, its choice marked against the one you marked; a preference comes back as the prompt for an agent. The marks are kept in the browser until they are sent, under the graph the server serves, so a reload keeps them and a server of another graph on the same port shows none of them; each read of the queue drops a mark whose decision no longer waits or whose text changed, and a mark made while a send is on its way stays. The server takes the answers only with the token and from its own origin (`Origin` is `http://` and the `Host` named), as a JSON body of at most 64 KiB; else 403 or 400 with a JSON refusal (`token`, `origin`, `body`). After a restart the open page shows the refusal of the token: open the address the server printed last, and the marks not sent are still there. `accepted_via` records the path an answer took, not who gave it.

## Development

```bash
make setup        # install the git hooks
make ci           # fmt + clippy + test + audit (run before pushing)
make page         # the page's generated types, type check and unit tests (needs Node)
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the full development guide.

## License

Apache-2.0
