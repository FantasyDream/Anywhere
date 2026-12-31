use super::state::{self, menu_expired};
use super::sys::{self, cf_equal, AxAttribute, AxBackend, AX_ERROR_API_DISABLED};
use objc2::runtime::AnyObject;
use serde_json::{json, Value};

const MAX_TITLE_BYTES: usize = 8192;

pub(super) const SUPPORTED_BUNDLES: [&str; 8] = [
    "com.jetbrains.intellij",
    "com.jetbrains.intellij.ce",
    "com.jetbrains.intellij-EAP",
    "com.microsoft.VSCode",
    "com.microsoft.VSCodeInsiders",
    "com.todesktop.230313mzl4w4u92",
    "com.exafunction.windsurf",
    "com.vscodium",
];

pub(super) fn supports(bundle_id: &str) -> bool {
    SUPPORTED_BUNDLES.contains(&bundle_id)
}

pub(super) fn project_window_for_app<B: AxBackend>(backend: &B, app: &AnyObject) -> Value {
    let window = state::ax_value(backend, app, AxAttribute::FocusedWindow);
    let Some(window) = window else {
        if state::menu_ax_failure() == AX_ERROR_API_DISABLED {
            return json!({"status": "untrusted"});
        }
        return json!({"status": if menu_expired() { "timeout" } else { "no_window" }});
    };
    let title = state::ax_string(backend, &window, AxAttribute::Title);
    let current = state::ax_value(backend, app, AxAttribute::FocusedWindow);
    if state::menu_ax_failure() == AX_ERROR_API_DISABLED {
        return json!({"status": "untrusted"});
    }
    if menu_expired() {
        return json!({"status": "timeout"});
    }
    let same = current
        .as_ref()
        .is_some_and(|current| cf_equal(&window, current));
    if !same {
        return json!({"status": "changed"});
    }
    let Some(title) = title else {
        return json!({"status": "unavailable"});
    };
    if title.length() > MAX_TITLE_BYTES || title.len() > MAX_TITLE_BYTES {
        return json!({"status": "too_large"});
    }
    json!({"status": "ok", "title": title.to_string()})
}

pub(super) fn query<B: AxBackend>(
    backend: &B,
    running: &objc2_app_kit::NSRunningApplication,
) -> Value {
    state::reset_for_traversal(sys::now() + 0.5);
    match sys::create_application_element(running.processIdentifier()) {
        Some(app) => project_window_for_app(backend, &app),
        None => json!({"status": "no_window"}),
    }
}
