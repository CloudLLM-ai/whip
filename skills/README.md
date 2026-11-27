---
name: skills-index
description: Index of all skills in this folder. Read this first to find the right skill for the task.
---

# Whip Project Skills

Project-local skills for agents and humans working on Whip. Same convention as
cloudllm-ai/mentisdb and cloudllm-ai/cloudllm: one markdown file per skill,
YAML frontmatter (`name`, `description`, `triggers`), and an append-only
`## Version history` at the bottom.

## How to use this folder

For humans: scan the list, read each frontmatter `description`, and follow
the `triggers` to see when a skill applies.

For agents: read the frontmatter. If your task matches a `triggers` phrase,
load the full skill before you start.

## Skill list

### Whip-specific

- **`whip-architecture.md`**: crate layout and boundaries (`whip-core`,
  `whip-memory`, `whip-macos`, `whip`, `fuzz/`), the helper contract every
  platform follows, memory on one MentisDB chain, the prompt envelope, and
  where new code goes. Triggers: "architecture", "where does this go",
  "add a platform", "new crate", "prompt envelope", "memory", "mentisdb".
- **`whip-models.md`**: models through cloudllm: the local runtime
  (`LocalClient`, llama.cpp), the catalog and anonymous Hugging Face
  downloads, cloud providers, the planner turn, action tools, tok/s, and
  what to upstream to cloudllm. Triggers: "model", "local model", "llama",
  "hugging face", "download", "provider", "cloudllm", "tok/s", "tool call".
- **`whip-engineering.md`**: the gates (`make clippy`, tests in `tests/`,
  rustdoc-as-manual, coverage ≥ 90% on the library crates, fuzzing),
  the pre-push hook,
  changelog and commit conventions. Triggers: "implement", "fix bug",
  "write tests", "coverage", "clippy", "commit", "review".
- **`whip-release.md`**: version bump, tag, the release workflow and the
  installers it builds (.dmg/.pkg, .msi, .deb/.rpm/.AppImage). Triggers:
  "release", "tag", "installer", "package", "dmg", "msi", "deb".

### Shared Rust skills (from cloudllm-ai/mentisdb)

- **`rust-engineer.md`**: house Rust standards (KISS, warning-free clippy,
  tests outside `src/`, rustdoc as manual, enums over strings, typed errors,
  regression test for every bug, changelog by impact), adapted to Whip.
  Triggers: "rust engineer", "implement rust", "fix rust bug", "clippy",
  "public API", "write tests", "review rust".
- **`rust-fuzzing.md`**: cargo-fuzz + `arbitrary`, invariants beyond "no
  panic", model-based targets, findings into stable regression tests, a
  nightly-only `fuzz/` package outside the stable gates. Copied unchanged.
  Triggers: "fuzz", "cargo fuzz", "fuzz target", "corpus", "untrusted input".

Not copied (MentisDB-specific or not yet relevant): `engineering-pipeline.md`
and `hotfix-release.md` (crates.io/Docker release flow; Whip's release lives in
`whip-release.md`), `cookbook-as-test.md` (Whip has no HTML cookbook; doctests
cover examples), `rust-concurrency-patterns.md` and
`rust-criterion-benchmarking.md` (no shared-state service or hot path yet;
copy them when that changes).

## Version history

- **2026-11-26**: Initial index with the Whip skills and the shared Rust skills.
- **2026-11-27**: Architecture and engineering entries mention memory (MentisDB).
