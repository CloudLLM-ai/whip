//! Whip's model manager: which local models exist, where they live on disk,
//! and how they get there.
//!
//! End users never install a model runtime or create an account. The first
//! time Whip needs a local model, this crate downloads its GGUF weights
//! straight from Hugging Face's public file endpoints, **anonymously** (no
//! token is ever read or sent), into the per-user model cache:
//!
//! | Platform | Model cache |
//! |----------|-------------|
//! | macOS | `~/Library/Application Support/Whip/models` |
//! | Windows | `%LOCALAPPDATA%\Whip\models` |
//! | Linux | `$XDG_DATA_HOME/whip/models`, else `~/.local/share/whip/models` |
//!
//! (next to the memory chain; see [`whip_core::paths`]).
//!
//! - [`catalog`]: the models Whip knows, pinned to a repo revision with each
//!   file's size and sha256, and [`DEFAULT_MODEL`].
//! - [`ModelRef`]: what `--model` names: a catalog id or any public GGUF as
//!   `hf:OWNER/REPO/FILE.gguf[@REVISION]`.
//! - [`ModelStore`]: the cache directory (install, list, remove).
//! - [`Downloader`]: resumable downloads with progress and sha256
//!   verification, plus [`Downloader::resolve`] for `hf:` references (sizes
//!   and hashes from the Hub's tree API).
//! - [`hub`]: parsing the Hub's JSON (fuzzed: it comes from the network).
//!
//! # Examples
//!
//! ```
//! use whip_models::{catalog, ModelRef, ModelStore, DEFAULT_MODEL};
//!
//! let default = catalog::find(DEFAULT_MODEL).expect("the default is in the catalog");
//! assert!(default.files[0].path.ends_with(".gguf"));
//!
//! let dir = tempfile::tempdir()?;
//! let store = ModelStore::new(dir.path());
//! assert!(!store.is_installed(&default));
//! assert_eq!(ModelRef::parse(DEFAULT_MODEL)?, ModelRef::Catalog(DEFAULT_MODEL.into()));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod catalog;
mod download;
pub mod hub;
mod spec;
mod store;

pub use catalog::DEFAULT_MODEL;
pub use download::{DownloadError, Downloader, Progress, DEFAULT_ENDPOINT, ENDPOINT_ENV};
pub use spec::{format_bytes, ModelFile, ModelRef, ModelSpec, PromptFormat, SpecError};
pub use store::{InstalledModel, ModelStore, StoreError, MARKER_FILE};
