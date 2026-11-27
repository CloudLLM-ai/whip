//! One module per OS, selected at compile time. Each exposes
//! `run(Options) -> Result<(), String>` and must not return until the user quits.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::run;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::run;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::run;

#[cfg(not(target_os = "macos"))]
mod stdin_only;

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
compile_error!("whip supports macOS, Windows and Linux");

use std::sync::Arc;

use whip_core::memory::Memory;
use whip_core::options::Options;
use whip_core::{EchoProvider, FocusLog, Harness, Platform};

/// The harness every platform runs: echo provider (no model yet), the
/// command line's limits, memory errors on stderr.
fn harness(
    platform: Platform,
    options: &Options,
    memory: Arc<dyn Memory>,
) -> Harness<EchoProvider> {
    Harness::new(EchoProvider, platform)
        .with_history_limit(options.prompt_history)
        .with_memory_limit(options.prompt_memories)
        .with_memory(memory)
        .on_memory_error(|err| eprintln!("whip: {err}"))
}

/// One request through the harness, as the text to print.
fn reply(harness: &Harness<EchoProvider>, request: &str, focus: &FocusLog) -> String {
    match harness.run(request, focus) {
        Ok(reply) => reply.text,
        Err(err) => format!("whip: {err}"),
    }
}
