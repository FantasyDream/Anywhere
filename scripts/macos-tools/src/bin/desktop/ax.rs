use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_core_foundation::{
    CFArray, CFBoolean, CFEqual, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};

use super::Blocked;

pub type Element = CFRetained<CFType>;

const AX_ERROR_SUCCESS: i32 = 0;
const AX_ERROR_CANNOT_COMPLETE: i32 = -25204;
const AX_ERROR_NO_VALUE: i32 = -25212;
const AX_ERROR_ATTRIBUTE_UNSUPPORTED: i32 = -25205;

const AX_VALUE_CG_POINT: u32 = 1;
const AX_VALUE_CG_SIZE: u32 = 2;

mod ffi {
    use super::*;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C-unwind" {
        pub fn AXUIElementCreateApplication(pid: libc::pid_t) -> Option<NonNull<CFType>>;
        pub fn AXUIElementCopyAttributeValue(
            element: &CFType,
            attribute: &CFString,
            value: *mut *mut CFType,
        ) -> i32;
        pub fn AXUIElementSetAttributeValue(
            element: &CFType,
            attribute: &CFString,
            value: *const CFType,
        ) -> i32;
        pub fn AXUIElementPerformAction(element: &CFType, action: &CFString) -> i32;
        pub fn AXUIElementSetMessagingTimeout(element: &CFType, timeout: f32);
        pub fn AXIsProcessTrusted() -> u8;
        pub fn AXValueGetValue(value: &CFType, value_type: u32, out: *mut c_void) -> u8;
    }
}

fn cf_string(text: &str) -> CFRetained<CFString> {
    CFString::from_str(text)
}

fn release_raw(ptr: *mut CFType) {
    if let Some(ptr) = NonNull::new(ptr) {
        // SAFETY: AX copy functions return a +1 CFType reference on success.
        drop(unsafe { CFRetained::from_raw(ptr) });
    }
}

pub fn is_process_trusted() -> bool {
    // SAFETY: AXIsProcessTrusted has no arguments and is safe to query at any time.
    unsafe { ffi::AXIsProcessTrusted() != 0 }
}

pub fn application_checked(pid: libc::pid_t) -> Result<Element, Blocked> {
    // SAFETY: AXUIElementCreateApplication returns a newly retained AX reference for this PID.
    let ptr = unsafe { ffi::AXUIElementCreateApplication(pid) }
        .ok_or_else(|| Blocked::new("The target AX application is unavailable"))?;
    // SAFETY: The create function follows the Core Foundation create rule (+1 retained).
    Ok(unsafe { CFRetained::from_raw(ptr) })
}

pub fn set_messaging_timeout(element: &Element, timeout: f32) {
    // SAFETY: element is a live AXUIElement reference and timeout is a plain float.
    unsafe { ffi::AXUIElementSetMessagingTimeout(element.as_ref(), timeout) };
}

pub fn copy_attribute(element: &Element, name: &str) -> Result<Option<Element>, Blocked> {
    let attribute = cf_string(name);
    let mut value: *mut CFType = ptr::null_mut();
    // SAFETY: element and attribute are valid Core Foundation objects, and value is an out-pointer.
    let mut result =
        unsafe { ffi::AXUIElementCopyAttributeValue(element.as_ref(), &attribute, &mut value) };
    let mut attempts = 0;
    while result == AX_ERROR_CANNOT_COMPLETE && attempts < 6 {
        release_raw(value);
        value = ptr::null_mut();
        // SAFETY: usleep is called with a fixed 30 ms delay.
        unsafe { libc::usleep(30_000) };
        // SAFETY: same valid arguments as the initial call.
        result =
            unsafe { ffi::AXUIElementCopyAttributeValue(element.as_ref(), &attribute, &mut value) };
        attempts += 1;
    }
    if result == AX_ERROR_SUCCESS {
        return Ok(NonNull::new(value).map(|ptr| {
            // SAFETY: a successful copy returns a +1 retained Core Foundation object.
            unsafe { CFRetained::from_raw(ptr) }
        }));
    }
    release_raw(value);
    if result == AX_ERROR_NO_VALUE || result == AX_ERROR_ATTRIBUTE_UNSUPPORTED {
        return Ok(None);
    }
    Err(Blocked::new(format!("{name} unavailable (AX {result})")))
}

pub fn raw_attribute_once(element: &Element, name: &str) -> Option<Element> {
    let attribute = cf_string(name);
    let mut value: *mut CFType = ptr::null_mut();
    // SAFETY: element and attribute are valid Core Foundation objects, and value is an out-pointer.
    let result =
        unsafe { ffi::AXUIElementCopyAttributeValue(element.as_ref(), &attribute, &mut value) };
    if result == AX_ERROR_SUCCESS {
        return NonNull::new(value).map(|ptr| {
            // SAFETY: a successful copy returns a +1 retained Core Foundation object.
            unsafe { CFRetained::from_raw(ptr) }
        });
    }
    release_raw(value);
    None
}

pub fn string_attribute(element: &Element, name: &str) -> Result<Option<String>, Blocked> {
    let Some(value) = copy_attribute(element, name)? else {
        return Ok(None);
    };
    Ok(value
        .downcast_ref::<CFString>()
        .map(|string| string.to_string()))
}

pub fn bool_attribute(element: &Element, name: &str) -> Result<Option<bool>, Blocked> {
    let Some(value) = copy_attribute(element, name)? else {
        return Ok(None);
    };
    if let Some(boolean) = value.downcast_ref::<CFBoolean>() {
        return Ok(Some(boolean.as_bool()));
    }
    if let Some(number) = value.downcast_ref::<CFNumber>() {
        return Ok(number.as_i64().map(|value| value != 0));
    }
    Ok(None)
}

pub fn value_string(element: &Element) -> Option<String> {
    let value = raw_attribute_once(element, "AXValue")?;
    if let Some(text) = value.downcast_ref::<CFString>() {
        return Some(text.to_string());
    }
    if let Some(boolean) = value.downcast_ref::<CFBoolean>() {
        return Some(if boolean.as_bool() { "1" } else { "0" }.to_string());
    }
    if let Some(number) = value.downcast_ref::<CFNumber>() {
        if let Some(integer) = number.as_i64() {
            return Some(integer.to_string());
        }
        if let Some(float) = number.as_f64() {
            return Some(format!("{float}"));
        }
    }
    None
}

pub fn array_attribute(element: &Element, name: &str) -> Result<Vec<Element>, Blocked> {
    let Some(value) = copy_attribute(element, name)? else {
        return Ok(Vec::new());
    };
    let Some(array) = value.downcast_ref::<CFArray>() else {
        return Ok(Vec::new());
    };
    // SAFETY: AX arrays contain Core Foundation objects, represented here as CFType.
    let typed = unsafe { array.cast_unchecked::<CFType>() };
    Ok(typed.to_vec())
}

pub fn children(element: &Element) -> Result<Vec<Element>, Blocked> {
    array_attribute(element, "AXChildren")
}

pub fn role_is(element: &Element, role: &str) -> Result<bool, Blocked> {
    Ok(string_attribute(element, "AXRole")?.as_deref() == Some(role))
}

pub fn find<F>(
    root: &Element,
    depth: usize,
    limit: usize,
    mut matching: F,
) -> Result<Vec<Element>, Blocked>
where
    F: FnMut(&Element) -> Result<bool, Blocked>,
{
    let mut remaining = limit;
    let mut matches = Vec::new();

    fn visit<F>(
        node: &Element,
        level: usize,
        depth: usize,
        remaining: &mut usize,
        matching: &mut F,
        matches: &mut Vec<Element>,
    ) -> Result<(), Blocked>
    where
        F: FnMut(&Element) -> Result<bool, Blocked>,
    {
        if *remaining == 0 {
            return Err(Blocked::new("AX tree exceeded its inspection limit"));
        }
        *remaining -= 1;
        if matching(node)? {
            matches.push(node.clone());
        }
        if level >= depth {
            return Ok(());
        }
        for child in children(node)? {
            visit(&child, level + 1, depth, remaining, matching, matches)?;
        }
        Ok(())
    }

    visit(root, 0, depth, &mut remaining, &mut matching, &mut matches)?;
    Ok(matches)
}

pub fn press(element: &Element) -> Result<(), Blocked> {
    let action = cf_string("AXPress");
    // SAFETY: element is a live AXUIElement and action is a valid CFString.
    let result = unsafe { ffi::AXUIElementPerformAction(element.as_ref(), &action) };
    if result == AX_ERROR_SUCCESS || result == AX_ERROR_CANNOT_COMPLETE {
        return Ok(());
    }
    Err(Blocked::new(format!("AXPress unavailable (AX {result})")))
}

pub fn cancel_menu(element: &Element) {
    let action = cf_string("AXCancel");
    // SAFETY: element is a live AXUIElement and action is a valid CFString.
    let _ = unsafe { ffi::AXUIElementPerformAction(element.as_ref(), &action) };
}

pub fn set_value(element: &Element, value: &str) -> i32 {
    let attribute = cf_string("AXValue");
    let value = cf_string(value);
    // SAFETY: element, attribute and value are valid Core Foundation objects.
    unsafe {
        ffi::AXUIElementSetAttributeValue(
            element.as_ref(),
            &attribute,
            (&*value as *const CFString).cast::<CFType>(),
        )
    }
}

pub fn bounds(element: &Element) -> Result<Option<CGRect>, Blocked> {
    let Some(position) = copy_attribute(element, "AXPosition")? else {
        return Ok(None);
    };
    let Some(size) = copy_attribute(element, "AXSize")? else {
        return Ok(None);
    };
    let mut origin = CGPoint::ZERO;
    let mut extent = CGSize::ZERO;
    // SAFETY: AXPosition and AXSize are AXValue objects and the out-pointers match the requested types.
    let has_point = unsafe {
        ffi::AXValueGetValue(
            position.as_ref(),
            AX_VALUE_CG_POINT,
            (&mut origin as *mut CGPoint).cast::<c_void>(),
        ) != 0
    };
    // SAFETY: the size AXValue uses the same ABI and out-pointer pattern as the point value.
    let has_size = unsafe {
        ffi::AXValueGetValue(
            size.as_ref(),
            AX_VALUE_CG_SIZE,
            (&mut extent as *mut CGSize).cast::<c_void>(),
        ) != 0
    };
    if !has_point || !has_size {
        return Ok(None);
    }
    Ok(Some(CGRect::new(origin, extent)))
}

pub fn equal(left: &Element, right: &Element) -> bool {
    CFEqual(Some(left.as_ref()), Some(right.as_ref()))
}
