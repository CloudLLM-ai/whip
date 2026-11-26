//! Linux: planned. Focus via X11 `_NET_ACTIVE_WINDOW` or a per-compositor
//! Wayland backend, hotkey via `XGrabKey` or the GlobalShortcuts portal.
//! See `docs/platforms/linux.md`.

use whip_core::options::Options;
use whip_core::Platform;

pub fn run(options: Options) -> Result<(), String> {
    super::stdin_only::run(&options, Platform::Linux)
}
