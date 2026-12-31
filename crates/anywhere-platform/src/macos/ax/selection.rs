use super::sys::{
    self, is_ax_ui_element, is_cf_string, with_ax_strings, AxBackend, AxError,
    AX_ERROR_API_DISABLED, AX_ERROR_ATTRIBUTE_UNSUPPORTED, AX_ERROR_CANNOT_COMPLETE,
    AX_ERROR_NO_VALUE, AX_ERROR_SUCCESS,
};
use objc2::runtime::AnyObject;
use objc2_foundation::NSString;
use serde_json::{json, Value};

const MAX_SELECTED_TEXT_BYTES: usize = 16 * 1024;

pub(super) fn selected_text_error_status(error: AxError) -> &'static str {
    match error {
        AX_ERROR_ATTRIBUTE_UNSUPPORTED => "unsupported",
        AX_ERROR_NO_VALUE => "no_selection",
        AX_ERROR_API_DISABLED => "untrusted",
        AX_ERROR_CANNOT_COMPLETE => "timeout",
        _ => "unavailable",
    }
}

pub(super) fn selected_text_for_app<B: AxBackend>(
    backend: &B,
    app: &AnyObject,
    configure_timeout: bool,
    deadline: f64,
) -> Value {
    let (focus_error, focused) =
        with_ax_strings(|strings| backend.copy_attribute_value(app, &strings.focused_ui_element));
    let Some(focused) = focused.filter(|_| focus_error == AX_ERROR_SUCCESS) else {
        let error = if focus_error == AX_ERROR_SUCCESS {
            AX_ERROR_NO_VALUE
        } else {
            focus_error
        };
        return json!({"status": selected_text_error_status(error)});
    };
    if sys::now() >= deadline {
        return json!({"status": "timeout"});
    }
    if configure_timeout && is_ax_ui_element(&focused) {
        let _ = backend.set_messaging_timeout(&focused, 0.15);
    }
    let (selection_error, selected) =
        with_ax_strings(|strings| backend.copy_attribute_value(&focused, &strings.selected_text));
    drop(focused);
    let Some(selected) = selected.filter(|_| selection_error == AX_ERROR_SUCCESS) else {
        let error = if selection_error == AX_ERROR_SUCCESS {
            AX_ERROR_NO_VALUE
        } else {
            selection_error
        };
        return json!({"status": selected_text_error_status(error)});
    };
    if sys::now() >= deadline {
        return json!({"status": "timeout"});
    }
    if !is_cf_string(&selected) {
        return json!({"status": "unsupported"});
    }
    let Ok(value) = selected.downcast::<NSString>() else {
        return json!({"status": "unsupported"});
    };
    if value.length() > MAX_SELECTED_TEXT_BYTES || value.len() > MAX_SELECTED_TEXT_BYTES {
        return json!({"status": "too_large"});
    }
    if value.length() > 0 {
        json!({"status": "ok", "text": value.to_string()})
    } else {
        json!({"status": "no_selection"})
    }
}
