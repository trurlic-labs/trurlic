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

- **Decisions as files.** Each TOML file in `.trurlic/` records a choice, its reason, the alternatives you rejected and the code it applies to.
- **CLI and MCP.** An agent reads the decisions on a file before editing it and proposes new choices as it works.
- **Only you accept.** Review proposals in the terminal, in your browser or in your agent's approval form.
- **Checked without a model.** `trurlic check` reports broken rules and references to code that no longer exists.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/trurlic-labs/trurlic/master/install.sh | bash
```

[Releases](https://github.com/trurlic-labs/trurlic/releases) support Linux x86_64 and aarch64 with glibc 2.35 or newer. The installer uses `curl`, `sha256sum`, `tar`, `minisign` and `jq` to download and verify the archive.

To build from source, use Rust 1.90 or newer and a C compiler.

```bash
cargo install --locked --git https://github.com/trurlic-labs/trurlic
```

Keep Git on your `PATH`.

## Quick start

Run `trurlic status` in the project root. If it finds a graph, run `trurlic check` and skip initialization. If the graph is missing, create one.

```bash
trurlic init --placement tracked
git add .trurlic
trurlic check
```

**Placement.** With `tracked`, commit decisions alongside the code. To share one local graph across linked worktrees, use `trurlic init --placement shared` at the main worktree root and leave `.trurlic/` out of Git. [Placement guide](https://trurlic-docs.pages.dev/guides/placement/).

**Agent setup.** Run `trurlic install --project` for `AGENTS.md` or `trurlic install claude-code --project` for `CLAUDE.md`. To keep agent files private, install the [protocol](skills/trurlic-protocol/SKILL.md) and [design](skills/trurlic-design/SKILL.md) skills in your user profile. See [Codex](https://trurlic-docs.pages.dev/integrations/codex/), [Claude Code](https://trurlic-docs.pages.dev/integrations/claude-code/) or [other agents](https://trurlic-docs.pages.dev/integrations/other-clients/).

**First decision.** Pick a file you plan to change and ask your agent.

> Read src/parser.rs and one caller. What does the caller rely on? Check for an existing decision. If none covers this behavior, show me one alternative and what would break.

Once you agree on the choice, ask the agent to record a proposal. Run `trurlic ui` to review it or follow the [terminal walkthrough](https://trurlic-docs.pages.dev/getting-started/).

## How it works

The [CLI](https://trurlic-docs.pages.dev/reference/cli/) and [MCP](https://trurlic-docs.pages.dev/reference/mcp-tools/) share five tools.

| Tool | Purpose |
|---|---|
| `brief` | Read the decisions that apply to files or a component. |
| `apply` | Record or revise decisions in one atomic batch. |
| `accept` | Ask the owner about proposals and save the answers. |
| `status` | Inspect decisions, pending proposals and check findings. |
| `review` | See which decisions a change affects and what code they leave uncovered. |

Proposals apply immediately unless they require your answer first. By default, decisions with a rule and project-wide decisions [ask first](https://trurlic-docs.pages.dev/guides/accept/).

## Rules

Trurlic uses its own [dependency rule](.trurlic/decisions/budget-names-nothing-of-the-crate.toml) to keep `budget` independent. Tools rely on it to limit their output. Importing a tool back into `budget` would create a cycle.

```bash
trurlic brief src/budget.rs
trurlic check
```

The brief shows the rule. Add `use crate::tools;` to `src/budget.rs` and the check fails on that line. A decision can also [name a test](https://trurlic-docs.pages.dev/guides/rules/). Trurlic looks it up. Run the test separately to verify behavior.

## Limits of the index

Trurlic indexes Rust macro definitions without expanding invocations. In C and C++, it skips known attribute, specifier and namespace macros without running a preprocessor. Definitions generated by function-like macros stay invisible. [Anchor](https://trurlic-docs.pages.dev/guides/anchors/) the macro, a definition outside the invocation or the file itself.

## License

[Apache-2.0](LICENSE)
