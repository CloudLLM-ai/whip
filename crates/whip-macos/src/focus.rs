use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification,
};
use objc2_foundation::{MainThreadMarker, NSNotification};
use whip_core::{FocusEvent, FocusLog};

/// The focus log, shared between the main thread (which writes it) and any
/// reader such as the stdin thread.
pub type SharedFocusLog = Arc<Mutex<FocusLog>>;

/// Called on the main thread for each recorded switch, e.g. to persist it to
/// memory or print it for `--verbose`.
pub type FocusCallback = Box<dyn Fn(&FocusEvent) + Send + Sync>;

/// Records app activations into a [`SharedFocusLog`] until dropped.
///
/// The helper's own process is never recorded, so its prompt panel can't
/// become "the last app".
pub struct FocusTracker {
    log: SharedFocusLog,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl FocusTracker {
    /// Starts from `log` (for example the history `whip_core::memory::restore_focus`
    /// rebuilt from memory), records the current frontmost app and starts
    /// observing `NSWorkspaceDidActivateApplicationNotification`.
    pub fn start(_mtm: MainThreadMarker, log: FocusLog, on_event: Option<FocusCallback>) -> Self {
        let log: SharedFocusLog = Arc::new(Mutex::new(log));
        let workspace = NSWorkspace::sharedWorkspace();
        let recorder = Recorder {
            log: Arc::clone(&log),
            on_event,
            own_pid: std::process::id(),
        };
        if let Some(app) = workspace.frontmostApplication() {
            recorder.record(&app);
        }

        let block = RcBlock::new(move |note: NonNull<NSNotification>| {
            // SAFETY: AppKit passes a valid notification for the duration of the call.
            let note = unsafe { note.as_ref() };
            if let Some(app) = activated_app(note) {
                recorder.record(&app);
            }
        });
        // SAFETY: `queue: None` runs the block synchronously on the posting
        // thread; NSWorkspace posts activations on the main thread, which is
        // where this tracker lives. The name is a valid static NSString.
        let observer = unsafe {
            workspace
                .notificationCenter()
                .addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceDidActivateApplicationNotification),
                    None,
                    None,
                    &block,
                )
        };
        Self { log, observer }
    }

    /// A handle to the log, for readers on any thread.
    pub fn log(&self) -> SharedFocusLog {
        Arc::clone(&self.log)
    }
}

impl Drop for FocusTracker {
    fn drop(&mut self) {
        // SAFETY: `observer` is the token returned by addObserverForName for this center.
        unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .removeObserver(self.observer.as_ref())
        };
    }
}

struct Recorder {
    log: SharedFocusLog,
    on_event: Option<FocusCallback>,
    own_pid: u32,
}

impl Recorder {
    fn record(&self, app: &NSRunningApplication) {
        // Apps without a pid report -1; there is nothing useful to log for them.
        let Ok(pid) = u32::try_from(app.processIdentifier()) else {
            return;
        };
        if pid == self.own_pid {
            return;
        }
        let app_id = app.bundleIdentifier().map(|id| id.to_string());
        let app_name = app
            .localizedName()
            .map(|name| name.to_string())
            .or_else(|| app_id.clone())
            .unwrap_or_else(|| format!("pid {pid}"));
        let event = FocusEvent::new(app_name, app_id.as_deref(), pid, SystemTime::now());
        if let Some(on_event) = &self.on_event {
            on_event(&event);
        }
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record(event);
    }
}

fn activated_app(note: &NSNotification) -> Option<Retained<NSRunningApplication>> {
    let info = note.userInfo()?;
    // SAFETY: NSWorkspaceApplicationKey is a valid static NSString.
    let key = unsafe { NSWorkspaceApplicationKey };
    info.objectForKey(key.as_ref())?
        .downcast::<NSRunningApplication>()
        .ok()
}
