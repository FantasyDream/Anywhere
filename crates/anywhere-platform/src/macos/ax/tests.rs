use super::menu;
use super::state;
use super::sys::{self, AxAttribute, AxBackend};
use super::{application_identity_matches, running_app};
use crate::macos::identity;
use crate::{ApplicationInfo, MenuDiscovery, SelectedTextError};
use objc2::rc::autoreleasepool;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::Message;
use objc2_app_kit::NSRunningApplication;
use objc2_core_foundation::CFString;
use objc2_foundation::{NSArray, NSMutableDictionary, NSNull, NSNumber, NSString};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};

const AX_ERROR_ACTION_UNSUPPORTED: i32 = -25206;

struct TestState {
    press_count: usize,
    attribute_count: usize,
    window_reads: usize,
    prepared_element: Option<usize>,
    prepared_timeout: f32,
    require_bound: bool,
}

struct TestBackend {
    state: RefCell<TestState>,
}

impl TestBackend {
    fn new() -> Self {
        Self {
            state: RefCell::new(TestState {
                press_count: 0,
                attribute_count: 0,
                window_reads: 0,
                prepared_element: None,
                prepared_timeout: 0.0,
                require_bound: false,
            }),
        }
    }

    fn set_require_bound(&self, value: bool) {
        self.state.borrow_mut().require_bound = value;
    }

    fn press_count(&self) -> usize {
        self.state.borrow().press_count
    }

    fn attribute_count(&self) -> usize {
        self.state.borrow().attribute_count
    }

    fn prepared_timeout(&self) -> f32 {
        self.state.borrow().prepared_timeout
    }

    fn reset_window_reads(&self) {
        self.state.borrow_mut().window_reads = 0;
    }

    fn check_bound(&self, element: &AnyObject) {
        let request_timeout = state::request_timeout();
        let mut held = self.state.borrow_mut();
        if !held.require_bound {
            return;
        }
        assert_eq!(
            held.prepared_element,
            Some(element as *const AnyObject as usize),
            "every AX read or press must be prepared on the exact element"
        );
        let limit = (if request_timeout > 0.0 {
            request_timeout
        } else {
            0.1
        }) as f32
            + 0.001;
        assert!(
            held.prepared_timeout > 0.0 && held.prepared_timeout <= limit,
            "prepared timeout {} exceeds {}",
            held.prepared_timeout,
            limit
        );
        held.prepared_element = None;
    }
}

fn into_any<T: Message>(object: Retained<T>) -> Retained<AnyObject> {
    // SAFETY: every fixture is an Objective-C object; AnyObject is its root representation.
    unsafe { Retained::cast_unchecked::<AnyObject>(object) }
}

fn ns_string(value: &str) -> Retained<NSString> {
    NSString::from_str(value)
}

fn str_value(value: &str) -> Retained<AnyObject> {
    into_any(ns_string(value))
}

fn bool_value(value: bool) -> Retained<AnyObject> {
    into_any(NSNumber::new_bool(value))
}

fn int_value(value: i32) -> Retained<AnyObject> {
    into_any(NSNumber::new_i32(value))
}

fn null_value() -> Retained<AnyObject> {
    into_any(NSNull::null())
}

fn dict_with(entries: &[(&str, Retained<AnyObject>)]) -> Retained<AnyObject> {
    let dict = NSMutableDictionary::<NSString, AnyObject>::new();
    for (key, value) in entries {
        let key = ns_string(key);
        dict.insert(&*key, &**value);
    }
    into_any(dict)
}

fn array(items: &[Retained<AnyObject>]) -> Retained<AnyObject> {
    into_any(NSArray::<AnyObject>::from_retained_slice(items))
}

fn dict_get(
    dict: &NSMutableDictionary<NSString, AnyObject>,
    key: &str,
) -> Option<Retained<AnyObject>> {
    let key = ns_string(key);
    dict.objectForKey(&key)
}

fn as_dict(object: &AnyObject) -> Option<&NSMutableDictionary<NSString, AnyObject>> {
    // SAFETY: synthetic AX fixtures are always mutable string-keyed dictionaries.
    Some(unsafe {
        &*(object as *const AnyObject as *const NSMutableDictionary<NSString, AnyObject>)
    })
}

fn leaf(title: &str, identifier: &str, enabled: bool) -> Retained<AnyObject> {
    dict_with(&[
        ("AXRole", str_value("AXMenuItem")),
        ("AXTitle", str_value(title)),
        ("AXIdentifier", str_value(identifier)),
        ("AXEnabled", bool_value(enabled)),
    ])
}

fn pointer(object: &AnyObject) -> usize {
    object as *const AnyObject as usize
}

impl AxBackend for TestBackend {
    fn set_messaging_timeout(&self, element: &AnyObject, timeout: f32) -> i32 {
        let error = as_dict(element)
            .and_then(|node| dict_get(node, "TestTimeoutError"))
            .and_then(|value| value.downcast::<NSNumber>().ok())
            .map(|value| value.as_i32())
            .unwrap_or(0);
        let mut held = self.state.borrow_mut();
        held.prepared_element = Some(pointer(element));
        held.prepared_timeout = timeout;
        error
    }

    fn copy_attribute_value(
        &self,
        element: &AnyObject,
        attribute: &CFString,
    ) -> (i32, Option<Retained<AnyObject>>) {
        self.check_bound(element);
        self.state.borrow_mut().attribute_count += 1;
        let Some(node) = as_dict(element) else {
            return (0, None);
        };
        let attribute_name = attribute.to_string();
        if attribute_name == "AXEnabled" {
            if let Some(title) = dict_get(node, "TestTitleAfterEnabled") {
                let key = ns_string("AXTitle");
                node.insert(&*key, &*title);
            }
        }
        if let Some(fault) = dict_get(node, "TestAXError") {
            if let Ok(fault) = fault.downcast::<NSNumber>() {
                return (fault.as_i32(), None);
            }
        }
        if attribute_name == "AXFocusedWindow" && dict_get(node, "TestSecondWindow").is_some() {
            let read = {
                let held = self.state.borrow();
                held.window_reads
            };
            self.state.borrow_mut().window_reads += 1;
            let key = if read == 0 {
                "AXFocusedWindow"
            } else {
                "TestSecondWindow"
            };
            return (0, dict_get(node, key));
        }
        let key = ns_string(&attribute_name);
        match node.objectForKey(&key) {
            Some(value) => (0, Some(value)),
            None => (-25212, None),
        }
    }

    fn copy_multiple_attribute_values(
        &self,
        element: &AnyObject,
        attributes: &[&CFString],
    ) -> (i32, Option<Retained<AnyObject>>) {
        self.check_bound(element);
        self.state.borrow_mut().attribute_count += 1;
        let Some(node) = as_dict(element) else {
            return (0, None);
        };
        if let Some(fault) = dict_get(node, "TestAXError") {
            if let Ok(fault) = fault.downcast::<NSNumber>() {
                return (fault.as_i32(), None);
            }
        }
        let mut values = Vec::with_capacity(attributes.len());
        for attribute in attributes {
            let name = attribute.to_string();
            values.push(dict_get(node, &name).unwrap_or_else(null_value));
        }
        (0, Some(array(&values)))
    }

    fn copy_action_names(&self, element: &AnyObject) -> (i32, Option<Retained<AnyObject>>) {
        self.check_bound(element);
        let press = ns_string("AXPress");
        (0, Some(array(&[str_value(&press.to_string())])))
    }

    fn perform_action(&self, element: &AnyObject, _action: &CFString) -> i32 {
        self.check_bound(element);
        self.state.borrow_mut().press_count += 1;
        0
    }
}

fn reset_lookup(deadline: f64) {
    state::with_state(|state| {
        state.deadline.set(deadline);
        state.incomplete.set(false);
        state.visited.set(0);
        state.ax_failure.set(0);
        state.failure_operation.set(None);
    });
}

fn lookup(
    backend: &TestBackend,
    children: &[Retained<AnyObject>],
    titles: &[&str],
    identifiers: &[Option<&str>],
) -> Option<Retained<AnyObject>> {
    reset_lookup(0.0);
    let root = dict_with(&[("AXChildren", array(children))]);
    let titles: Vec<String> = titles.iter().map(|title| (*title).to_owned()).collect();
    let identifiers: Vec<Option<String>> = identifiers
        .iter()
        .map(|identifier| identifier.map(str::to_owned))
        .collect();
    let mut status = -1;
    menu::locate(backend, &root, &titles, &identifiers, &mut status)
}

fn lookup_status(
    backend: &TestBackend,
    root: &AnyObject,
    titles: &[&str],
    identifiers: &[Option<&str>],
    deadline: f64,
) -> i32 {
    reset_lookup(deadline);
    let titles: Vec<String> = titles.iter().map(|title| (*title).to_owned()).collect();
    let identifiers: Vec<Option<String>> = identifiers
        .iter()
        .map(|identifier| identifier.map(str::to_owned))
        .collect();
    let mut status = -1;
    let found = menu::locate(backend, root, &titles, &identifiers, &mut status);
    drop(found);
    status
}

fn collect_items(backend: &TestBackend, root: &AnyObject, parent_enabled: bool) -> Vec<Value> {
    let mut out = Vec::new();
    menu::collect_items(backend, root, &[], &[], &mut out, parent_enabled);
    out
}

fn capture_selection(backend: &TestBackend, focused: Option<&AnyObject>) -> Value {
    let root = match focused {
        Some(focused) => dict_with(&[("AXFocusedUIElement", focused.retain())]),
        None => dict_with(&[]),
    };
    super::selection::selected_text_for_app(backend, &root, false, sys::now() + 1.0)
}

#[test]
fn incomplete_discovery_never_decodes_partial_items_as_ready() {
    let partial = json!({"status": "timeout", "ax_error": -25204,
        "operation": "AXIdentifier", "deadline_reached": false,
        "items": [{"title": "unsafe partial item"}]});
    assert_eq!(
        super::decode_menu_discovery(partial).unwrap(),
        MenuDiscovery::TimedOut
    );
    assert_eq!(
        super::decode_menu_discovery(json!({"status": "timeout"})).unwrap(),
        MenuDiscovery::TimedOut
    );
    assert_eq!(
        super::decode_menu_discovery(json!({"status": "ok", "items": []})).unwrap(),
        MenuDiscovery::Ready(vec![])
    );
}

#[test]
fn selected_text_statuses_remain_distinct_and_bounded() {
    assert_eq!(
        super::decode_selected_text(&json!({"status":"no_selection"})).unwrap(),
        None
    );
    assert_eq!(
        super::decode_selected_text(&json!({"status":"ok", "text":"hello"})).unwrap(),
        Some("hello".into())
    );
    for (status, expected) in [
        ("unsupported", SelectedTextError::Unsupported),
        ("untrusted", SelectedTextError::PermissionDenied),
        ("application_changed", SelectedTextError::ApplicationChanged),
        ("timeout", SelectedTextError::TimedOut),
        ("too_large", SelectedTextError::TooLarge),
        ("unavailable", SelectedTextError::Unavailable),
    ] {
        let error = super::decode_selected_text(&json!({"status":status})).unwrap_err();
        assert_eq!(error.downcast_ref::<SelectedTextError>(), Some(&expected));
    }
    assert!(
        super::decode_selected_text(&json!({"status":"ok", "text":"x".repeat(16 * 1024 + 1)}))
            .is_err()
    );
    assert_eq!(
        super::decode_selected_text(&json!({"status":"ok", "text":"truncated", "truncated":true}))
            .unwrap_err()
            .downcast_ref::<SelectedTextError>(),
        Some(&SelectedTextError::TooLarge)
    );
}

#[test]
fn selected_text_requires_a_frozen_process_identity() {
    let application = ApplicationInfo {
        bundle_id: "test.editor".into(),
        name: "Editor".into(),
        pid: 0,
        instance_id: None,
    };
    let error = super::selected_text(&application).unwrap_err();
    assert_eq!(
        error.downcast_ref::<SelectedTextError>(),
        Some(&SelectedTextError::ApplicationChanged)
    );
}

#[test]
fn application_identity_matches_exact_fields() {
    let identity = ApplicationInfo {
        pid: 42,
        bundle_id: "test.editor".into(),
        name: "Editor".into(),
        instance_id: Some("one".into()),
    };
    assert!(application_identity_matches(
        &identity,
        42,
        "test.editor",
        "one"
    ));
    assert!(!application_identity_matches(
        &identity,
        42,
        "other.app",
        "one"
    ));
    assert!(!application_identity_matches(
        &identity,
        43,
        "test.editor",
        "one"
    ));
    assert!(!application_identity_matches(
        &identity,
        42,
        "test.editor",
        "two"
    ));
}

#[test]
fn finder_process_identity_is_validated() {
    let self_pid = i32::try_from(std::process::id()).unwrap();
    let self_instance = identity::instance(self_pid);
    assert!(self_instance
        .as_deref()
        .is_some_and(|value| !value.is_empty()));
    assert_eq!(identity::instance(self_pid), self_instance);
    assert!(identity::instance(-1).is_none());
    let finder = autoreleasepool(|_| {
        NSRunningApplication::runningApplicationsWithBundleIdentifier(&ns_string(
            "com.apple.finder",
        ))
        .firstObject()
    });
    let Some(finder) = finder else {
        return;
    };
    let pid = finder.processIdentifier();
    let instance = identity::instance(pid);
    assert!(instance.as_deref().is_some_and(|value| !value.is_empty()));
    let identity_info = ApplicationInfo {
        pid,
        bundle_id: "com.apple.finder".into(),
        name: "Finder".into(),
        instance_id: instance,
    };
    assert!(running_app(&identity_info).is_some());
    assert!(running_app(&ApplicationInfo {
        instance_id: None,
        ..identity_info
    })
    .is_none());
}

#[test]
fn menu_lookup_requires_unique_current_snapshot() {
    let backend = TestBackend::new();
    let a = leaf("Duplicate", "a", true);
    let b = leaf("Duplicate", "b", true);
    let found = lookup(
        &backend,
        &[a.clone(), b.clone()],
        &["Duplicate"],
        &[Some("b")],
    );
    assert_eq!(
        found.as_ref().map(|value| pointer(value)),
        Some(pointer(&b))
    );
    drop(found);
    assert!(lookup(
        &backend,
        std::slice::from_ref(&a),
        &["Duplicate"],
        &[Some("b")]
    )
    .is_none());
    assert!(lookup(&backend, &[a.clone(), b.clone()], &["Duplicate"], &[None]).is_none());
    let save = leaf("Save", "", true);
    let found = lookup(
        &backend,
        &[a.clone(), save.clone(), b.clone()],
        &["Save"],
        &[None],
    );
    assert_eq!(
        found.as_ref().map(|value| pointer(value)),
        Some(pointer(&save))
    );
    drop(found);
    let found = lookup(&backend, &[save.clone(), a.clone()], &["Save"], &[None]);
    assert_eq!(
        found.as_ref().map(|value| pointer(value)),
        Some(pointer(&save))
    );
    drop(found);
    let localized = leaf("保存", "save", true);
    assert!(lookup(
        &backend,
        std::slice::from_ref(&localized),
        &["Save"],
        &[Some("save")]
    )
    .is_none());
    let found = lookup(
        &backend,
        std::slice::from_ref(&localized),
        &["保存"],
        &[Some("save")],
    );
    assert_eq!(
        found.as_ref().map(|value| pointer(value)),
        Some(pointer(&localized))
    );
    drop(found);
    assert_eq!(
        menu::press_snapshot(&backend, &localized, "保存", Some("save"), || true),
        0
    );
    assert_eq!(backend.press_count(), 1);
    assert_eq!(
        menu::press_snapshot(&backend, &localized, "Save", Some("save"), || true),
        3
    );
    assert_eq!(
        menu::press_snapshot(&backend, &localized, "保存", None, || true),
        3
    );
    assert_eq!(
        menu::press_snapshot(&backend, &localized, "保存", Some("save"), || false),
        1
    );
    let changing = leaf("Save", "save", true);
    if let Some(node) = as_dict(&changing) {
        let key = ns_string("TestTitleAfterEnabled");
        node.insert(&*key, &*str_value("Delete"));
    }
    assert_eq!(
        menu::press_snapshot(&backend, &changing, "Save", Some("save"), || true),
        3
    );
    assert_eq!(backend.press_count(), 1);
    assert!(lookup(
        &backend,
        &[leaf("Delete", "save", true)],
        &["Save"],
        &[Some("save")]
    )
    .is_none());
    assert!(lookup(
        &backend,
        &[leaf("Save", "other-command", true)],
        &["Save"],
        &[None]
    )
    .is_none());
    assert!(lookup(
        &backend,
        &[leaf("Save", "", true)],
        &["Save"],
        &[Some("save")]
    )
    .is_none());
    let found = lookup(
        &backend,
        &[leaf("Save", "save", true), leaf("Delete", "save", true)],
        &["Save"],
        &[Some("save")],
    );
    assert!(found.is_some());
    drop(found);
    assert!(lookup(
        &backend,
        &[leaf("Save", "save", true), leaf("Save", "save", true)],
        &["Save"],
        &[Some("save")],
    )
    .is_none());
    let parent = dict_with(&[
        ("AXRole", str_value("AXMenuItem")),
        ("AXTitle", str_value("File")),
        ("AXEnabled", bool_value(false)),
        ("AXChildren", array(std::slice::from_ref(&save))),
    ]);
    assert!(lookup(
        &backend,
        std::slice::from_ref(&parent),
        &["File", "Save"],
        &[None, None]
    )
    .is_none());
    let parent_root = dict_with(&[("AXChildren", array(&[parent]))]);
    assert_eq!(
        lookup_status(
            &backend,
            &parent_root,
            &["File", "Save"],
            &[None, None],
            0.0
        ),
        4
    );
    let save_root = dict_with(&[("AXChildren", array(std::slice::from_ref(&save)))]);
    assert_eq!(
        lookup_status(&backend, &save_root, &["Other"], &[None], 0.0),
        3
    );
    assert_eq!(
        lookup_status(&backend, &save_root, &["Save"], &[None], sys::now() - 1.0),
        9
    );
    let disabled_root = dict_with(&[("TestAXError", int_value(-25211))]);
    assert_eq!(
        lookup_status(&backend, &disabled_root, &["Save"], &[None], 0.0),
        7
    );
    let incomplete_root = dict_with(&[("TestAXError", int_value(-25204))]);
    assert_eq!(
        lookup_status(&backend, &incomplete_root, &["Save"], &[None], 0.0),
        9
    );
    assert_eq!(state::menu_ax_status(-25211, 2), 7);
    assert_eq!(state::menu_ax_status(-25204, 5), 9);
    assert_eq!(state::menu_ax_status(AX_ERROR_ACTION_UNSUPPORTED, 5), 5);
}

#[test]
fn menu_collect_items_filters_ambiguous_and_preserves_insertion_order() {
    let backend = TestBackend::new();
    let disabled = leaf("Save", "save", false);
    let root = dict_with(&[("AXChildren", array(&[disabled]))]);
    let items = collect_items(&backend, &root, true);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["enabled"], false);
    let ambiguous = dict_with(&[(
        "AXChildren",
        array(&[leaf("Same", "", true), leaf("Same", "", true)]),
    )]);
    assert!(collect_items(&backend, &ambiguous, true).is_empty());
    let duplicate_ids = dict_with(&[(
        "AXChildren",
        array(&[
            leaf("Save", "shared", true),
            leaf("Delete", "shared", true),
            leaf("Open", "", true),
        ]),
    )]);
    let items = collect_items(&backend, &duplicate_ids, true);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["title"], "Save");
    assert_eq!(items[1]["title"], "Delete");
    let duplicate_pair = dict_with(&[(
        "AXChildren",
        array(&[
            leaf("Save", "shared", true),
            leaf("Save", "shared", true),
            leaf("Open", "", true),
        ]),
    )]);
    let items = collect_items(&backend, &duplicate_pair, true);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["title"], "Open");
    let file_menu = dict_with(&[
        ("AXRole", str_value("AXMenuBarItem")),
        ("AXTitle", str_value("File")),
        ("AXIdentifier", str_value("handleAction:")),
        ("AXEnabled", bool_value(true)),
        (
            "AXChildren",
            array(&[dict_with(&[
                ("AXRole", str_value("AXMenu")),
                (
                    "AXChildren",
                    array(&[
                        leaf("Open…", "handleAction:", true),
                        leaf("Save All", "handleAction:", true),
                    ]),
                ),
            ])]),
        ),
    ]);
    let edit_menu = dict_with(&[
        ("AXRole", str_value("AXMenuBarItem")),
        ("AXTitle", str_value("Edit")),
        ("AXIdentifier", str_value("handleAction:")),
        ("AXEnabled", bool_value(true)),
        (
            "AXChildren",
            array(&[dict_with(&[
                ("AXRole", str_value("AXMenu")),
                (
                    "AXChildren",
                    array(&[
                        leaf("Copy", "handleAction:", true),
                        leaf("Paste", "handleAction:", false),
                    ]),
                ),
            ])]),
        ),
    ]);
    let shared_menus = dict_with(&[("AXChildren", array(&[file_menu.clone(), edit_menu.clone()]))]);
    let items = collect_items(&backend, &shared_menus, true);
    assert_eq!(items.len(), 4);
    assert_eq!(items[1]["menu_path"], json!(["File", "Save All"]));
    assert_eq!(
        items[1]["identifiers"],
        json!(["handleAction:", "handleAction:"])
    );
    assert_eq!(items[3]["enabled"], false);
    let found = lookup(
        &backend,
        &[edit_menu.clone(), file_menu.clone()],
        &["File", "Save All"],
        &[Some("handleAction:"), Some("handleAction:")],
    );
    assert!(found.is_some());
    if let Some(found) = &found {
        assert_eq!(
            menu::press_snapshot(&backend, found, "Save All", Some("handleAction:"), || true),
            0
        );
    }
    drop(found);
    assert_eq!(backend.press_count(), 1);
    assert!(lookup(
        &backend,
        &[edit_menu.clone(), file_menu.clone()],
        &["File", "Save As"],
        &[Some("handleAction:"), Some("handleAction:")],
    )
    .is_none());
    assert!(lookup(
        &backend,
        &[edit_menu, file_menu],
        &["File", "Save All"],
        &[Some("handleAction:"), Some("missing-id")],
    )
    .is_none());
}

#[test]
fn menu_discovery_retries_transient_ax_failures_only() {
    let backend = TestBackend::new();
    let save = leaf("Save", "", true);
    let healthy_bar = dict_with(&[("AXChildren", array(&[leaf("Save As", "", true)]))]);
    let healthy_app = dict_with(&[("AXMenuBar", healthy_bar)]);
    let failed_bar = dict_with(&[(
        "AXChildren",
        array(&[save, dict_with(&[("TestAXError", int_value(-25204))])]),
    )]);
    let failed_app = dict_with(&[("AXMenuBar", failed_bar)]);
    let attempts = Cell::new(0usize);
    let presses_before = backend.press_count();
    let original_deadline = sys::now() + 1.0;
    reset_lookup(original_deadline);
    backend.set_require_bound(true);
    let retry = menu::menu_discovery_with_retry(
        &backend,
        || {
            let attempt = attempts.get();
            attempts.set(attempt + 1);
            Some(if attempt == 0 {
                failed_app.clone()
            } else {
                healthy_app.clone()
            })
        },
        || true,
    );
    assert_eq!(attempts.get(), 2);
    assert_eq!(retry["status"], "ok");
    assert_eq!(retry["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(retry["items"][0]["title"], "Save As");
    assert_eq!(
        state::with_state(|state| state.deadline.get()),
        original_deadline
    );
    assert_eq!(state::request_timeout(), 0.0);
    assert_eq!(backend.press_count(), presses_before);
    for error in [-25204, -25202, -25211] {
        attempts.set(0);
        reset_lookup(sys::now() + 1.0);
        let bad_app = dict_with(&[("TestAXError", int_value(error))]);
        let failure = menu::menu_discovery_with_retry(
            &backend,
            || {
                attempts.set(attempts.get() + 1);
                Some(bad_app.clone())
            },
            || true,
        );
        let denied = error == -25211;
        assert_eq!(attempts.get(), if denied { 1 } else { 2 });
        assert_eq!(
            failure["status"],
            if denied { "untrusted" } else { "timeout" }
        );
        assert!(failure.get("items").is_none());
        if !denied {
            assert_eq!(failure["ax_error"], error);
            assert_eq!(failure["operation"], "AXMenuBar");
        }
    }
    attempts.set(0);
    reset_lookup(sys::now() + 0.01);
    let retry = menu::menu_discovery_with_retry(
        &backend,
        || {
            attempts.set(attempts.get() + 1);
            Some(failed_app.clone())
        },
        || true,
    );
    assert_eq!(attempts.get(), 1);
    assert_eq!(retry["status"], "timeout");
    attempts.set(0);
    reset_lookup(sys::now() + 1.0);
    let retry = menu::menu_discovery_with_retry(
        &backend,
        || {
            attempts.set(attempts.get() + 1);
            Some(healthy_app.clone())
        },
        || attempts.get() == 0,
    );
    assert_eq!(attempts.get(), 1);
    assert_eq!(retry["status"], "unavailable");
    assert!(retry.get("items").is_none());
    backend.set_require_bound(false);
    reset_lookup(0.0);
}

#[test]
fn editor_project_window_requires_stable_focused_window() {
    let backend = TestBackend::new();
    let save = leaf("Save", "", true);
    reset_lookup(0.0);
    let project_window = dict_with(&[("AXTitle", str_value("project [~/repo] – Foo.java"))]);
    let project_app = dict_with(&[("AXFocusedWindow", project_window.clone())]);
    backend.set_require_bound(true);
    let project_result = super::editor::project_window_for_app(&backend, &project_app);
    assert_eq!(project_result["status"], "ok");
    assert_eq!(project_result["title"], "project [~/repo] – Foo.java");
    state::with_state(|state| state.deadline.set(sys::now() + 0.03));
    assert!(state::ax_value(&backend, &project_window, AxAttribute::Title).is_some());
    assert!(backend.prepared_timeout() <= 0.03);
    state::with_state(|state| state.deadline.set(0.0));
    assert!(state::ax_has_press(&backend, &save));
    assert_eq!(
        menu::press_snapshot(&backend, &save, "Save", None, || true),
        0
    );
    let reads_before_failure = backend.attribute_count();
    let invalid_window = dict_with(&[
        ("TestTimeoutError", int_value(-25202)),
        ("AXTitle", str_value("stale")),
    ]);
    assert!(state::ax_value(&backend, &invalid_window, AxAttribute::Title).is_none());
    assert!(state::with_state(|state| state.incomplete.get()));
    assert_eq!(backend.attribute_count(), reads_before_failure);
    state::with_state(|state| {
        state.incomplete.set(false);
        state.ax_failure.set(0);
    });
    backend.set_require_bound(false);
    backend.reset_window_reads();
    let changing_window = dict_with(&[
        ("AXFocusedWindow", project_window.clone()),
        (
            "TestSecondWindow",
            dict_with(&[("AXTitle", str_value("different [~/other] – Bar.java"))]),
        ),
    ]);
    assert_eq!(
        super::editor::project_window_for_app(&backend, &changing_window)["status"],
        "changed"
    );
    let empty_app = dict_with(&[]);
    assert_eq!(
        super::editor::project_window_for_app(&backend, &empty_app)["status"],
        "no_window"
    );
    let large_title = "x".repeat(8193);
    let large_app = dict_with(&[(
        "AXFocusedWindow",
        dict_with(&[("AXTitle", str_value(&large_title))]),
    )]);
    assert_eq!(
        super::editor::project_window_for_app(&backend, &large_app)["status"],
        "too_large"
    );
    state::with_state(|state| state.deadline.set(sys::now() - 1.0));
    assert_eq!(
        super::editor::project_window_for_app(&backend, &project_app)["status"],
        "timeout"
    );
    reset_lookup(0.0);
    let untrusted_app = dict_with(&[("TestAXError", int_value(-25211))]);
    assert_eq!(
        super::editor::project_window_for_app(&backend, &untrusted_app)["status"],
        "untrusted"
    );
}

#[test]
fn selected_text_capture_is_bounded_and_distinct() {
    let backend = TestBackend::new();
    reset_lookup(0.0);
    let hello = dict_with(&[("AXSelectedText", str_value("hello"))]);
    assert_eq!(capture_selection(&backend, Some(&hello))["text"], "hello");
    let empty = dict_with(&[("AXSelectedText", str_value(""))]);
    assert_eq!(
        capture_selection(&backend, Some(&empty))["status"],
        "no_selection"
    );
    assert_eq!(capture_selection(&backend, None)["status"], "no_selection");
    let unsupported = dict_with(&[("TestAXError", int_value(-25205))]);
    assert_eq!(
        capture_selection(&backend, Some(&unsupported))["status"],
        "unsupported"
    );
    let untrusted = dict_with(&[("TestAXError", int_value(-25211))]);
    assert_eq!(
        capture_selection(&backend, Some(&untrusted))["status"],
        "untrusted"
    );
    let timeout = dict_with(&[("TestAXError", int_value(-25204))]);
    assert_eq!(
        capture_selection(&backend, Some(&timeout))["status"],
        "timeout"
    );
    let non_string = dict_with(&[("AXSelectedText", int_value(42))]);
    assert_eq!(
        capture_selection(&backend, Some(&non_string))["status"],
        "unsupported"
    );
    let untrusted_focus = dict_with(&[("TestAXError", int_value(-25211))]);
    let result = super::selection::selected_text_for_app(
        &backend,
        &untrusted_focus,
        false,
        sys::now() + 1.0,
    );
    assert_eq!(result["status"], "untrusted");
    let focused = dict_with(&[("AXSelectedText", str_value("hello"))]);
    let root = dict_with(&[("AXFocusedUIElement", focused)]);
    let result = super::selection::selected_text_for_app(&backend, &root, false, sys::now() - 1.0);
    assert_eq!(result["status"], "timeout");
    let long_selection = "x".repeat(5000);
    let capped = capture_selection(
        &backend,
        Some(&dict_with(&[(
            "AXSelectedText",
            str_value(&long_selection),
        )])),
    );
    assert_eq!(capped["status"], "ok");
    assert_eq!(capped["text"], long_selection);
    let near_pair = "x".repeat(16380);
    let exact_limit = capture_selection(
        &backend,
        Some(&dict_with(&[(
            "AXSelectedText",
            str_value(&format!("{near_pair}😀")),
        )])),
    );
    assert_eq!(exact_limit["status"], "ok");
    assert_eq!(exact_limit["text"].as_str().map(str::len), Some(16384));
    let surrogate_pair = format!("{near_pair}😀suffix");
    let capped_pair = capture_selection(
        &backend,
        Some(&dict_with(&[(
            "AXSelectedText",
            str_value(&surrogate_pair),
        )])),
    );
    assert_eq!(capped_pair["status"], "too_large");
    assert!(capped_pair.get("text").is_none());
    let oversized = capture_selection(
        &backend,
        Some(&dict_with(&[(
            "AXSelectedText",
            str_value(&"x".repeat(16385)),
        )])),
    );
    assert_eq!(oversized["status"], "too_large");
    assert!(oversized.get("text").is_none());
}

#[test]
fn shortcut_values_render_modifiers_and_virtual_keys() {
    let backend = TestBackend::new();
    reset_lookup(0.0);
    let shortcut = dict_with(&[
        ("AXMenuItemCmdVirtualKey", int_value(123)),
        ("AXMenuItemCmdModifiers", int_value(0)),
    ]);
    let values = menu::menu_attributes(&backend, &shortcut);
    assert_eq!(menu::shortcut_values(&values).as_deref(), Some("⌘←"));
}

#[test]
fn menu_discovery_is_empty_when_untrusted() {
    use crate::macos::MacOsPlatform;
    use crate::{ApplicationHost, MenuHost};
    let platform = MacOsPlatform;
    let trusted = platform.accessibility_trusted(false);
    let Some(app) = platform.frontmost_application().unwrap() else {
        return;
    };
    assert!(app.pid > 0);
    let discovery = platform.discover_menu_actions(&app).unwrap();
    if trusted {
        assert!(
            discovery
                .items()
                .iter()
                .all(|item| !item.title.is_empty() && !item.menu_path.is_empty()),
            "menu leaves must have titles"
        );
    } else {
        assert!(
            matches!(discovery, MenuDiscovery::Untrusted) || discovery.is_empty(),
            "untrusted accessibility must not yield menu actions"
        );
    }
}
