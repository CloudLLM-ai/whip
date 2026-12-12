---
name: rust-engineer
description: >
  Rust engineering standards for writing, reviewing and fixing Whip code.
  Adapted from cloudllm-ai/mentisdb skills/rust-engineer.md (same bar, Whip
  paths). Load before implementing features, fixing bugs, adding public API
  or reviewing Rust changes. For parsers and untrusted input, also load
  rust-fuzzing. For Whip's gates and commands, also load whip-engineering.
triggers:
  - rust engineer
  - rust coding style
  - implement rust
  - fix rust bug
  - clippy
  - public API
  - write tests
  - review rust
---

# Rust Engineer Skill (Whip)

## whip review checklist

Trace a hotkey request through focus capture, prompt construction, cancellation and result delivery. Switch applications mid-request and verify stale output cannot target the new window. Use a recording executor in tests and keep raw focus logs out of diagnostics.

Record the smallest failing fixture, the command run, the observed result and any platform or feature left untested.

## Companion skills

| Skill | When |
|-------|------|
| [`whip-engineering.md`](whip-engineering.md) | The exact gates, commands, coverage floors, hook, commit format |
| [`whip-architecture.md`](whip-architecture.md) | Which crate or module a change belongs in |
| [`rust-fuzzing.md`](rust-fuzzing.md) | Anything that parses input from outside the process (envelope fields, CLI args, future IPC) |

## Non-negotiables

1. **Warning-free builds.** `make clippy` (cargo fmt + clippy `--all-targets
   --all-features -D warnings`) is the gate, also for the macOS and Windows
   code (`make check-all` cross-checks from Linux). No `#[allow]` without a
   written reason next to it.
2. **Tests live outside production modules.** Integration tests under each
   crate's `tests/`; no `#[cfg(test)] mod tests` in `src/`. Tests see only
   the public API, which keeps the API honest.
3. **Every bug fix needs a regression test** that fails without the fix.
4. **Public surface is a manual.** `missing_docs` is a workspace lint (an
   error under `-D warnings`). Every exported item gets rustdoc; crates and
   modules get `//!` overviews; prefer a runnable `# Examples` doctest. Document
   `# Errors` and invariants.
5. **Correct by construction.** Enums and newtypes over strings
   (`Platform`, `Role`, `InputMode`); typed error enums implementing
   `Display` + `Error` (`OptionsError`, `ProviderError`, `HotKeyError`), not
   `String` errors in library code.
6. **Update `changelog.txt`** under the top (`UNRELEASED`) block, sorted by
   impact (security, user-facing bugs, features, performance, tests and
   refactors, docs and chores).

## Design bias (KISS + robust)

- Small functions, obvious control flow, no clever macros.
- Co-locate types used together. One coherent module over scattered helpers.
- Platform crates are thin OS glue. Anything that can be platform-neutral goes
  in `whip-core`, where it is tested and fuzzed.
- `unsafe` only at FFI boundaries (objc2 / Win32 / X11), each block with a
  `// SAFETY:` comment saying why it holds.
- No `unwrap()` outside tests (`clippy::unwrap_used` is on). Recover from a
  poisoned mutex with `PoisonError::into_inner` rather than panic.
- Comment the *why* (threading, OS quirks, security), not the what.
- No new dependency without a reason; prefer std. `whip-core` depends only
  on `humantime`.

## Documentation style

```rust
//! Module overview: what this is and when to use it.

/// One-line summary.
///
/// Policy, invariants, failure modes.
///
/// # Examples
///
/// ```
/// use whip_core::FocusLog;
/// let log = FocusLog::new(10);
/// assert!(log.is_empty());
/// ```
pub fn example() {}
```

## Implementation checklist

| Step | Action |
|------|--------|
| 1 | Read neighboring modules for naming, error and layout patterns |
| 2 | Extend an existing type before adding a parallel abstraction |
| 3 | `Result` + domain error enum with `Display` + `Error` |
| 4 | Add or update tests under the crate's `tests/` |
| 5 | Input from outside the process? Add or extend a fuzz target |
| 6 | `make clippy`, `make test`, `make coverage` (whip-core changes) |
| 7 | Update rustdoc and `docs/` if a contract changed (e.g. `docs/prompt-format.md`) |
| 8 | `changelog.txt` entry under `UNRELEASED`, re-sorted by impact |

## Anti-patterns

- Stringly-typed platforms, roles or modes where an enum fits
- Large test modules inside `src/`
- `unwrap()` in non-test code; `unsafe` without a `SAFETY` comment
- Platform logic duplicated across helpers instead of moved into `whip-core`
- Changing the envelope without bumping `prompt::VERSION`, the golden file
  and `docs/prompt-format.md` together
- Drive-by refactors unrelated to the task
- Shipping a change without a changelog line

## Version history

- **2026-11-26**: Adapted from cloudllm-ai/mentisdb `skills/rust-engineer.md`
  (2026-10-30 version) for Whip: same non-negotiables, Whip crates, lints and
  commands; dropped MentisDB-specific storage, auth and HTTP rules.
