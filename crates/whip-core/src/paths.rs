//! Where Whip keeps its per-user data.
//!
//! Memory lives in the OS's standard per-user, machine-local data directory:
//!
//! | Platform | Directory |
//! |----------|-----------|
//! | macOS | `$HOME/Library/Application Support/Whip/memory` |
//! | Windows | `%LOCALAPPDATA%\Whip\memory` (local, not roaming: memory stays on this machine) |
//! | Linux | `$XDG_DATA_HOME/whip/memory`, else `$HOME/.local/share/whip/memory` |
//!
//! Resolution is a pure function of the platform and an environment lookup,
//! so it is tested for every OS on any OS. Empty variables count as unset,
//! and so does a relative `XDG_DATA_HOME` (the XDG spec says to ignore it).
//!
//! # Examples
//!
//! ```
//! use std::path::PathBuf;
//! use whip_core::{paths, Platform};
//!
//! let env = |name: &str| (name == "HOME").then(|| "/home/ada".into());
//! assert_eq!(
//!     paths::memory_dir(Platform::Linux, env),
//!     Some(PathBuf::from("/home/ada/.local/share/whip/memory"))
//! );
//! ```

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::Platform;

/// The memory directory for `platform`, reading variables through `env`.
///
/// Returns `None` when the variables it needs are unset.
///
/// # Examples
///
/// ```
/// use std::path::PathBuf;
/// use whip_core::{paths, Platform};
///
/// let mac = |name: &str| (name == "HOME").then(|| "/Users/ada".into());
/// assert_eq!(
///     paths::memory_dir(Platform::MacOs, mac),
///     Some(PathBuf::from("/Users/ada/Library/Application Support/Whip/memory"))
/// );
/// assert_eq!(paths::memory_dir(Platform::Windows, |_| None), None);
/// ```
pub fn memory_dir(platform: Platform, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name: &str| {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let base = match platform {
        Platform::MacOs => var("HOME")?
            .join("Library")
            .join("Application Support")
            .join("Whip"),
        Platform::Windows => var("LOCALAPPDATA")?.join("Whip"),
        Platform::Linux => match var("XDG_DATA_HOME").filter(|dir| is_absolute(dir)) {
            Some(data) => data.join("whip"),
            None => var("HOME")?.join(".local").join("share").join("whip"),
        },
    };
    Some(base.join("memory"))
}

/// [`memory_dir`] for the platform this binary was built for, from the real
/// environment. `None` on unsupported platforms or when the variables are unset.
///
/// # Examples
///
/// ```
/// if let Some(dir) = whip_core::paths::default_memory_dir() {
///     assert!(dir.ends_with("memory"));
/// }
/// ```
pub fn default_memory_dir() -> Option<PathBuf> {
    memory_dir(Platform::current()?, |name| std::env::var_os(name))
}

/// Absolute in the Unix sense: XDG paths are only meaningful on Linux, and
/// this must give the same answer when the tests run on Windows.
fn is_absolute(path: &Path) -> bool {
    path.has_root()
}
