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
