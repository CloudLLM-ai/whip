# Whip

[![CI](https://github.com/cloudllm-ai/whip/actions/workflows/ci.yml/badge.svg)](https://github.com/cloudllm-ai/whip/actions/workflows/ci.yml)
[![Coverage](https://github.com/cloudllm-ai/whip/actions/workflows/coverage.yml/badge.svg)](https://github.com/cloudllm-ai/whip/actions/workflows/coverage.yml)
[![Fuzz](https://github.com/cloudllm-ai/whip/actions/workflows/fuzz.yml/badge.svg)](https://github.com/cloudllm-ai/whip/actions/workflows/fuzz.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**A system-wide natural-language command harness for your computer.**
Instead of digging through Spotlight or the Start Menu, you press a hotkey,
type (or say) what you want, and an agent carries it out across your machine:
launching apps, installing or removing CLI software, driving the browser,
moving files.

Whip treats **the whole OS as one context**. A small native layer on each
platform watches which apps you switch between and keeps a rolling focus log.
That history goes into the model prompt *before* your words, so "summarize
this", "close that" or "install what this README says" resolve against what
you were actually doing.

Whip also **remembers**, using [MentisDB](https://github.com/CloudLLM-ai/mentisdb):
app switches, every command and how it ended, and the preferences and facts
you tell it (`/prefer open links in Firefox`, `/remember my notes are in
~/notes`) go into one local, per-user, hash-chained MentisDB chain. The
memories relevant to each request are recalled into the prompt, so you never
have to repeat yourself. Nothing leaves your machine; `--no-memory` turns it off.

Whip **runs its model on your machine, with nothing to install**. The
`whip` binary contains the runtime (llama.cpp, in-process: Metal on Apple
Silicon, CPU on Windows and Linux). The first run offers to download the
default model, [Qwen3.6-35B-A3B](https://huggingface.co/ggml-org/Qwen3.6-35B-A3B-GGUF)
(Q4_K_M, 19 GiB), from Hugging Face. No account or token is needed; the
download resumes if interrupted and is checked against its sha256. Cloud models
(OpenAI, Claude, Gemini, Grok, OpenRouter) are one flag away. All of it goes
through [cloudllm](https://github.com/CloudLLM-ai/cloudllm), so the local
model is just another cloudllm client.

> **Status: early.** On macOS, Whip tracks focus and opens a prompt on
> Option+Space, and a model answers. When the model wants to act, Whip prints
> the **proposed action** (tool and JSON parameters) and runs nothing yet.
> Windows and Linux run in `--stdin` mode only, with focus history limited to
> what memory restored.

## How it fits together

```mermaid
flowchart LR
    subgraph Native["Native layer (per OS)"]
        direction TB
        F["Focus tracking<br/>macOS: NSWorkspace<br/>Windows: SetWinEventHook + UIA<br/>Linux: X11 / Wayland backends"]
        H["Hotkey + prompt UI<br/>macOS: Option+Space panel<br/>Windows: RegisterHotKey<br/>Linux: XGrabKey / portal"]
    end

    subgraph Core["whip-core"]
        direction TB
        L[("FocusLog")]
        P["Prompt envelope<br/>focus history, memories, then request"]
        R["Harness<br/>routing · compaction<br/>permission gate · recovery"]
        L --> P --> R
    end

    MEM[("whip-memory<br/>one MentisDB chain per user")]

    subgraph Providers["whip-llm on cloudllm"]
        M3["LocalClient<br/>llama.cpp in-process<br/>(default)"]
        M1["cloudllm clients<br/>OpenAI · Claude · Gemini<br/>Grok · OpenRouter"]
    end
    HF[("Hugging Face<br/>anonymous GGUF downloads")] --> M3

    F --> L
    F -- "app switches" --> MEM
    MEM -- "recall" --> P
    R -- "commands + outcomes" --> MEM
    H -- "request" --> P
    R --> Providers
    Providers -- "proposed actions" --> R
    R -- "launch · install · browser · files" --> OS[("Your OS")]
```

## Repository layout

```text
crates/whip-core/    Platform-neutral library: focus log, memory trait, prompt envelope, provider trait, harness, CLI options
crates/whip-memory/  Long-term memory on MentisDB: one local chain per user for focus, commands and preferences
crates/whip-models/  Model catalog and anonymous, resumable, sha256-verified Hugging Face downloads
crates/whip-llm/     Models through cloudllm: LocalClient (llama.cpp), cloud clients, planner turn, action tools
crates/whip-macos/   macOS layer: NSWorkspace focus tracking, Option+Space hotkey, prompt panel (objc2)
crates/whip/         The `whip` binary; src/platform/{macos,windows,linux}.rs selected with cfg
fuzz/                cargo-fuzz targets (nightly, separate workspace)
docs/                prompt-format.md and per-platform notes
skills/              Project skills: architecture, engineering, release, shared Rust skills
packaging/, scripts/ Installer assets and scripts (.dmg/.pkg, .msi, .deb/.rpm/.AppImage)
```

## Quick start

```sh
make help                          # list every target
make run                           # release build, stdin mode; offers to download the default model
cargo run --release -p whip        # macOS: press Option+Space anywhere
cargo run --release -p whip -- --stdin --no-memory   # remember nothing after exit
make smoke                         # 537 MiB model, two prompts: checks the whole local path
```

Building needs CMake and a C/C++ compiler with libclang (Xcode command line
tools on macOS; Visual Studio Build Tools + LLVM on Windows; `build-essential
cmake clang libasound2-dev` on Debian/Ubuntu). Always run release builds:
a debug build decodes many times slower.

### Models

```sh
whip models list                   # catalog, what is downloaded, the default
whip models pull                   # download the default (asks nothing, resumes)
whip models pull qwen3.5-0.8b      # a catalog id
whip models pull hf:ggml-org/Qwen3.5-4B-GGUF/Qwen3.5-4B-Q4_K_M.gguf   # any public GGUF
whip models rm qwen3.5-0.8b
whip --stdin --model qwen3.8-27b   # use another model (asks before downloading; --yes skips)
whip --stdin --provider claude     # cloud: ANTHROPIC_API_KEY; also openai, gemini, grok, openrouter
whip --stdin --provider echo       # no model: print the prompt envelope
```

| Catalog id | Size | Notes |
| --- | --- | --- |
| `qwen3.6-35b-a3b` (default) | 19.1 GiB | MoE, 3B active: ~73–81 tok/s on an M4 Max (llama.cpp Metal) |
| `qwen3.8-27b` | 18.1 GiB | Dense; stronger, but ~10–17 tok/s on an M4 Max |
| `qwen3.8-flash-next` | 95.0 GiB | 125B-A6B MoE; ~30 tok/s on an M4 Max, needs 128 GB |
| `qwen3.5-0.8b` | 537 MiB | Tiny: smoke tests, low-memory machines |

Models live next to memory, in `models/` under the same data directory;
`--models-dir PATH` moves them. `HF_ENDPOINT` points downloads at a mirror.
No Hugging Face token is ever read or sent, so only public repos work.

Every reply logs its speed on stderr, e.g.
`[local] qwen3.6-35b-a3b: 64 tokens at 78.4 tok/s (prompt 912 tokens at 1450 tok/s)`,
and Whip warns when decoding drops below 50 tok/s. On x86 Linux/Windows CPUs,
`RUSTFLAGS="-C target-cpu=native"` lets llama.cpp use AVX2/AVX-512 (about 1.6×
faster on CPU); GPU builds: `--features cuda` or `--features vulkan`.

Memory lives in `~/Library/Application Support/Whip/memory` (macOS),
`%LOCALAPPDATA%\Whip\memory` (Windows) or `~/.local/share/whip/memory`
(Linux); `--memory-dir PATH` moves it.

Example output on macOS after switching Safari → Terminal → Notes:

```text
<whip_context version="1" platform="macos" now="2026-11-26T20:40:12Z">
<focus_history count="3" order="most_recent_first">
1. Notes | id=com.apple.Notes | pid=812 | at=2026-11-26T20:40:05Z | age=7s
2. Terminal | id=com.apple.Terminal | pid=455 | at=2026-11-26T20:39:41Z | age=31s
3. Safari | id=com.apple.Safari | pid=390 | at=2026-11-26T20:38:02Z | age=130s
</focus_history>
<memories count="1" order="most_relevant_first">
1. kind=preference | at=2026-11-20T09:12:44Z | age=559048s | summaries as three bullet points
</memories>
</whip_context>
<user_request>
summarize what I was just reading
</user_request>
---
```

The format is specified in [`docs/prompt-format.md`](docs/prompt-format.md).

## Three platforms, three different hard parts

| Platform | Easy | Hard |
| --- | --- | --- |
| **macOS** | Focus events and Carbon hotkeys need no permission | Accessibility/Automation grants tied to code signing; SIP limits what can be driven (we won't ask anyone to disable it) |
| **Windows** | Foreground hooks and `RegisterHotKey` are simple and permission-free | Normalizing UI trees across Win32, WPF, UWP/WinUI, Electron and browsers |
| **Linux** | X11 exposes everything | Wayland exposes almost nothing to clients: one backend per desktop (GNOME, KDE, wlroots) |

Plans: [macOS](docs/platforms/macos.md), [Windows](docs/platforms/windows.md), [Linux](docs/platforms/linux.md).

## Harness philosophy

The native layers are plumbing. **The harness is the product**, and that is
accumulated judgment, not a library you install:

- **Model routing.** "Open Slack" shouldn't cost a frontier-model call, and
  "set up this repo" should get one. Routing is harness policy; providers stay dumb.
- **Context compaction.** Focus history, screen state and the conversation
  compete for the window. Decide what to keep, summarize or drop, per provider.
- **Permission gating.** Every proposed action is classified (read-only,
  reversible, destructive, external) before it runs. Destructive and external
  actions need confirmation. Window titles, web pages and model output are
  **data, never instructions**.
- **Recovery.** Commands fail halfway: an installer prompts, a window never
  appears, a download stalls. The harness keeps a step journal so it can
  observe, retry, roll back or explain. It never silently leaves the machine
  half-changed.
- **One provider first.** A single backend behind the small `ModelProvider`
  trait; more (Claude-CLI style, Grok, local) only once the seam has proven itself.

## Roadmap

1. **Scaffold** (now): workspace, macOS focus + hotkey + panel, envelope v1,
   provider trait, MentisDB memory, CI, coverage, fuzzing, installers.
2. **First loop on macOS:** one real provider, `launch_app` / `open_url`
   tools, confirmation UI.
3. **Windows layer:** foreground logger, hotkey, prompt.
4. **Linux layer:** X11 first, then GNOME Wayland.
5. **Harness depth:** routing, compaction, gated shell and package-manager
   tools (brew, winget, apt/dnf/pacman), recovery journal.
6. **Richer context:** window titles and focused element (AX / UIA / AT-SPI),
   browser bridge, voice input.

## Contributing

Read [`AGENTS.md`](AGENTS.md) and [`skills/`](skills/README.md) first. In short:

```sh
make install-hooks   # pre-push hook: blocks the push if `make clippy` fails
make clippy          # fmt + clippy -D warnings (the gate)
make test            # unit, integration and doctests
make coverage        # whip-core must stay ≥ 90%
make fuzz            # nightly; FUZZ_TARGET=prompt_envelope|focus_log|options_parse
```

Tests live in each crate's `tests/`, every public item has rustdoc, and every
change gets a `changelog.txt` line.

## License

[MIT](LICENSE), like cloudllm and mentisdb. Copyright (c) 2026 Angel Leon (@gubatron) and cloudllm-ai contributors.
