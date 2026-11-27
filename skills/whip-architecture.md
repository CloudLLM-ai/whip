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
  - memory
  - mentisdb
  - remember
---

# Whip Architecture

## Workspace

```text
crates/
  whip-core/    platform-neutral library; all logic that can be tested on any OS
  whip-memory/  the MentisDB-backed `Memory` (the only crate that depends on mentisdb directly)
  whip-models/  model catalog, Hugging Face downloads (anonymous, resumable, sha256), model cache
  whip-llm/     models through cloudllm: LocalClient + LlamaEngine (feature `llama`), cloud
                clients, CloudllmProvider (planner turn), action tools (skills/whip-models.md)
  whip-macos/   macOS glue (objc2 / AppKit / global-hotkey); empty on other OSes
  whip/         the `whip` binary: parses options, opens memory, picks src/platform/<os>.rs
fuzz/           nightly-only cargo-fuzz package, its own workspace (excluded)
docs/           prompt-format.md (envelope spec), platforms/*.md
packaging/      Info.plist, .desktop file, icon used by the installers
scripts/        coverage gate, macOS and AppImage packaging
skills/         these skills
```

Dependency direction is one way: `whip` → `whip-macos` → `whip-core`,
`whip` → `whip-memory` → `whip-core`, and `whip` → `whip-llm` → `whip-models`
→ `whip-core` (whip-llm also depends on cloudllm). `whip-core` never depends
on a platform crate, mentisdb, cloudllm or llama.cpp; it stays at one
dependency (humantime). Its `ModelProvider` is a thin synchronous seam;
the real implementation is `whip_llm::CloudllmProvider`.

## whip-core modules

| Module | Owns |
|--------|------|
| `focus` | `FocusEvent`, `FocusLog` (bounded, collapses repeat activations, most recent last; `recent(n)` returns most recent first) |
| `memory` | `Memory` trait (`&self`, `Send + Sync`), `MemoryKind` (focus, command, preference, fact) and its `whip:<kind>` tags, `MemoryEntry`, `CommandOutcome`, `RecallQuery`, `MemoryError`, `InMemory`, `focus_text`/`parse_focus_text`, `restore_focus`, `Directive` (`/prefer`, `/remember`) |
| `paths` | `data_dir`, `memory_dir`, `models_dir` (pure, tested for every OS), `default_memory_dir()`, `default_models_dir()` |
| `prompt` | `Platform`, `render()`: the v1 envelope (focus history, memories, request). Escapes `& < >`; focus and memory entries kept to one line; memory text capped at 280 chars |
| `provider` | `ModelProvider` trait, `Message`/`Role`/`ModelRequest`/`ModelResponse`, `ProviderError`, `EchoProvider` |
| `harness` | `Harness`: directives, recall, envelope, provider call, command + outcome recorded. Routing, compaction, permission gating and recovery grow here |
| `options` | CLI parsing shared by every helper (`parse`, `Options`, `InputMode`, `OptionsError`, `USAGE`), incl. `--memories`, `--memory-dir`, `--no-memory` |
| `output` | Today's sink: `write_record` (envelope + `---`) and `serve_lines` (stdin mode) |

## The helper contract

Every platform module in `crates/whip/src/platform/` provides
`run(Options) -> Result<(), String>` and:

1. tracks app focus into a `FocusLog` (never logging itself);
2. owns the hotkey and prompt UI (`InputMode::HotKey`) or reads stdin
   (`InputMode::Stdin`);
3. opens memory with `crate::memory::open` (src/memory.rs), seeds the
   focus log with `restore_focus`, and persists every new focus event as a
   `MemoryEntry::focus`;
4. runs each request through `platform::harness(..)` / `platform::reply`
   (`Harness::run` with `EchoProvider`) and writes it with
   `output::write_record`. **No model call yet**: the echo reply is the envelope.

Status: macOS implements all four (`whip-macos`: `FocusTracker`, `HotKey`,
`PromptPanel`, `run_app`). Windows and Linux share `stdin_only.rs`: stdin
mode with the focus log restored from memory (nothing records new switches
yet); hotkey mode exits with an error. Plans:
`docs/platforms/windows.md`, `docs/platforms/linux.md`.

### macOS threading

AppKit objects are main-thread only (`MainThreadMarker`). The focus observer
and panel callbacks run on the main thread. The log is an
`Arc<Mutex<FocusLog>>` (`SharedFocusLog`) so the stdin thread can read it.
global-hotkey wants a `Send + Sync` handler, so the action is kept in a
main-thread `thread_local!` and looked up from the handler.

## Memory (MentisDB)

**One chain, everything in it.** Whip keeps a single MentisDB chain per user,
key `whip` (`whip_memory::CHAIN_KEY`), written by agent `whip`, in the OS
data dir (`paths`): `~/Library/Application Support/Whip/memory`,
`%LOCALAPPDATA%\Whip\memory`, `$XDG_DATA_HOME/whip/memory` or
`~/.local/share/whip/memory`. Never add a per-kind, per-session or
per-project chain: kinds are told apart inside the chain by thought type and
tag.

| `MemoryKind` | Written by | ThoughtType | Tags | Importance | Read back by |
|--------------|------------|-------------|------|------------|--------------|
| `Focus` | platform focus callback (`MemoryEntry::focus`) | `Finding` | `whip`, `whip:focus` | 0.1 | `restore_focus` at startup |
| `Command` | `Harness::run` after every provider call | `ActionTaken` | `whip`, `whip:command` | 0.4 | recall into `<memories>` |
| `Preference` | `/prefer TEXT` | `PreferenceUpdate` | `whip`, `whip:preference` | 0.9 | recall into `<memories>` |
| `Fact` | `/remember TEXT` | `FactLearned` | `whip`, `whip:fact` | 0.8 | recall into `<memories>` |

- **Embedded, local.** `mentisdb` with `default-features = false`: no
  daemon, MCP server, ONNX embeddings or LLM extraction. Recall is
  `MentisDb::query_ranked` (BM25 + thesaurus) filtered by `tags_any`;
  blank text falls back to `MentisDb::query` (newest). The directory is
  created `0700` on Unix; MentisDB writes its files `0600`.
- **Durable.** MentisDB's default `auto_flush` flushes every append, so a
  helper that exits via `process::exit` loses nothing.
- **Best effort.** Memory errors never fail a command: `Harness` sends them
  to `on_memory_error` (the binary prints them). Opening the chain at startup
  *is* fatal, with a hint to use `--no-memory`.
- **The trait is the seam.** Code outside `whip-memory` only sees
  `Arc<dyn Memory>`. Tests use `InMemory`; `--no-memory` and builds without
  the `whip` crate's default `mentisdb` feature use it too.
- **Cross-target lint.** MentisDB pulls ring/aws-lc-sys (TLS for its HTTP
  client), which compile C for the target, so `make clippy-cross` /
  `check-all` lint macOS and Windows with `--exclude whip-memory
  --no-default-features`. Native CI jobs build the full workspace on all OSes.
- **One writer per chain.** MentisDB has no cross-process lock; two `whip`
  processes on one chain can interleave appends. Run one helper per user.

## The prompt envelope

Spec: `docs/prompt-format.md` (v1: focus history, then `<memories>`, then
the request). Pinned by
`crates/whip-core/tests/data/envelope-v1.golden.txt` and fuzzed by
`fuzz/fuzz_targets/prompt_envelope.rs`. Any change to its shape bumps
`prompt::VERSION` and updates the spec, the golden file and the fuzz
invariants together.

## Adding things

- **A platform backend:** new `crates/whip-<os>` crate for the OS glue (gate
  the whole crate with `#![cfg(target_os = ...)]` like `whip-macos`), wire it
  in `crates/whip/src/platform/<os>.rs`, keep the helper contract.
- **A model provider:** if cloudllm has a client, map a `--provider` name to
  it in `whip_llm::cloud`. If it doesn't, write a cloudllm `ClientWrapper`
  (in whip-llm, generic enough to upstream to cloudllm), never a new
  `ModelProvider`. Routing between providers is harness policy.
- **An action:** a cloudllm tool in `whip_llm::actions` (a `CustomToolProtocol`
  tool or an existing cloudllm protocol), gated by the `PolicyEngine`.
- **Anything parsing outside input** (IPC messages, config files, text read
  back from memory): put it in `whip-core`, give it typed errors, tests in
  `tests/` and a fuzz target (`memory_text` covers focus text and directives).
- **A new memory kind:** add a `MemoryKind` variant (append-only: its tag is
  stored forever), map it to a ThoughtType and importance in `whip-memory`,
  decide whether it is in `MemoryKind::RECALLED`, and update the table above,
  `docs/prompt-format.md` and the crate docs. Still the same one chain.
- **A memory backend:** implement `whip_core::memory::Memory` in its own
  crate; only `crates/whip/src/memory.rs` chooses the backend.

## Version history

- **2026-11-26**: Initial architecture skill for the Rust scaffold.
- **2026-11-27**: Models: whip-models and whip-llm on cloudllm, local
  runtime in-process, `models/` next to `memory/`.
- **2026-11-27**: Memory on MentisDB: `whip-core::memory` and `paths`,
  the `whip-memory` crate, one chain per user for every kind, envelope v1
  with `<memories>`, the cross-target lint without MentisDB.
