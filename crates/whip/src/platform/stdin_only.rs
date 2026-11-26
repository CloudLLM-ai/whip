//! Shared fallback for platforms whose native helper is not written yet:
//! stdin mode with an empty focus log. Hotkey mode is refused with a pointer
//! to `--stdin`.

use std::io;

use whip_core::options::{InputMode, Options};
use whip_core::output::serve_lines;
use whip_core::{EchoProvider, FocusLog, Harness, Platform};

pub fn run(options: &Options, platform: Platform) -> Result<(), String> {
    if options.input == InputMode::HotKey {
        return Err(format!(
            "the {platform} helper (focus tracking + hotkey) is not implemented yet; run with --stdin"
        ));
    }
    eprintln!("whip: {platform} focus tracking is not implemented yet; prompts carry an empty focus history.");
    let harness = Harness::new(EchoProvider, platform).with_history_limit(options.prompt_history);
    let focus = FocusLog::new(options.log_capacity);
    serve_lines(io::stdin().lock(), io::stdout().lock(), |request| {
        harness.render(request, &focus)
    })
    .map(drop)
    .map_err(|err| err.to_string())
}
