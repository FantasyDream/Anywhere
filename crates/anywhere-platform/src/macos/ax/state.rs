use super::sys::{
    self, with_ax_strings, AxAttribute, AxBackend, AxError, AX_ERROR_API_DISABLED,
    AX_ERROR_CANNOT_COMPLETE, AX_ERROR_INVALID_UI_ELEMENT, AX_ERROR_SUCCESS,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSNumber, NSString};
use std::cell::Cell;
use std::thread_local;

pub(super) struct AxState {
    pub(super) deadline: Cell<f64>,
    pub(super) incomplete: Cell<bool>,
    pub(super) visited: Cell<usize>,
    pub(super) ax_failure: Cell<AxError>,
    pub(super) request_timeout: Cell<f64>,
    pub(super) failure_operation: Cell<Option<&'static str>>,
}

impl AxState {
    fn new() -> Self {
        Self {
            deadline: Cell::new(0.0),
            incomplete: Cell::new(false),
            visited: Cell::new(0),
            ax_failure: Cell::new(AX_ERROR_SUCCESS),
            request_timeout: Cell::new(0.0),
            failure_operation: Cell::new(None),
        }
    }
}

thread_local! {
    static STATE: AxState = AxState::new();
}

pub(super) fn with_state<R>(f: impl FnOnce(&AxState) -> R) -> R {
    STATE.with(f)
}

pub(super) fn reset_for_traversal(deadline: f64) {
    with_state(|state| {
        state.deadline.set(deadline);
        state.incomplete.set(false);
        state.visited.set(0);
        state.ax_failure.set(AX_ERROR_SUCCESS);
        state.failure_operation.set(None);
    });
}

pub(super) fn menu_ax_failure() -> AxError {
    with_state(|state| state.ax_failure.get())
}

#[cfg(test)]
pub(super) fn request_timeout() -> f64 {
    with_state(|state| state.request_timeout.get())
}

pub(super) fn menu_ax_status(error: AxError, fallback: i32) -> i32 {
    if error == AX_ERROR_API_DISABLED {
        7
    } else if error == AX_ERROR_CANNOT_COMPLETE {
        9
    } else {
        fallback
    }
}

pub(super) fn note_ax_error(error: AxError) {
    with_state(|state| {
        if error == AX_ERROR_API_DISABLED {
            state.ax_failure.set(error);
            state.incomplete.set(true);
        } else if error == AX_ERROR_CANNOT_COMPLETE || error == AX_ERROR_INVALID_UI_ELEMENT {
            if state.ax_failure.get() != AX_ERROR_API_DISABLED {
                state.ax_failure.set(error);
            }
            state.incomplete.set(true);
        }
    });
}

pub(super) fn note_operation(error: AxError, operation: &'static str) {
    if error != AX_ERROR_API_DISABLED
        && error != AX_ERROR_CANNOT_COMPLETE
        && error != AX_ERROR_INVALID_UI_ELEMENT
    {
        return;
    }
    with_state(|state| state.failure_operation.set(Some(operation)));
}

pub(super) fn interrupted_status() -> i32 {
    if menu_ax_failure() == AX_ERROR_API_DISABLED {
        7
    } else {
        9
    }
}

pub(super) fn menu_expired() -> bool {
    with_state(|state| {
        let deadline = state.deadline.get();
        if deadline > 0.0 && sys::now() >= deadline {
            state.incomplete.set(true);
        }
        state.incomplete.get()
    })
}

pub(super) fn ax_prepare<B: AxBackend>(backend: &B, element: &AnyObject) -> bool {
    if menu_expired() {
        return false;
    }
    let remaining = with_state(|state| {
        let deadline = state.deadline.get();
        if deadline > 0.0 {
            deadline - sys::now()
        } else {
            0.1
        }
    });
    let per_request = with_state(|state| {
        let timeout = state.request_timeout.get();
        if timeout > 0.0 {
            timeout
        } else {
            0.1
        }
    });
    if remaining <= 0.0 {
        with_state(|state| state.incomplete.set(true));
        return false;
    }
    let timeout = remaining.min(per_request) as f32;
    let error = backend.set_messaging_timeout(element, timeout);
    if error != AX_ERROR_SUCCESS {
        note_ax_error(error);
        note_operation(error, "AXMessagingTimeout");
        with_state(|state| state.incomplete.set(true));
        return false;
    }
    true
}

pub(super) fn ax_value<B: AxBackend>(
    backend: &B,
    element: &AnyObject,
    attribute: AxAttribute,
) -> Option<Retained<AnyObject>> {
    if !ax_prepare(backend, element) {
        return None;
    }
    let (error, value) = with_ax_strings(|strings| {
        backend.copy_attribute_value(element, attribute.cf_string(strings))
    });
    note_ax_error(error);
    note_operation(error, attribute.name());
    if error != AX_ERROR_SUCCESS || value.is_none() || menu_expired() {
        return None;
    }
    value
}

pub(super) fn ax_string<B: AxBackend>(
    backend: &B,
    element: &AnyObject,
    attribute: AxAttribute,
) -> Option<Retained<NSString>> {
    ax_value(backend, element, attribute).and_then(|value| value.downcast::<NSString>().ok())
}

pub(super) fn ax_bool<B: AxBackend>(
    backend: &B,
    element: &AnyObject,
    attribute: AxAttribute,
    fallback: bool,
) -> bool {
    ax_value(backend, element, attribute)
        .and_then(|value| {
            value
                .downcast::<NSNumber>()
                .ok()
                .map(|value| value.as_bool())
        })
        .unwrap_or(fallback)
}

pub(super) fn ax_has_press<B: AxBackend>(backend: &B, element: &AnyObject) -> bool {
    if !ax_prepare(backend, element) {
        return false;
    }
    let (error, names) = backend.copy_action_names(element);
    note_ax_error(error);
    note_operation(error, "AXActionNames");
    if error != AX_ERROR_SUCCESS || names.is_none() || menu_expired() {
        return false;
    }
    let Some(names) = names else {
        return false;
    };
    let Some(array) = names.downcast_ref::<NSArray<AnyObject>>() else {
        return false;
    };
    array.iter().any(|name| {
        name.downcast_ref::<NSString>()
            .is_some_and(|name| name.to_string() == "AXPress")
    })
}

pub(super) fn press_action<B: AxBackend>(backend: &B, element: &AnyObject) -> AxError {
    with_ax_strings(|strings| backend.perform_action(element, &strings.press_action))
}
