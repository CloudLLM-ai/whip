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

> **Status: early scaffold.** On macOS, Whip tracks focus and opens a prompt on
> Option+Space, then prints the prompt it *would* send. No model is called and
> nothing is executed yet. Windows and Linux run in `--stdin` mode only, with
> an empty focus history.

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
        P["Prompt envelope<br/>focus history, then request"]
        R["Harness<br/>routing · compaction<br/>permission gate · recovery"]
        L --> P --> R
    end

    subgraph Providers["ModelProvider (pluggable)"]
        M1["Claude-CLI style"]
        M2["Grok"]
        M3["Local models"]
    end

    F --> L
    H -- "request" --> P
    R --> Providers
    Providers -- "proposed actions" --> R
    R -- "launch · install · browser · files" --> OS[("Your OS")]
```

## Repository layout

```text
crates/whip-core/    Platform-neutral library: focus log, prompt envelope, provider trait, harness, CLI options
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
cargo run -p whip                  # macOS: press Option+Space anywhere
cargo run -p whip -- --stdin -v    # any OS: type prompts in the terminal
```

Example output on macOS after switching Safari → Terminal → Notes:

```text
<whip_context version="0" platform="macos" now="2026-11-26T20:40:12Z">
<focus_history count="3" order="most_recent_first">
1. Notes | id=com.apple.Notes | pid=812 | at=2026-11-26T20:40:05Z | age=7s
2. Terminal | id=com.apple.Terminal | pid=455 | at=2026-11-26T20:39:41Z | age=31s
3. Safari | id=com.apple.Safari | pid=390 | at=2026-11-26T20:38:02Z | age=130s
</focus_history>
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

1. **Scaffold** (now): workspace, macOS focus + hotkey + panel, envelope v0,
   provider trait, CI, coverage, fuzzing, installers.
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
