//! macOS native layer for Whip.
//!
//! Three small pieces, each owning one OS concern, wired together by the
//! `whip` binary:
//!
//! - `FocusTracker`: records every `NSWorkspaceDidActivateApplicationNotification`
//!   into a shared `whip_core::FocusLog`. Needs no permission.
//! - `HotKey`: a system-wide Option+Space shortcut (Carbon
//!   `RegisterEventHotKey`, through the `global-hotkey` crate). Needs no permission.
//! - `PromptPanel`: a Spotlight-style, non-activating `NSPanel` with one
//!   text field. Return submits, Escape or clicking away dismisses.
//!
//! `run_app` starts the AppKit event loop that all three depend on.
//!
//! Everything here must run on the main thread, which the APIs enforce by
//! taking a `MainThreadMarker`. On other platforms this crate is empty, so
//! these names are plain text here; see the item docs on a macOS build.
//!
//! # Examples
//!
//! ```no_run
//! # #[cfg(target_os = "macos")]
//! # fn main() -> Result<(), whip_macos::HotKeyError> {
//! use whip_macos::{run_app, FocusTracker, HotKey, MainThreadMarker, PromptPanel};
//!
//! let mtm = MainThreadMarker::new().expect("main thread");
//! let tracker = FocusTracker::start(mtm, whip_core::FocusLog::new(50), None);
//! let log = tracker.log();
//! let panel = PromptPanel::new(mtm, move |request| {
//!     let focus = log.lock().unwrap_or_else(|e| e.into_inner());
//!     println!("{request} (last app: {:?})", focus.recent(1).first().map(|e| e.app_name.clone()));
//! });
//! let _hotkey = HotKey::option_space(move |_| panel.toggle())?;
//! run_app(mtm);
//! # Ok(())
//! # }
//! # #[cfg(not(target_os = "macos"))]
//! # fn main() {}
//! ```

#![cfg(target_os = "macos")]

mod app;
mod focus;
mod hotkey;
mod panel;

pub use app::run_app;
pub use focus::{FocusCallback, FocusTracker, SharedFocusLog};
pub use hotkey::{HotKey, HotKeyError};
pub use objc2_foundation::MainThreadMarker;
pub use panel::PromptPanel;
