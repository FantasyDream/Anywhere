use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint,
};
use objc2_core_graphics::{
    kCGWindowBounds, kCGWindowLayer, kCGWindowName, kCGWindowOwnerName, kCGWindowOwnerPID, CGEvent,
    CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventType, CGMouseButton, CGScrollEventUnit, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSRange, NSString, NSURL};
use serde_json::{json, Value};

use super::ax::{self, Element};
use super::{Blocked, Request};

mod ffi {
    use super::*;

    #[link(name = "proc")]
    extern "C-unwind" {
        pub fn proc_listallpids(buffer: *mut c_void, buffer_size: i32) -> i32;
    }

    #[link(name = "Carbon", kind = "framework")]
    extern "C-unwind" {
        pub fn TISCopyCurrentKeyboardInputSource() -> Option<NonNull<CFType>>;
        pub fn TISCreateInputSourceList(
            properties: *const CFDictionary,
            include_all_installed: bool,
        ) -> Option<NonNull<CFArray>>;
        pub fn TISGetInputSourceProperty(source: &CFType, key: &CFString) -> *mut c_void;
        pub fn TISSelectInputSource(source: &CFType) -> i32;
        pub static kTISPropertyInputSourceID: &'static CFString;
    }
}

pub fn resolved_executable_path(app: &NSRunningApplication) -> Option<String> {
    let url = app.executableURL()?;
    let resolved: Option<Retained<NSURL>> =
        // SAFETY: URLByResolvingSymlinksInPath is a side-effect-free NSURL accessor.
        unsafe { msg_send![&*url, URLByResolvingSymlinksInPath] };
    let url = resolved.unwrap_or(url);
    url.path().map(|path| path.to_string())
}

fn executable_matches(app: &NSRunningApplication, executable: &str) -> bool {
    resolved_executable_path(app).as_deref() == Some(executable)
}

pub fn running_anywhere() -> Vec<Retained<NSRunningApplication>> {
    // SAFETY: proc_listallpids accepts a null buffer to query the required PID count.
    let count = unsafe { ffi::proc_listallpids(ptr::null_mut(), 0) };
    if count <= 0 {
        return Vec::new();
    }
    let capacity = count as usize + 64;
    let mut pids = vec![0 as libc::pid_t; capacity];
    // SAFETY: pids is writable for the declared byte length and outlives the call.
    let filled = unsafe {
        ffi::proc_listallpids(
            pids.as_mut_ptr().cast::<c_void>(),
            (capacity * std::mem::size_of::<libc::pid_t>()) as i32,
        )
    };
    if filled <= 0 {
        return Vec::new();
    }
    pids.truncate((filled as usize).min(pids.len()));
    pids.into_iter()
        .filter(|pid| *pid > 0)
        .filter_map(NSRunningApplication::runningApplicationWithProcessIdentifier)
        .filter(|application| !application.isTerminated())
        .filter(|application| {
            let bundle_matches = application
                .bundleIdentifier()
                .is_some_and(|identifier| identifier.to_string() == "dev.anywhere.launcher");
            let executable_name_matches = application
                .executableURL()
                .and_then(|url| url.lastPathComponent())
                .is_some_and(|name| name.to_string() == "Anywhere");
            bundle_matches || executable_name_matches
        })
        .collect()
}

pub fn app_for(request: &Request) -> Result<Retained<NSRunningApplication>, Blocked> {
    let (Some(pid), Some(executable)) = (request.pid, request.executable.as_deref()) else {
        return Err(Blocked::new(
            "The request is missing the run process identity",
        ));
    };
    let mut actual = "missing".to_string();
    for _ in 0..10 {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            if !app.isTerminated() {
                actual = resolved_executable_path(&app).unwrap_or_else(|| "nil".to_string());
                if actual == executable {
                    return Ok(app);
                }
            }
        }
        // SAFETY: usleep is called with a fixed 50 ms delay.
        unsafe { libc::usleep(50_000) };
    }
    Err(Blocked::new(format!(
        "The launched PID no longer matches the run executable: {actual} != {executable}"
    )))
}

pub fn app_ax(request: &Request) -> Result<Element, Blocked> {
    let app = app_for(request)?;
    let element = ax::application_checked(app.processIdentifier())?;
    ax::set_messaging_timeout(&element, 0.7);
    Ok(element)
}

pub fn focused_window(request: &Request) -> Result<Option<Element>, Blocked> {
    let _ = app_for(request)?;
    ax::copy_attribute(&app_ax(request)?, "AXFocusedWindow")
}

pub fn menu_bar(app: &Element) -> Result<Element, Blocked> {
    ax::copy_attribute(app, "AXExtrasMenuBar")?
        .ok_or_else(|| Blocked::new("The target status bar is unavailable through AX"))
}

pub fn session_ready() -> bool {
    let Some(dictionary) = objc2_core_graphics::CGSessionCopyCurrentDictionary() else {
        return false;
    };
    // SAFETY: CGSessionCopyCurrentDictionary returns a CFDictionary with CFString keys.
    let dictionary = unsafe { dictionary.cast_unchecked::<CFString, CFType>() };
    let on_console_key = CFString::from_str("kCGSSessionOnConsoleKey");
    let locked_key = CFString::from_str("CGSSessionScreenIsLocked");
    let on_console = dictionary
        .get(&on_console_key)
        .and_then(|value| cf_bool(&value));
    let locked = dictionary
        .get(&locked_key)
        .and_then(|value| cf_bool(&value));
    on_console == Some(true) && locked != Some(true)
}

fn cf_bool(value: &CFType) -> Option<bool> {
    if let Some(boolean) = value.downcast_ref::<CFBoolean>() {
        return Some(boolean.as_bool());
    }
    value
        .downcast_ref::<CFNumber>()
        .and_then(|number| number.as_i64())
        .map(|number| number != 0)
}

fn current_input_source_id() -> Option<String> {
    // SAFETY: TISCopyCurrentKeyboardInputSource returns a +1 retained TISInputSource.
    let source = unsafe { ffi::TISCopyCurrentKeyboardInputSource() }?;
    // SAFETY: the copy function follows Core Foundation ownership rules.
    let source = unsafe { CFRetained::from_raw(source) };
    let key = unsafe { ffi::kTISPropertyInputSourceID };
    // SAFETY: source is a live TISInputSource and key is the documented property string.
    let property = unsafe { ffi::TISGetInputSourceProperty(source.as_ref(), key) };
    if property.is_null() {
        return None;
    }
    // SAFETY: TISGetInputSourceProperty returns an unretained CFString valid with the source.
    Some(unsafe { &*property.cast::<CFString>() }.to_string())
}

pub fn input_source_id() -> String {
    current_input_source_id().unwrap_or_default()
}

pub fn ascii_layout() -> bool {
    matches!(
        current_input_source_id().as_deref(),
        Some("com.apple.keylayout.ABC" | "com.apple.keylayout.US")
    )
}

pub fn select_input_source(identifier: &str) -> bool {
    // SAFETY: a null property dictionary requests all enabled input sources.
    let Some(list) = (unsafe { ffi::TISCreateInputSourceList(ptr::null(), false) }) else {
        return false;
    };
    // SAFETY: TISCreateInputSourceList follows the Core Foundation create rule.
    let list = unsafe { CFRetained::from_raw(list) };
    // SAFETY: the returned CFArray contains TISInputSource Core Foundation objects.
    let list = unsafe { list.cast_unchecked::<CFType>() };
    let key = unsafe { ffi::kTISPropertyInputSourceID };
    for source in list.to_vec() {
        // SAFETY: source is a live TISInputSource from the list.
        let property = unsafe { ffi::TISGetInputSourceProperty(source.as_ref(), key) };
        if property.is_null() {
            continue;
        }
        // SAFETY: the property is an unretained CFString valid while source is alive.
        let id = unsafe { &*property.cast::<CFString>() }.to_string();
        if id == identifier {
            // SAFETY: source is a valid TISInputSource reference.
            return unsafe { ffi::TISSelectInputSource(source.as_ref()) == 0 };
        }
    }
    false
}

pub fn post_events_allowed() -> bool {
    objc2_core_graphics::CGPreflightPostEventAccess()
}

fn event_source() -> Result<CFRetained<CGEventSource>, Blocked> {
    if !post_events_allowed() {
        return Err(Blocked::new(
            "CoreGraphics could not create keyboard events",
        ));
    }
    CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .ok_or_else(|| Blocked::new("CoreGraphics could not create keyboard events"))
}

pub fn type_unicode(text: &str) -> Result<(), Blocked> {
    let source = event_source()?;
    let ns_text = NSString::from_str(text);
    let all_units = text.encode_utf16().collect::<Vec<_>>();
    let length = ns_text.length();
    let mut offset = 0usize;
    while offset < length {
        let range: NSRange = unsafe {
            // SAFETY: offset is within the immutable NSString's UTF-16 length.
            msg_send![&*ns_text, rangeOfComposedCharacterSequenceAtIndex: offset]
        };
        let start = range.location;
        let end = start + range.length;
        let units = &all_units[start..end];
        let down = CGEvent::new_keyboard_event(Some(&source), 0, true)
            .ok_or_else(|| Blocked::new("CoreGraphics could not create text events"))?;
        let up = CGEvent::new_keyboard_event(Some(&source), 0, false)
            .ok_or_else(|| Blocked::new("CoreGraphics could not create text events"))?;
        // SAFETY: units points to UTF-16 code units owned by the current call.
        unsafe {
            CGEvent::keyboard_set_unicode_string(Some(&down), units.len() as _, units.as_ptr());
            CGEvent::keyboard_set_unicode_string(Some(&up), units.len() as _, units.as_ptr());
        }
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&down));
        // SAFETY: fixed 15 ms delay between key down and up.
        unsafe { libc::usleep(15_000) };
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&up));
        // SAFETY: fixed 15 ms delay before the next composed character.
        unsafe { libc::usleep(15_000) };
        offset = end;
    }
    Ok(())
}

pub fn key_press(code: u16, modifiers: u64) -> Result<(), Blocked> {
    if !post_events_allowed() {
        return Err(Blocked::new(
            "CoreGraphics could not create or post keyboard events",
        ));
    }
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .ok_or_else(|| Blocked::new("CoreGraphics could not create or post keyboard events"))?;
    let down = CGEvent::new_keyboard_event(Some(&source), code, true)
        .ok_or_else(|| Blocked::new("CoreGraphics could not create or post keyboard events"))?;
    let up = CGEvent::new_keyboard_event(Some(&source), code, false)
        .ok_or_else(|| Blocked::new("CoreGraphics could not create or post keyboard events"))?;
    let flags = CGEventFlags(modifiers);
    CGEvent::set_flags(Some(&down), flags);
    CGEvent::set_flags(Some(&up), flags);
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&down));
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&up));
    Ok(())
}

pub fn click(point: CGPoint, right_button: bool, count: isize) -> Result<(), Blocked> {
    if !post_events_allowed() {
        return Err(Blocked::new(
            "CoreGraphics could not create or post mouse events",
        ));
    }
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .ok_or_else(|| Blocked::new("CoreGraphics could not create or post mouse events"))?;
    let down_type = if right_button {
        CGEventType::RightMouseDown
    } else {
        CGEventType::LeftMouseDown
    };
    let up_type = if right_button {
        CGEventType::RightMouseUp
    } else {
        CGEventType::LeftMouseUp
    };
    let button = if right_button {
        CGMouseButton::Right
    } else {
        CGMouseButton::Left
    };
    let moved = CGEvent::new_mouse_event(Some(&source), CGEventType::MouseMoved, point, button)
        .ok_or_else(|| Blocked::new("CoreGraphics could not construct mouse events"))?;
    let down = CGEvent::new_mouse_event(Some(&source), down_type, point, button)
        .ok_or_else(|| Blocked::new("CoreGraphics could not construct mouse events"))?;
    let up = CGEvent::new_mouse_event(Some(&source), up_type, point, button)
        .ok_or_else(|| Blocked::new("CoreGraphics could not construct mouse events"))?;
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&moved));
    for index in 1..=count.max(1) {
        CGEvent::set_integer_value_field(
            Some(&down),
            CGEventField::MouseEventClickState,
            index as i64,
        );
        CGEvent::set_integer_value_field(
            Some(&up),
            CGEventField::MouseEventClickState,
            index as i64,
        );
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&down));
        // SAFETY: fixed 50 ms mouse-down interval.
        unsafe { libc::usleep(50_000) };
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&up));
    }
    Ok(())
}

pub fn scroll(point: CGPoint, delta: i32) -> Result<(), Blocked> {
    if !post_events_allowed() {
        return Err(Blocked::new("CoreGraphics could not create scroll events"));
    }
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .ok_or_else(|| Blocked::new("CoreGraphics could not create scroll events"))?;
    if let Some(moved) = CGEvent::new_mouse_event(
        Some(&source),
        CGEventType::MouseMoved,
        point,
        CGMouseButton::Left,
    ) {
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&moved));
    }
    // SAFETY: fixed 30 ms delay before posting the scroll event.
    unsafe { libc::usleep(30_000) };
    let event =
        CGEvent::new_scroll_wheel_event2(Some(&source), CGScrollEventUnit::Pixel, 1, delta, 0, 0)
            .ok_or_else(|| Blocked::new("CoreGraphics could not construct scroll event"))?;
    CGEvent::set_location(Some(&event), point);
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    Ok(())
}

fn value_string(value: &CFType) -> String {
    value
        .downcast_ref::<CFString>()
        .map(|string| string.to_string())
        .unwrap_or_default()
}

fn value_i64(value: Option<CFRetained<CFType>>) -> i64 {
    value
        .and_then(|value| value.downcast_ref::<CFNumber>().and_then(CFNumber::as_i64))
        .unwrap_or(0)
}

fn value_f64(value: Option<CFRetained<CFType>>) -> f64 {
    value
        .and_then(|value| value.downcast_ref::<CFNumber>().and_then(CFNumber::as_f64))
        .unwrap_or(0.0)
}

pub fn cg_windows() -> Value {
    let Some(raw) = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    ) else {
        return json!([]);
    };
    // SAFETY: CGWindowListCopyWindowInfo returns an array of CFDictionary values.
    let raw = unsafe { raw.cast_unchecked::<CFType>() };
    let mut result = Vec::new();
    for item in raw.to_vec() {
        let Some(dictionary) = item.downcast_ref::<CFDictionary>() else {
            continue;
        };
        // SAFETY: CG window dictionaries use CFString keys and Core Foundation values.
        let dictionary = unsafe { dictionary.cast_unchecked::<CFString, CFType>() };
        let mut x = 0.0;
        let mut y = 0.0;
        let mut width = 0.0;
        let mut height = 0.0;
        if let Some(bounds_value) = dictionary.get(unsafe { kCGWindowBounds }) {
            if let Some(bounds_dict) = bounds_value.downcast_ref::<CFDictionary>() {
                // SAFETY: kCGWindowBounds is a dictionary with string keys and numeric values.
                let bounds_dict = unsafe { bounds_dict.cast_unchecked::<CFString, CFType>() };
                x = value_f64(bounds_dict.get(&CFString::from_str("X")));
                y = value_f64(bounds_dict.get(&CFString::from_str("Y")));
                width = value_f64(bounds_dict.get(&CFString::from_str("Width")));
                height = value_f64(bounds_dict.get(&CFString::from_str("Height")));
            }
        }
        let owner_pid = value_i64(dictionary.get(unsafe { kCGWindowOwnerPID }));
        let owner = dictionary
            .get(unsafe { kCGWindowOwnerName })
            .map(|value| value_string(&value))
            .unwrap_or_default();
        let title = dictionary
            .get(unsafe { kCGWindowName })
            .map(|value| value_string(&value))
            .unwrap_or_default();
        let layer = value_i64(dictionary.get(unsafe { kCGWindowLayer }));
        result.push(json!({
            "owner_pid": owner_pid,
            "owner": owner,
            "title": title,
            "layer": layer,
            "x": x,
            "y": y,
            "width": width,
            "height": height,
        }));
    }
    json!(result)
}

pub fn activate_application(app: &NSRunningApplication) -> bool {
    app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows)
}

pub fn executable_is_target(app: &NSRunningApplication, request: &Request) -> bool {
    request
        .executable
        .as_deref()
        .is_some_and(|executable| executable_matches(app, executable))
}
