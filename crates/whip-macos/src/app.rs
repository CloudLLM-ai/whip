use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::MainThreadMarker;

/// Runs the AppKit event loop as a background ("accessory") app: no Dock icon,
/// no menu bar. Focus notifications, the hotkey and the panel all need it.
///
/// Does not return while the app runs.
pub fn run_app(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.run();
}
