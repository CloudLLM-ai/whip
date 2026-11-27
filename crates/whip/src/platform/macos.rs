//! macOS: NSWorkspace focus tracking (persisted to memory), Option+Space
//! panel or stdin mode.

use std::io;
use std::sync::{Arc, PoisonError};

use whip_core::memory::{restore_focus, Memory, MemoryEntry};
use whip_core::options::{InputMode, Options};
use whip_core::output::{serve_lines, write_record};
use whip_core::Platform;
use whip_macos::{
    run_app, FocusCallback, FocusTracker, HotKey, MainThreadMarker, PromptPanel, SharedFocusLog,
};

pub fn run(options: Options) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("whip must start on the main thread")?;
    let memory = crate::memory::open(&options)?;
    let restored =
        restore_focus(memory.as_ref(), options.log_capacity).map_err(|e| e.to_string())?;
    let tracker = FocusTracker::start(
        mtm,
        restored,
        Some(persist_focus(Arc::clone(&memory), options.verbose)),
    );
    let render = renderer(tracker.log(), &options, memory)?;

    // Kept alive for the life of the event loop.
    let _hotkey = match options.input {
        InputMode::Stdin => {
            eprintln!(
                "whip: reading prompts from stdin. Switch apps, then type a line. Ctrl-D to quit."
            );
            std::thread::spawn(move || {
                let code = match serve_lines(io::stdin().lock(), io::stdout().lock(), |r| render(r))
                {
                    Ok(_) => 0,
                    Err(err) => {
                        eprintln!("whip: {err}");
                        1
                    }
                };
                std::process::exit(code);
            });
            None
        }
        InputMode::HotKey => {
            let panel = PromptPanel::new(mtm, move |request| {
                if let Err(err) = write_record(io::stdout().lock(), &render(request)) {
                    eprintln!("whip: {err}");
                }
            });
            let hotkey = HotKey::option_space(move |_| panel.toggle())
                .map_err(|e| format!("{e}; try --stdin"))?;
            eprintln!("whip: press Option+Space to open the prompt. Ctrl-C to quit.");
            Some(hotkey)
        }
    };

    run_app(mtm);
    drop(tracker);
    Ok(())
}

/// Writes every app switch to memory (and to stderr with `--verbose`).
fn persist_focus(memory: Arc<dyn Memory>, verbose: bool) -> FocusCallback {
    Box::new(move |e: &whip_core::FocusEvent| {
        if verbose {
            eprintln!(
                "[focus] {} ({}) pid={}",
                e.app_name,
                e.app_id.as_deref().unwrap_or("unknown"),
                e.pid
            );
        }
        if let Err(err) = memory.remember(&MemoryEntry::focus(e)) {
            eprintln!("whip: {err}");
        }
    })
}

fn renderer(
    log: SharedFocusLog,
    options: &Options,
    memory: Arc<dyn Memory>,
) -> Result<impl Fn(&str) -> String + Send + 'static, String> {
    let harness = Arc::new(super::harness(Platform::MacOs, options, memory)?);
    Ok(move |request: &str| {
        let focus = log.lock().unwrap_or_else(PoisonError::into_inner).clone();
        super::reply(&harness, request, &focus)
    })
}
