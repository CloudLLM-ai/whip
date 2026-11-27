//! Whip's long-term memory, stored in [MentisDB](https://github.com/CloudLLM-ai/mentisdb).
//!
//! [`MentisMemory`] implements [`whip_core::memory::Memory`] on an embedded,
//! in-process MentisDB: no daemon, no network, nothing leaves the machine.
//!
//! # One chain for everything
//!
//! Whip keeps **a single MentisDB chain per user**, key [`CHAIN_KEY`]
//! (`"whip"`), in the per-user data directory
//! ([`whip_core::paths::default_memory_dir`]). Focus history, commands with
//! their outcomes, preferences and facts all go into that one chain; there
//! are no per-kind or per-session chains. Entries are told apart inside the
//! chain by thought type and tag:
//!
//! | [`MemoryKind`] | MentisDB `ThoughtType` | Tags | Importance |
//! |----------------|------------------------|------|------------|
//! | `Focus` | `Finding` | `whip`, `whip:focus` | 0.1 |
//! | `Command` | `ActionTaken` | `whip`, `whip:command` | 0.4 |
//! | `Preference` | `PreferenceUpdate` | `whip`, `whip:preference` | 0.9 |
//! | `Fact` | `FactLearned` | `whip`, `whip:fact` | 0.8 |
//!
//! Every thought is written by the agent [`AGENT_ID`] (`"whip"`). Reads
//! filter by the `whip:<kind>` tag, so thoughts another tool appends to the
//! chain without one are ignored. Recall uses MentisDB's ranked search
//! (BM25 with thesaurus expansion; vector search is not compiled in).
//!
//! # Durability and time
//!
//! Appends are flushed before [`Memory::remember`] returns (MentisDB's
//! default `auto_flush`), so a helper that exits abruptly loses nothing.
//! MentisDB stamps each thought at write time; that stamp is the `at`
//! recalled entries carry.
//!
//! # Examples
//!
//! ```
//! use std::time::SystemTime;
//! use whip_core::memory::{Memory, MemoryEntry, MemoryKind, RecallQuery};
//! use whip_memory::MentisMemory;
//!
//! let dir = tempfile::tempdir()?;
//! let memory = MentisMemory::open(dir.path())?;
//! memory.remember(&MemoryEntry::preference("open web links in Firefox", SystemTime::now()))?;
//! drop(memory);
//!
//! // A later run sees it.
//! let memory = MentisMemory::open(dir.path())?;
//! let hits = memory.recall(&RecallQuery::new("open this web link"))?;
//! assert_eq!(hits[0].kind, MemoryKind::Preference);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use mentisdb::{MentisDb, RankedSearchQuery, Thought, ThoughtInput, ThoughtQuery, ThoughtType};
use whip_core::memory::{Memory, MemoryEntry, MemoryError, MemoryKind, RecallQuery};

/// The one chain all of Whip's memory lives in.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_memory::CHAIN_KEY, "whip");
/// ```
pub const CHAIN_KEY: &str = "whip";

/// The agent every Whip thought is written as.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_memory::AGENT_ID, "whip");
/// ```
pub const AGENT_ID: &str = "whip";

/// Tag on every thought Whip writes, alongside the kind's own tag.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_memory::WHIP_TAG, "whip");
/// ```
pub const WHIP_TAG: &str = "whip";

/// A [`Memory`] backed by Whip's MentisDB chain.
///
/// `MentisDb` needs `&mut` to append, so the chain sits behind a mutex; the
/// store is shared across the helper's threads as an `Arc<dyn Memory>`.
///
/// # Examples
///
/// ```
/// use whip_memory::{MentisMemory, CHAIN_KEY};
///
/// let dir = tempfile::tempdir()?;
/// let memory = MentisMemory::open(dir.path().join("memory"))?;
/// assert_eq!(memory.dir(), dir.path().join("memory"));
/// assert_eq!(memory.chain_key(), CHAIN_KEY);
/// assert_eq!(memory.len(), 0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct MentisMemory {
    dir: PathBuf,
    db: Mutex<MentisDb>,
}

impl MentisMemory {
    /// Opens (or creates) Whip's chain in `dir`, creating the directory (and
    /// any missing parents) readable only by the user on Unix (`0700`).
    ///
    /// # Errors
    ///
    /// [`MemoryError::Unavailable`] when the directory cannot be created or
    /// the chain cannot be opened (permissions, corruption).
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, MemoryError> {
        let dir = dir.as_ref().to_path_buf();
        let unavailable =
            |err: std::io::Error| MemoryError::Unavailable(format!("{}: {err}", dir.display()));
        create_private_dir(&dir).map_err(unavailable)?;
        let db = MentisDb::open_with_key(&dir, CHAIN_KEY).map_err(unavailable)?;
        Ok(Self {
            dir,
            db: Mutex::new(db),
        })
    }

    /// Opens the chain in the OS's per-user data directory
    /// ([`whip_core::paths::default_memory_dir`]).
    ///
    /// # Errors
    ///
    /// [`MemoryError::Unavailable`] when there is no data directory (for
    /// example `HOME` is unset) or [`open`](Self::open) fails.
    pub fn open_default() -> Result<Self, MemoryError> {
        let dir = whip_core::paths::default_memory_dir().ok_or_else(|| {
            MemoryError::Unavailable("no per-user data directory (is HOME set?)".into())
        })?;
        Self::open(dir)
    }

    /// The directory holding the chain.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The chain key, always [`CHAIN_KEY`].
    pub fn chain_key(&self) -> &'static str {
        CHAIN_KEY
    }

    /// Number of thoughts in the chain (every kind).
    pub fn len(&self) -> usize {
        self.lock().thoughts().len()
    }

    /// Whether the chain has no thoughts.
    ///
    /// # Examples
    ///
    /// ```
    /// let dir = tempfile::tempdir()?;
    /// assert!(whip_memory::MentisMemory::open(dir.path())?.is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the chain's hash links and signatures verify.
    ///
    /// # Examples
    ///
    /// ```
    /// let dir = tempfile::tempdir()?;
    /// assert!(whip_memory::MentisMemory::open(dir.path())?.verify_integrity());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn verify_integrity(&self) -> bool {
        self.lock().verify_integrity()
    }

    fn lock(&self) -> MutexGuard<'_, MentisDb> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Memory for MentisMemory {
    fn name(&self) -> &'static str {
        "mentisdb"
    }

    fn remember(&self, entry: &MemoryEntry) -> Result<(), MemoryError> {
        let input = ThoughtInput::new(thought_type(entry.kind), entry.text.clone())
            .with_importance(importance(entry.kind))
            .with_tags([WHIP_TAG, entry.kind.tag()]);
        self.lock()
            .append_thought(AGENT_ID, input)
            .map(drop)
            .map_err(|err| MemoryError::Storage(err.to_string()))
    }

    fn recall(&self, query: &RecallQuery) -> Result<Vec<MemoryEntry>, MemoryError> {
        let kinds: Vec<MemoryKind> = MemoryKind::ALL
            .into_iter()
            .filter(|kind| query.matches_kind(*kind))
            .collect();
        if query.limit == 0 || kinds.is_empty() {
            return Ok(Vec::new());
        }
        let filter = ThoughtQuery::new().with_tags_any(kinds.iter().map(|kind| kind.tag()));
        let db = self.lock();
        if query.text.trim().is_empty() {
            return Ok(newest_first(db.query(&filter.with_limit(query.limit))));
        }
        let ranked = RankedSearchQuery::new()
            .with_text(query.text.trim())
            .with_filter(filter)
            .with_limit(query.limit);
        Ok(db
            .query_ranked(&ranked)
            .hits
            .iter()
            .filter_map(|hit| entry(hit.thought))
            .collect())
    }

    fn recent(&self, kind: MemoryKind, limit: usize) -> Result<Vec<MemoryEntry>, MemoryError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let filter = ThoughtQuery::new()
            .with_tags_any([kind.tag()])
            .with_limit(limit);
        Ok(newest_first(self.lock().query(&filter)))
    }
}

/// `create_dir_all`, with new directories private to the user on Unix.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// `MentisDb::query` returns matches oldest first.
fn newest_first(thoughts: Vec<&Thought>) -> Vec<MemoryEntry> {
    thoughts.into_iter().rev().filter_map(entry).collect()
}

fn entry(thought: &Thought) -> Option<MemoryEntry> {
    let kind = thought
        .tags
        .iter()
        .find_map(|tag| MemoryKind::from_tag(tag))?;
    Some(MemoryEntry::new(
        kind,
        thought.content.clone(),
        SystemTime::from(thought.timestamp),
    ))
}

fn thought_type(kind: MemoryKind) -> ThoughtType {
    match kind {
        MemoryKind::Focus => ThoughtType::Finding,
        MemoryKind::Command => ThoughtType::ActionTaken,
        MemoryKind::Preference => ThoughtType::PreferenceUpdate,
        MemoryKind::Fact => ThoughtType::FactLearned,
    }
}

fn importance(kind: MemoryKind) -> f32 {
    match kind {
        MemoryKind::Focus => 0.1,
        MemoryKind::Command => 0.4,
        MemoryKind::Preference => 0.9,
        MemoryKind::Fact => 0.8,
    }
}
