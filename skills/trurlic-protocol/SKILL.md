---
name: trurlic-protocol
description: "Use when adopting Trurlic in an existing project or starting a task in a project that uses it. Propose a first decision from existing code, read and record contracts, and review changes."
---

## Architecture decisions (Trurlic)

### Setup

When adopting Trurlic, run `trurlic status` at the project root. Reuse an existing graph. Only if the graph is missing, ask how the owner wants to version decisions.

- `trurlic init --placement tracked` for decisions versioned with the code. With permission, run `git add .trurlic`.
- `trurlic init --placement shared` for separate history. In Git, run it at the main worktree root.

Run `trurlic check` after setup.

### Before design or edits

Run `brief` or `trurlic brief --json <file>...` for the affected files. For project-wide rules run `trurlic brief --component project`. Pass each page's `"next"` as `"from_position"` (`--from-position` on the CLI). Read relevant decisions in full with `trurlic status --section decision --name <name>`.

Proposals bind too. If `brief` says to ask first, present options and a recommendation and wait for the owner before building on the proposal. On such a revision, the accepted choice still binds.

### Starting with existing code

When asked for a first decision or changing an undocumented contract, start with one file the owner plans to edit. An empty `brief` alone calls for no decision.

1. Check for an existing decision in the component. Use `trurlic map --frame <file>` to locate the definition. Read it alongside a caller, test or published contract.
2. Show what depends on the behavior, a real alternative and what it would break. Skip unsupported guesses. Record only what the owner confirms, as a proposal.
3. Reuse the component or add it before the decision in the same batch. Reserve the project component for project-wide rules. Repeat `brief` to verify the decision reaches the file.

### Recording and accepting

- Record contracts, including deliberate choices to keep existing behavior. State the reason and rejected alternatives. Anchor the enforcing code. Name the test or rule that checks the choice, or explain why neither can. Trurlic never runs tests.
- Use one `apply` batch (`trurlic apply <file>`) with a descriptive origin. Revise, rename or remove stale decisions in that batch. Use MCP `tools/list`, CLI `--help` or `trurlic apply --schema` for syntax. Optional `[quality]` rules in `.trurlic/project.toml` supplement the built-in checks.
- Prefer versioned anchors and tests for decisions that must work across checkouts. If `apply` reports an ignored path, confirm the local dependency with the owner. Never force-add a private file to clear a warning.
- Only the owner accepts through `accept` by name or origin. Without forms, ask them to run `trurlic accept --origin <origin>` in a terminal. Never edit acceptance by hand. If they prefer an alternative, revise through `apply` and ask again.

### Before reporting changes

Run `trurlic review` for the working tree (`--base` to include earlier commits, `--staged` for the index). Follow every affected decision or revise it through `apply`. Run `trurlic check` until it passes and inspect warnings. Require these steps of delegated agents and repeat them after integration.
