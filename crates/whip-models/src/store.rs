//! The per-user model cache.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::spec::ModelSpec;

/// Written next to a model's files once every file is downloaded and
/// verified; holds the [`ModelSpec`] as JSON. A directory without it is an
/// unfinished download.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_models::MARKER_FILE, "whip-model.json");
/// ```
pub const MARKER_FILE: &str = "whip-model.json";

/// A model found in the cache.
///
/// # Examples
///
/// ```
/// let dir = tempfile::tempdir()?;
/// let store = whip_models::ModelStore::new(dir.path());
/// assert!(store.list()?.is_empty());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledModel {
    /// The spec it was downloaded from.
    pub spec: ModelSpec,
    /// Its directory.
    pub dir: PathBuf,
}

/// A failure reading or changing the cache.
///
/// # Examples
///
/// ```
/// let err = whip_models::StoreError::NotInstalled("qwen".into());
/// assert_eq!(err.to_string(), "model \"qwen\" is not downloaded");
/// ```
#[derive(Debug)]
pub enum StoreError {
    /// Filesystem error, with the path involved.
    Io(PathBuf, io::Error),
    /// `rm` of a model that is not in the cache.
    NotInstalled(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, err) => write!(f, "{}: {err}", path.display()),
            Self::NotInstalled(id) => write!(f, "model {id:?} is not downloaded"),
        }
    }
}

impl std::error::Error for StoreError {}

/// The model cache: one directory per model, named [`ModelSpec::dir_name`].
///
/// ```text
/// models/
///   qwen3.6-35b-a3b/
///     Qwen3.6-35B-A3B-Q4_K_M.gguf
///     whip-model.json          <- written after sha256 verification
///   qwen3.5-0.8b/
///     Qwen3.5-0.8B-Q4_0.gguf.part   <- an interrupted download, resumed next pull
/// ```
///
/// # Examples
///
/// ```
/// use whip_models::{catalog, ModelStore};
///
/// let store = ModelStore::new("/tmp/whip-models");
/// let tiny = catalog::find("qwen3.5-0.8b").expect("in catalog");
/// assert_eq!(
///     store.primary_path(&tiny),
///     std::path::Path::new("/tmp/whip-models/qwen3.5-0.8b/Qwen3.5-0.8B-Q4_0.gguf")
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelStore {
    root: PathBuf,
}

impl ModelStore {
    /// A store rooted at `root` (created on first download).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The store in the OS's per-user data directory
    /// ([`whip_core::paths::default_models_dir`]); `None` when it cannot be
    /// resolved (e.g. `HOME` unset).
    ///
    /// # Examples
    ///
    /// ```
    /// if let Some(store) = whip_models::ModelStore::open_default() {
    ///     assert!(store.root().ends_with("models"));
    /// }
    /// ```
    pub fn open_default() -> Option<Self> {
        whip_core::paths::default_models_dir().map(Self::new)
    }

    /// The cache directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where `spec`'s files go.
    pub fn model_dir(&self, spec: &ModelSpec) -> PathBuf {
        self.root.join(spec.dir_name())
    }

    /// Where one of `spec`'s files goes.
    pub fn file_path(&self, spec: &ModelSpec, index: usize) -> PathBuf {
        self.model_dir(spec).join(spec.files[index].file_name())
    }

    /// The file the runtime loads.
    pub fn primary_path(&self, spec: &ModelSpec) -> PathBuf {
        self.file_path(spec, 0)
    }

    /// True when the download finished and was verified (the marker exists)
    /// and every file still has its expected size. Hashes are checked at
    /// download time, not on every start: rehashing 20 GB would take seconds.
    pub fn is_installed(&self, spec: &ModelSpec) -> bool {
        self.model_dir(spec).join(MARKER_FILE).is_file()
            && (0..spec.files.len()).all(|i| {
                fs::metadata(self.file_path(spec, i)).is_ok_and(|m| m.len() == spec.files[i].size)
            })
    }

    /// Records that `spec` is fully downloaded and verified.
    ///
    /// # Errors
    ///
    /// [`StoreError::Io`] when the marker cannot be written.
    pub fn mark_installed(&self, spec: &ModelSpec) -> Result<(), StoreError> {
        let dir = self.model_dir(spec);
        fs::create_dir_all(&dir).map_err(|e| StoreError::Io(dir.clone(), e))?;
        let path = dir.join(MARKER_FILE);
        let json = serde_json::to_string_pretty(spec).unwrap_or_default();
        fs::write(&path, json).map_err(|e| StoreError::Io(path, e))
    }

    /// Every finished model in the cache, sorted by id. Directories without
    /// a readable marker (partial downloads, foreign files) are skipped.
    ///
    /// # Errors
    ///
    /// [`StoreError::Io`] when the cache exists but cannot be read.
    pub fn list(&self) -> Result<Vec<InstalledModel>, StoreError> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(StoreError::Io(self.root.clone(), err)),
        };
        let mut models: Vec<InstalledModel> = entries
            .flatten()
            .filter_map(|entry| {
                let dir = entry.path();
                let text = fs::read_to_string(dir.join(MARKER_FILE)).ok()?;
                let spec: ModelSpec = serde_json::from_str(&text).ok()?;
                Some(InstalledModel { spec, dir })
            })
            .collect();
        models.sort_by(|a, b| a.spec.id.cmp(&b.spec.id));
        Ok(models)
    }

    /// Deletes the model with this id (finished or partial).
    ///
    /// # Errors
    ///
    /// [`StoreError::NotInstalled`] when nothing is cached under that id,
    /// [`StoreError::Io`] when deletion fails.
    pub fn remove(&self, spec: &ModelSpec) -> Result<PathBuf, StoreError> {
        let dir = self.model_dir(spec);
        if !dir.exists() {
            return Err(StoreError::NotInstalled(spec.id.clone()));
        }
        fs::remove_dir_all(&dir).map_err(|e| StoreError::Io(dir.clone(), e))?;
        Ok(dir)
    }
}
