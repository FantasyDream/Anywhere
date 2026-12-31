//! Read-only AX snapshot with bounded traversal.
use objc2_core_foundation::{CFArray, CFGetTypeID, CFRetained, CFString, CFType, CGPoint, CGSize};
use objc2_foundation::NSNumber;
use serde_json::{json, Value};
use std::ptr::NonNull;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> *mut CFType;
    fn AXUIElementSetMessagingTimeout(node: &CFType, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(node: &CFType, name: &CFString, out: *mut *mut CFType) -> i32;
    fn AXUIElementGetTypeID() -> usize;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(value: &CFType, kind: u32, out: *mut std::ffi::c_void) -> bool;
}
fn attr(node: &CFType, key: &str) -> Option<CFRetained<CFType>> {
    let mut out = std::ptr::null_mut();
    // SAFETY: inputs remain live for AXCopy, which transfers a +1 CF reference on success.
    unsafe {
        if AXUIElementCopyAttributeValue(node, &CFString::from_str(key), &mut out) != 0 {
            return None;
        }
        Some(CFRetained::from_raw(NonNull::new(out)?))
    }
}
fn text(node: &CFType, key: &str) -> String {
    let Some(value) = attr(node, key) else {
        return String::new();
    };
    if let Some(s) = value.downcast_ref::<CFString>() {
        return s.to_string();
    }
    let object: &objc2::runtime::AnyObject = (*value).as_ref();
    object
        .downcast_ref::<NSNumber>()
        .map(|n| n.stringValue().to_string())
        .unwrap_or_default()
}
fn frame(node: &CFType) -> Option<[f64; 4]> {
    let pos = attr(node, "AXPosition")?;
    let size = attr(node, "AXSize")?;
    let mut p = CGPoint::ZERO;
    let mut s = CGSize::ZERO;
    // SAFETY: check both dynamic CF types. AXValue validates CGPoint (1) and CGSize (2) before writing.
    unsafe {
        if CFGetTypeID(Some(&pos)) != AXValueGetTypeID()
            || CFGetTypeID(Some(&size)) != AXValueGetTypeID()
            || !AXValueGetValue(&pos, 1, std::ptr::from_mut(&mut p).cast())
            || !AXValueGetValue(&size, 2, std::ptr::from_mut(&mut s).cast())
        {
            return None;
        }
    }
    Some([p.x, p.y, s.width, s.height])
}
fn children(node: &CFType, attribute: &str) -> Vec<CFRetained<CFType>> {
    let Some(value) = attr(node, attribute) else {
        return vec![];
    };
    let Some(array) = value.downcast_ref::<CFArray>() else {
        return vec![];
    };
    // SAFETY: AXWindows/AXChildren return arrays of CF objects. Check node type before messaging.
    let array = unsafe { &*std::ptr::from_ref(array).cast::<CFArray<CFType>>() };
    (0..array.len().min(4000))
        .filter_map(|i| array.get(i))
        .filter(|n| unsafe { CFGetTypeID(Some(n)) == AXUIElementGetTypeID() })
        .collect()
}
fn visit(node: &CFType, depth: usize, nodes: &mut Vec<Value>) {
    if nodes.len() >= 4000 || depth > 12 {
        return;
    }
    let mut item = json!({"role":text(node,"AXRole"),"subrole":text(node,"AXSubrole"),"title":text(node,"AXTitle"),"description":text(node,"AXDescription"),"identifier":text(node,"AXIdentifier"),"value":text(node,"AXValue"),"placeholder":text(node,"AXPlaceholderValue")});
    if let Some(bounds) = frame(node) {
        item["frame"] = json!(bounds);
    }
    nodes.push(item);
    for child in children(node, "AXChildren") {
        if nodes.len() >= 4000 {
            break;
        }
        visit(&child, depth + 1, nodes);
    }
}

pub fn summary(pid: i32) -> Value {
    // SAFETY: AXCreate transfers ownership of the application proxy, retained for the traversal.
    let app = unsafe {
        let Some(ptr) = NonNull::new(AXUIElementCreateApplication(pid)) else {
            return json!({"windows":[]});
        };
        let app = CFRetained::from_raw(ptr);
        AXUIElementSetMessagingTimeout(&app, 0.7);
        app
    };
    let windows:Vec<_>=children(&app,"AXWindows").into_iter().map(|window|{
        let mut nodes=vec![];
        visit(&window,0,&mut nodes);
        json!({"title":text(&window,"AXTitle"),"identifier":text(&window,"AXIdentifier"),"frame":frame(&window).map(Vec::from).unwrap_or_default(),"nodes":nodes})
    }).collect();
    json!({"windows":windows})
}
