# Whip Standards

Whip follows the same engineering bar as `cloudllm` and `mentisdb`.
Start with `skills/README.md`; load `rust-engineer`, `whip-engineering` and
`whip-architecture` before changing code.

- `make clippy` must pass (fmt + clippy, `-D warnings`) before every commit;
  the pre-push hook enforces it (`make install-hooks`).
- Tests live in each crate's `tests/`, not in `src/`.
- Every public item has rustdoc (`missing_docs` is a workspace lint).
- whip-core and whip-memory coverage stays ≥ 90% (`make coverage`).
- Memory is one MentisDB chain per user (key `whip`); distinguish entries by
  type and tag, never by adding chains (skills/whip-architecture.md, "Memory").
- New behavior needs tests; input from outside the process needs a fuzz target.
- Update `changelog.txt` under `UNRELEASED`, sorted by impact.
- License: MIT (LICENSE). Keep the Cargo `license` fields and the packaging
  metadata (.deb, .rpm, wix, Info.plist) in sync with it.
- Dependency direction: `whip` → `whip-macos` → `whip-core` and
  `whip` → `whip-memory` → `whip-core`; never the reverse. Only whip-memory
  depends on mentisdb.
