mod editor;
mod menu;
mod selection;
mod state;
mod sys;
#[cfg(test)]
mod tests;

use crate::{ApplicationInfo, MenuLocator, SelectedTextError};
use anyhow::{bail, Context, Result};
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration,
};
use objc2_core_foundation::{CFBoolean, CFDictionary};
use objc2_foundation::{NSError, NSOperationQueue, NSThread};
use serde_json::{json, Value};
use std::sync::mpsc;
use std::time::Duration;
use sys::{ax_is_process_trusted, create_application_element, now, AxBackend, SystemBackend};

fn application_identity_matches(
    identity: &ApplicationInfo,
    pid: i32,
    bundle: &str,
    instance: &str,
) -> bool {
    identity.pid > 0
        && identity.pid == pid
        && !identity.bundle_id.is_empty()
        && identity.bundle_id == bundle
        && identity
            .instance_id
            .as_deref()
            .is_some_and(|value| !value.is_empty() && value == instance)
}

fn running_app(application: &ApplicationInfo) -> Option<objc2::rc::Retained<NSRunningApplication>> {
    if application.pid <= 0 {
        return None;
    }
    let running = NSRunningApplication::runningApplicationWithProcessIdentifier(application.pid)?;
    if running.isTerminated() {
        return None;
    }
    let bundle = running.bundleIdentifier()?;
    let instance = super::identity::instance(running.processIdentifier())?;
    application_identity_matches(
        application,
        running.processIdentifier(),
        &bundle.to_string(),
        &instance,
    )
    .then_some(running)
}

pub(super) fn accessibility_trusted(prompt: bool) -> bool {
    if ax_is_process_trusted() {
        return true;
    }
    if !prompt {
        return false;
    }
    let check = || {
        autoreleasepool(|_| {
            let prompt_value = CFBoolean::new(true);
            // SAFETY: immutable system-owned accessibility option key.
            let prompt_key = unsafe { sys::kAXTrustedCheckOptionPrompt };
            let options = CFDictionary::from_slices(&[prompt_key], &[prompt_value]);
            let _ = sys::ax_is_process_trusted_with_options(&options);
        });
    };
    if NSThread::isMainThread_class() {
        check();
    } else {
        let block: RcBlock<dyn Fn()> = RcBlock::new(check);
        // SAFETY: NSOperationQueue retains the heap block until execution; it captures no borrowed state.
        unsafe {
            NSOperationQueue::mainQueue().addOperationWithBlock(&block);
        }
    }
    ax_is_process_trusted()
}

pub(super) fn selected_text(application: &ApplicationInfo) -> Result<Option<String>> {
    if application.pid <= 0 || application.instance_id.is_none() {
        return Err(SelectedTextError::ApplicationChanged.into());
    }
    let value = autoreleasepool(|_| {
        if !ax_is_process_trusted() {
            return json!({"status": "untrusted"});
        }
        let Some(running) = running_app(application) else {
            return json!({"status": "application_changed"});
        };
        let deadline = now() + 0.5;
        let backend = SystemBackend;
        let result = match create_application_element(running.processIdentifier()) {
            Some(app) => {
                let _ = backend.set_messaging_timeout(&app, 0.15);
                selection::selected_text_for_app(&backend, &app, true, deadline)
            }
            None => json!({"status": "unavailable"}),
        };
        if running_app(application).is_none() {
            return json!({"status": "application_changed"});
        }
        if now() >= deadline {
            return json!({"status": "timeout"});
        }
        result
    });
    decode_selected_text(&value)
}

fn decode_selected_text(value: &Value) -> Result<Option<String>> {
    match value.get("status").and_then(|status| status.as_str()) {
        Some("ok") => {
            if value.get("truncated").and_then(|flag| flag.as_bool()) == Some(true) {
                return Err(SelectedTextError::TooLarge.into());
            }
            let text = value
                .get("text")
                .and_then(|text| text.as_str())
                .context("selected text status has no text")?;
            if text.len() > 16 * 1024 {
                return Err(SelectedTextError::TooLarge.into());
            }
            Ok((!text.is_empty()).then(|| text.to_owned()))
        }
        Some("no_selection") => Ok(None),
        Some("unsupported") => Err(SelectedTextError::Unsupported.into()),
        Some("untrusted") => Err(SelectedTextError::PermissionDenied.into()),
        Some("application_changed") => Err(SelectedTextError::ApplicationChanged.into()),
        Some("timeout") => Err(SelectedTextError::TimedOut.into()),
        Some("too_large") => Err(SelectedTextError::TooLarge.into()),
        Some("unavailable") => Err(SelectedTextError::Unavailable.into()),
        _ => bail!("unknown selected text status"),
    }
}

pub(super) fn discover_menu_actions(application: &ApplicationInfo) -> Result<crate::MenuDiscovery> {
    if application.pid <= 0 {
        return Ok(crate::MenuDiscovery::Unavailable);
    }
    let decoded = autoreleasepool(|_| {
        if !ax_is_process_trusted() {
            return json!({"status": "untrusted"});
        }
        let Some(running) = running_app(application) else {
            return json!({"status": "unavailable"});
        };
        state::reset_for_traversal(now() + 3.0);
        let backend = SystemBackend;
        let pid = running.processIdentifier();
        menu::menu_discovery_with_retry(
            &backend,
            || create_application_element(pid),
            || running_app(application).is_some(),
        )
    });
    decode_menu_discovery(decoded)
}

fn decode_menu_discovery(value: Value) -> Result<crate::MenuDiscovery> {
    if value.is_array() {
        return Ok(crate::MenuDiscovery::Ready(serde_json::from_value(value)?));
    }
    match value.get("status").and_then(|status| status.as_str()) {
        Some("ok") => {
            let items = value
                .get("items")
                .cloned()
                .unwrap_or_else(|| serde_json::json!([]));
            Ok(crate::MenuDiscovery::Ready(serde_json::from_value(items)?))
        }
        Some("untrusted") => Ok(crate::MenuDiscovery::Untrusted),
        Some("timeout") => {
            tracing::warn!(
                ax_error = ?value.get("ax_error").and_then(|v| v.as_i64()),
                operation = ?value.get("operation").and_then(|v| v.as_str()),
                deadline_reached = ?value.get("deadline_reached").and_then(|v| v.as_bool()),
                "menu_discovery_incomplete"
            );
            Ok(crate::MenuDiscovery::TimedOut)
        }
        Some("unavailable") => Ok(crate::MenuDiscovery::Unavailable),
        _ => anyhow::bail!("unknown menu discovery status"),
    }
}

pub(super) fn perform_menu_action(
    application: &ApplicationInfo,
    locator: &MenuLocator,
) -> Result<()> {
    let status = perform_menu_action_status(application, locator);
    match status {
        0 => Ok(()),
        1 => bail!("application instance changed or is not running"),
        2 => bail!("menu bar is not available"),
        3 => bail!("menu item was not found"),
        4 => bail!("菜单项当前不可用"),
        5 => bail!("menu item could not be performed"),
        6 => bail!("menu locator is invalid"),
        7 => bail!("accessibility permission is not granted"),
        8 => bail!("could not activate the captured application"),
        9 => bail!("menu inspection could not finish; try again"),
        other => bail!("menu action failed ({other})"),
    }
}

fn perform_menu_action_status(application: &ApplicationInfo, locator: &MenuLocator) -> i32 {
    if !ax_is_process_trusted() {
        return 7;
    }
    if locator.titles.is_empty()
        || locator.titles.len() != locator.identifiers.len()
        || locator.bundle_id != application.bundle_id
    {
        return 6;
    }
    autoreleasepool(|_| {
        let Some(running) = running_app(application) else {
            return 1;
        };
        let _ = running.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
        for _ in 0..15 {
            if running.isActive() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !running.isActive() {
            if let Some(url) = running.bundleURL() {
                let configuration = NSWorkspaceOpenConfiguration::configuration();
                configuration.setActivates(true);
                configuration.setCreatesNewApplicationInstance(false);
                let (sender, receiver) = mpsc::sync_channel(1);
                let completion_sender = sender.clone();
                let handler = RcBlock::new(
                    move |_activated: *mut NSRunningApplication, _error: *mut NSError| {
                        let _ = completion_sender.try_send(());
                    },
                );
                NSWorkspace::sharedWorkspace()
                    .openApplicationAtURL_configuration_completionHandler(
                        &url,
                        &configuration,
                        Some(&handler),
                    );
                let _ = receiver.recv_timeout(Duration::from_millis(250));
                drop(sender);
                for _ in 0..15 {
                    if running.isActive() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        if !running.isActive() || running_app(application).is_none() {
            return 8;
        }
        let backend = SystemBackend;
        menu::perform_action_status(&backend, locator, &running, || {
            running.isActive() && running_app(application).is_some()
        })
    })
}

pub(super) fn query_editor_project_window(application: &ApplicationInfo) -> Result<Value> {
    autoreleasepool(|_| {
        if !editor::supports(&application.bundle_id) {
            return Ok(json!({"status": "unsupported"}));
        }
        if !ax_is_process_trusted() {
            return Ok(json!({"status": "untrusted"}));
        }
        let Some(running) = running_app(application) else {
            return Ok(json!({"status": "changed"}));
        };
        let backend = SystemBackend;
        let result = editor::query(&backend, &running);
        if running_app(application).is_none() {
            return Ok(json!({"status": "changed"}));
        }
        Ok(result)
    })
}
