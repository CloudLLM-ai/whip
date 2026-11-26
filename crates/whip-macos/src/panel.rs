use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSEvent, NSEventMask, NSFloatingWindowLevel,
    NSFont, NSPanel, NSTextField, NSWindowButton, NSWindowCollectionBehavior,
    NSWindowDidResignKeyNotification, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize,
};

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 60.0;
const KEY_RETURN: u16 = 36;
const KEY_ENTER: u16 = 76;
const KEY_ESCAPE: u16 = 53;

/// A Spotlight-style floating prompt.
///
/// The panel is non-activating: it takes keyboard input without making Whip
/// the active app, so the app the user was in stays first in the focus log.
/// Return submits the trimmed text (empty input is ignored); Escape or
/// clicking away dismisses.
pub struct PromptPanel {
    panel: Retained<NSPanel>,
    field: Retained<NSTextField>,
    _key_monitor: Option<Retained<AnyObject>>,
    _resign_observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl PromptPanel {
    /// Builds the (hidden) panel. `on_submit` runs on the main thread.
    pub fn new(mtm: MainThreadMarker, on_submit: impl Fn(&str) + 'static) -> Self {
        let panel = build_panel(mtm);
        let field = build_field(mtm);
        if let Some(content) = panel.contentView() {
            content.addSubview(&field);
        }

        let key_monitor = {
            let (panel, field) = (panel.clone(), field.clone());
            let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
                // SAFETY: AppKit passes a valid event for the duration of the call.
                let key = unsafe { event.as_ref() }.keyCode();
                if !panel.isKeyWindow() {
                    return event.as_ptr();
                }
                match key {
                    KEY_RETURN | KEY_ENTER => {
                        let text = field.stringValue().to_string();
                        panel.orderOut(None);
                        let request = text.trim();
                        if !request.is_empty() {
                            on_submit(request);
                        }
                        std::ptr::null_mut()
                    }
                    KEY_ESCAPE => {
                        panel.orderOut(None);
                        std::ptr::null_mut()
                    }
                    _ => event.as_ptr(),
                }
            });
            // SAFETY: the block returns either the event it was given or null,
            // both valid per the API contract.
            unsafe {
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)
            }
        };

        let resign_observer = {
            let hide = panel.clone();
            let block = RcBlock::new(move |_: NonNull<NSNotification>| hide.orderOut(None));
            // SAFETY: `queue: None` runs on the posting (main) thread, where the
            // panel lives; the name is a valid static NSString.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(NSWindowDidResignKeyNotification),
                    Some(panel.as_ref()),
                    None,
                    &block,
                )
            }
        };

        Self {
            panel,
            field,
            _key_monitor: key_monitor,
            _resign_observer: resign_observer,
        }
    }

    /// Shows the panel with an empty field, or hides it if it is showing.
    pub fn toggle(&self) {
        if self.panel.isVisible() {
            self.panel.orderOut(None);
            return;
        }
        self.field.setStringValue(ns_string!(""));
        self.panel.center();
        self.panel.makeKeyAndOrderFront(None);
        self.panel.makeFirstResponder(Some(self.field.as_ref()));
    }
}

fn build_panel(mtm: MainThreadMarker) -> Retained<NSPanel> {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::NonactivatingPanel
        | NSWindowStyleMask::FullSizeContentView;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT));
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        frame,
        style,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: the panel is owned by `PromptPanel` for the app's lifetime and never closed.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    panel.setTitlebarAppearsTransparent(true);
    panel.setFloatingPanel(true);
    panel.setLevel(NSFloatingWindowLevel);
    panel.setHidesOnDeactivate(false);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    for button in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(button) = panel.standardWindowButton(button) {
            button.setHidden(true);
        }
    }
    panel
}

fn build_field(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(ns_string!(""), mtm);
    field.setPlaceholderString(Some(ns_string!("Tell Whip what to do…")));
    field.setFont(Some(&NSFont::systemFontOfSize(22.0)));
    field.setBezeled(false);
    field.setDrawsBackground(false);
    field.setFrame(NSRect::new(
        NSPoint::new(16.0, 14.0),
        NSSize::new(WIDTH - 32.0, 32.0),
    ));
    field.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    field
}
