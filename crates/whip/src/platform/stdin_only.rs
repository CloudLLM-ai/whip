//! Shared fallback for platforms whose native helper is not written yet:
//! stdin mode with focus history restored from memory (nothing records new
//! switches yet). Hotkey mode is refused with a pointer to `--stdin`.

use std::io;

use whip_core::memory::restore_focus;
use whip_core::options::{InputMode, Options};
use whip_core::output::serve_lines;
use whip_core::Platform;

pub fn run(options: &Options, platform: Platform) -> Result<(), String> {
    if options.input == InputMode::HotKey {
        return Err(format!(
            "the {platform} helper (focus tracking + hotkey) is not implemented yet; run with --stdin"
        ));
    }
    eprintln!("whip: {platform} focus tracking is not implemented yet; prompts carry only remembered focus history.");
    let memory = crate::memory::open(options)?;
    let focus = restore_focus(memory.as_ref(), options.log_capacity).map_err(|e| e.to_string())?;
    let harness = super::harness(platform, options, memory)?;
    serve_lines(io::stdin().lock(), io::stdout().lock(), |request| {
        super::reply(&harness, request, &focus)
    })
    .map(drop)
    .map_err(|err| err.to_string())
}
