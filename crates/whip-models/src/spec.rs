//! Model specifications and the `--model` syntax.

use std::fmt;

use serde::{Deserialize, Serialize};

/// One file of a model: where it is in the Hub repo, and what it must be.
///
/// # Examples
///
/// ```
/// use whip_models::ModelFile;
///
/// let file = ModelFile::new("UD-Q4_K_XL/model-00001-of-00002.gguf", 10, "ab".repeat(32));
/// assert_eq!(file.file_name(), "model-00001-of-00002.gguf");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFile {
    /// Path inside the repo, e.g. `Qwen3.6-35B-A3B-Q4_K_M.gguf`.
    pub path: String,
    /// Exact size in bytes.
    pub size: u64,
    /// Lowercase hex sha256 of the content (the Hub's LFS oid).
    pub sha256: String,
}

impl ModelFile {
    /// Creates a file entry.
    pub fn new(path: impl Into<String>, size: u64, sha256: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            size,
            sha256: sha256.into(),
        }
    }

    /// The last path component: the name the file gets in the cache.
    pub fn file_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// How a model expects its conversation to be laid out.
///
/// The local runtime (whip-llm) renders prompts itself instead of running
/// the GGUF's Jinja template, so every catalog model names its format here.
///
/// # Examples
///
/// ```
/// use whip_models::PromptFormat;
///
/// assert_eq!(PromptFormat::default(), PromptFormat::ChatMl { thinking: false });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PromptFormat {
    /// ChatML (`<|im_start|>role ... <|im_end|>`), used by every Qwen model.
    /// With `thinking: false` the assistant turn opens with an empty
    /// `<think></think>` block, which is how Qwen3.x templates switch
    /// reasoning off: a hotkey command wants the answer, not a monologue.
    ChatMl {
        /// Let the model reason before answering.
        thinking: bool,
    },
}

impl Default for PromptFormat {
    fn default() -> Self {
        Self::ChatMl { thinking: false }
    }
}

/// Everything needed to fetch, verify and run one model.
///
/// # Examples
///
/// ```
/// use whip_models::catalog;
///
/// let tiny = catalog::find("qwen3.5-0.8b").expect("in catalog");
/// assert_eq!(tiny.files.len(), 1);
/// assert!(tiny.total_size() < 1_000_000_000);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    /// Stable id, e.g. `qwen3.6-35b-a3b`, or `hf:owner/repo/file` for ad-hoc models.
    pub id: String,
    /// Hub repo, e.g. `ggml-org/Qwen3.6-35B-A3B-GGUF`.
    pub repo: String,
    /// Pinned commit (or branch, for ad-hoc models).
    pub revision: String,
    /// Files to download; the first is the one the runtime loads (split
    /// GGUFs list every part, first part first).
    pub files: Vec<ModelFile>,
    /// Context the runtime allocates, in tokens.
    pub context_window: u32,
    /// Conversation layout.
    #[serde(default)]
    pub format: PromptFormat,
    /// One line for `whip models list`.
    #[serde(default)]
    pub summary: String,
}

impl ModelSpec {
    /// Bytes to download for the whole model.
    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// The file the runtime opens (the first part of a split GGUF).
    ///
    /// # Panics
    ///
    /// Never for specs from the catalog or [`crate::Downloader::resolve`],
    /// which always have at least one file.
    pub fn primary_file(&self) -> &ModelFile {
        &self.files[0]
    }

    /// Directory name inside the [`crate::ModelStore`]: the id with every
    /// character outside `[A-Za-z0-9._-]` replaced by `_`.
    ///
    /// # Examples
    ///
    /// ```
    /// use whip_models::{ModelFile, ModelSpec, PromptFormat};
    ///
    /// let spec = ModelSpec {
    ///     id: "hf:owner/repo/m.gguf@main".into(), repo: "owner/repo".into(), revision: "main".into(),
    ///     files: vec![ModelFile::new("m.gguf", 1, "00")], context_window: 4096,
    ///     format: PromptFormat::default(), summary: String::new(),
    /// };
    /// assert_eq!(spec.dir_name(), "hf_owner_repo_m.gguf_main");
    /// ```
    pub fn dir_name(&self) -> String {
        self.id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    }
}

/// What `--model` (or `whip models pull NAME`) refers to.
///
/// # Examples
///
/// ```
/// use whip_models::ModelRef;
///
/// assert_eq!(ModelRef::parse("qwen3.5-0.8b")?, ModelRef::Catalog("qwen3.5-0.8b".into()));
/// assert_eq!(
///     ModelRef::parse("hf:ggml-org/Qwen3.5-0.8B-GGUF/Qwen3.5-0.8B-Q8_0.gguf@1c0b529")?,
///     ModelRef::HuggingFace {
///         repo: "ggml-org/Qwen3.5-0.8B-GGUF".into(),
///         path: "Qwen3.5-0.8B-Q8_0.gguf".into(),
///         revision: Some("1c0b529".into()),
///     }
/// );
/// assert!(ModelRef::parse("hf:just-a-repo").is_err());
/// # Ok::<(), whip_models::SpecError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelRef {
    /// An id from [`crate::catalog`].
    Catalog(String),
    /// Any public GGUF on the Hub.
    HuggingFace {
        /// `owner/name`.
        repo: String,
        /// File path inside the repo (may contain `/`).
        path: String,
        /// Commit or branch; `None` means `main`.
        revision: Option<String>,
    },
}

/// Why a model reference or spec was rejected.
///
/// # Examples
///
/// ```
/// use whip_models::{ModelRef, SpecError};
///
/// assert_eq!(ModelRef::parse(""), Err(SpecError::Empty));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecError {
    /// The reference was blank.
    Empty,
    /// An `hf:` reference that is not `OWNER/REPO/FILE.gguf[@REVISION]`.
    BadHubReference(String),
    /// A catalog id that does not exist.
    UnknownModel(String),
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("model name is empty"),
            Self::BadHubReference(text) => {
                write!(f, "{text:?} is not hf:OWNER/REPO/FILE.gguf[@REVISION]")
            }
            Self::UnknownModel(id) => write!(
                f,
                "unknown model {id:?}; run `whip models list`, or use hf:OWNER/REPO/FILE.gguf"
            ),
        }
    }
}

impl std::error::Error for SpecError {}

impl ModelRef {
    /// Parses a catalog id or an `hf:` reference.
    ///
    /// # Errors
    ///
    /// [`SpecError::Empty`] for blank input, [`SpecError::BadHubReference`]
    /// for an `hf:` reference without owner, repo and a `.gguf` file, or with
    /// `..`, empty path segments or whitespace.
    pub fn parse(text: &str) -> Result<Self, SpecError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(SpecError::Empty);
        }
        let Some(rest) = text.strip_prefix("hf:") else {
            return Ok(Self::Catalog(text.to_owned()));
        };
        let bad = || SpecError::BadHubReference(text.to_owned());
        let (location, revision) = match rest.rsplit_once('@') {
            Some((location, revision)) if valid_segment(revision) => {
                (location, Some(revision.to_owned()))
            }
            Some(_) => return Err(bad()),
            None => (rest, None),
        };
        let segments: Vec<&str> = location.split('/').collect();
        if segments.len() < 3 || !segments.iter().all(|s| valid_segment(s)) {
            return Err(bad());
        }
        let path = segments[2..].join("/");
        if !path.to_ascii_lowercase().ends_with(".gguf") {
            return Err(bad());
        }
        Ok(Self::HuggingFace {
            repo: format!("{}/{}", segments[0], segments[1]),
            path,
            revision,
        })
    }

    /// The id a spec resolved from this reference gets.
    ///
    /// # Examples
    ///
    /// ```
    /// use whip_models::ModelRef;
    ///
    /// let r = ModelRef::parse("hf:a/b/c.gguf")?;
    /// assert_eq!(r.id(), "hf:a/b/c.gguf@main");
    /// # Ok::<(), whip_models::SpecError>(())
    /// ```
    pub fn id(&self) -> String {
        match self {
            Self::Catalog(id) => id.clone(),
            Self::HuggingFace {
                repo,
                path,
                revision,
            } => format!("hf:{repo}/{path}@{}", revision.as_deref().unwrap_or("main")),
        }
    }
}

fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
}

/// Human-readable size in binary units, for progress and `whip models list`.
///
/// # Examples
///
/// ```
/// use whip_models::format_bytes;
///
/// assert_eq!(format_bytes(512), "512 B");
/// assert_eq!(format_bytes(1536), "1.5 KiB");
/// assert_eq!(format_bytes(20_542_732_576), "19.1 GiB");
/// ```
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}
