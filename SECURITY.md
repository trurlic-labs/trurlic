# Security Policy

## Supported versions

Only the latest release receives security fixes.

## Reporting a vulnerability

Do not open a public issue. Report it through [GitHub's private vulnerability reporting](https://github.com/trurlic-labs/trurlic/security/advisories/new), or by email to m2papierz@gmail.com with the subject `[Trurlic Security]`. Include what an attacker gains, the steps or a proof of concept that show it, and the version it affects.

A report is acknowledged within 48 hours and assessed within 5 business days. It is disclosed once its fix is released, and the release notes credit the reporter unless they ask otherwise. Research done in good faith, that harms no one's data or service beyond what shows the vulnerability, and that is reported here before any disclosure, is welcome, and no legal action follows it.

## Scope

Trurlic runs on the machine of the person who uses it; it listens on the loopback interface alone and calls no network service. In scope:

- The graph: the read and write of `.trurlic/` (validation of any file there, a hand-edited or hostile one included, the atomic commit, the lock, a file whose name another process could replace) and a shared graph's own git repository, `.trurlic/.git`.
- `trurlic serve`: the MCP server on stdio and the tool calls it parses.
- `trurlic ui`: the HTTP server on 127.0.0.1 and its token. A page of another site, or a process of another account of the machine, that reads or writes the graph without the address `trurlic ui` printed is a vulnerability.
- The commit gate: the git hooks `trurlic install --git-hook` writes and the `trurlic hook pre-commit` they run.
- `trurlic install`: the skills it writes into Claude Code's profile, the block it writes into an instruction file, the hooks, and the `claude` CLI it runs.
- The code index: the parse of the project's files, through the vendored tree-sitter runtime and its bounds patch, and its cache under `.trurlic/.state/`.
- The `git` processes Trurlic runs and the configuration it gives them.
- `install.sh` and the checksums and signatures of release archives.

Out of scope:

- What the project's own git configuration runs: the clean filter, filter process and `core.fsmonitor` that git runs during a review and the commit gate, as under `git status`.
- The refusal of `accept` without a form or a terminal. It keeps an ordinary call from accepting by mistake and is no boundary: a process that poses as a client with forms, or opens a pseudo-terminal, answers as the owner would, and a hand edit of a decision's `status` is legal.
- The token's cookie: a browser sends a host's cookies to each of its ports, so a server another account runs on another port of 127.0.0.1 learns the token if this browser opens one of its pages.
- The coding agents and MCP clients that read Trurlic's output, and the text of the decisions.
