//! Where Whip keeps its per-user data.
//!
//! Everything lives under the OS's standard per-user, machine-local data
//! directory ([`data_dir`]), with one subdirectory per concern: `memory`
//! (the MentisDB chain, [`memory_dir`]) and `models` (downloaded model
//! weights, [`models_dir`]).
//!
//! | Platform | Data directory |
//! |----------|----------------|
//! | macOS | `$HOME/Library/Application Support/Whip` |
//! | Windows | `%LOCALAPPDATA%\Whip` (local, not roaming: memory and multi-GB models stay on this machine) |
//! | Linux | `$XDG_DATA_HOME/whip`, else `$HOME/.local/share/whip` |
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

/// Whip's per-user data directory for `platform`, reading variables through `env`.
///
/// Returns `None` when the variables it needs are unset.
///
/// # Examples
///
/// ```
/// use std::path::PathBuf;
/// use whip_core::{paths, Platform};
///
/// let win = |name: &str| (name == "LOCALAPPDATA").then(|| r"C:\Users\ada\AppData\Local".into());
/// assert_eq!(
///     paths::data_dir(Platform::Windows, win),
///     Some(PathBuf::from(r"C:\Users\ada\AppData\Local").join("Whip"))
/// );
/// let xdg = |name: &str| (name == "XDG_DATA_HOME").then(|| "/data".into());
/// assert_eq!(paths::data_dir(Platform::Linux, xdg), Some(PathBuf::from("/data/whip")));
/// ```
pub fn data_dir(platform: Platform, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name: &str| {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    Some(match platform {
        Platform::MacOs => var("HOME")?
            .join("Library")
            .join("Application Support")
            .join("Whip"),
        Platform::Windows => var("LOCALAPPDATA")?.join("Whip"),
        Platform::Linux => match var("XDG_DATA_HOME").filter(|dir| is_absolute(dir)) {
            Some(data) => data.join("whip"),
            None => var("HOME")?.join(".local").join("share").join("whip"),
        },
    })
}

/// The memory directory for `platform`: [`data_dir`]`/memory`.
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
    Some(data_dir(platform, env)?.join("memory"))
}

/// The model cache for `platform`: [`data_dir`]`/models`, next to memory.
///
/// Returns `None` when the variables it needs are unset.
///
/// # Examples
///
/// ```
/// use std::path::PathBuf;
/// use whip_core::{paths, Platform};
///
/// let linux = |name: &str| (name == "HOME").then(|| "/home/ada".into());
/// assert_eq!(
///     paths::models_dir(Platform::Linux, linux),
///     Some(PathBuf::from("/home/ada/.local/share/whip/models"))
/// );
/// ```
pub fn models_dir(platform: Platform, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    Some(data_dir(platform, env)?.join("models"))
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

/// [`models_dir`] for the platform this binary was built for, from the real
/// environment. `None` on unsupported platforms or when the variables are unset.
///
/// # Examples
///
/// ```
/// if let Some(dir) = whip_core::paths::default_models_dir() {
///     assert!(dir.ends_with("models"));
/// }
/// ```
pub fn default_models_dir() -> Option<PathBuf> {
    models_dir(Platform::current()?, |name| std::env::var_os(name))
}

/// Absolute in the Unix sense: XDG paths are only meaningful on Linux, and
/// this must give the same answer when the tests run on Windows.
fn is_absolute(path: &Path) -> bool {
    path.has_root()
}
