.PHONY: install test bench check fmt msrv audit links page ci setup clean

# ── Install ───────────────────────────────────────────────────────────────────
# Installs to ~/.local/bin/ — same location as install.sh for end users.

install:
	cargo install --path . --locked --root ~/.local
	@echo ""
	@echo "  ✓ trurlic installed to ~/.local/bin/trurlic"

# ── Setup ─────────────────────────────────────────────────────────────────────

setup:
	git config core.hooksPath .githooks
	@echo "  ✓ Git hooks installed"

# ── Format & Lint ─────────────────────────────────────────────────────────────

fmt:
	cargo fmt --all
	cargo clippy --workspace --all-targets --fix --allow-dirty --allow-staged -- -D warnings

check:
	cargo fmt --all -- --check
	cargo clippy --locked --workspace --all-targets -- -D warnings
	cargo clippy --locked --workspace --all-targets --all-features -- -D warnings

# ── Test ──────────────────────────────────────────────────────────────────────

# `failpoints` arms the crash sites in src/failpoint.rs; tests only.
test:
	cargo test --workspace --locked --features failpoints

# ── Bench ─────────────────────────────────────────────────────────────────────

# `bench` builds the seeded corpus and the in-process server the benches
# drive; without it, `cargo bench` has no bench target to run. Benches run
# locally only. Criterion compares each run with the previous one under
# target/criterion. Smoke run, each bench once:
# `cargo bench --features bench -- --test`. The git the benches start reads
# no system or user configuration, so a run times this machine alone.
bench:
	GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null cargo bench --locked --features bench

# ── MSRV ──────────────────────────────────────────────────────────────────────
# Every target and feature builds with the oldest compiler `rust-version` in
# Cargo.toml admits; keep the two in step, and the CI job's toolchain. The
# explicit `+1.90` overrides rust-toolchain.toml, which pins the newer
# development toolchain.

msrv:
	cargo +1.90 check --locked --workspace --all-targets --all-features

# ── Audit ─────────────────────────────────────────────────────────────────────
# Requires `cargo install cargo-deny`.

audit:
	cargo deny check

# ── Links ─────────────────────────────────────────────────────────────────────
# Requires lychee (https://github.com/lycheeverse/lychee) and the network.
# Every link of the README and of the two guides it links resolves: a
# relative one to a file, a `#fragment` to a heading, an external one to a
# page that answers.

links:
	lychee --no-progress --include-fragments README.md CONTRIBUTING.md SECURITY.md

# ── The page ──────────────────────────────────────────────────────────────────
# Requires Node 24, the version the CI job pins; `cargo build` needs none. The types of the
# routes' JSON equal the schemas the goldens pin, every module passes the
# strict type check, and the page's pure logic passes its unit tests.

page:
	cd ui && npm ci --ignore-scripts --no-audit --no-fund
	cd ui && node tools/types.js --check
	cd ui && npx tsc -p .
	cd ui && npx tsc -p logic
	cd ui && node --test test/*.test.js

# ── CI gate (run before pushing) ──────────────────────────────────────────────
# Exactly the targets the jobs of .github/workflows/ci.yml run, one a job;
# tests/ci.rs holds the two equal.

ci: check test page msrv audit links
	@echo "  ✓ All checks passed"

# ── Clean ─────────────────────────────────────────────────────────────────────

clean:
	cargo clean
