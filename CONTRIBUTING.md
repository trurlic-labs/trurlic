# Contributing to Trurlic

## Issues

Report a security vulnerability privately, as [SECURITY.md](SECURITY.md) says, never in a public issue.

Report a bug as a GitHub issue with the output of `trurlic --version`, your platform and the steps that reproduce it. Open an issue before you write code for a feature: a change to the `.trurlic/` format, an MCP tool or a command changes a contract others rely on.

## Setup

You need [rustup](https://rustup.rs), `git` and `make`. `rust-toolchain.toml` pins the toolchain the repository is built and linted with, Rust 1.100 with rustfmt and clippy; the crate itself builds on Rust 1.90 or newer. `make msrv` needs that toolchain (`rustup toolchain install 1.90`), `make audit` needs `cargo install cargo-deny`, `make page` needs Node 24, and `make links` needs [lychee](https://github.com/lycheeverse/lychee) and the network.

```bash
git clone https://github.com/trurlic-labs/trurlic.git
cd trurlic
make setup    # git uses .githooks/, whose pre-commit runs make check
```

## Checks

| Command | Runs |
|---|---|
| `make check` | rustfmt's check and clippy, with default and with all features, warnings denied |
| `make test` | the unit and integration tests, with the `failpoints` feature |
| `make page` | the owner's page: its route types against the schemas, the strict type check, its unit tests |
| `make msrv` | `cargo check` of every target and feature on Rust 1.90, the `rust-version` |
| `make audit` | `cargo deny check`: advisories, licenses, bans and sources |
| `make links` | lychee over the links of the README, this file and `SECURITY.md`, fragments included |
| `make ci` | `check`, `test`, `page`, `msrv`, `audit` and `links`, the targets the jobs of `ci.yml` run, one a job: run it before you push |
| `make bench` | the criterion benches over a seeded corpus, locally only |
| `make fmt` | rustfmt, then clippy's automatic fixes |

One test by name: `cargo test --locked --features failpoints <name>`.

## Changes

1. Branch from `master`, the branch named for its type: `feat/<subject>`, `fix/<subject>`.
2. Read `CLAUDE.md`: the module map, the invariants and where each rule lives.
3. This repository records its own architecture decisions in `.trurlic/`. Read those on the files you change, with `cargo run -q -- brief --json <file>...`, and follow them; a decision your change makes stale is revised through `trurlic apply` in the same pull request.
4. A change to the on-disk format raises `FORMAT_VERSION` in `src/store/model/schema.rs` and appends the step that reaches it to `src/store/format/migration/steps.rs`, with a fixture under `tests/fixtures/formats/`.
5. Before you open the pull request against `master`: `make ci`, then `cargo run -q -- review` and `cargo run -q -- check`.

Commits follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), `<type>(<scope>): <subject>`, the scope naming the module or the area changed:

```
fix(store): waiters take the lock in the order they came, under any number of sessions
feat(hook): a pre-commit gate that judges the staged side by the decisions, installed by install --git-hook
```

## Code style

The lints are the rules: `[lints]` in `Cargo.toml` and `clippy.toml`, each held by a seeded violation in `tests/lints.rs`. Outside tests, no `unsafe`, `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!` or `dbg!`; no `HashMap` or `HashSet`; output only through `console`'s `out!` and `diag!`; the clock only through `Timestamp::now`. An exception is `#[expect(lint, reason = "...")]` at its site; `#[allow]` is refused. Errors are `thiserror` types.
