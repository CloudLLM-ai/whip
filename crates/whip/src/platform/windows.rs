//! Windows: planned. Focus via `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` and
//! UI Automation, hotkey via `RegisterHotKey`. See `docs/platforms/windows.md`.

use whip_core::options::Options;
use whip_core::Platform;

pub fn run(options: Options) -> Result<(), String> {
    super::stdin_only::run(&options, Platform::Windows)
}
