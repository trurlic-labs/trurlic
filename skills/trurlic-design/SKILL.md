---
name: trurlic-design
description: "Use before adding or changing a contract in a Trurlic project. Compare options with the owner, record the design and resolve conflicts with existing decisions."
---

## Designing with Trurlic decisions

Use `trurlic-protocol` for setup, existing code and final checks.

1. Run `brief` for the affected files, then `trurlic brief --component <name>` for each affected component. Read each decision the design could change and those that depend on it.
2. Keep one decision per question. If a decision already answers it, revise that decision.
3. Present two to four options and their costs, starting with your recommendation. Wait for the owner's choice before building on it.
4. Name a test that checks the choice or a rule that expresses it. If neither applies, explain why in the reason.
5. Record the agreed decisions and revisions in one `apply` batch with a descriptive origin. For revisions, merges and removals, put the choices you read in `"expects"`. The batch will fail if a choice has changed.
6. Resolve the collisions that `apply` reports.
   - Tell the owner which accepted decisions await their answer after a revision, removal or merge, and why.
   - For a shared anchor, read both decisions. Keep both if they answer different questions. Otherwise merge them or narrow their scope.
   - For a likely duplicate, revise the existing decision or clarify how the choices differ.
   - For an ignored anchor or test, choose a versioned file that enforces the same contract across checkouts. Keep a local file only if the owner confirms the dependency.
7. Implement the design and run the protocol's final checks. Call `accept` with the origin for the owner's answers. If they prefer an alternative, revise through `apply` and ask again.
