## Designing with Trurlic decisions

Follow these steps when a task adds or changes a contract, before you write its code. The skill `trurlic-protocol` holds the rules they follow; a tool's arguments and result are in its description, and the bar a decision meets is `[quality]` in `.trurlic/project.toml`.

1. Read first. Run `brief` with the files the task touches and the directory of its component. Read whole each decision your design could change, and the decisions that depend on it.
2. One question, one decision. Split the design into the questions it answers, and record each as one decision. A question a decision already answers is a revision of that decision, never a second one.
3. Ask before you build. Put every choice to the owner before you build on it: the question, two to four options with what each costs, and your recommendation first. Wait for the answer; a choice `brief` marks as asking first is never settled without it.
4. Record what was agreed, in one batch. One `apply` holds every decision and revision of the task, under one origin that names the change in words. On an op that revises, merges or removes a decision you read, state the choice you read as its expects, so that a change made since is refused instead of overwritten.
5. Prove what can be proved. Name a test as the proof where a test holds the choice, a rule where the rule's form can state it, and say in the reason where neither can.
6. Resolve the collisions before you go on. The result of `apply` lists them:
   - an accepted decision revised, removed or merged: tell the owner which and why, since it waits for their answer;
   - a shared anchor: read the other decision; when it answers the same question, merge the two or revise yours to its own question, else keep both;
   - a likely duplicate: revise the existing decision instead of keeping two, or revise them until they read apart.
7. Build, close and ask. Build the code and close the task as the protocol says, then call `accept` with the origin. An alternative the owner prefers comes back as a prompt: revise to it through `apply`, then call `accept` again.
