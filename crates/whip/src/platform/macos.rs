//! macOS: NSWorkspace focus tracking, Option+Space panel or stdin mode.

use std::io;
use std::sync::{Arc, PoisonError};

use whip_core::options::{InputMode, Options};
use whip_core::output::{serve_lines, write_record};
use whip_core::{EchoProvider, Harness, Platform};
use whip_macos::{
    run_app, FocusCallback, FocusTracker, HotKey, MainThreadMarker, PromptPanel, SharedFocusLog,
};

pub fn run(options: Options) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("whip must start on the main thread")?;
    let verbose: Option<FocusCallback> = options.verbose.then(|| {
        Box::new(|e: &whip_core::FocusEvent| {
            eprintln!(
                "[focus] {} ({}) pid={}",
                e.app_name,
                e.app_id.as_deref().unwrap_or("unknown"),
                e.pid
            );
        }) as FocusCallback
    });
    let tracker = FocusTracker::start(mtm, options.log_capacity, verbose);
    let render = renderer(tracker.log(), options.prompt_history);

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

fn renderer(log: SharedFocusLog, history: usize) -> impl Fn(&str) -> String + Send + 'static {
    let harness = Arc::new(Harness::new(EchoProvider, Platform::MacOs).with_history_limit(history));
    move |request| harness.render(request, &log.lock().unwrap_or_else(PoisonError::into_inner))
}
