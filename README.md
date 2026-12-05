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
  <a href="SECURITY.md">Report a vulnerability</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="CHANGELOG.md">Changelog</a>
</p>

---

Trurlic keeps a project's architecture decisions next to its code and holds coding agents to them.

- **Decisions as files.** One TOML file per decision in `.trurlic/`: the choice, the reason, the rejected alternatives, and the code it is anchored to.
- **Delivered over MCP.** An agent reads the decisions on a file before it edits it, and records a new choice as a proposal.
- **Only you accept.** A proposal becomes an accepted decision through your answer, never the agent's. Under `shared` the graph's own history shows an acceptance no answer of yours wrote: `check` fails on it, and `accept` refuses until it is restored. Under `tracked` your answer and a hand edit of the file write the same diff, which no tool can tell apart: `review` and the commit gate list each acceptance a change holds for you to judge.
- **Checked without a model.** `trurlic check` fails when an anchor no longer resolves or the code breaks a rule a decision states.

Trurlic makes no LLM call. The reasoning is your agent's; the record and the checks are deterministic.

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

In the project's root:

```bash
trurlic init --placement tracked        # create .trurlic/
git add .trurlic                        # check fails until git tracks the graph
trurlic install claude-code             # register the MCP server and the skills, for your user
trurlic install claude-code --project   # write the protocol into the project's CLAUDE.md
trurlic install --git-hook              # optional: the commit gate
```

Then ask your agent for a design or a change, as usual.

**Placement.** `tracked` commits `.trurlic/` with the code; every clone and worktree carries its own. `shared` keeps it out of the project's git: one graph serves every worktree, with its own history in `.trurlic/.git`, one commit per write.

**Other MCP clients.** Register `trurlic serve` as a stdio server:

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

and write the protocol into the project's `AGENTS.md` with `trurlic install --project`.

**Commit gate.** The hooks `pre-commit` and `pre-merge-commit` run `trurlic hook pre-commit` on what the commit stages. It reports what `trurlic check` would find there, and each change to a decision that waits for your answer. It blocks nothing unless `.trurlic/project.toml` sets `[hooks] commit = "block"`, at `HEAD` or in the commit: the stricter of the two judges it.

`install` never replaces a file, a hook or an MCP entry of yours. `--remove` with the same arguments takes away what was added; an instruction file loses its block and stays.

## How it works

The agent works through five MCP tools:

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

A proposed decision binds like an accepted one. A decision that asks you first is not built on until you answer: one a rule holds, and one of a component listed in `[ownership] ask_first` (by default the project-wide decisions, `project`).

Every tool result fits 24 KiB; a longer one is paged or names each cut in `truncated`.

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

- `nodes`: the files or directories the rule judges, each alone. Its non-test code may name nothing outside itself.
- `names_only`: the nodes it may name after all.
- `ordered = true`: each node may also name the nodes listed before it.

A rule reads the paths Rust code writes and the dependencies a `Cargo.toml` states. It does not see macro output, method calls or fields, and a file of another language leaves it undecided. A broken rule of an accepted decision is an error; an undecided one is a warning; a rule of a decision you never accepted only notes. `trurlic status --section rules` lists what every rule finds.

The other proof names a test, `proof = { test = { file = "tests/store.rs", symbol = "a_write_is_one_commit" } }`. `check` verifies that it names a test; Trurlic never runs it.

## The files

```
.trurlic/
  project.toml              format_version, name, placement, [quality], [ownership], [hooks]
  components/<name>.toml    description
  decisions/<name>.toml     one decision; the file stem is its name
  .state/                   lock and index cache; kept out of git
```

The format is 0.6.0; `trurlic migrate` carries an older graph to it. A decision's keys:

| Key | Holds |
|---|---|
| `component` | A component's name, or `project` for a project-wide decision |
| `choice` | One line: the constraint |
| `reason` | Why it holds and what breaks without it |
| `alternatives` | The options rejected, each with why |
| `status` | `proposed` or `accepted`; with `accepted_via` (`elicitation`, `cli` or `ui`) once accepted, and `[accepted_text]` while a revision of an accepted decision waits |
| `origin` | The change that last wrote its text |
| `created` | When it was recorded |
| `anchors` | Where it applies: `{ file = "src/auth/token.rs", symbol = "sign" }`; the symbol is optional |
| `depends_on` | The decisions it builds on |
| `proof` | A rule or a test |
| `[removal]` | A removal or merge of an accepted decision that waits for you |

**Anchors.** `file` is a path from the code root, a file or a directory. `symbol` is a `::`-separated path of names from the outermost container:

| Source | Example |
|---|---|
| Rust, Python, TypeScript, JavaScript, C, C++ | `Store::open` |
| Rust trait impl | `Config::<Display>::fmt` |
| TOML or JSON key | `profile::release::panic` |
| Markdown heading, under its parents | `Install::From source` |
| Makefile target | `ci` |

**Limits of the index.** It runs no preprocessor and expands no macro. An item a Rust macro invocation produces is no definition: anchor the macro, an item written outside the invocation such as a method in the type's `impl`, or the file. Before a C or C++ file is parsed, the macros the tree's own headers define as attributes, specifiers or a namespace's opening and closing are blanked; what a function-like macro writes, a macro defined outside the tree, and the segments of a namespace a macro opens stay unseen.

**Hand edits** are legal. Every load validates the files, `trurlic check` reports what is wrong, and `trurlic fmt` rewrites each file in canonical form, so branches merge cleanly. `[quality]` in `project.toml` sets limits and patterns that `apply` holds every decision it writes to; [`examples/quality.toml`](examples/quality.toml) is a complete table.

## CLI

| Command | Purpose |
|---|---|
| `trurlic init --placement <tracked\|shared>` | Create `.trurlic/` in the current directory |
| `trurlic install` | The MCP entry and skills (`claude-code`), the protocol block (`--project`), the commit gate (`--git-hook`); `--remove` undoes each |
| `trurlic serve` | The MCP server, on stdio |
| `trurlic brief --json <file>...` | The `brief` tool's JSON; `--component <name>` for a component |
| `trurlic apply <file>` | A batch of ops from a JSON file, or `-` for stdin |
| `trurlic accept [<name>...] [--origin <change>]` | Answer the proposals on a terminal |
| `trurlic status` | The graph at a glance; `--section <name>` for one section |
| `trurlic review` | The work tree against where its branch forked; `--staged`, `--base`, `--range` |
| `trurlic check` | Validate the graph, its placement in git, its anchors and its rules; `--json` for the whole verdict |
| `trurlic map --json [<node>]` | The code tree a level at a time, with the decisions on each node; `--decisions`, `--frame <file>`, `--search <text>` |
| `trurlic fmt` | Rewrite each file of `.trurlic/` into canonical form |
| `trurlic migrate` | Carry `.trurlic/` to the current format; `--dry-run` shows what would change |
| `trurlic ui` | Serve the owner's page on 127.0.0.1:7387 (`--port` for another) |

`trurlic ui` prints an address carrying a token made at the server's start; a request without it gets nothing of the graph. The page shows the queue of proposals with what `check` finds, each decision whole, the code tree with its decisions, and a file with its decisions beside its lines, and it takes your answers.

Each command documents its arguments in `--help`; each tool in its description and schema, which `tools/list` gives every MCP client.

## License

[Apache-2.0](LICENSE)
