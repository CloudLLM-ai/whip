---
name: whip-engineering
description: >
  How Whip is built, tested and gated: make targets, lints, tests-in-tests/,
  rustdoc-as-manual, coverage ≥ 90% on whip-core, fuzzing, the pre-push hook,
  CI workflows, changelog and commit conventions. Load before writing code,
  tests or commits.
triggers:
  - implement
  - fix bug
  - write tests
  - coverage
  - clippy
  - pre-push
  - ci
  - commit
  - review
---

# Whip Engineering

## Setup (once per clone)

```bash
rustup component add clippy rustfmt llvm-tools-preview
rustup target add aarch64-apple-darwin x86_64-pc-windows-msvc   # make check-all
rustup toolchain install nightly                                 # fuzzing
cargo install cargo-llvm-cov cargo-fuzz
make install-hooks                                               # pre-push runs make clippy
```

## Gates (all must pass before a commit or push)

| Gate | Command | Notes |
|------|---------|-------|
| Format + lint | `make clippy` | `cargo fmt`, then clippy `--workspace --all-targets --all-features -D warnings` (release profile) |
| Cross-OS lint | `make check-all` and clippy with `--target aarch64-apple-darwin` / `x86_64-pc-windows-msvc` | macOS/Windows code is checked from Linux; CI `lint` job runs it |
| Tests | `make test` | unit + integration (`tests/`) + doctests |
| Docs | `make doc` | `RUSTDOCFLAGS=-D warnings`: missing docs or broken links fail |
| Coverage | `make coverage` | whip-core only; floors 90% functions / regions / lines; table in `target/coverage/summary.md` |
| Fuzz regression | `make fuzz-build fuzz-replay` | nightly; replays `fuzz/corpus/*` |

The `.githooks/pre-push` hook runs `make clippy` and blocks the push if it
fails or if `cargo fmt` changed files. Bypass (`--no-verify`) only in an
emergency, and say so in the PR.

## Lints (workspace `[workspace.lints]`)

`missing_docs`, `unsafe_op_in_unsafe_fn`, `clippy::unwrap_used`,
`clippy::dbg_macro`, `clippy::todo`, all as warnings, which `-D warnings`
turns into errors. Every crate has `[lints] workspace = true`.

## Tests

- Each crate's tests live in `crates/<crate>/tests/*.rs`. Name tests as
  sentences: `focus_log_collapses_repeated_activation_of_the_same_app`.
- Each test file starts with a `//!` line saying what it covers (required by
  `missing_docs`).
- Use `expect("why")` / `expect_err("why")`, not `unwrap()`.
- Envelope changes: update `tests/data/envelope-v0.golden.txt` deliberately,
  never by pasting the new output.
- Golden and data files must stay LF on every OS. `.gitattributes` sets
  `* text=auto eol=lf` because Windows runners check out with
  `core.autocrlf=true`; without it the golden file arrives as CRLF and the
  byte-exact test fails only on Windows. Reproduce on Linux with
  `git -c core.autocrlf=true clone …`. Mark new binary assets in
  `.gitattributes`.
- `crates/whip/tests/cli.rs` runs the real binary. Stdin-mode tests are
  skipped on macOS because they start AppKit.

## Coverage

`make coverage` uses `cargo llvm-cov` on stable over `whip-core`, then
`scripts/coverage_gate.py` (adapted from mentisdb) prints the table and fails
below the floors in the Makefile. Floors only go up. Platform crates are OS
glue covered by the CLI tests and manual runs, not by the gate.

## Fuzzing

See `rust-fuzzing.md`. Targets: `prompt_envelope` (unique tags, one line per
entry, no raw markup), `focus_log` (model-based against a `Vec`),
`options_parse` (typed error or positive sizes). CI replays the corpus on
every push and fuzzes each target 5 minutes daily (`.github/workflows/fuzz.yml`),
uploading `fuzz/artifacts/<target>` on failure. Every finding becomes a test
in `crates/whip-core/tests/`. The fuzz Makefile targets pass
`--target $(FUZZ_TRIPLE)` (the nightly host triple) because CI's prebuilt
cargo-fuzz is a musl binary that would otherwise build for musl.

## CI workflows

- `ci.yml`: lint (fmt, clippy incl. macOS/Windows targets, rustdoc), tests on
  ubuntu/macos/windows, MSRV `cargo check` on 1.90.
- `coverage.yml`: `make coverage`, summary + HTML artifact.
- `fuzz.yml`: replay on push/PR, daily fuzzing on schedule.
- `release.yml`: installers on `v*` tags (see `whip-release.md`).

## Changelog and commits

- `changelog.txt`: bullet under `UNRELEASED`, prefix `feat(scope):`,
  `fix(scope):`, `test(scope):`, `docs(scope):`, `ci:`, `chore:`; say what
  changed and why it matters; sort the block by impact.
- Commits: Conventional-style subject (`feat(core): ...`), body explains why.
  Author and committer `Angel Leon <gubatron@gmail.com>`. Commits written with
  an agent end with a blank line and
  `Co-authored-by: Canuto (Grok Bot) <canuto@grokbot.invalid>`.
- Run `make clippy` before every commit.

## Version history

- **2026-11-26**: Initial engineering skill for the Rust scaffold.
