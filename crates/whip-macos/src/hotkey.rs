use std::cell::RefCell;
use std::fmt;

use global_hotkey::hotkey::{Code, HotKey as Shortcut, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2_foundation::MainThreadMarker;

type Action = Box<dyn Fn(MainThreadMarker)>;

thread_local! {
    // global-hotkey wants a `Send + Sync` handler, but AppKit objects are
    // main-thread only. The handler runs on the main thread on macOS (Carbon
    // delivers through the main run loop), so it looks the action up here.
    static ACTION: RefCell<Option<(u32, Action)>> = const { RefCell::new(None) };
}

/// Why a hotkey could not be registered.
#[derive(Debug)]
pub enum HotKeyError {
    /// Another app already owns the shortcut, or the OS refused it.
    Register(global_hotkey::Error),
}

impl fmt::Display for HotKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Register(err) => write!(f, "could not register the global hotkey: {err}"),
        }
    }
}

impl std::error::Error for HotKeyError {}

/// A registered system-wide shortcut. Unregistered when dropped.
///
/// Only one `HotKey` is active at a time; registering a new one replaces the
/// previous action.
pub struct HotKey {
    manager: GlobalHotKeyManager,
    shortcut: Shortcut,
}

impl HotKey {
    /// Registers Option+Space and runs `action` on the main thread on each press.
    ///
    /// # Errors
    ///
    /// [`HotKeyError::Register`] when the shortcut is taken or the OS refuses it.
    pub fn option_space(action: impl Fn(MainThreadMarker) + 'static) -> Result<Self, HotKeyError> {
        let manager = GlobalHotKeyManager::new().map_err(HotKeyError::Register)?;
        let shortcut = Shortcut::new(Some(Modifiers::ALT), Code::Space);
        manager.register(shortcut).map_err(HotKeyError::Register)?;

        ACTION.with(|slot| *slot.borrow_mut() = Some((shortcut.id(), Box::new(action))));
        GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            if event.state() != HotKeyState::Pressed {
                return;
            }
            ACTION.with(|slot| {
                if let Some((id, action)) = slot.borrow().as_ref() {
                    if *id == event.id() {
                        action(mtm);
                    }
                }
            });
        }));
        Ok(Self { manager, shortcut })
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        let _ = self.manager.unregister(self.shortcut);
        ACTION.with(|slot| slot.borrow_mut().take());
    }
}
