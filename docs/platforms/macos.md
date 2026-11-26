# whip-macos

The macOS native layer for [Whip](../../README.md). It implements the helper
contract (`skills/whip-architecture.md`) with:

- **`FocusTracker`**: observes `NSWorkspaceDidActivateApplicationNotification`
  and records app name, bundle id, pid and time into a shared `FocusLog`.
  It never logs its own process. Needs no permission.
- **`HotKey`**: Option+Space through the `global-hotkey` crate (Carbon
  `RegisterEventHotKey`). Needs no permission.
- **`PromptPanel`**: a non-activating `NSPanel` with one text field, so the
  app you were in stays frontmost and first in the log. Return submits;
  Escape or clicking away dismisses.
- **`run_app`**: runs AppKit as an accessory app (no Dock icon).

## Run

```sh
cargo run -p whip                       # press Option+Space anywhere
cargo run -p whip -- --stdin --verbose  # headless: type prompts in the terminal
```

Each submission prints the prompt envelope (`docs/prompt-format.md`) and a
`---` line. No model is called yet.

## Permissions

| Capability | Permission | Status |
| --- | --- | --- |
| App focus events (`NSWorkspace`) | none | used now |
| Global hotkey (Carbon) | none | used now |
| Window titles, focused element (`AXUIElement`) | **Accessibility** | next |
| Synthesized keys/clicks (`CGEvent`) | **Accessibility** | later |
| Driving apps via Apple Events | **Automation** (per app) | later |

- Grants are tied to the code signature. Unsigned `cargo run` builds (or the
  terminal hosting them) are what get listed, and rebuilds can invalidate the
  grant. Real use needs the signed `Whip.app` (`make package-macos`, bundle id
  `ai.cloudllm.whip`).
- Check with `AXIsProcessTrustedWithOptions` and deep-link to System Settings →
  Privacy & Security → Accessibility instead of failing silently.
- SIP stays on. Whip will never ask anyone to disable it.
- Option+Space types a non-breaking space in some layouts. It will become
  configurable; Cmd+Space (Spotlight) is deliberately avoided.

## Next steps

- [ ] Hand envelopes to the harness and a real provider instead of printing them
- [ ] Focused window title and element via AX, behind the permission check
- [ ] Login item and a menu bar status item
- [ ] Configurable hotkey
- [ ] Push-to-talk voice input
