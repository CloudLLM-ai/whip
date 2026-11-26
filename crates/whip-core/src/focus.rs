//! Focus history: which apps the user switched between, most recent last.
//!
//! Native helpers push a [`FocusEvent`] on every app activation. The
//! [`FocusLog`] keeps the newest `capacity` switches and collapses repeated
//! activations of the same app, so it records *switches*, not notifications.

use std::collections::VecDeque;
use std::time::SystemTime;

/// One observed switch to an application.
///
/// # Examples
///
/// ```
/// use std::time::SystemTime;
/// use whip_core::FocusEvent;
///
/// let event = FocusEvent::new("Safari", Some("com.apple.Safari"), 42, SystemTime::now());
/// assert_eq!(event.app_id.as_deref(), Some("com.apple.Safari"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusEvent {
    /// Human-readable app name, e.g. `"Safari"`.
    pub app_name: String,
    /// Stable platform identifier when one exists: macOS bundle id, Windows
    /// AUMID or executable, Linux `.desktop` id.
    pub app_id: Option<String>,
    /// Process id of the activated app.
    pub pid: u32,
    /// When the switch was observed.
    pub at: SystemTime,
}

impl FocusEvent {
    /// Creates an event.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::SystemTime;
    /// use whip_core::FocusEvent;
    ///
    /// let event = FocusEvent::new("Terminal", None, 7, SystemTime::now());
    /// assert_eq!(event.app_id, None);
    /// ```
    pub fn new(
        app_name: impl Into<String>,
        app_id: Option<&str>,
        pid: u32,
        at: SystemTime,
    ) -> Self {
        Self {
            app_name: app_name.into(),
            app_id: app_id.map(str::to_owned),
            pid,
            at,
        }
    }

    fn is_same_app(&self, other: &FocusEvent) -> bool {
        self.pid == other.pid && self.app_id == other.app_id
    }
}

/// A rolling, bounded log of [`FocusEvent`]s; the oldest are dropped first.
///
/// # Examples
///
/// ```
/// use std::time::SystemTime;
/// use whip_core::{FocusEvent, FocusLog};
///
/// let mut log = FocusLog::new(2);
/// for (pid, name) in [(1, "Mail"), (2, "Safari"), (3, "Notes")] {
///     log.record(FocusEvent::new(name, None, pid, SystemTime::now()));
/// }
/// let names: Vec<_> = log.recent(10).into_iter().map(|e| e.app_name).collect();
/// assert_eq!(names, ["Notes", "Safari"]);
/// ```
#[derive(Debug, Clone)]
pub struct FocusLog {
    capacity: usize,
    events: VecDeque<FocusEvent>,
}

impl FocusLog {
    /// Default number of switches kept by the helpers.
    pub const DEFAULT_CAPACITY: usize = 50;

    /// Creates an empty log holding at most `capacity` events.
    ///
    /// A `capacity` of 0 is treated as 1, so the log always remembers the
    /// current app.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            capacity,
            events: VecDeque::with_capacity(capacity),
        }
    }

    /// Maximum number of events kept.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Number of events currently held.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// Whether no event has been recorded yet.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Records a switch. A repeat activation of the most recent app only
    /// refreshes its timestamp.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::{Duration, UNIX_EPOCH};
    /// use whip_core::{FocusEvent, FocusLog};
    ///
    /// let mut log = FocusLog::new(10);
    /// log.record(FocusEvent::new("Mail", None, 1, UNIX_EPOCH));
    /// log.record(FocusEvent::new("Mail", None, 1, UNIX_EPOCH + Duration::from_secs(5)));
    /// assert_eq!(log.len(), 1);
    /// assert_eq!(log.recent(1)[0].at, UNIX_EPOCH + Duration::from_secs(5));
    /// ```
    pub fn record(&mut self, event: FocusEvent) {
        if let Some(last) = self.events.back_mut() {
            if last.is_same_app(&event) {
                *last = event;
                return;
            }
        }
        if self.events.len() == self.capacity {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    /// Up to `limit` events, most recent first.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::SystemTime;
    /// use whip_core::{FocusEvent, FocusLog};
    ///
    /// let mut log = FocusLog::default();
    /// log.record(FocusEvent::new("Mail", None, 1, SystemTime::now()));
    /// log.record(FocusEvent::new("Notes", None, 2, SystemTime::now()));
    /// assert_eq!(log.recent(1)[0].app_name, "Notes");
    /// assert_eq!(log.recent(0).len(), 0);
    /// ```
    pub fn recent(&self, limit: usize) -> Vec<FocusEvent> {
        self.events.iter().rev().take(limit).cloned().collect()
    }
}

impl Default for FocusLog {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}
