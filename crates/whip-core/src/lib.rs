//! Platform-neutral core of Whip.
//!
//! The native helpers (macOS today, Windows and Linux next) only observe the
//! desktop and collect the user's request. Everything else lives here:
//!
//! - [`focus`]: the rolling, bounded log of app switches.
//! - [`prompt`]: the v0 prompt envelope that puts focus history before the
//!   user's text (spec: `docs/prompt-format.md`).
//! - [`provider`]: the [`ModelProvider`] trait every model backend implements.
//! - [`harness`]: the [`Harness`] that turns a request into a model call.
//! - [`options`]: command-line options shared by every helper.
//! - [`output`]: how envelopes are written today (stdout records, stdin mode).
//!
//! # Examples
//!
//! ```
//! use std::time::SystemTime;
//! use whip_core::{FocusEvent, FocusLog, Platform, prompt};
//!
//! let mut log = FocusLog::new(50);
//! log.record(FocusEvent::new("Safari", Some("com.apple.Safari"), 42, SystemTime::now()));
//! let text = prompt::render("summarize this page", &log.recent(10), SystemTime::now(), Platform::MacOs);
//! assert!(text.contains("1. Safari | id=com.apple.Safari"));
//! ```

pub mod focus;
pub mod harness;
pub mod options;
pub mod output;
pub mod prompt;
pub mod provider;

pub use focus::{FocusEvent, FocusLog};
pub use harness::Harness;
pub use prompt::Platform;
pub use provider::{
    EchoProvider, Message, ModelProvider, ModelRequest, ModelResponse, ProviderError, Role,
};
