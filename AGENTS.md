# Whip Standards

Whip follows the same engineering bar as `cloudllm` and `mentisdb`.
Start with `skills/README.md`; load `rust-engineer`, `whip-engineering` and
`whip-architecture` before changing code.

- `make clippy` must pass (fmt + clippy, `-D warnings`) before every commit;
  the pre-push hook enforces it (`make install-hooks`).
- Tests live in each crate's `tests/`, not in `src/`.
- Every public item has rustdoc (`missing_docs` is a workspace lint).
- whip-core coverage stays ≥ 90% (`make coverage`).
- New behavior needs tests; input from outside the process needs a fuzz target.
- Update `changelog.txt` under `UNRELEASED`, sorted by impact.
- License: MIT (LICENSE). Keep the Cargo `license` fields and the packaging
  metadata (.deb, .rpm, wix, Info.plist) in sync with it.
- Dependency direction: `whip` → `whip-macos` → `whip-core`; never the reverse.
