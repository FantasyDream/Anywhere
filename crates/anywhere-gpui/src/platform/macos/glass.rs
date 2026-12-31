//! AppKit owns a single decorative sibling behind the Metal view. Never reparent
//! GPUIView: its responder chain, input context and embedded views must survive.
use super::*;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSUserInterfaceItemIdentification, NSWindowOrderingMode,
};

const BACKDROP_ID: &str = "anywhere.native-glass";

pub(in crate::platform) fn sync_glass(window: &NSWindow, enabled: bool) -> bool {
    let Some(content) = window.contentView() else {
        return false;
    };
    let id = NSString::from_str(BACKDROP_ID);
    let existing = content
        .subviews()
        .iter()
        .find(|view| view.identifier().as_deref() == Some(&*id));
    if !enabled {
        if let Some(view) = existing {
            view.removeFromSuperview();
        }
        return false;
    }
    if existing.is_some() {
        return true;
    }

    // Runtime lookup keeps macOS 15 free of a hard link to the macOS 26 class.
    let Some(class) = AnyClass::get(c"NSGlassEffectView") else {
        return false;
    };
    let bounds = content.bounds();
    // SAFETY: NSGlassEffectView is an NSView subclass. AppKit calls here run on
    // the main thread, using the SDK's NSRect initializer and CGFloat setter.
    let glass: Option<Retained<NSView>> = unsafe {
        let allocated = msg_send![class, alloc];
        msg_send![allocated, initWithFrame: bounds]
    };
    let Some(glass) = glass else { return false };
    glass.setIdentifier(Some(&id));
    glass.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    // SAFETY: only the dynamically constructed NSGlassEffectView receives this selector.
    unsafe {
        let _: () =
            msg_send![&*glass, setCornerRadius: f64::from(crate::ui::LAUNCHER_CORNER_RADIUS)];
    }
    content.addSubview_positioned_relativeTo(&glass, NSWindowOrderingMode::Below, None);
    tracing::debug!("native_glass_attached");
    true
}
