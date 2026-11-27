//! Anonymous, resumable, verified downloads from the Hugging Face Hub.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::header::RANGE;
use reqwest::StatusCode;
use sha2::{Digest, Sha256};

use crate::catalog;
use crate::hub::{self, HubError};
use crate::spec::{ModelFile, ModelRef, ModelSpec, PromptFormat, SpecError};
use crate::store::{ModelStore, StoreError};

/// Where models come from unless [`ENDPOINT_ENV`] says otherwise.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_models::DEFAULT_ENDPOINT, "https://huggingface.co");
/// ```
pub const DEFAULT_ENDPOINT: &str = "https://huggingface.co";

/// Environment variable that points downloads at a Hub mirror (same
/// convention as the Hugging Face tools). Tests point it at a local server.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_models::ENDPOINT_ENV, "HF_ENDPOINT");
/// ```
pub const ENDPOINT_ENV: &str = "HF_ENDPOINT";

/// Context window given to ad-hoc `hf:` models.
const HUB_MODEL_CONTEXT: u32 = 8_192;

/// Download progress, reported as bytes arrive (at most every 1 MiB plus
/// once per file at start and end).
///
/// # Examples
///
/// ```
/// let p = whip_models::Progress { file: "m.gguf".into(), file_index: 0, file_count: 1, done: 512, total: 1024, resumed_from: 0 };
/// assert_eq!(p.percent(), 50.0);
/// assert_eq!(p.to_string(), "m.gguf [1/1] 512 B / 1.0 KiB (50.0%)");
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// File being fetched.
    pub file: String,
    /// Zero-based index of the file in the model.
    pub file_index: usize,
    /// Files in the model.
    pub file_count: usize,
    /// Bytes of this file on disk so far.
    pub done: u64,
    /// Expected size of this file.
    pub total: u64,
    /// Bytes that were already on disk from an earlier, interrupted download.
    pub resumed_from: u64,
}

impl Progress {
    /// Percent of this file done (100 for empty files).
    pub fn percent(&self) -> f64 {
        if self.total == 0 {
            100.0
        } else {
            self.done as f64 * 100.0 / self.total as f64
        }
    }
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} [{}/{}] {} / {} ({:.1}%)",
            self.file,
            self.file_index + 1,
            self.file_count,
            crate::format_bytes(self.done),
            crate::format_bytes(self.total),
            self.percent()
        )
    }
}

/// Why a model could not be fetched.
///
/// # Examples
///
/// ```
/// use whip_models::DownloadError;
///
/// let err = DownloadError::Gated { url: "https://huggingface.co/x".into() };
/// assert!(err.to_string().contains("needs a Hugging Face login"));
/// ```
#[derive(Debug)]
pub enum DownloadError {
    /// Bad model reference.
    Spec(SpecError),
    /// Network failure (DNS, TLS, connection reset...).
    Http(String),
    /// The server answered with an unexpected status.
    Status {
        /// Requested URL.
        url: String,
        /// HTTP status code.
        status: u16,
    },
    /// The repo is private or gated: Whip only uses models anyone can fetch.
    Gated {
        /// Requested URL.
        url: String,
    },
    /// The file is not in the repo listing.
    MissingFile {
        /// Repo searched.
        repo: String,
        /// Path asked for.
        path: String,
    },
    /// The Hub listing has no sha256 for a file, so it cannot be verified.
    Unverifiable(String),
    /// Unparseable Hub API answer.
    Hub(HubError),
    /// The finished file has the wrong size.
    SizeMismatch {
        /// File name.
        file: String,
        /// Size from the spec.
        expected: u64,
        /// Size on disk.
        actual: u64,
    },
    /// The finished file hashes to something else; it was deleted.
    ChecksumMismatch {
        /// File name.
        file: String,
        /// sha256 from the spec.
        expected: String,
        /// sha256 of what arrived.
        actual: String,
    },
    /// Writing to the cache failed.
    Io(PathBuf, io::Error),
    /// The cache refused the finished model.
    Store(StoreError),
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spec(err) => err.fmt(f),
            Self::Http(detail) => write!(f, "download failed: {detail}"),
            Self::Status { url, status } => write!(f, "{url} answered HTTP {status}"),
            Self::Gated { url } => write!(
                f,
                "{url} needs a Hugging Face login (private or gated repo); Whip only downloads public models"
            ),
            Self::MissingFile { repo, path } => write!(f, "{path:?} is not in {repo}"),
            Self::Unverifiable(path) => {
                write!(f, "the Hub lists no sha256 for {path:?}, so it cannot be verified")
            }
            Self::Hub(err) => err.fmt(f),
            Self::SizeMismatch {
                file,
                expected,
                actual,
            } => write!(f, "{file}: expected {expected} bytes, got {actual}"),
            Self::ChecksumMismatch {
                file,
                expected,
                actual,
            } => write!(
                f,
                "{file}: sha256 mismatch (expected {expected}, got {actual}); the file was deleted, run the pull again"
            ),
            Self::Io(path, err) => write!(f, "{}: {err}", path.display()),
            Self::Store(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for DownloadError {}

impl From<SpecError> for DownloadError {
    fn from(err: SpecError) -> Self {
        Self::Spec(err)
    }
}

/// Fetches models from the Hub (or a mirror), without credentials.
///
/// No `Authorization` header is ever sent and no token is read: every
/// catalog repo is public. Downloads go to `<file>.part` and resume with an
/// HTTP `Range` request after an interruption; the bytes are hashed while
/// they stream, and the file is renamed into place only when size and
/// sha256 match.
///
/// # Examples
///
/// Pull from a mirror (here a URL that is never contacted):
///
/// ```
/// use whip_models::Downloader;
///
/// let hub = Downloader::with_endpoint("http://127.0.0.1:9/")?;
/// assert_eq!(
///     hub.file_url("ggml-org/Qwen3.5-0.8B-GGUF", "main", "Qwen3.5-0.8B-Q4_0.gguf"),
///     "http://127.0.0.1:9/ggml-org/Qwen3.5-0.8B-GGUF/resolve/main/Qwen3.5-0.8B-Q4_0.gguf"
/// );
/// # Ok::<(), whip_models::DownloadError>(())
/// ```
#[derive(Debug, Clone)]
pub struct Downloader {
    client: Client,
    endpoint: String,
}

impl Downloader {
    /// A downloader for [`DEFAULT_ENDPOINT`], or the mirror in [`ENDPOINT_ENV`].
    ///
    /// # Errors
    ///
    /// [`DownloadError::Http`] when the HTTP client cannot be built (TLS setup).
    pub fn new() -> Result<Self, DownloadError> {
        let endpoint = std::env::var(ENDPOINT_ENV)
            .ok()
            .filter(|e| !e.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_ENDPOINT.to_owned());
        Self::with_endpoint(&endpoint)
    }

    /// A downloader for `endpoint` (scheme and host, e.g. a mirror).
    ///
    /// # Errors
    ///
    /// [`DownloadError::Http`] when the HTTP client cannot be built.
    pub fn with_endpoint(endpoint: &str) -> Result<Self, DownloadError> {
        let client = Client::builder()
            .user_agent(concat!("whip/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(30))
            // The blocking client's default 30 s timeout covers the whole
            // response; a 100 GB file takes as long as it takes.
            .timeout(None::<Duration>)
            .build()
            .map_err(|e| DownloadError::Http(e.to_string()))?;
        Ok(Self {
            client,
            endpoint: endpoint.trim_end_matches('/').to_owned(),
        })
    }

    /// The endpoint downloads go to.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The public download URL of one file at one revision.
    pub fn file_url(&self, repo: &str, revision: &str, path: &str) -> String {
        format!("{}/{repo}/resolve/{revision}/{path}", self.endpoint)
    }

    /// Turns a reference into a spec: catalog ids offline, `hf:` references
    /// through the Hub's tree API (sizes and sha256 from LFS metadata; every
    /// part of a split GGUF).
    ///
    /// # Errors
    ///
    /// [`DownloadError::Spec`] for unknown catalog ids,
    /// [`DownloadError::MissingFile`] / [`DownloadError::Unverifiable`] when
    /// the file is absent or has no hash, and the HTTP errors.
    pub fn resolve(&self, model: &ModelRef) -> Result<ModelSpec, DownloadError> {
        let (repo, path, revision) = match model {
            ModelRef::Catalog(id) => {
                return catalog::find(id).ok_or_else(|| SpecError::UnknownModel(id.clone()).into())
            }
            ModelRef::HuggingFace {
                repo,
                path,
                revision,
            } => (repo, path, revision.as_deref().unwrap_or("main")),
        };
        let url = format!(
            "{}/api/models/{repo}/tree/{revision}?recursive=true",
            self.endpoint
        );
        let body = self
            .get(&url, None)?
            .text()
            .map_err(|e| DownloadError::Http(e.to_string()))?;
        let listing = hub::parse_tree(&body).map_err(DownloadError::Hub)?;
        let parts = hub::model_files(&listing, path).ok_or_else(|| DownloadError::MissingFile {
            repo: repo.clone(),
            path: path.clone(),
        })?;
        let files = parts
            .into_iter()
            .map(|f| match f.sha256 {
                Some(sha) => Ok(ModelFile::new(f.path, f.size, sha)),
                None => Err(DownloadError::Unverifiable(f.path)),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ModelSpec {
            id: model.id(),
            repo: repo.clone(),
            revision: revision.to_owned(),
            files,
            context_window: HUB_MODEL_CONTEXT,
            format: PromptFormat::default(),
            summary: format!("{repo}/{path}"),
        })
    }

    /// Downloads every missing file of `spec` into `store`, resuming partial
    /// files, verifying sizes and sha256, then marks the model installed.
    /// Returns the path the runtime should load.
    ///
    /// # Errors
    ///
    /// Any [`DownloadError`]. A checksum mismatch deletes the bad file so the
    /// next pull starts clean; other errors keep the `.part` file to resume.
    pub fn pull(
        &self,
        spec: &ModelSpec,
        store: &ModelStore,
        progress: &mut dyn FnMut(&Progress),
    ) -> Result<PathBuf, DownloadError> {
        let dir = store.model_dir(spec);
        fs::create_dir_all(&dir).map_err(|e| DownloadError::Io(dir.clone(), e))?;
        for (index, file) in spec.files.iter().enumerate() {
            let target = store.file_path(spec, index);
            let done = fs::metadata(&target).is_ok_and(|m| m.len() == file.size);
            if done && store.is_installed(spec) {
                continue;
            }
            if done && hash_file(&target)? == file.sha256 {
                continue;
            }
            let url = self.file_url(&spec.repo, &spec.revision, &file.path);
            self.fetch(&url, file, &target, index, spec.files.len(), progress)?;
        }
        store.mark_installed(spec).map_err(DownloadError::Store)?;
        Ok(store.primary_path(spec))
    }

    fn fetch(
        &self,
        url: &str,
        file: &ModelFile,
        target: &Path,
        file_index: usize,
        file_count: usize,
        progress: &mut dyn FnMut(&Progress),
    ) -> Result<(), DownloadError> {
        let part = target.with_file_name(format!("{}.part", file.file_name()));
        let io_err = |e| DownloadError::Io(part.clone(), e);
        let mut hasher = Sha256::new();
        let mut have = match fs::metadata(&part) {
            Ok(meta) if meta.len() <= file.size => meta.len(),
            Ok(_) => {
                fs::remove_file(&part).map_err(io_err)?;
                0
            }
            Err(_) => 0,
        };
        if have > 0 {
            // Re-hash what is already on disk so the final digest covers it.
            copy_into(
                &mut File::open(&part).map_err(io_err)?,
                &mut hasher,
                None,
                &mut |_| {},
            )
            .map_err(io_err)?;
        }
        let resumed_from = have;
        let mut report = Progress {
            file: file.file_name().to_owned(),
            file_index,
            file_count,
            done: have,
            total: file.size,
            resumed_from,
        };
        progress(&report);
        if have < file.size {
            let mut response = self.get(url, (have > 0).then_some(have))?;
            let mut out = if response.status() == StatusCode::PARTIAL_CONTENT {
                OpenOptions::new()
                    .append(true)
                    .open(&part)
                    .map_err(io_err)?
            } else {
                // The server ignored the range: start over.
                hasher = Sha256::new();
                have = 0;
                File::create(&part).map_err(io_err)?
            };
            let mut last_report = have;
            copy_into(&mut response, &mut hasher, Some(&mut out), &mut |n| {
                have += n as u64;
                if have - last_report >= 1 << 20 {
                    last_report = have;
                    report.done = have;
                    progress(&report);
                }
            })
            .map_err(|e| DownloadError::Http(e.to_string()))?;
            out.flush().map_err(io_err)?;
            out.sync_all().map_err(io_err)?;
        }
        report.done = have;
        progress(&report);
        if have != file.size {
            return Err(DownloadError::SizeMismatch {
                file: file.file_name().to_owned(),
                expected: file.size,
                actual: have,
            });
        }
        let actual = hex(&hasher.finalize());
        if !actual.eq_ignore_ascii_case(&file.sha256) {
            let _ = fs::remove_file(&part);
            return Err(DownloadError::ChecksumMismatch {
                file: file.file_name().to_owned(),
                expected: file.sha256.clone(),
                actual,
            });
        }
        fs::rename(&part, target).map_err(|e| DownloadError::Io(target.to_path_buf(), e))
    }

    fn get(
        &self,
        url: &str,
        from: Option<u64>,
    ) -> Result<reqwest::blocking::Response, DownloadError> {
        let mut request = self.client.get(url);
        if let Some(from) = from {
            request = request.header(RANGE, format!("bytes={from}-"));
        }
        let response = request
            .send()
            .map_err(|e| DownloadError::Http(e.to_string()))?;
        match response.status() {
            s if s.is_success() => Ok(response),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(DownloadError::Gated {
                url: url.to_owned(),
            }),
            s => Err(DownloadError::Status {
                url: url.to_owned(),
                status: s.as_u16(),
            }),
        }
    }
}

/// Streams `from` into the hasher (and `to`), calling `on_chunk` with each
/// chunk's length.
fn copy_into(
    from: &mut dyn Read,
    hasher: &mut Sha256,
    mut to: Option<&mut File>,
    on_chunk: &mut dyn FnMut(usize),
) -> io::Result<()> {
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        hasher.update(&buf[..n]);
        if let Some(out) = to.as_deref_mut() {
            out.write_all(&buf[..n])?;
        }
        on_chunk(n);
    }
}

fn hash_file(path: &Path) -> Result<String, DownloadError> {
    let mut hasher = Sha256::new();
    let mut file = File::open(path).map_err(|e| DownloadError::Io(path.to_path_buf(), e))?;
    copy_into(&mut file, &mut hasher, None, &mut |_| {})
        .map_err(|e| DownloadError::Io(path.to_path_buf(), e))?;
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
