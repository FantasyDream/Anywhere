mod ax;
mod capture;
mod system;
mod vision;

use std::fmt;

use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use serde::Deserialize;
use serde_json::{json, Value};

use ax::Element;

pub struct Blocked {
    message: String,
}

impl Blocked {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Debug for Blocked {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("Blocked")
            .field(&self.message)
            .finish()
    }
}

impl fmt::Display for Blocked {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Blocked {}

#[derive(Debug, Deserialize)]
pub struct Request {
    pub command: String,
    pub pid: Option<i32>,
    pub executable: Option<String>,
    pub labels: Option<Vec<String>>,
    pub identifier: Option<String>,
    pub expected: Option<String>,
    pub key: Option<u16>,
    pub modifiers: Option<u64>,
    pub button: Option<String>,
    pub count: Option<isize>,
    pub role: Option<String>,
    pub index: Option<isize>,
    pub delta: Option<i32>,
}

fn empty_object() -> Value {
    json!({})
}

fn control(
    window: &Element,
    identifier: Option<&str>,
    labels: &[String],
    roles: &[&str],
    index: Option<isize>,
) -> Result<Option<Element>, Blocked> {
    if let Some(identifier) = identifier {
        let by_id = ax::find(window, 12, 4000, |node| {
            Ok(ax::string_attribute(node, "AXIdentifier")?.as_deref() == Some(identifier))
        })?;
        if by_id.len() > 1 {
            return Err(Blocked::new("The target AX identifier is ambiguous"));
        }
        if let Some(node) = by_id.into_iter().next() {
            return Ok(Some(node));
        }
        if identifier != "launcher-search-input" {
            return Ok(None);
        }
        let fields = ax::find(window, 12, 4000, |node| ax::role_is(node, "AXTextField"))?;
        if fields.len() > 1 {
            return Err(Blocked::new(
                "The launcher search AX text field is ambiguous",
            ));
        }
        return Ok(fields.into_iter().next());
    }
    let matches = ax::find(window, 12, 4000, |node| {
        let Some(role) = ax::string_attribute(node, "AXRole")? else {
            return Ok(false);
        };
        if !roles.contains(&role.as_str()) {
            return Ok(false);
        }
        if labels.is_empty() {
            return Ok(true);
        }
        for name in ["AXTitle", "AXDescription", "AXPlaceholderValue"] {
            if let Some(label) = ax::string_attribute(node, name)? {
                if labels.contains(&label) {
                    return Ok(true);
                }
            }
        }
        if role == "AXStaticText" {
            if let Some(value) = ax::value_string(node) {
                if labels.contains(&value) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })?;
    if let Some(index) = index {
        return Ok(if index >= 0 && (index as usize) < matches.len() {
            Some(matches[index as usize].clone())
        } else {
            None
        });
    }
    if matches.len() == 1 {
        return Ok(matches.into_iter().next());
    }
    if matches.is_empty() {
        return Ok(None);
    }
    Err(Blocked::new(format!(
        "The requested AX control is ambiguous ({} matches)",
        matches.len()
    )))
}

fn input_field(window: &Element, identifier: &str) -> Result<Option<Element>, Blocked> {
    control(window, Some(identifier), &[], &[], None)
}

fn matches_labeled_role(
    node: &Element,
    role: &str,
    labels: &[String],
    include_placeholder: bool,
) -> Result<bool, Blocked> {
    if !ax::role_is(node, role)? {
        return Ok(false);
    }
    let mut names = vec!["AXTitle", "AXDescription"];
    if include_placeholder {
        names.push("AXPlaceholderValue");
    }
    for name in names {
        if let Some(label) = ax::string_attribute(node, name)? {
            if labels.contains(&label) {
                return Ok(true);
            }
        }
    }
    if role == "AXStaticText" {
        if let Some(value) = ax::value_string(node) {
            if labels.contains(&value) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn contains_point(rect: CGRect, point: CGPoint) -> bool {
    let rect = rect.standardize();
    let max = rect.max();
    point.x >= rect.origin.x && point.x < max.x && point.y >= rect.origin.y && point.y < max.y
}

fn inset(rect: CGRect, dx: f64, dy: f64) -> CGRect {
    let rect = rect.standardize();
    CGRect::new(
        CGPoint::new(rect.origin.x + dx, rect.origin.y + dy),
        CGSize::new(rect.size.width - 2.0 * dx, rect.size.height - 2.0 * dy),
    )
}

fn status_bar_items(bar: &Element, depth: usize, role: &str) -> Result<Vec<Element>, Blocked> {
    ax::find(bar, depth, 4000, |node| ax::role_is(node, role))
}

pub fn execute(request: &Request) -> Result<Value, Blocked> {
    match request.command.as_str() {
        "doctor" => {
            let applications = system::running_anywhere();
            return Ok(json!({
                "interactive": system::session_ready(),
                "accessibility": ax::is_process_trusted(),
                "screen_capture": capture::screen_capture_allowed(),
                "post_events": system::post_events_allowed(),
                "ascii_layout": system::ascii_layout(),
                "existing_pids": applications
                    .iter()
                    .map(|application| application.processIdentifier())
                    .collect::<Vec<_>>(),
            }));
        }
        "calibrate" => {
            let image = vision::calibration_image().ok_or_else(|| {
                Blocked::new("Vision did not correctly match the synthetic calibration image")
            })?;
            if !vision::recognizes("qaocr", &image)? || vision::recognizes("qaocrx", &image)? {
                return Err(Blocked::new(
                    "Vision did not correctly match the synthetic calibration image",
                ));
            }
            return Ok(empty_object());
        }
        "running" => {
            let applications = system::running_anywhere();
            let pids = applications
                .iter()
                .map(|application| application.processIdentifier())
                .collect::<Vec<_>>();
            let target_pids = applications
                .iter()
                .filter(|application| system::executable_is_target(application, request))
                .map(|application| application.processIdentifier())
                .collect::<Vec<_>>();
            return Ok(json!({"pids": pids, "target_pids": target_pids}));
        }
        "terminate" => {
            let application = system::app_for(request)?;
            return Ok(json!({"requested": application.terminate()}));
        }
        "activate" => {
            let application = system::app_for(request)?;
            return Ok(json!({"activated": system::activate_application(&application)}));
        }
        _ => {}
    }

    if !system::session_ready() || !ax::is_process_trusted() {
        return Err(Blocked::new(
            "The interactive desktop or AX authorization has become unavailable",
        ));
    }

    match request.command.as_str() {
        "open-status" => {
            let app = system::app_ax(request)?;
            let bar = system::menu_bar(&app)?;
            let items = status_bar_items(&bar, 2, "AXMenuBarItem")?;
            if items.len() != 1 {
                return Err(Blocked::new(
                    "The Anywhere status item could not be uniquely located",
                ));
            }
            ax::press(&items[0])?;
        }
        "cancel-status" => {
            let app = system::app_ax(request)?;
            let bar = system::menu_bar(&app)?;
            let menus = status_bar_items(&bar, 3, "AXMenu")?;
            if menus.len() == 1 {
                ax::cancel_menu(&menus[0]);
            }
        }
        "pick-status" => {
            let app = system::app_ax(request)?;
            let bar = system::menu_bar(&app)?;
            let labels = request.labels.clone().unwrap_or_default();
            let items = ax::find(&bar, 4, 4000, |node| {
                if !ax::role_is(node, "AXMenuItem")? {
                    return Ok(false);
                }
                let Some(title) = ax::string_attribute(node, "AXTitle")? else {
                    return Ok(false);
                };
                Ok(labels
                    .iter()
                    .any(|label| title == *label || title.starts_with(&format!("{label}  "))))
            })?;
            if items.len() > 1 {
                return Err(Blocked::new("The requested status menu item is ambiguous"));
            }
            let Some(item) = items.first() else {
                return Ok(json!({"pressed": false}));
            };
            ax::press(item)?;
            return Ok(json!({"pressed": true}));
        }
        "click-button" | "click-control" => {
            let Some(window) = system::focused_window(request)? else {
                return Ok(json!({"clicked": false}));
            };
            let labels = request.labels.clone().unwrap_or_default();
            let role = request.role.as_deref().unwrap_or("AXButton");
            let matches = ax::find(&window, 12, 4000, |node| {
                if !ax::role_is(node, role)? {
                    return Ok(false);
                }
                for name in ["AXTitle", "AXDescription"] {
                    if let Some(label) = ax::string_attribute(node, name)? {
                        if labels.contains(&label) {
                            return Ok(true);
                        }
                    }
                }
                if role == "AXStaticText" {
                    if let Some(value) = ax::value_string(node) {
                        if labels.contains(&value) {
                            return Ok(true);
                        }
                    }
                }
                Ok(false)
            })?;
            let selected = if let Some(index) = request.index {
                if index >= 0 && (index as usize) < matches.len() {
                    Some(matches[index as usize].clone())
                } else if matches.len() == 1 {
                    matches.first().cloned()
                } else {
                    None
                }
            } else if matches.len() == 1 {
                matches.first().cloned()
            } else {
                None
            };
            let Some(button) = selected else {
                return Err(Blocked::new(
                    "The requested AX button is ambiguous or has no bounds",
                ));
            };
            let frame = ax::bounds(&button)?.ok_or_else(|| {
                Blocked::new("The requested AX button is ambiguous or has no bounds")
            })?;
            system::click(
                frame.mid(),
                request.button.as_deref() == Some("right"),
                request.count.unwrap_or(1),
            )?;
            return Ok(json!({"clicked": true}));
        }
        "settings-category" => {
            let Some(window) = system::focused_window(request)? else {
                return Ok(json!({"found": false, "selected": false}));
            };
            let labels = request.labels.clone().unwrap_or_default();
            let matches = match ax::find(&window, 12, 4000, |node| {
                matches_labeled_role(node, "AXButton", &labels, false)
            }) {
                Ok(matches) => matches,
                Err(_) => return Ok(json!({"found": false, "selected": false})),
            };
            if matches.len() > 1 {
                return Err(Blocked::new("The settings category AX label is ambiguous"));
            }
            let Some(category) = matches.first() else {
                return Ok(json!({"found": false, "selected": false}));
            };
            let selected = ax::bool_attribute(category, "AXSelected")?;
            if request.expected.as_deref() == Some("press") {
                ax::press(category)?;
            }
            return Ok(json!({
                "found": true,
                "selected": selected == Some(true),
                "readable": selected.is_some(),
            }));
        }
        "has-control" => {
            let (Some(window), Some(labels)) =
                (system::focused_window(request)?, request.labels.as_deref())
            else {
                return Ok(json!({"present": false, "count": 0}));
            };
            let roles = [
                "AXButton",
                "AXCheckBox",
                "AXRadioButton",
                "AXPopUpButton",
                "AXTextField",
            ];
            let matches = match ax::find(&window, 12, 4000, |node| {
                let Some(role) = ax::string_attribute(node, "AXRole")? else {
                    return Ok(false);
                };
                if !roles.contains(&role.as_str()) {
                    return Ok(false);
                }
                for name in ["AXTitle", "AXDescription"] {
                    if let Some(label) = ax::string_attribute(node, name)? {
                        if labels.contains(&label) {
                            return Ok(true);
                        }
                    }
                }
                Ok(false)
            }) {
                Ok(matches) => matches,
                Err(_) => return Ok(json!({"present": false, "count": 0})),
            };
            return Ok(json!({"present": !matches.is_empty(), "count": matches.len()}));
        }
        "has-text" => {
            let expected = request.expected.as_deref().unwrap_or_default();
            if expected.is_empty() {
                return Ok(json!({"present": false, "count": 0}));
            }
            let Some(window) = system::focused_window(request)? else {
                return Ok(json!({"present": false, "count": 0}));
            };
            let matches = match ax::find(&window, 12, 4000, |node| {
                for name in [
                    "AXValue",
                    "AXTitle",
                    "AXDescription",
                    "AXHelp",
                    "AXPlaceholderValue",
                ] {
                    if let Some(text) = ax::string_attribute(node, name)? {
                        if text.contains(expected) {
                            return Ok(true);
                        }
                    }
                }
                Ok(false)
            }) {
                Ok(matches) => matches,
                Err(_) => return Ok(json!({"present": false, "count": 0})),
            };
            return Ok(json!({"present": !matches.is_empty(), "count": matches.len()}));
        }
        "press-control" => {
            let Some(window) = system::focused_window(request)? else {
                return Ok(json!({"found": false, "pressed": false}));
            };
            let roles = match request.role.as_deref() {
                Some(role) => vec![role],
                None => vec!["AXButton", "AXCheckBox", "AXRadioButton", "AXPopUpButton"],
            };
            let labels = request.labels.clone().unwrap_or_default();
            let Some(node) = control(
                &window,
                request.identifier.as_deref(),
                &labels,
                &roles,
                request.index,
            )?
            else {
                return Ok(json!({"found": false, "pressed": false}));
            };
            ax::press(&node)?;
            return Ok(json!({"found": true, "pressed": true}));
        }
        "reveal-control" => {
            let Some(window) = system::focused_window(request)? else {
                return Ok(json!({"found": false, "visible": false}));
            };
            let roles = match request.role.as_deref() {
                Some(role) => vec![role],
                None => vec!["AXButton", "AXCheckBox", "AXRadioButton", "AXPopUpButton"],
            };
            let labels = request.labels.clone().unwrap_or_default();
            for _ in 0..16 {
                let Some(node) = control(
                    &window,
                    request.identifier.as_deref(),
                    &labels,
                    &roles,
                    request.index,
                )?
                else {
                    return Ok(json!({"found": false, "visible": false}));
                };
                let (Some(window_frame), Some(node_frame)) =
                    (ax::bounds(&window)?, ax::bounds(&node)?)
                else {
                    return Ok(json!({"found": true, "visible": false}));
                };
                let point = node_frame.mid();
                if contains_point(inset(window_frame, 4.0, 4.0), point) {
                    return Ok(json!({"found": true, "visible": true}));
                }
                let delta = if point.y > window_frame.mid().y {
                    -140
                } else {
                    140
                };
                system::scroll(window_frame.mid(), delta)?;
                // SAFETY: fixed 120 ms delay between reveal-scroll attempts.
                unsafe { libc::usleep(120_000) };
            }
            return Ok(json!({"found": true, "visible": false}));
        }
        "control-value" => {
            let Some(window) = system::focused_window(request)? else {
                return Ok(json!({"present": false, "readable": false}));
            };
            let roles = match request.role.as_deref() {
                Some(role) => vec![role],
                None => vec![
                    "AXButton",
                    "AXCheckBox",
                    "AXRadioButton",
                    "AXPopUpButton",
                    "AXTextField",
                    "AXTextArea",
                ],
            };
            let labels = request.labels.clone().unwrap_or_default();
            let Some(node) = control(
                &window,
                request.identifier.as_deref(),
                &labels,
                &roles,
                request.index,
            )?
            else {
                return Ok(json!({"present": false, "readable": false}));
            };
            let value = ax::value_string(&node);
            let enabled = ax::bool_attribute(&node, "AXEnabled")?;
            let focused = ax::bool_attribute(&node, "AXFocused")?;
            return Ok(json!({
                "present": true,
                "value": value.clone().unwrap_or_default(),
                "readable": value.is_some(),
                "enabled": enabled.unwrap_or(true),
                "focused": focused.unwrap_or(false),
            }));
        }
        "set-value" => {
            let expected = request
                .expected
                .as_deref()
                .ok_or_else(|| Blocked::new("set-value requires a value"))?;
            let Some(window) = system::focused_window(request)? else {
                return Ok(json!({"present": false, "set": false}));
            };
            let roles = match request.role.as_deref() {
                Some(role) => vec![role],
                None => vec!["AXTextField", "AXTextArea", "AXComboBox"],
            };
            let labels = request.labels.clone().unwrap_or_default();
            let Some(node) = control(
                &window,
                request.identifier.as_deref(),
                &labels,
                &roles,
                request.index,
            )?
            else {
                return Ok(json!({"present": false, "set": false}));
            };
            let result = ax::set_value(&node, expected);
            return Ok(json!({
                "present": true,
                "set": result == 0,
                "error": result,
                "value": ax::value_string(&node).unwrap_or_default(),
            }));
        }
        "type-text" => {
            let expected = request
                .expected
                .as_deref()
                .ok_or_else(|| Blocked::new("type-text requires text"))?;
            if request.identifier.is_some()
                || request.labels.is_some()
                || request.role.is_some()
                || request.index.is_some()
            {
                let Some(window) = system::focused_window(request)? else {
                    return Ok(json!({"present": false, "typed": false}));
                };
                let roles = match request.role.as_deref() {
                    Some(role) => vec![role],
                    None => vec!["AXTextField", "AXTextArea", "AXComboBox"],
                };
                let labels = request.labels.clone().unwrap_or_default();
                let Some(node) = control(
                    &window,
                    request.identifier.as_deref(),
                    &labels,
                    &roles,
                    request.index,
                )?
                else {
                    return Ok(json!({"present": false, "typed": false}));
                };
                let frame = ax::bounds(&node)?
                    .ok_or_else(|| Blocked::new("The text target has no AX bounds"))?;
                system::click(frame.mid(), false, 1)?;
                // SAFETY: fixed 80 ms delay after focusing the text target.
                unsafe { libc::usleep(80_000) };
            }
            system::type_unicode(expected)?;
            return Ok(json!({"typed": true}));
        }
        "key" => {
            let _ = system::app_for(request)?;
            let key = request
                .key
                .ok_or_else(|| Blocked::new("A virtual key code is required"))?;
            system::key_press(key, request.modifiers.unwrap_or(0))?;
        }
        "scroll" => {
            let delta = request
                .delta
                .ok_or_else(|| Blocked::new("scroll requires delta"))?;
            let window = system::focused_window(request)?;
            let frame = match window.as_ref() {
                Some(window) => ax::bounds(window)?,
                None => None,
            };
            let Some(frame) = frame else {
                return Err(Blocked::new(
                    "The target window has no bounds for scrolling",
                ));
            };
            system::scroll(frame.mid(), delta)?;
            return Ok(json!({"scrolled": true}));
        }
        "windows" => {
            let app = system::app_ax(request)?;
            let windows = ax::array_attribute(&app, "AXWindows")?;
            let mut result = Vec::new();
            for window in windows {
                let title = ax::string_attribute(&window, "AXTitle")?.unwrap_or_default();
                let identifier = ax::string_attribute(&window, "AXIdentifier")?.unwrap_or_default();
                let subrole = ax::string_attribute(&window, "AXSubrole")?.unwrap_or_default();
                let focused = ax::bool_attribute(&window, "AXFocused")?.unwrap_or(false);
                let frame = ax::bounds(&window)?;
                result.push(json!({
                    "title": title,
                    "identifier": identifier,
                    "subrole": subrole,
                    "focused": focused,
                    "x": frame.map(|rect| rect.origin.x).unwrap_or(0.0),
                    "y": frame.map(|rect| rect.origin.y).unwrap_or(0.0),
                    "width": frame.map(|rect| rect.size.width).unwrap_or(0.0),
                    "height": frame.map(|rect| rect.size.height).unwrap_or(0.0),
                }));
            }
            return Ok(json!({"windows": result}));
        }
        "cg-windows" => return Ok(json!({"windows": system::cg_windows()})),
        "input-source" => return Ok(json!({"id": system::input_source_id()})),
        "ocr-window" => {
            let Some(pid) = request.pid else {
                return Ok(json!({"present": false, "text": "", "matches": false}));
            };
            let focused = system::focused_window(request)?;
            let Some(window) = focused else {
                return Ok(json!({"present": false, "text": "", "matches": false}));
            };
            let Some(frame) = ax::bounds(&window)? else {
                return Ok(json!({"present": false, "text": "", "matches": false}));
            };
            let image = capture::capture_window(pid, frame)?;
            let text = vision::recognize_text(&image)?;
            let folded = vision::fold_ocr(&text);
            let labels = match &request.labels {
                Some(labels) => labels.clone(),
                None => request.expected.iter().cloned().collect(),
            };
            let matched = labels
                .iter()
                .filter(|label| folded.contains(&vision::fold_ocr(label)))
                .cloned()
                .collect::<Vec<_>>();
            let missing = labels
                .iter()
                .filter(|label| !folded.contains(&vision::fold_ocr(label)))
                .cloned()
                .collect::<Vec<_>>();
            return Ok(json!({
                "present": true,
                "text": text,
                "matches": missing.is_empty(),
                "matched": matched,
                "missing": missing,
            }));
        }
        "select-input-source" => {
            let target = request
                .expected
                .as_deref()
                .ok_or_else(|| Blocked::new("select-input-source requires a source id"))?;
            return Ok(json!({"selected": system::select_input_source(target)}));
        }
        "read-input" | "type-key" | "ocr-input" => {
            let (Some(identifier), Some(expected)) =
                (request.identifier.as_deref(), request.expected.as_deref())
            else {
                return Err(Blocked::new(
                    "The request is missing its input selector or expected text",
                ));
            };
            let window = system::focused_window(request)?;
            let field = match window.as_ref() {
                Some(window) => input_field(window, identifier)?,
                None => None,
            };
            let (Some(window), Some(field)) = (window, field) else {
                return Ok(json!({"present": false, "focused": false, "matches": false}));
            };
            let app = system::app_ax(request)?;
            let focused = ax::copy_attribute(&app, "AXFocusedUIElement")?;
            let reports_focus = ax::bool_attribute(&field, "AXFocused")?;
            let field_focused = focused
                .as_ref()
                .is_some_and(|focused| ax::equal(focused, &field))
                || reports_focus == Some(true);
            let value = ax::string_attribute(&field, "AXValue")?;
            if request.command == "type-key" {
                let key = request.key;
                if !field_focused
                    || key.is_none()
                    || value.as_deref() != Some(expected)
                    || !system::ascii_layout()
                {
                    return Err(Blocked::new(
                        "Input focus, previous value or keyboard layout changed before injection",
                    ));
                }
                let current = system::focused_window(request)?;
                if !current
                    .as_ref()
                    .is_some_and(|current| ax::equal(&window, current))
                {
                    return Err(Blocked::new(
                        "Input focus, previous value or keyboard layout changed before injection",
                    ));
                }
                system::key_press(key.unwrap_or(0), request.modifiers.unwrap_or(0))?;
                return Ok(json!({"sent": true}));
            }
            if request.command == "ocr-input" {
                if !(field_focused
                    && value.as_deref() == Some(expected)
                    && capture::screen_capture_allowed())
                {
                    return Err(Blocked::new("The OCR input target is no longer observable"));
                }
                let pid = request
                    .pid
                    .ok_or_else(|| Blocked::new("The OCR input target is no longer observable"))?;
                let outer = ax::bounds(&window)?.ok_or_else(|| {
                    Blocked::new("AX did not provide valid window or input bounds")
                })?;
                let inner = ax::bounds(&field)?.ok_or_else(|| {
                    Blocked::new("AX did not provide valid window or input bounds")
                })?;
                let matched = capture::capture_input(outer, inner, pid, expected)?;
                let current = system::focused_window(request)?;
                if !current
                    .as_ref()
                    .is_some_and(|current| ax::equal(&window, current))
                {
                    return Err(Blocked::new("The input surface changed during capture"));
                }
                if ax::string_attribute(&field, "AXValue")?.as_deref() != Some(expected) {
                    return Err(Blocked::new("The input surface changed during capture"));
                }
                return Ok(json!({"matches": matched}));
            }
            return Ok(json!({
                "present": true,
                "focused": field_focused,
                "matches": value.as_deref() == Some(expected),
                "readable": value.is_some(),
            }));
        }
        "global-key" => {
            let app = system::app_for(request)?;
            let pids = system::running_anywhere()
                .iter()
                .map(|application| application.processIdentifier())
                .collect::<Vec<_>>();
            if pids != vec![app.processIdentifier()] {
                return Err(Blocked::new(
                    "Another Anywhere process appeared before global hotkey injection",
                ));
            }
            let key = request
                .key
                .ok_or_else(|| Blocked::new("A virtual key code is required"))?;
            system::key_press(key, request.modifiers.unwrap_or(0))?;
        }
        _ => return Err(Blocked::new("Unknown desktop adapter command")),
    }
    Ok(empty_object())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_desktop_request_fields() {
        let request: Request = serde_json::from_str(
            r#"{"command":"click-button","pid":42,"executable":"/tmp/Anywhere","labels":["Save"],"identifier":"save","expected":"text","key":36,"modifiers":1179648,"button":"right","count":2,"role":"AXButton","index":1,"delta":-80}"#,
        )
        .expect("valid request");
        assert_eq!(request.command, "click-button");
        assert_eq!(request.pid, Some(42));
        assert_eq!(request.labels.as_deref(), Some(&["Save".to_string()][..]));
        assert_eq!(request.key, Some(36));
        assert_eq!(request.modifiers, Some(1_179_648));
        assert_eq!(request.count, Some(2));
        assert_eq!(request.index, Some(1));
        assert_eq!(request.delta, Some(-80));
    }

    #[test]
    fn geometry_helpers_match_core_graphics_semantics() {
        let rect = CGRect::new(CGPoint::new(10.0, 20.0), CGSize::new(100.0, 50.0));
        let inner = inset(rect, 4.0, 4.0);
        assert!(contains_point(inner, CGPoint::new(14.0, 24.0)));
        assert!(!contains_point(inner, CGPoint::new(13.9, 24.0)));
        assert!(!contains_point(inner, CGPoint::new(106.0, 24.0)));
    }
}
