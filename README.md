<p align="center">
  <img src="./banner.svg" alt="Trurlic — Delegate the code. Own the architecture." width="100%">
</p>

<p align="center">
  <b>The architecture layer for AI-assisted codebases.</b><br>
  <sub>Named after <a href="https://en.wikipedia.org/wiki/Trurl">Trurl</a>, the constructor of Stanisław Lem's <i>The Cyberiad</i>.</sub>
</p>

<p align="center">
  <a href="https://github.com/trurlic-labs/trurlic/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/trurlic-labs/trurlic/ci.yml?style=flat-square&label=CI" alt="CI"></a>
  <img src="https://img.shields.io/badge/license-Apache--2.0-blue?style=flat-square" alt="License">
  <img src="https://img.shields.io/badge/rust-1.90%2B-orange?style=flat-square" alt="Rust">
  <br>
  <a href="https://trurlic-docs.pages.dev/">Documentation</a> · <a href="SECURITY.md">Report a vulnerability</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="CHANGELOG.md">Changelog</a>
</p>

---

Trurlic keeps a project's architecture decisions next to its code and holds coding agents to them.

- **Decisions as files.** One TOML file per decision in `.trurlic/`: the choice, the reason, the rejected alternatives, and the code it is anchored to.
- **Available through the CLI and MCP.** An agent reads the decisions on a file before it edits it, and records a new choice as a proposal.
- **Only you accept.** A proposal becomes an accepted decision through your answer, never the agent's.
- **Checked without a model.** `trurlic check` fails when an anchor no longer resolves or the code breaks a rule a decision states.

Trurlic makes no LLM call. The reasoning is your agent's; the record and the checks are deterministic.

This file is the short version. The [documentation](https://trurlic-docs.pages.dev/) holds the guides and the reference.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/trurlic-labs/trurlic/master/install.sh | bash
```

Pre-built binaries are published for Linux x86_64 and aarch64 (glibc 2.35 or newer) on the [Releases](https://github.com/trurlic-labs/trurlic/releases) page. The script verifies the archive's SHA-256 checksum and minisign signature; it needs `curl`, `sha256sum`, `tar`, `minisign` and `jq`.

On any other system, build from source with Rust 1.90 or newer and a C compiler:

```bash
cargo install --locked --git https://github.com/trurlic-labs/trurlic
```

`git` must be on `PATH`.

## Quick start

Run `trurlic status` in the project root. If it finds a graph, use it and run `trurlic check`. If it reports a missing graph, choose where to keep the decisions.

**Commit decisions with the code** so each clone and worktree has its own graph.

```bash
trurlic init --placement tracked
git add .trurlic
trurlic check
```

**Keep decisions local** to share one graph across linked worktrees. Run this at the root of the main worktree.

```bash
trurlic init --placement shared
trurlic check
```

With `tracked`, include `.trurlic/` in your commits and in your sparse checkout if you use one. Its own `.gitignore` excludes the lock and caches in `.state/`. With `shared`, each write commits to `.trurlic/.git` and the project's Git excludes the graph through `info/exclude`. [Placement guide](https://trurlic-docs.pages.dev/guides/placement/).

### Connect your agent

An agent with shell access can use the CLI directly. Choose how it gets the instructions.

| Integration | Setup |
|---|---|
| Project instructions | Run `trurlic install --project` for `AGENTS.md` or `trurlic install claude-code --project` for `CLAUDE.md`. This preserves everything outside the marked block. |
| Agent skills | Run `trurlic install --skills <directory>` with your client's skills directory. This works even before `init`. It writes only the two skills. |
| MCP | Register `trurlic serve` as a [stdio server](https://trurlic-docs.pages.dev/integrations/other-clients/) in the project. The CLI remains available alongside MCP. |

The [protocol skill](skills/trurlic-protocol/SKILL.md) covers setup, everyday edits and review. The [design skill](skills/trurlic-design/SKILL.md) helps compare alternatives with the owner before changing a contract. The project instructions contain the same protocol.

**Codex.** Use `trurlic install --project` for [project instructions](https://developers.openai.com/codex/guides/agents-md/). To use [skills](https://developers.openai.com/codex/skills/) instead, run `trurlic install --skills .agents/skills` in the repository or `trurlic install --skills "$HOME/.agents/skills"` for your account. For [MCP](https://developers.openai.com/codex/mcp/), check `codex mcp list` first. If the name is free, run `codex mcp add trurlic -- trurlic serve`.

**Claude Code.** Run `trurlic install claude-code` once for both the MCP server and the skills in your user profile.

Repeat the same `trurlic install` command after upgrading. Add `--remove` to undo that installation.

### Keep agent files local

You can leave agent directories such as `.agents/` or `.claude/` out of Git in either placement. Install skills in your user directory or use Git's local `info/exclude` for private project files.

For decisions that need to work in every clone, anchor versioned code and name a versioned test. A local script can still be an explicit anchor or test. Name the file itself, such as `local/checks/test_api.py`. Trurlic checks that file without scanning the ignored directory. `apply` warns when Git ignores the file and still records the proposal.

Run `trurlic check` after changing local files. Git diffs omit them. If an accepted anchor is missing here and resolves in another linked worktree, `check` can report it as pending there. If it resolves nowhere, the check fails.

### Start with one existing file

A new graph has no decisions. A passing `check` tells you the graph is consistent. It says nothing about which design choices you have yet to record.

Pick a file you plan to change, for example `src/parser.rs`. You can start with this request.

> Read src/parser.rs and a caller or test. Which behavior does the caller rely on? Show me one alternative and what would break. Check for an existing decision before proposing a new one.

After confirming the choice, have the agent record it. Run `trurlic brief src/parser.rs` to see what the next agent will read. Run `trurlic ui` and open the printed URL to inspect the code under **System** and answer proposals under **Review**.

Without MCP, `trurlic map --frame src/parser.rs` lists the file's definitions. `trurlic apply --schema` prints the JSON Schema for the batch that `trurlic apply <file>` reads. In a new graph, add a component before its first decision in the same batch. Use the built-in `project` component for project-wide decisions.

### Optional commit gate

Run `trurlic install --git-hook` to check staged changes before commits and merges. The hooks report check findings and decisions awaiting your answer. To block commits, set `commit = "block"` under `[hooks]` in `.trurlic/project.toml`. The gate uses the stricter settings from `HEAD` and the staged file, including both lists of components under `[ownership] ask_first`. [Commit gate guide](https://trurlic-docs.pages.dev/guides/commit-gate/).

`install` never replaces a file, a hook or an MCP entry of yours. `--remove` with the same arguments takes away what was added; an instruction file loses its block and stays.

## How it works

The CLI and MCP share five operations.

| Tool | Purpose |
|---|---|
| `brief` | The decisions that bind a set of files or a component |
| `apply` | The one write: a batch of ops (record, revise, rename, merge, remove, repair anchors), committed together or refused whole |
| `accept` | Puts the proposed decisions to you in a form and writes your answers |
| `status` | The graph at a glance; on request the anchor findings, the queue of proposals, what each rule finds, one decision whole |
| `review` | What a change did to the decisions: the ones it touched, the rules it breaks, the anchors it leaves unresolved, the changed code no decision covers |

1. Before editing a file, the agent calls `brief` and works within the decisions it lists.
2. A choice no decision covers is recorded through `apply` as `proposed`.
3. `accept` asks you about each proposal: accept it, prefer one of its alternatives (the agent then revises it), or reject it. Where the client shows no form, answer with `trurlic accept --origin <change>` in a terminal or on the page `trurlic ui` serves.
4. Before it reports, the agent runs `trurlic review` and `trurlic check`.

Proposals bind immediately unless they ask you first. A rule or a component listed in `[ownership] ask_first` (by default `project`) requires your answer before the agent builds on it. During such a revision, the accepted choice still applies.

Only `accept` accepts. Under `shared` the graph's own history shows an acceptance a hand edit of the files wrote: `check` fails on it, and `accept` refuses until it is restored. Whoever rewrites or removes that history itself is not told from you. Under `tracked` your answer and a hand edit of the file write the same diff, which no tool can tell apart: `review` and the commit gate list each acceptance a change holds for you to judge.

Every tool result fits 24 KiB; a longer one is paged or names each cut in `truncated`.

Every tool has a command on the same code, and each command documents its arguments in `--help`: the [CLI reference](https://trurlic-docs.pages.dev/reference/cli/) lists them.

## Rules

A decision can carry a proof that `check` judges. A rule states which part of the code may name which. Take a crate where `src/c.rs` calls into `src/b.rs`:

```rust
pub(crate) fn g() {
    crate::b::f();
}
```

and an accepted decision that `c` stands alone:

```toml
# .trurlic/decisions/c-stands-alone.toml
component = "project"
choice = "c names nothing of the crate"
reason = "c is the module the others lean on, so it leans on none of them."
alternatives = [
    "Let c call b: rejected because b would then have to stay below c",
]
status = "accepted"
accepted_via = "cli"
origin = "c stands alone"
created = "2026-12-04T17:09:00.622203281Z"
anchors = [
    { file = "src/c.rs" },
]

[proof.rule]
nodes = [
    "src/c.rs",
]
```

```console
$ trurlic check
  error: rule of `c-stands-alone` is broken: `src/c.rs:2` names `src/b.rs`, outside what `src/c.rs` may name
error: 1 consistency error(s) found
```

A rule reads the paths Rust code writes and the dependencies a `Cargo.toml` states. It does not see macro output, method calls or fields. A file of Python, TypeScript, JavaScript, C or C++ leaves it undecided, and a file of a kind no resolver reads, such as a `.cu` kernel, is not read and not judged. `trurlic status --section rules` lists what every rule finds.

The other proof names a test, `proof = { test = { file = "tests/store.rs", symbol = "a_write_is_one_commit" } }`. The test count in `status` tells you how many decisions name a test. Read `check` for the findings. It reports an error for a known non-test and an `unverified` warning when it cannot identify the test form, including Python functions named `test_*`. Trurlic never runs tests.

The [rules guide](https://trurlic-docs.pages.dev/guides/rules/) has the rule's keys, layers and severities.

## Limits of the index

The index runs no preprocessor and expands no macro. An item a Rust macro invocation produces is no definition: anchor the macro, an item written outside the invocation such as a method in the type's `impl`, or the file. Before a C or C++ file is parsed, the macros the tree's own headers define as attributes, specifiers or a namespace's opening and closing are blanked; what a function-like macro writes, a macro defined outside the tree, and the segments of a namespace a macro opens stay unseen.

An anchor's symbol names each definition of its file whose path ends with it, so `open` names `Store::open` too, and where it is the whole path of one, that one alone. The [anchors guide](https://trurlic-docs.pages.dev/guides/anchors/) has the symbol grammar of each language, the findings and their repairs.

## License

[Apache-2.0](LICENSE)
