#![allow(non_snake_case)]

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::Message;
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFEqual, CFGetTypeID, CFString, CFType, CFTypeID,
};
use objc2_foundation::{NSArray, NSNull, NSNumber};
use std::ffi::c_void;
use std::ptr;
use std::thread_local;

pub(super) type AxError = i32;

pub(super) const AX_ERROR_SUCCESS: AxError = 0;
pub(super) const AX_ERROR_INVALID_UI_ELEMENT: AxError = -25202;
pub(super) const AX_ERROR_CANNOT_COMPLETE: AxError = -25204;
pub(super) const AX_ERROR_ATTRIBUTE_UNSUPPORTED: AxError = -25205;
pub(super) const AX_ERROR_API_DISABLED: AxError = -25211;
pub(super) const AX_ERROR_NO_VALUE: AxError = -25212;

pub(super) const AX_VALUE_TYPE_AX_ERROR: u32 = 5;

pub(super) const AX_COPY_MULTIPLE_ATTRIBUTE_OPTIONS_DEFAULT: u32 = 0;

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFArrayRef = *const c_void;
type CFDictionaryRef = *const c_void;
type AXUIElementRef = *const c_void;
type AXValueRef = *const c_void;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    pub(super) static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
    fn AXUIElementGetTypeID() -> CFTypeID;
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout: f32) -> AxError;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AxError;
    fn AXUIElementCopyMultipleAttributeValues(
        element: AXUIElementRef,
        attributes: CFArrayRef,
        options: u32,
        values: *mut CFArrayRef,
    ) -> AxError;
    fn AXUIElementCopyActionNames(element: AXUIElementRef, names: *mut CFArrayRef) -> AxError;
    fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> AxError;
    fn AXValueGetTypeID() -> CFTypeID;
    fn AXValueGetType(value: AXValueRef) -> u32;
    fn AXValueGetValue(value: AXValueRef, the_type: u32, out: *mut c_void) -> u8;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AxAttribute {
    Role,
    Title,
    Identifier,
    Enabled,
    Children,
    CmdChar,
    CmdVirtualKey,
    CmdModifiers,
    MenuBar,
    FocusedWindow,
}

impl AxAttribute {
    pub(super) const MULTIPLE: [Self; 8] = [
        Self::Role,
        Self::Title,
        Self::Identifier,
        Self::Enabled,
        Self::Children,
        Self::CmdChar,
        Self::CmdVirtualKey,
        Self::CmdModifiers,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Role => "AXRole",
            Self::Title => "AXTitle",
            Self::Identifier => "AXIdentifier",
            Self::Enabled => "AXEnabled",
            Self::Children => "AXChildren",
            Self::CmdChar => "AXMenuItemCmdChar",
            Self::CmdVirtualKey => "AXMenuItemCmdVirtualKey",
            Self::CmdModifiers => "AXMenuItemCmdModifiers",
            Self::MenuBar => "AXMenuBar",
            Self::FocusedWindow => "AXFocusedWindow",
        }
    }

    pub(super) fn cf_string(self, strings: &AxStrings) -> &CFString {
        match self {
            Self::Role => &strings.role,
            Self::Title => &strings.title,
            Self::Identifier => &strings.identifier,
            Self::Enabled => &strings.enabled,
            Self::Children => &strings.children,
            Self::CmdChar => &strings.cmd_char,
            Self::CmdVirtualKey => &strings.cmd_virtual_key,
            Self::CmdModifiers => &strings.cmd_modifiers,
            Self::MenuBar => &strings.menu_bar,
            Self::FocusedWindow => &strings.focused_window,
        }
    }
}

pub(super) struct AxStrings {
    role: objc2_core_foundation::CFRetained<CFString>,
    title: objc2_core_foundation::CFRetained<CFString>,
    identifier: objc2_core_foundation::CFRetained<CFString>,
    enabled: objc2_core_foundation::CFRetained<CFString>,
    children: objc2_core_foundation::CFRetained<CFString>,
    cmd_char: objc2_core_foundation::CFRetained<CFString>,
    cmd_virtual_key: objc2_core_foundation::CFRetained<CFString>,
    cmd_modifiers: objc2_core_foundation::CFRetained<CFString>,
    menu_bar: objc2_core_foundation::CFRetained<CFString>,
    focused_window: objc2_core_foundation::CFRetained<CFString>,
    pub(super) focused_ui_element: objc2_core_foundation::CFRetained<CFString>,
    pub(super) selected_text: objc2_core_foundation::CFRetained<CFString>,
    pub(super) press_action: objc2_core_foundation::CFRetained<CFString>,
}

impl AxStrings {
    fn new() -> Self {
        Self {
            role: CFString::from_static_str("AXRole"),
            title: CFString::from_static_str("AXTitle"),
            identifier: CFString::from_static_str("AXIdentifier"),
            enabled: CFString::from_static_str("AXEnabled"),
            children: CFString::from_static_str("AXChildren"),
            cmd_char: CFString::from_static_str("AXMenuItemCmdChar"),
            cmd_virtual_key: CFString::from_static_str("AXMenuItemCmdVirtualKey"),
            cmd_modifiers: CFString::from_static_str("AXMenuItemCmdModifiers"),
            menu_bar: CFString::from_static_str("AXMenuBar"),
            focused_window: CFString::from_static_str("AXFocusedWindow"),
            focused_ui_element: CFString::from_static_str("AXFocusedUIElement"),
            selected_text: CFString::from_static_str("AXSelectedText"),
            press_action: CFString::from_static_str("AXPress"),
        }
    }
}

thread_local! {
    static AX_STRINGS: AxStrings = AxStrings::new();
}

pub(super) fn with_ax_strings<R>(f: impl FnOnce(&AxStrings) -> R) -> R {
    AX_STRINGS.with(f)
}

pub(super) trait AxBackend {
    fn set_messaging_timeout(&self, element: &AnyObject, timeout: f32) -> AxError;
    fn copy_attribute_value(
        &self,
        element: &AnyObject,
        attribute: &CFString,
    ) -> (AxError, Option<Retained<AnyObject>>);
    fn copy_multiple_attribute_values(
        &self,
        element: &AnyObject,
        attributes: &[&CFString],
    ) -> (AxError, Option<Retained<AnyObject>>);
    fn copy_action_names(&self, element: &AnyObject) -> (AxError, Option<Retained<AnyObject>>);
    fn perform_action(&self, element: &AnyObject, action: &CFString) -> AxError;
}

pub(super) struct SystemBackend;

fn take_retained(raw: CFTypeRef) -> Option<Retained<AnyObject>> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: AX copy functions return a +1 retained CF object that is toll-free
    // bridged with Objective-C and accepted by objc2's Retained ownership.
    unsafe { Retained::from_raw(raw.cast::<AnyObject>().cast_mut()) }
}

fn element_ptr(element: &AnyObject) -> AXUIElementRef {
    element as *const AnyObject as AXUIElementRef
}

impl AxBackend for SystemBackend {
    fn set_messaging_timeout(&self, element: &AnyObject, timeout: f32) -> AxError {
        // SAFETY: element is an AXUIElementRef supplied by AX or its application container.
        unsafe { AXUIElementSetMessagingTimeout(element_ptr(element), timeout) }
    }

    fn copy_attribute_value(
        &self,
        element: &AnyObject,
        attribute: &CFString,
    ) -> (AxError, Option<Retained<AnyObject>>) {
        let mut raw: CFTypeRef = ptr::null();
        // SAFETY: element is an AX object, attribute is a CFString, and raw is a valid out pointer.
        let error = unsafe {
            AXUIElementCopyAttributeValue(
                element_ptr(element),
                attribute as *const CFString as CFStringRef,
                &mut raw,
            )
        };
        let value = take_retained(raw);
        if error == AX_ERROR_SUCCESS {
            (error, value)
        } else {
            drop(value);
            (error, None)
        }
    }

    fn copy_multiple_attribute_values(
        &self,
        element: &AnyObject,
        attributes: &[&CFString],
    ) -> (AxError, Option<Retained<AnyObject>>) {
        let names = CFArray::from_objects(attributes);
        let mut raw: CFArrayRef = ptr::null();
        // SAFETY: names is a CFArray of CFStrings retained for the call; raw is a valid out pointer.
        let error = unsafe {
            AXUIElementCopyMultipleAttributeValues(
                element_ptr(element),
                objc2_core_foundation::CFRetained::as_ptr(&names)
                    .as_ptr()
                    .cast(),
                AX_COPY_MULTIPLE_ATTRIBUTE_OPTIONS_DEFAULT,
                &mut raw,
            )
        };
        let value = take_retained(raw);
        if error == AX_ERROR_SUCCESS {
            (error, value)
        } else {
            drop(value);
            (error, None)
        }
    }

    fn copy_action_names(&self, element: &AnyObject) -> (AxError, Option<Retained<AnyObject>>) {
        let mut raw: CFArrayRef = ptr::null();
        // SAFETY: element is an AX object and raw is a valid out pointer.
        let error = unsafe { AXUIElementCopyActionNames(element_ptr(element), &mut raw) };
        let value = take_retained(raw);
        if error == AX_ERROR_SUCCESS {
            (error, value)
        } else {
            drop(value);
            (error, None)
        }
    }

    fn perform_action(&self, element: &AnyObject, action: &CFString) -> AxError {
        // SAFETY: element is an AX object and action is a CFString retained for the call.
        unsafe {
            AXUIElementPerformAction(
                element_ptr(element),
                action as *const CFString as CFStringRef,
            )
        }
    }
}

pub(super) fn ax_is_process_trusted() -> bool {
    // SAFETY: no arguments; queries the current process trust state.
    unsafe { AXIsProcessTrusted() != 0 }
}

pub(super) fn ax_is_process_trusted_with_options(
    options: &objc2_core_foundation::CFRetained<CFDictionary<CFString, CFBoolean>>,
) -> bool {
    // SAFETY: options is a valid CFDictionary retained for the synchronous call.
    unsafe {
        AXIsProcessTrustedWithOptions(
            objc2_core_foundation::CFRetained::as_ptr(options)
                .as_ptr()
                .cast::<c_void>() as CFDictionaryRef,
        ) != 0
    }
}

pub(super) fn create_application_element(pid: i32) -> Option<Retained<AnyObject>> {
    // SAFETY: pid is a plain process identifier; AX returns a +1 retained AXUIElementRef.
    let raw = unsafe { AXUIElementCreateApplication(pid) };
    take_retained(raw)
}

pub(super) fn now() -> f64 {
    objc2_core_foundation::CFAbsoluteTimeGetCurrent()
}

fn cf_type_id(value: &AnyObject) -> CFTypeID {
    // SAFETY: every AX attribute value and toll-free bridged Foundation fixture is CF-compatible.
    let cf: &CFType = unsafe { &*(value as *const AnyObject as *const CFType) };
    CFGetTypeID(Some(cf))
}

pub(super) fn cf_equal(left: &AnyObject, right: &AnyObject) -> bool {
    // SAFETY: both AX references are CF-compatible objects, matching native CFEqual usage.
    let left: &CFType = unsafe { &*(left as *const AnyObject as *const CFType) };
    let right: &CFType = unsafe { &*(right as *const AnyObject as *const CFType) };
    CFEqual(Some(left), Some(right))
}

pub(super) fn is_ax_ui_element(value: &AnyObject) -> bool {
    // SAFETY: AXUIElementGetTypeID has no preconditions.
    cf_type_id(value) == unsafe { AXUIElementGetTypeID() }
}

pub(super) fn is_cf_string(value: &AnyObject) -> bool {
    use objc2_core_foundation::ConcreteType;
    cf_type_id(value) == CFString::type_id()
}

pub(super) fn ax_value_error(value: &AnyObject) -> Option<AxError> {
    if cf_type_id(value) != unsafe { AXValueGetTypeID() } {
        return None;
    }
    let raw = value as *const AnyObject as AXValueRef;
    // SAFETY: the type id matched AXValue, so AXValueGetType expects this object.
    if unsafe { AXValueGetType(raw) } != AX_VALUE_TYPE_AX_ERROR {
        return None;
    }
    let mut error: AxError = AX_ERROR_SUCCESS;
    // SAFETY: the value is an AXError wrapper; the output pointer is a valid AXError slot.
    let decoded = unsafe {
        AXValueGetValue(
            raw,
            AX_VALUE_TYPE_AX_ERROR,
            (&mut error as *mut AxError).cast(),
        )
    };
    Some(if decoded != 0 {
        error
    } else {
        AX_ERROR_SUCCESS
    })
}

pub(super) fn is_null_value(value: &AnyObject) -> bool {
    value.downcast_ref::<NSNull>().is_some()
}

pub(super) fn string_from_any(value: &AnyObject) -> Option<Retained<objc2_foundation::NSString>> {
    value
        .downcast_ref::<objc2_foundation::NSString>()
        .map(|value| value.retain())
}

pub(super) fn number_from_any(value: &AnyObject) -> Option<&NSNumber> {
    value.downcast_ref::<NSNumber>()
}

pub(super) fn array_from_any(value: &AnyObject) -> Option<&NSArray<AnyObject>> {
    value.downcast_ref::<NSArray<AnyObject>>()
}
