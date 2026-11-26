---
name: whip-architecture
description: >
  Whip's architecture: the Cargo workspace, what each crate owns, the
  contract every platform helper follows, the prompt envelope, and where new
  code goes. Load before adding a module, crate, platform backend or provider.
triggers:
  - architecture
  - where does this go
  - add a platform
  - windows helper
  - linux helper
  - new crate
  - prompt envelope
  - model provider
---

# Whip Architecture

## Workspace

```text
crates/
  whip-core/    platform-neutral library; all logic that can be tested on any OS
  whip-macos/   macOS glue (objc2 / AppKit / global-hotkey); empty on other OSes
  whip/         the `whip` binary: parses options, picks src/platform/<os>.rs
fuzz/           nightly-only cargo-fuzz package, its own workspace (excluded)
docs/           prompt-format.md (envelope spec), platforms/*.md
packaging/      Info.plist, .desktop file, icon used by the installers
scripts/        coverage gate, macOS and AppImage packaging
skills/         these skills
```

Dependency direction is one way: `whip` → `whip-macos` → `whip-core`.
`whip-core` never depends on a platform crate.

## whip-core modules

| Module | Owns |
|--------|------|
| `focus` | `FocusEvent`, `FocusLog` (bounded, collapses repeat activations, most recent last; `recent(n)` returns most recent first) |
| `prompt` | `Platform`, `render()`: the v0 envelope. Escapes `& < >`; focus fields kept to one line |
| `provider` | `ModelProvider` trait, `Message`/`Role`/`ModelRequest`/`ModelResponse`, `ProviderError`, `EchoProvider` |
| `harness` | `Harness`: envelope + provider call. Routing, compaction, permission gating and recovery grow here |
| `options` | CLI parsing shared by every helper (`parse`, `Options`, `InputMode`, `OptionsError`, `USAGE`) |
| `output` | Today's sink: `write_record` (envelope + `---`) and `serve_lines` (stdin mode) |

## The helper contract

Every platform module in `crates/whip/src/platform/` provides
`run(Options) -> Result<(), String>` and:

1. tracks app focus into a `FocusLog` (never logging itself);
2. owns the hotkey and prompt UI (`InputMode::HotKey`) or reads stdin
   (`InputMode::Stdin`);
3. renders each request with `Harness::render` and writes it with
   `output::write_record`. **No model call yet.**

Status: macOS implements all three (`whip-macos`: `FocusTracker`, `HotKey`,
`PromptPanel`, `run_app`). Windows and Linux share `stdin_only.rs`: stdin
mode with an empty focus log; hotkey mode exits with an error. Plans:
`docs/platforms/windows.md`, `docs/platforms/linux.md`.

### macOS threading

AppKit objects are main-thread only (`MainThreadMarker`). The focus observer
and panel callbacks run on the main thread. The log is an
`Arc<Mutex<FocusLog>>` (`SharedFocusLog`) so the stdin thread can read it.
global-hotkey wants a `Send + Sync` handler, so the action is kept in a
main-thread `thread_local!` and looked up from the handler.

## The prompt envelope

Spec: `docs/prompt-format.md`. Pinned by
`crates/whip-core/tests/data/envelope-v0.golden.txt` and fuzzed by
`fuzz/fuzz_targets/prompt_envelope.rs`. Any change to its shape bumps
`prompt::VERSION` and updates the spec, the golden file and the fuzz
invariants together.

## Adding things

- **A platform backend:** new `crates/whip-<os>` crate for the OS glue (gate
  the whole crate with `#![cfg(target_os = ...)]` like `whip-macos`), wire it
  in `crates/whip/src/platform/<os>.rs`, keep the helper contract.
- **A model provider:** implement `ModelProvider` in `whip-core` (or a
  `whip-provider-<name>` crate if it pulls heavy deps). Routing between
  providers is harness policy, not provider code.
- **Anything parsing outside input** (IPC messages, config files): put it in
  `whip-core`, give it typed errors, tests in `tests/` and a fuzz target.

## Version history

- **2026-11-26**: Initial architecture skill for the Rust scaffold.
