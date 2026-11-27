//! Long-term memory: what Whip remembers across runs.
//!
//! The harness writes four kinds of [`MemoryEntry`] through the [`Memory`]
//! trait and recalls the relevant ones into the prompt envelope's
//! `<memories>` section (spec: `docs/prompt-format.md`):
//!
//! | [`MemoryKind`] | Written when | Recalled into the prompt |
//! |----------------|--------------|--------------------------|
//! | `Focus` | every app switch a helper observes | no: it seeds the [`FocusLog`] at startup ([`restore_focus`]) |
//! | `Command` | every request the harness runs, with its [`CommandOutcome`] | yes, when relevant to the new request |
//! | `Preference` | the user says `/prefer ...` ([`Directive`]) | yes |
//! | `Fact` | the user says `/remember ...` ([`Directive`]) | yes |
//!
//! All kinds live in **one store per user**. The production backend is the
//! `whip-memory` crate, which keeps a single MentisDB chain (key `whip`) in
//! the OS data directory ([`crate::paths`]) and tells kinds apart by thought
//! type and tag ([`MemoryKind::tag`]), never by separate chains.
//! [`InMemory`] is the dependency-free implementation used by tests and by
//! `whip --no-memory`.
//!
//! Memory is best effort: a failed write or recall must never block a
//! command, so the [`Harness`](crate::Harness) reports [`MemoryError`]s to a
//! callback and carries on.
//!
//! # Examples
//!
//! ```
//! use std::time::SystemTime;
//! use whip_core::memory::{InMemory, Memory, MemoryEntry, MemoryKind, RecallQuery};
//!
//! let memory = InMemory::new();
//! memory.remember(&MemoryEntry::preference("open web links in Firefox", SystemTime::now()))?;
//! memory.remember(&MemoryEntry::fact("my notes live in ~/notes", SystemTime::now()))?;
//!
//! let hits = memory.recall(&RecallQuery::new("open this link").limit(5))?;
//! assert_eq!(hits.len(), 1);
//! assert_eq!(hits[0].kind, MemoryKind::Preference);
//! # Ok::<(), whip_core::memory::MemoryError>(())
//! ```

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::str::FromStr;
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use crate::{FocusEvent, FocusLog};

/// What a memory is about. Each kind maps to one tag in the shared store.
///
/// # Examples
///
/// ```
/// use whip_core::memory::MemoryKind;
///
/// assert_eq!(MemoryKind::Preference.as_str(), "preference");
/// assert_eq!(MemoryKind::Preference.tag(), "whip:preference");
/// assert_eq!(MemoryKind::from_tag("whip:fact"), Some(MemoryKind::Fact));
/// assert_eq!("command".parse(), Ok(MemoryKind::Command));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MemoryKind {
    /// An app switch; text is [`focus_text`].
    Focus,
    /// A request the harness ran and how it ended; text is
    /// `"{request} → {outcome}"`.
    Command,
    /// Something the user wants done a certain way.
    Preference,
    /// Something true about the user or their machine.
    Fact,
}

impl MemoryKind {
    /// Every kind, in declaration order.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(whip_core::memory::MemoryKind::ALL.len(), 4);
    /// ```
    pub const ALL: [MemoryKind; 4] = [Self::Focus, Self::Command, Self::Preference, Self::Fact];

    /// The kinds the harness recalls into the prompt (everything but focus,
    /// which the envelope already carries as `<focus_history>`).
    ///
    /// # Examples
    ///
    /// ```
    /// use whip_core::memory::MemoryKind;
    ///
    /// assert!(!MemoryKind::RECALLED.contains(&MemoryKind::Focus));
    /// ```
    pub const RECALLED: [MemoryKind; 3] = [Self::Preference, Self::Fact, Self::Command];

    /// Stable lowercase name, used as `kind=` in the envelope.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(whip_core::memory::MemoryKind::Focus.as_str(), "focus");
    /// ```
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::Command => "command",
            Self::Preference => "preference",
            Self::Fact => "fact",
        }
    }

    /// The tag a backend stores this kind under: `whip:{name}`.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(whip_core::memory::MemoryKind::Command.tag(), "whip:command");
    /// ```
    pub fn tag(self) -> &'static str {
        match self {
            Self::Focus => "whip:focus",
            Self::Command => "whip:command",
            Self::Preference => "whip:preference",
            Self::Fact => "whip:fact",
        }
    }

    /// The kind a [`tag`](Self::tag) names, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// use whip_core::memory::MemoryKind;
    ///
    /// assert_eq!(MemoryKind::from_tag("whip:focus"), Some(MemoryKind::Focus));
    /// assert_eq!(MemoryKind::from_tag("focus"), None);
    /// ```
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.tag() == tag)
    }
}

impl fmt::Display for MemoryKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A string that is not a [`MemoryKind`] name.
///
/// # Examples
///
/// ```
/// use whip_core::memory::MemoryKind;
///
/// let err = "nope".parse::<MemoryKind>().expect_err("not a kind");
/// assert_eq!(err.to_string(), r#"unknown memory kind "nope""#);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseMemoryKindError(pub String);

impl fmt::Display for ParseMemoryKindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown memory kind {:?}", self.0)
    }
}

impl Error for ParseMemoryKindError {}

impl FromStr for MemoryKind {
    type Err = ParseMemoryKindError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == s)
            .ok_or_else(|| ParseMemoryKindError(s.to_owned()))
    }
}

/// How a command ended, as stored with it.
///
/// # Examples
///
/// ```
/// use whip_core::memory::CommandOutcome;
///
/// assert_eq!(CommandOutcome::Completed("opened Notes".into()).to_string(), "completed: opened Notes");
/// assert_eq!(CommandOutcome::Failed("timeout".into()).to_string(), "failed: timeout");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandOutcome {
    /// The command finished; the detail says what happened.
    Completed(String),
    /// The command failed; the detail says why.
    Failed(String),
}

impl fmt::Display for CommandOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Completed(detail) => write!(f, "completed: {detail}"),
            Self::Failed(detail) => write!(f, "failed: {detail}"),
        }
    }
}

/// One remembered thing.
///
/// `at` is when it happened. Backends that stamp entries themselves (MentisDB
/// stamps every thought at write time) return their own time on recall.
///
/// # Examples
///
/// ```
/// use std::time::SystemTime;
/// use whip_core::memory::{CommandOutcome, MemoryEntry, MemoryKind};
///
/// let entry = MemoryEntry::command(
///     "open my notes",
///     &CommandOutcome::Completed("opened Notes".into()),
///     SystemTime::now(),
/// );
/// assert_eq!(entry.kind, MemoryKind::Command);
/// assert_eq!(entry.text, "open my notes → completed: opened Notes");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryEntry {
    /// What the memory is about.
    pub kind: MemoryKind,
    /// The memory itself, as plain text.
    pub text: String,
    /// When it happened.
    pub at: SystemTime,
}

impl MemoryEntry {
    /// Creates an entry of any kind.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::UNIX_EPOCH;
    /// use whip_core::memory::{MemoryEntry, MemoryKind};
    ///
    /// let entry = MemoryEntry::new(MemoryKind::Fact, "the NAS is at 10.0.0.5", UNIX_EPOCH);
    /// assert_eq!(entry.at, UNIX_EPOCH);
    /// ```
    pub fn new(kind: MemoryKind, text: impl Into<String>, at: SystemTime) -> Self {
        Self {
            kind,
            text: text.into(),
            at,
        }
    }

    /// A focus entry for an app switch; its text is [`focus_text`].
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::SystemTime;
    /// use whip_core::FocusEvent;
    /// use whip_core::memory::MemoryEntry;
    ///
    /// let entry = MemoryEntry::focus(&FocusEvent::new("Safari", Some("com.apple.Safari"), 42, SystemTime::now()));
    /// assert_eq!(entry.text, "Safari | id=com.apple.Safari | pid=42");
    /// ```
    pub fn focus(event: &FocusEvent) -> Self {
        Self::new(MemoryKind::Focus, focus_text(event), event.at)
    }

    /// A command entry: `"{request} → {outcome}"`, request trimmed.
    pub fn command(request: &str, outcome: &CommandOutcome, at: SystemTime) -> Self {
        Self::new(
            MemoryKind::Command,
            format!("{} → {outcome}", request.trim()),
            at,
        )
    }

    /// A preference entry.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::SystemTime;
    /// use whip_core::memory::{MemoryEntry, MemoryKind};
    ///
    /// assert_eq!(MemoryEntry::preference("dark mode", SystemTime::now()).kind, MemoryKind::Preference);
    /// ```
    pub fn preference(text: impl Into<String>, at: SystemTime) -> Self {
        Self::new(MemoryKind::Preference, text, at)
    }

    /// A fact entry.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::SystemTime;
    /// use whip_core::memory::{MemoryEntry, MemoryKind};
    ///
    /// assert_eq!(MemoryEntry::fact("I use zsh", SystemTime::now()).kind, MemoryKind::Fact);
    /// ```
    pub fn fact(text: impl Into<String>, at: SystemTime) -> Self {
        Self::new(MemoryKind::Fact, text, at)
    }
}

/// What to recall: memories relevant to `text`, of some kinds, at most `limit`.
///
/// Empty `kinds` means every kind. Text without words (blank, or only
/// punctuation and single letters) means "the most recent".
///
/// # Examples
///
/// ```
/// use whip_core::memory::{MemoryKind, RecallQuery};
///
/// let query = RecallQuery::new("open my notes").kinds([MemoryKind::Fact]).limit(3);
/// assert_eq!(query.limit, 3);
/// assert!(query.matches_kind(MemoryKind::Fact));
/// assert!(!query.matches_kind(MemoryKind::Focus));
/// assert!(RecallQuery::new("x").matches_kind(MemoryKind::Focus));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecallQuery {
    /// Free text to match, usually the user's request.
    pub text: String,
    /// Kinds to consider; empty means all.
    pub kinds: Vec<MemoryKind>,
    /// Maximum number of entries returned.
    pub limit: usize,
}

impl RecallQuery {
    /// Default [`limit`](Self::limit).
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(whip_core::memory::RecallQuery::new("x").limit, whip_core::memory::RecallQuery::DEFAULT_LIMIT);
    /// ```
    pub const DEFAULT_LIMIT: usize = 5;

    /// A query over every kind with the default limit.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kinds: Vec::new(),
            limit: Self::DEFAULT_LIMIT,
        }
    }

    /// Restricts the query to `kinds`.
    pub fn kinds(mut self, kinds: impl IntoIterator<Item = MemoryKind>) -> Self {
        self.kinds = kinds.into_iter().collect();
        self
    }

    /// Sets the maximum number of results.
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    /// Whether entries of `kind` are wanted.
    pub fn matches_kind(&self, kind: MemoryKind) -> bool {
        self.kinds.is_empty() || self.kinds.contains(&kind)
    }
}

/// Why a memory operation failed.
///
/// # Examples
///
/// ```
/// use whip_core::memory::MemoryError;
///
/// let err = MemoryError::Storage("disk full".into());
/// assert_eq!(err.to_string(), "memory storage error: disk full");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryError {
    /// The store could not be opened (no data directory, permissions, a
    /// corrupt chain).
    Unavailable(String),
    /// A read or write against an open store failed.
    Storage(String),
}

impl fmt::Display for MemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(detail) => write!(f, "memory unavailable: {detail}"),
            Self::Storage(detail) => write!(f, "memory storage error: {detail}"),
        }
    }
}

impl Error for MemoryError {}

/// A memory store. Implementations are shared across threads (the macOS
/// helper writes focus events on the main thread and runs commands on
/// another), so every method takes `&self`.
///
/// # Examples
///
/// Implementing it for a store that forgets everything:
///
/// ```
/// use whip_core::memory::{Memory, MemoryEntry, MemoryError, MemoryKind, RecallQuery};
///
/// struct Forgetful;
///
/// impl Memory for Forgetful {
///     fn name(&self) -> &'static str { "forgetful" }
///     fn remember(&self, _: &MemoryEntry) -> Result<(), MemoryError> { Ok(()) }
///     fn recall(&self, _: &RecallQuery) -> Result<Vec<MemoryEntry>, MemoryError> { Ok(vec![]) }
///     fn recent(&self, _: MemoryKind, _: usize) -> Result<Vec<MemoryEntry>, MemoryError> { Ok(vec![]) }
/// }
///
/// assert!(Forgetful.recall(&RecallQuery::new("anything"))?.is_empty());
/// # Ok::<(), MemoryError>(())
/// ```
pub trait Memory: Send + Sync {
    /// Short backend name for logs, e.g. `"mentisdb"`.
    fn name(&self) -> &'static str;

    /// Stores one entry.
    ///
    /// # Errors
    ///
    /// [`MemoryError::Storage`] when the write fails.
    fn remember(&self, entry: &MemoryEntry) -> Result<(), MemoryError>;

    /// Entries relevant to `query.text`, most relevant first, at most
    /// `query.limit`. Text without words returns the most recent matching
    /// entries.
    ///
    /// # Errors
    ///
    /// [`MemoryError::Storage`] when the read fails.
    fn recall(&self, query: &RecallQuery) -> Result<Vec<MemoryEntry>, MemoryError>;

    /// The newest `limit` entries of `kind`, most recent first.
    ///
    /// # Errors
    ///
    /// [`MemoryError::Storage`] when the read fails.
    fn recent(&self, kind: MemoryKind, limit: usize) -> Result<Vec<MemoryEntry>, MemoryError>;
}

/// A process-local [`Memory`]: nothing survives the process.
///
/// Recall scores each entry by how many distinct words (letters and digits,
/// two or more, case-insensitive) it shares with the query, drops entries
/// that share none, and breaks ties by recency. It is a test double and the
/// `--no-memory` fallback, not a search engine.
///
/// # Examples
///
/// ```
/// use std::time::{Duration, UNIX_EPOCH};
/// use whip_core::memory::{InMemory, Memory, MemoryEntry, MemoryKind, RecallQuery};
///
/// let memory = InMemory::new();
/// memory.remember(&MemoryEntry::fact("notes are in ~/notes", UNIX_EPOCH))?;
/// memory.remember(&MemoryEntry::fact("open notes with Obsidian", UNIX_EPOCH + Duration::from_secs(1)))?;
/// memory.remember(&MemoryEntry::fact("the printer is in the hall", UNIX_EPOCH))?;
///
/// let hits = memory.recall(&RecallQuery::new("open my notes"))?;
/// let texts: Vec<_> = hits.iter().map(|e| e.text.as_str()).collect();
/// assert_eq!(texts, ["open notes with Obsidian", "notes are in ~/notes"]);
/// assert_eq!(memory.len(), 3);
/// # Ok::<(), whip_core::memory::MemoryError>(())
/// ```
#[derive(Debug, Default)]
pub struct InMemory {
    entries: Mutex<Vec<MemoryEntry>>,
}

impl InMemory {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of stored entries.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Whether nothing is stored.
    ///
    /// # Examples
    ///
    /// ```
    /// assert!(whip_core::memory::InMemory::new().is_empty());
    /// ```
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// A copy of every entry, oldest first.
    pub fn entries(&self) -> Vec<MemoryEntry> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<MemoryEntry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Memory for InMemory {
    fn name(&self) -> &'static str {
        "in-memory"
    }

    fn remember(&self, entry: &MemoryEntry) -> Result<(), MemoryError> {
        self.lock().push(entry.clone());
        Ok(())
    }

    fn recall(&self, query: &RecallQuery) -> Result<Vec<MemoryEntry>, MemoryError> {
        let entries = self.lock();
        let wanted = words(&query.text);
        // Newest first, so a stable sort by score keeps recency as the tiebreak.
        let mut scored: Vec<(usize, &MemoryEntry)> = entries
            .iter()
            .rev()
            .filter(|entry| query.matches_kind(entry.kind))
            .map(|entry| (words(&entry.text).intersection(&wanted).count(), entry))
            .filter(|(score, _)| wanted.is_empty() || *score > 0)
            .collect();
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        Ok(scored
            .into_iter()
            .take(query.limit)
            .map(|(_, entry)| entry.clone())
            .collect())
    }

    fn recent(&self, kind: MemoryKind, limit: usize) -> Result<Vec<MemoryEntry>, MemoryError> {
        Ok(self
            .lock()
            .iter()
            .rev()
            .filter(|entry| entry.kind == kind)
            .take(limit)
            .cloned()
            .collect())
    }
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 2)
        .map(str::to_lowercase)
        .collect()
}

/// The text a focus memory stores: `"{app name} | id={id or unknown} | pid={pid}"`.
///
/// Control characters become spaces and `|` becomes `/` in the name and id,
/// so [`parse_focus_text`] can always split it back.
///
/// # Examples
///
/// ```
/// use std::time::SystemTime;
/// use whip_core::FocusEvent;
/// use whip_core::memory::focus_text;
///
/// let event = FocusEvent::new("Fancy | App\n", None, 7, SystemTime::now());
/// assert_eq!(focus_text(&event), "Fancy / App  | id=unknown | pid=7");
/// ```
pub fn focus_text(event: &FocusEvent) -> String {
    format!(
        "{} | id={} | pid={}",
        focus_field(&event.app_name),
        focus_field(event.app_id.as_deref().unwrap_or(UNKNOWN_ID)),
        event.pid
    )
}

const UNKNOWN_ID: &str = "unknown";

fn focus_field(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '|' => '/',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

/// Why a stored focus text could not be read back.
///
/// # Examples
///
/// ```
/// use std::time::UNIX_EPOCH;
/// use whip_core::memory::{parse_focus_text, FocusTextError};
///
/// assert_eq!(parse_focus_text("Safari", UNIX_EPOCH), Err(FocusTextError::MissingPid));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusTextError {
    /// No ` | pid=` field.
    MissingPid,
    /// The pid is not a `u32`.
    InvalidPid(String),
    /// No ` | id=` field.
    MissingId,
}

impl fmt::Display for FocusTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingPid => f.write_str("focus memory has no pid field"),
            Self::InvalidPid(pid) => write!(f, "focus memory has an invalid pid {pid:?}"),
            Self::MissingId => f.write_str("focus memory has no id field"),
        }
    }
}

impl Error for FocusTextError {}

/// Reads a [`focus_text`] back into a [`FocusEvent`] observed `at`.
///
/// The id `unknown` reads back as `None`.
///
/// # Errors
///
/// A [`FocusTextError`] when a field is missing or the pid is not a number.
///
/// # Examples
///
/// ```
/// use std::time::UNIX_EPOCH;
/// use whip_core::FocusEvent;
/// use whip_core::memory::{focus_text, parse_focus_text};
///
/// let event = FocusEvent::new("Safari", Some("com.apple.Safari"), 42, UNIX_EPOCH);
/// assert_eq!(parse_focus_text(&focus_text(&event), UNIX_EPOCH), Ok(event));
/// ```
pub fn parse_focus_text(text: &str, at: SystemTime) -> Result<FocusEvent, FocusTextError> {
    let (rest, pid) = text
        .rsplit_once(" | pid=")
        .ok_or(FocusTextError::MissingPid)?;
    let pid = pid
        .parse::<u32>()
        .map_err(|_| FocusTextError::InvalidPid(pid.to_owned()))?;
    let (name, id) = rest
        .rsplit_once(" | id=")
        .ok_or(FocusTextError::MissingId)?;
    let id = (id != UNKNOWN_ID).then_some(id);
    Ok(FocusEvent::new(name, id, pid, at))
}

/// Rebuilds a [`FocusLog`] of `capacity` from the newest focus memories, so
/// focus history survives a restart. Entries that do not parse are skipped.
///
/// # Errors
///
/// Propagates the [`MemoryError`] from [`Memory::recent`].
///
/// # Examples
///
/// ```
/// use std::time::{Duration, UNIX_EPOCH};
/// use whip_core::FocusEvent;
/// use whip_core::memory::{restore_focus, InMemory, Memory, MemoryEntry};
///
/// let memory = InMemory::new();
/// for (pid, name) in [(1, "Mail"), (2, "Safari")] {
///     let at = UNIX_EPOCH + Duration::from_secs(pid.into());
///     memory.remember(&MemoryEntry::focus(&FocusEvent::new(name, None, pid, at)))?;
/// }
/// let log = restore_focus(&memory, 50)?;
/// assert_eq!(log.recent(1)[0].app_name, "Safari");
/// assert_eq!(log.len(), 2);
/// # Ok::<(), whip_core::memory::MemoryError>(())
/// ```
pub fn restore_focus(memory: &dyn Memory, capacity: usize) -> Result<FocusLog, MemoryError> {
    let mut log = FocusLog::new(capacity);
    for entry in memory.recent(MemoryKind::Focus, capacity)?.iter().rev() {
        if let Ok(event) = parse_focus_text(&entry.text, entry.at) {
            log.record(event);
        }
    }
    Ok(log)
}

/// A request that talks to Whip's memory instead of the model.
///
/// `/prefer TEXT` stores a [`MemoryKind::Preference`], `/remember TEXT` a
/// [`MemoryKind::Fact`]. The command word is case-insensitive and must be
/// followed by whitespace and non-blank text.
///
/// # Examples
///
/// ```
/// use whip_core::memory::{Directive, MemoryKind};
///
/// assert_eq!(
///     Directive::parse("  /prefer   Firefox for links "),
///     Some(Directive { kind: MemoryKind::Preference, text: "Firefox for links".into() })
/// );
/// assert_eq!(Directive::parse("/REMEMBER the NAS is 10.0.0.5").map(|d| d.kind), Some(MemoryKind::Fact));
/// assert_eq!(Directive::parse("/prefer"), None);
/// assert_eq!(Directive::parse("/preferences"), None);
/// assert_eq!(Directive::parse("open notes"), None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    /// [`MemoryKind::Preference`] or [`MemoryKind::Fact`].
    pub kind: MemoryKind,
    /// What to remember, trimmed and never empty.
    pub text: String,
}

impl Directive {
    /// Parses a request; `None` when it is not a directive.
    pub fn parse(request: &str) -> Option<Self> {
        let request = request.trim();
        let (word, text) = request.split_once(char::is_whitespace)?;
        let kind = if word.eq_ignore_ascii_case("/prefer") {
            MemoryKind::Preference
        } else if word.eq_ignore_ascii_case("/remember") {
            MemoryKind::Fact
        } else {
            return None;
        };
        let text = text.trim();
        (!text.is_empty()).then(|| Self {
            kind,
            text: text.to_owned(),
        })
    }

    /// The entry this directive stores.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::UNIX_EPOCH;
    /// use whip_core::memory::{Directive, MemoryKind};
    ///
    /// let entry = Directive::parse("/remember I use zsh").expect("directive").entry(UNIX_EPOCH);
    /// assert_eq!((entry.kind, entry.text.as_str()), (MemoryKind::Fact, "I use zsh"));
    /// ```
    pub fn entry(&self, at: SystemTime) -> MemoryEntry {
        MemoryEntry::new(self.kind, self.text.clone(), at)
    }
}
