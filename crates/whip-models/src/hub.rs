//! Parsing what the Hugging Face Hub API returns.
//!
//! [`parse_tree`] reads the JSON of
//! `GET /api/models/{repo}/tree/{revision}?recursive=true`, which lists each
//! file with its size and, for LFS files, the sha256 (`lfs.oid`). This input
//! comes from the network, so it is fuzzed (`fuzz/fuzz_targets/hub_tree.rs`)
//! and never panics.
//!
//! # Examples
//!
//! ```
//! use whip_models::hub;
//!
//! let sha = "AB".repeat(32);
//! let json = format!(r#"[
//!   {{"type":"file","path":"README.md","size":120}},
//!   {{"type":"file","path":"m-Q4.gguf","size":10,"lfs":{{"oid":"{sha}","size":10}}}}
//! ]"#);
//! let files = hub::parse_tree(&json)?;
//! assert_eq!(files[0].sha256, None); // not in LFS: no hash
//! assert_eq!(files[1].sha256, Some("ab".repeat(32)));
//! # Ok::<(), whip_models::hub::HubError>(())
//! ```

use std::fmt;

use serde::Deserialize;

/// One file in a repo listing.
///
/// # Examples
///
/// ```
/// use whip_models::hub::HubFile;
///
/// let f = HubFile { path: "a.gguf".into(), size: 1, sha256: None };
/// assert_eq!(f.path, "a.gguf");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubFile {
    /// Path inside the repo.
    pub path: String,
    /// Size in bytes (the LFS size for LFS files).
    pub size: u64,
    /// Lowercase hex sha256, present for LFS files (every GGUF).
    pub sha256: Option<String>,
}

/// Why a Hub response could not be used.
///
/// # Examples
///
/// ```
/// assert!(whip_models::hub::parse_tree("{").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubError {
    /// Not the JSON shape the Hub documents.
    Malformed(String),
}

impl fmt::Display for HubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(detail) => write!(f, "unexpected Hugging Face API response: {detail}"),
        }
    }
}

impl std::error::Error for HubError {}

#[derive(Deserialize)]
struct RawEntry {
    #[serde(rename = "type", default)]
    kind: String,
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    lfs: Option<RawLfs>,
}

#[derive(Deserialize)]
struct RawLfs {
    oid: String,
    #[serde(default)]
    size: Option<u64>,
}

/// Files (not directories) in a tree listing. Hashes that are not 64 hex
/// digits are dropped (treated as unknown), never trusted.
///
/// # Errors
///
/// [`HubError::Malformed`] when the text is not a JSON array of entries.
pub fn parse_tree(json: &str) -> Result<Vec<HubFile>, HubError> {
    let entries: Vec<RawEntry> =
        serde_json::from_str(json).map_err(|err| HubError::Malformed(err.to_string()))?;
    Ok(entries
        .into_iter()
        .filter(|e| e.kind != "directory")
        .map(|e| {
            let (size, sha256) = match e.lfs {
                Some(lfs) => (
                    lfs.size.unwrap_or(e.size),
                    Some(lfs.oid.to_ascii_lowercase()),
                ),
                None => (e.size, None),
            };
            HubFile {
                path: e.path,
                size,
                sha256: sha256.filter(|h| is_sha256(h)),
            }
        })
        .collect())
}

/// The files that make up the model whose (first) file is `path`: just that
/// file, or every `-NNNNN-of-MMMMM.gguf` part of a split GGUF in order.
/// `None` when `path` is not in the listing or a part is missing.
///
/// # Examples
///
/// ```
/// use whip_models::hub::{model_files, HubFile};
///
/// let f = |p: &str| HubFile { path: p.into(), size: 1, sha256: None };
/// let listing = [f("q/m-00002-of-00002.gguf"), f("q/m-00001-of-00002.gguf"), f("other.gguf")];
/// let parts = model_files(&listing, "q/m-00001-of-00002.gguf").expect("both parts");
/// assert_eq!(parts[1].path, "q/m-00002-of-00002.gguf");
/// assert_eq!(model_files(&listing, "other.gguf").map(|v| v.len()), Some(1));
/// assert!(model_files(&listing, "missing.gguf").is_none());
/// ```
pub fn model_files(listing: &[HubFile], path: &str) -> Option<Vec<HubFile>> {
    let first = listing.iter().find(|f| f.path == path)?;
    let Some((stem, total)) = split_pattern(path) else {
        return Some(vec![first.clone()]);
    };
    (1..=total)
        .map(|part| {
            let want = format!("{stem}-{part:05}-of-{total:05}.gguf");
            listing.iter().find(|f| f.path == want).cloned()
        })
        .collect()
}

/// `("dir/name", 4)` for `dir/name-0000k-of-00004.gguf`.
fn split_pattern(path: &str) -> Option<(&str, u32)> {
    let base = path.strip_suffix(".gguf")?;
    let (rest, total) = base.rsplit_once("-of-")?;
    let (stem, _part) = rest.rsplit_once('-')?;
    let total: u32 = total.parse().ok()?;
    (total > 0 && total <= 999).then_some((stem, total))
}

/// 64 lowercase-or-uppercase hex digits.
///
/// # Examples
///
/// ```
/// assert!(whip_models::hub::is_sha256(&"a".repeat(64)));
/// assert!(!whip_models::hub::is_sha256("abc"));
/// ```
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}
