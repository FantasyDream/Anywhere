use super::state::{
    self, interrupted_status, menu_ax_failure, menu_ax_status, menu_expired, note_ax_error,
    note_operation, with_state,
};
use super::sys::{
    self, array_from_any, ax_value_error, is_null_value, number_from_any, string_from_any,
    with_ax_strings, AxAttribute, AxBackend, AX_ERROR_API_DISABLED, AX_ERROR_CANNOT_COMPLETE,
    AX_ERROR_INVALID_UI_ELEMENT, AX_ERROR_SUCCESS,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::Message;
use objc2_foundation::NSString;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const MAX_MENU_ITEMS: usize = 2000;
const MAX_VISITED: usize = 20000;
const MAX_DEPTH: usize = 16;
const MAX_PATH: usize = 12;

#[derive(Default)]
pub(super) struct MenuAttributes {
    pub(super) role: Option<Retained<NSString>>,
    pub(super) title: Option<Retained<NSString>>,
    pub(super) identifier: Option<Retained<NSString>>,
    pub(super) enabled: Option<bool>,
    pub(super) children: Option<Vec<Retained<AnyObject>>>,
    pub(super) cmd_char: Option<Retained<NSString>>,
    pub(super) cmd_virtual_key: Option<i64>,
    pub(super) cmd_modifiers: Option<usize>,
}

pub(super) fn menu_attributes<B: AxBackend>(backend: &B, element: &AnyObject) -> MenuAttributes {
    if !state::ax_prepare(backend, element) {
        return MenuAttributes::default();
    }
    let (error, raw) = with_ax_strings(|strings| {
        let attributes = AxAttribute::MULTIPLE.map(|attribute| attribute.cf_string(strings));
        backend.copy_multiple_attribute_values(element, &attributes)
    });
    note_ax_error(error);
    note_operation(error, "AXMultipleAttributes");
    if error != AX_ERROR_SUCCESS || raw.is_none() || menu_expired() {
        return MenuAttributes::default();
    }
    let Some(raw) = raw else {
        return MenuAttributes::default();
    };
    let Some(values) = array_from_any(&raw) else {
        return MenuAttributes::default();
    };
    let names = AxAttribute::MULTIPLE;
    let mut result = MenuAttributes::default();
    let count = names.len().min(values.count());
    for (index, attribute) in names.iter().take(count).enumerate() {
        let value = values.objectAtIndex(index);
        if let Some(attribute_error) = ax_value_error(&value) {
            let structural = matches!(attribute, AxAttribute::Role | AxAttribute::Children);
            if attribute_error == AX_ERROR_API_DISABLED || structural {
                note_ax_error(attribute_error);
                note_operation(attribute_error, attribute.name());
            }
        } else if !is_null_value(&value) {
            match attribute {
                AxAttribute::Role => result.role = string_from_any(&value),
                AxAttribute::Title => result.title = string_from_any(&value),
                AxAttribute::Identifier => result.identifier = string_from_any(&value),
                AxAttribute::Enabled => {
                    result.enabled = number_from_any(&value).map(|number| number.as_bool());
                }
                AxAttribute::Children => {
                    result.children = array_from_any(&value)
                        .map(|array| array.iter().map(|item| item.retain()).collect());
                }
                AxAttribute::CmdChar => result.cmd_char = string_from_any(&value),
                AxAttribute::CmdVirtualKey => {
                    result.cmd_virtual_key = number_from_any(&value).map(|number| number.as_i64());
                }
                AxAttribute::CmdModifiers => {
                    result.cmd_modifiers = number_from_any(&value).map(|number| number.as_usize());
                }
                AxAttribute::MenuBar | AxAttribute::FocusedWindow => {}
            }
        }
    }
    result
}

struct MenuEntry {
    element: Retained<AnyObject>,
    role: String,
    title: String,
    identifier: String,
    attributes: MenuAttributes,
}

fn menu_entries<B: AxBackend>(
    backend: &B,
    raw: Option<&[Retained<AnyObject>]>,
    depth: usize,
) -> Vec<MenuEntry> {
    if depth > MAX_DEPTH {
        with_state(|state| state.incomplete.set(true));
        return Vec::new();
    }
    let visited = with_state(|state| {
        let visited = state.visited.get() + 1;
        state.visited.set(visited);
        visited
    });
    if visited > MAX_VISITED || menu_expired() {
        with_state(|state| state.incomplete.set(true));
        return Vec::new();
    }
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for child in raw {
        let values = menu_attributes(backend, child);
        let role = values.role.as_ref().map(|role| role.to_string());
        if role.as_deref() == Some("AXMenu") || role.as_deref() == Some("AXMenuBar") {
            entries.extend(menu_entries(backend, values.children.as_deref(), depth + 1));
        } else if role.as_deref() == Some("AXMenuItem") || role.as_deref() == Some("AXMenuBarItem")
        {
            let title = values
                .title
                .as_ref()
                .map(|title| title.to_string())
                .unwrap_or_default();
            let identifier = values
                .identifier
                .as_ref()
                .map(|identifier| identifier.to_string())
                .unwrap_or_default();
            entries.push(MenuEntry {
                element: child.retain(),
                role: role.unwrap_or_default(),
                title,
                identifier,
                attributes: values,
            });
        }
        if menu_expired() {
            break;
        }
    }
    entries
}

fn virtual_key_symbol(key: i64) -> Option<&'static str> {
    Some(match key {
        36 => "↩",
        48 => "⇥",
        49 => "Space",
        51 => "⌫",
        53 => "⎋",
        115 => "↖",
        119 => "↘",
        116 => "⇞",
        121 => "⇟",
        117 => "⌦",
        123 => "←",
        124 => "→",
        125 => "↓",
        126 => "↑",
        122 => "F1",
        120 => "F2",
        99 => "F3",
        118 => "F4",
        96 => "F5",
        97 => "F6",
        98 => "F7",
        100 => "F8",
        101 => "F9",
        109 => "F10",
        103 => "F11",
        111 => "F12",
        _ => return None,
    })
}

pub(super) fn shortcut_values(values: &MenuAttributes) -> Option<String> {
    let mut cmd = values
        .cmd_char
        .as_ref()
        .filter(|value| !value.is_empty())
        .cloned();
    if cmd.as_ref().is_none() {
        cmd = values
            .cmd_virtual_key
            .and_then(virtual_key_symbol)
            .map(NSString::from_str);
    }
    let cmd = cmd.filter(|value| !value.is_empty())?;
    let modifiers = values.cmd_modifiers.unwrap_or(0);
    let no_command = modifiers & (1usize << 3) != 0;
    let shift = modifiers & (1usize << 0) != 0;
    let option = modifiers & (1usize << 1) != 0;
    let control = modifiers & (1usize << 2) != 0;
    let mut output = String::new();
    if control {
        output.push('⌃');
    }
    if option {
        output.push('⌥');
    }
    if shift {
        output.push('⇧');
    }
    if !no_command {
        output.push('⌘');
    }
    output.push_str(&cmd.uppercaseString().to_string());
    Some(output)
}

fn menu_children<B: AxBackend>(backend: &B, element: &AnyObject) -> Vec<MenuEntry> {
    let children = state::ax_value(backend, element, AxAttribute::Children);
    let arr = children
        .as_ref()
        .and_then(|value| array_from_any(value))
        .map(|array| array.iter().map(|item| item.retain()).collect::<Vec<_>>());
    menu_entries(backend, arr.as_deref(), 0)
}

fn unique_entry<'a>(
    entries: &'a [MenuEntry],
    title: &str,
    identifier: Option<&str>,
) -> Option<&'a MenuEntry> {
    let mut found = None;
    for entry in entries {
        let identifier_matches = match identifier {
            None | Some("") => true,
            Some(id) => entry.identifier == id,
        };
        let matches = entry.title == title && identifier_matches;
        if matches {
            if found.is_some() {
                return None;
            }
            found = Some(entry);
        }
    }
    found
}

fn is_apple_menu_title(title: &str) -> bool {
    if title.is_empty() || title == "" {
        return true;
    }
    let folded = title.to_lowercase();
    matches!(folded.as_str(), "apple" | "苹果" | "蘋果")
}

fn is_separator_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() || matches!(trimmed, "-" | "–" | "—") {
        return true;
    }
    trimmed
        .chars()
        .all(|character| matches!(character, '-' | '–' | '—'))
}

fn collect_entries<B: AxBackend>(
    backend: &B,
    children: &[MenuEntry],
    path: &[String],
    identifiers: &[Option<String>],
    out: &mut Vec<Value>,
    parent_enabled: bool,
) {
    if path.len() >= MAX_PATH {
        with_state(|state| state.incomplete.set(true));
        return;
    }
    if menu_expired() {
        return;
    }
    let mut pairs: HashMap<(&str, &str), usize> = HashMap::new();
    let mut titles: HashMap<&str, usize> = HashMap::new();
    for entry in children {
        *pairs
            .entry((entry.title.as_str(), entry.identifier.as_str()))
            .or_default() += 1;
        *titles.entry(entry.title.as_str()).or_default() += 1;
    }
    for entry in children {
        let visited = with_state(|state| {
            let visited = state.visited.get() + 1;
            state.visited.set(visited);
            visited
        });
        if visited > MAX_VISITED || out.len() >= MAX_MENU_ITEMS || menu_expired() {
            with_state(|state| state.incomplete.set(true));
            return;
        }
        let child = &entry.element;
        let role = entry.role.as_str();
        let title = entry.title.as_str();
        if path.is_empty() && is_apple_menu_title(title) {
            continue;
        }
        if is_separator_title(title) {
            continue;
        }
        let identifier = entry.identifier.as_str();
        let unique = if !identifier.is_empty() {
            pairs.get(&(title, identifier)).copied().unwrap_or(0)
        } else {
            titles.get(title).copied().unwrap_or(0)
        };
        if unique != 1 {
            continue;
        }
        let mut next_path = path.to_vec();
        next_path.push(title.to_owned());
        let mut next_identifiers = identifiers.to_vec();
        next_identifiers.push((!identifier.is_empty()).then(|| identifier.to_owned()));
        let values = &entry.attributes;
        let descendants = menu_entries(backend, values.children.as_deref(), 0);
        let enabled = parent_enabled
            && match values.enabled {
                Some(enabled) => enabled,
                None => !descendants.is_empty(),
            };
        if !descendants.is_empty() {
            collect_entries(
                backend,
                &descendants,
                &next_path,
                &next_identifiers,
                out,
                enabled,
            );
            continue;
        }
        if role != "AXMenuItem" || !state::ax_has_press(backend, child) {
            continue;
        }
        let mut item = json!({
            "title": title,
            "menu_path": next_path,
            "identifiers": next_identifiers,
            "enabled": enabled,
        });
        if let Some(shortcut) = shortcut_values(values) {
            item["shortcut"] = Value::String(shortcut);
        }
        out.push(item);
    }
}

pub(super) fn collect_items<B: AxBackend>(
    backend: &B,
    element: &AnyObject,
    path: &[String],
    identifiers: &[Option<String>],
    out: &mut Vec<Value>,
    parent_enabled: bool,
) {
    let children = menu_children(backend, element);
    collect_entries(backend, &children, path, identifiers, out, parent_enabled);
}

pub(super) fn locate<B: AxBackend>(
    backend: &B,
    root: &AnyObject,
    titles: &[String],
    identifiers: &[Option<String>],
    status: &mut i32,
) -> Option<Retained<AnyObject>> {
    *status = 6;
    if titles.is_empty() || titles.len() != identifiers.len() {
        return None;
    }
    let mut current = root.retain();
    for depth in 0..titles.len() {
        let title = &titles[depth];
        let identifier = identifiers[depth].as_deref();
        let children = menu_children(backend, &current);
        let entry = unique_entry(&children, title, identifier);
        let expected_identifier = identifier.unwrap_or("");
        let snapshot_matches = entry
            .is_some_and(|entry| entry.title == *title && entry.identifier == expected_identifier);
        if !snapshot_matches || menu_expired() {
            *status = if menu_expired() {
                interrupted_status()
            } else {
                3
            };
            return None;
        }
        let entry = entry?;
        let next = entry.element.retain();
        if depth + 1 < titles.len() && !state::ax_bool(backend, &next, AxAttribute::Enabled, true) {
            *status = if menu_expired() {
                interrupted_status()
            } else {
                4
            };
            return None;
        }
        current = next;
    }
    if menu_expired() {
        *status = interrupted_status();
        return None;
    }
    *status = 0;
    Some(current)
}

pub(super) fn press_snapshot<B: AxBackend>(
    backend: &B,
    item: &AnyObject,
    title: &str,
    identifier: Option<&str>,
    target_still_current: impl FnOnce() -> bool,
) -> i32 {
    let enabled = state::ax_bool(backend, item, AxAttribute::Enabled, false);
    if menu_expired() {
        return interrupted_status();
    }
    if !enabled {
        return 4;
    }
    let expected_identifier = identifier.unwrap_or("");
    let current_title = state::ax_string(backend, item, AxAttribute::Title)
        .map(|value| value.to_string())
        .unwrap_or_default();
    let current_identifier = state::ax_string(backend, item, AxAttribute::Identifier)
        .map(|value| value.to_string())
        .unwrap_or_default();
    if menu_expired() {
        return interrupted_status();
    }
    if current_title != title || current_identifier != expected_identifier {
        return 3;
    }
    if !target_still_current() {
        return 1;
    }
    if !state::ax_prepare(backend, item) {
        return interrupted_status();
    }
    let press = state::press_action(backend, item);
    if press == AX_ERROR_SUCCESS {
        0
    } else {
        menu_ax_status(
            press,
            if press == AX_ERROR_INVALID_UI_ELEMENT {
                3
            } else {
                5
            },
        )
    }
}

fn menu_discovery_attempt<B: AxBackend>(backend: &B, app: &AnyObject) -> Value {
    let menu_bar = state::ax_value(backend, app, AxAttribute::MenuBar);
    if menu_bar.is_none() {
        if menu_ax_failure() == AX_ERROR_API_DISABLED {
            return json!({"status": "untrusted"});
        }
        if !menu_expired() {
            return json!({"status": "unavailable"});
        }
    } else if let Some(menu_bar) = menu_bar {
        let mut items = Vec::new();
        collect_items(backend, &menu_bar, &[], &[], &mut items, true);
        if menu_ax_failure() == AX_ERROR_API_DISABLED {
            return json!({"status": "untrusted"});
        }
        if !menu_expired() {
            return json!({"status": "ok", "items": items});
        }
    }
    with_state(|state| {
        json!({
            "status": "timeout",
            "ax_error": state.ax_failure.get(),
            "operation": state.failure_operation.get().unwrap_or(""),
            "deadline_reached": sys::now() >= state.deadline.get(),
        })
    })
}

pub(super) fn menu_discovery_with_retry<B: AxBackend>(
    backend: &B,
    mut create: impl FnMut() -> Option<Retained<AnyObject>>,
    mut current: impl FnMut() -> bool,
) -> Value {
    let previous_timeout = with_state(|state| state.request_timeout.get());
    let mut result = json!({"status": "unavailable"});
    for attempt in 0..2 {
        if !current() {
            result = json!({"status": "unavailable"});
            break;
        }
        let deadline = with_state(|state| state.deadline.get());
        if sys::now() >= deadline {
            break;
        }
        with_state(|state| {
            state.incomplete.set(false);
            state.visited.set(0);
            state.ax_failure.set(AX_ERROR_SUCCESS);
            state.failure_operation.set(None);
            state
                .request_timeout
                .set(if attempt == 0 { 0.1 } else { 0.25 });
        });
        let app = match create() {
            Some(app) => app,
            None => break,
        };
        result = menu_discovery_attempt(backend, &app);
        drop(app);
        if !current() {
            result = json!({"status": "unavailable"});
            break;
        }
        let transient = menu_ax_failure() == AX_ERROR_CANNOT_COMPLETE
            || menu_ax_failure() == AX_ERROR_INVALID_UI_ELEMENT;
        let timed_out = result.get("status").and_then(Value::as_str) == Some("timeout");
        let deadline = with_state(|state| state.deadline.get());
        if !timed_out || !transient || sys::now() + 0.05 >= deadline || attempt == 1 {
            break;
        }
        std::thread::sleep(Duration::from_micros(20_000));
    }
    with_state(|state| state.request_timeout.set(previous_timeout));
    result
}

pub(super) fn perform_action_status<B: AxBackend>(
    backend: &B,
    locator: &crate::MenuLocator,
    running: &objc2_app_kit::NSRunningApplication,
    target_still_current: impl FnOnce() -> bool,
) -> i32 {
    state::reset_for_traversal(sys::now() + 3.0);
    let app = match sys::create_application_element(running.processIdentifier()) {
        Some(app) => app,
        None => {
            return if menu_expired() {
                interrupted_status()
            } else {
                2
            }
        }
    };
    let menu_bar = state::ax_value(backend, &app, AxAttribute::MenuBar);
    drop(app);
    let Some(menu_bar) = menu_bar else {
        return if menu_expired() {
            interrupted_status()
        } else {
            2
        };
    };
    let mut locate_status = 3;
    let item = locate(
        backend,
        &menu_bar,
        &locator.titles,
        &locator.identifiers,
        &mut locate_status,
    );
    let Some(item) = item else {
        return locate_status;
    };
    let title = locator.titles.last().map(String::as_str).unwrap_or("");
    let identifier = locator
        .identifiers
        .last()
        .and_then(|value| value.as_deref());
    press_snapshot(backend, &item, title, identifier, target_still_current)
}
