# Windows helper: planned

Status: **not started.** `whip --stdin` works (empty focus history);
hotkey mode exits with an error. Code goes in a new `crates/whip-windows`,
wired through `crates/whip/src/platform/windows.rs`.

| Piece | API | Notes |
| --- | --- | --- |
| Foreground changes | `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, …, WINEVENT_OUTOFCONTEXT)` | No injection; HWND → `GetWindowThreadProcessId` → process |
| Focused element / UI tree | UI Automation (`AddFocusChangedEventHandler`, `ElementFromHandle`) | For "what is selected", not just which app |
| App identity | `QueryFullProcessImageNameW`; AUMID via `GetApplicationUserModelId` | UWP windows live in `ApplicationFrameHost.exe`; resolve the real child |
| Global hotkey | `RegisterHotKey` + `WM_HOTKEY` (or `global-hotkey`, which wraps it) | Alt+Space is the system menu; pick another default |
| Prompt UI | Small topmost layered window | Ignore our own PID in the log |

Crates: `windows` (official bindings) for UIA and WinEvent hooks.

## The hard part: UI tree normalization

Win32, WinForms, WPF, UWP/WinUI, Electron and browsers expose very different
UIA trees. The harness needs one shape (role, name, value, bounds,
actionable). Start with foreground app and window title only, then add a
normalizer with per-toolkit adapters tested against real apps. For page
content, prefer a browser extension or CDP over UIA.

## Permissions

None for focus and hotkey. UIA can't reach elevated windows from a
non-elevated helper (UIPI). We report that rather than auto-elevate. Package
installs go through `winget` with explicit confirmation.

## Next steps

- [ ] `SetWinEventHook` foreground logger feeding `FocusLog`
- [ ] Hotkey + minimal prompt window
- [ ] UIA spike for normalization
