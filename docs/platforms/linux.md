# Linux helper: planned

Status: **not started.** `whip --stdin` works (empty focus history);
hotkey mode exits with an error. Code goes in a new `crates/whip-linux`,
wired through `crates/whip/src/platform/linux.rs`.

## Display server and desktop decide everything

| Session | Focus tracking | Global hotkey |
| --- | --- | --- |
| **X11** | `_NET_ACTIVE_WINDOW` `PropertyNotify` on the root window; `_NET_WM_PID`, `WM_CLASS` | `XGrabKey` (or `global-hotkey`) |
| **Wayland / GNOME** | No client API: a small GNOME Shell extension reporting `global.display.focus_window` over D-Bus | `org.freedesktop.portal.GlobalShortcuts`, else a custom keybinding running `whip invoke` |
| **Wayland / KDE** | KWin script (`workspace.windowActivated`) over D-Bus | GlobalShortcuts portal or KGlobalAccel |
| **Wayland / wlroots** | `wlr-foreign-toplevel-management`, or compositor IPC (`swaymsg -t subscribe`, Hyprland socket2) | Compositor keybinding running `whip invoke` |

App identity: map `WM_CLASS` / Wayland `app_id` to a `.desktop` id. The
accessibility tree, later, comes from AT-SPI2 over D-Bus (works on X11 and
Wayland for GTK/Qt apps).

## Plan

- X11 first (covers XWayland apps), then GNOME Wayland.
- Backends behind one trait, chosen at runtime from `XDG_SESSION_TYPE` /
  `XDG_CURRENT_DESKTOP`.
- A `whip invoke` entry point so any desktop can bind a hotkey to it.
- Crates: `x11rb`, `zbus`.

## Next steps

- [ ] X11 `_NET_ACTIVE_WINDOW` logger feeding `FocusLog`
- [ ] `whip invoke` + minimal prompt (GTK4 or terminal)
- [ ] GNOME Shell extension prototype
- [ ] Gated package manager tools: apt, dnf, pacman, flatpak
