//! The v0 prompt envelope.
//!
//! Every helper produces the same text: focus history first (most recent
//! first), then the user's request. The format is specified in
//! `docs/prompt-format.md` and pinned by a golden test
//! (`crates/whip-core/tests/data/envelope-v0.golden.txt`).

use std::fmt::{self, Write as _};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::FocusEvent;

/// Envelope format version. Bump on any change to shape or rules.
///
/// # Examples
///
/// ```
/// let text = whip_core::prompt::render("hi", &[], std::time::SystemTime::now(), whip_core::Platform::Linux);
/// assert!(text.contains(&format!("version=\"{}\"", whip_core::prompt::VERSION)));
/// ```
pub const VERSION: u32 = 0;

/// The operating system a helper runs on.
///
/// # Examples
///
/// ```
/// use whip_core::Platform;
///
/// assert_eq!(Platform::MacOs.as_str(), "macos");
/// assert_eq!(Platform::Windows.to_string(), "windows");
/// if cfg!(target_os = "linux") {
///     assert_eq!(Platform::current(), Some(Platform::Linux));
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// Apple macOS.
    MacOs,
    /// Microsoft Windows.
    Windows,
    /// Linux (any desktop environment).
    Linux,
}

impl Platform {
    /// The platform this binary was compiled for, if it is a supported one.
    pub fn current() -> Option<Self> {
        if cfg!(target_os = "macos") {
            Some(Self::MacOs)
        } else if cfg!(target_os = "windows") {
            Some(Self::Windows)
        } else if cfg!(target_os = "linux") {
            Some(Self::Linux)
        } else {
            None
        }
    }

    /// Stable lowercase name used in the envelope.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Renders focus history and the user's request into the v0 envelope.
///
/// `history` must be most recent first (what [`FocusLog::recent`] returns).
/// App names, ids and the request are escaped so they cannot close or forge an
/// envelope section, and each focus entry stays on one line. That is a
/// structural guard only: the content is still untrusted data.
///
/// [`FocusLog::recent`]: crate::FocusLog::recent
///
/// # Examples
///
/// ```
/// use std::time::{Duration, UNIX_EPOCH};
/// use whip_core::{prompt, Platform};
///
/// let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
/// let text = prompt::render("open <notes>", &[], now, Platform::Linux);
/// assert!(text.starts_with(r#"<whip_context version="0" platform="linux" now="2027-01-15T08:00:00Z">"#));
/// assert!(text.ends_with("<user_request>\nopen &lt;notes&gt;\n</user_request>"));
/// ```
pub fn render(
    request: &str,
    history: &[FocusEvent],
    now: SystemTime,
    platform: Platform,
) -> String {
    let mut out = String::new();
    // Writing into a String cannot fail.
    let _ = write_envelope(&mut out, request, history, now, platform);
    out
}

fn write_envelope(
    out: &mut String,
    request: &str,
    history: &[FocusEvent],
    now: SystemTime,
    platform: Platform,
) -> fmt::Result {
    writeln!(
        out,
        r#"<whip_context version="{VERSION}" platform="{platform}" now="{}">"#,
        timestamp(now)
    )?;
    writeln!(
        out,
        r#"<focus_history count="{}" order="most_recent_first">"#,
        history.len()
    )?;
    for (index, event) in history.iter().enumerate() {
        writeln!(
            out,
            "{}. {} | id={} | pid={} | at={} | age={}s",
            index + 1,
            field(&event.app_name),
            field(event.app_id.as_deref().unwrap_or("unknown")),
            event.pid,
            timestamp(event.at),
            age_secs(now, event.at),
        )?;
    }
    out.push_str("</focus_history>\n</whip_context>\n<user_request>\n");
    out.push_str(&escape(request.trim()));
    out.push_str("\n</user_request>");
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A focus-entry field: escaped, and kept on one line so a hostile window or
/// app name cannot add a fake history entry. Control characters become spaces.
fn field(text: &str) -> String {
    let one_line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    escape(&one_line)
}

/// UTC, second precision: `YYYY-MM-DDTHH:MM:SSZ`. Times before the epoch clamp to it.
fn timestamp(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    humantime::format_rfc3339_seconds(UNIX_EPOCH + Duration::from_secs(secs)).to_string()
}

/// Whole seconds from `at` to `now`, rounded half up, never negative.
fn age_secs(now: SystemTime, at: SystemTime) -> u64 {
    let age = now.duration_since(at).unwrap_or_default();
    age.as_secs() + u64::from(age.subsec_millis() >= 500)
}
