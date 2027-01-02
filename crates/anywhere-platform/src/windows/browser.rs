//! Windows Chrome/Edge running instances and UI Automation live-tab controls.
use super::shell::{self, Apartment};
use crate::browser::{
    BrowserKind, BrowserTab, BrowserTabTarget, BrowserTabsAvailability, BrowserTabsSnapshot,
    RunningBrowserInstance,
};
use anyhow::{bail, ensure, Context as _, Result};
use std::collections::HashSet;
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM},
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            Variant::VARIANT,
        },
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
                IUIAutomationSelectionItemPattern, TreeScope_Descendants, UIA_ButtonControlTypeId,
                UIA_ControlTypePropertyId, UIA_InvokePatternId, UIA_SelectionItemPatternId,
                UIA_TabItemControlTypeId,
            },
            WindowsAndMessaging::{
                EnumWindows, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_RESTORE,
            },
        },
    },
};

const MAX_BROWSER_WINDOWS: usize = 32;
const MAX_TABS_PER_WINDOW: usize = 200;
const MAX_TOTAL_TABS: usize = 500;
const TAB_ID_PREFIX: &str = "uia:";

struct BrowserWindow {
    hwnd: HWND,
    application: crate::ApplicationInfo,
    title: String,
}

fn enumerate_browser_windows(browser: BrowserKind) -> Vec<BrowserWindow> {
    struct EnumState {
        bundle_ids: &'static [&'static str],
        windows: Vec<BrowserWindow>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = unsafe { &mut *(lparam.0 as *mut EnumState) };
        if state.windows.len() >= MAX_BROWSER_WINDOWS {
            return BOOL(0);
        }
        if unsafe { !IsWindowVisible(hwnd).as_bool() } {
            return BOOL(1);
        }
        let Some(application) = shell::window_application(hwnd.0) else {
            return BOOL(1);
        };
        if !state.bundle_ids.contains(&application.bundle_id.as_str()) {
            return BOOL(1);
        }
        let Some(title) = shell::window_title(hwnd.0) else {
            return BOOL(1);
        };
        state.windows.push(BrowserWindow {
            hwnd,
            application,
            title,
        });
        BOOL(1)
    }

    let mut state = EnumState {
        bundle_ids: browser.bundle_ids(),
        windows: Vec::new(),
    };
    let _ = unsafe {
        EnumWindows(
            Some(callback),
            LPARAM(std::ptr::from_mut(&mut state) as isize),
        )
    };
    state.windows
}

pub(super) fn running_instances(browser: BrowserKind) -> Result<Vec<RunningBrowserInstance>> {
    let mut seen = HashSet::new();
    let mut instances = Vec::new();
    for window in enumerate_browser_windows(browser) {
        if seen.insert(window.application.pid) {
            instances.push(RunningBrowserInstance {
                browser,
                application: window.application,
            });
        }
    }
    Ok(instances)
}

fn looks_incognito(window_title: &str) -> bool {
    let lower = window_title.to_ascii_lowercase();
    lower.contains("incognito")
        || lower.contains("inprivate")
        || window_title.contains("无痕")
        || window_title.contains("隐私")
}

pub(super) fn live_tabs(browser: BrowserKind) -> Result<BrowserTabsSnapshot> {
    let windows = enumerate_browser_windows(browser);
    if windows.is_empty() {
        return Ok(BrowserTabsSnapshot {
            browser,
            availability: BrowserTabsAvailability::NotRunning,
            tabs: Vec::new(),
        });
    }
    let _apartment = Apartment::open()?;
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .context("Windows UI Automation is unavailable")?;
    let tab_condition = unsafe {
        automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TabItemControlTypeId.0),
        )
    }
    .context("Could not create browser tab condition")?;

    let mut tabs = Vec::new();
    for (window_index, browser_window) in windows.into_iter().enumerate() {
        if tabs.len() >= MAX_TOTAL_TABS {
            break;
        }
        let Ok(root) = (unsafe { automation.ElementFromHandle(browser_window.hwnd) }) else {
            continue;
        };
        let Ok(found) = (unsafe { root.FindAll(TreeScope_Descendants, &tab_condition) }) else {
            continue;
        };
        let count = unsafe { found.Length() }.unwrap_or(0).max(0) as usize;
        if count == 0 {
            continue;
        }
        let active_url = super::context::browser_window_url(&automation, browser_window.hwnd);
        let window_id = browser_window.hwnd.0.addr().to_string();
        let instance_id = browser_window
            .application
            .instance_id
            .clone()
            .unwrap_or_else(|| browser_window.application.pid.to_string());
        let incognito = looks_incognito(&browser_window.title);

        for index in 0..count.min(MAX_TABS_PER_WINDOW) {
            if tabs.len() >= MAX_TOTAL_TABS {
                break;
            }
            let Ok(element) = (unsafe { found.GetElement(index as i32) }) else {
                continue;
            };
            let title = unsafe { element.CurrentName() }
                .map(|name| name.to_string())
                .unwrap_or_default()
                .trim()
                .to_owned();
            if title.is_empty() {
                continue;
            }
            let active = unsafe {
                element
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                    .and_then(|pattern| pattern.CurrentIsSelected())
                    .map(|selected| selected.as_bool())
                    .unwrap_or(false)
            };
            let url = if active {
                active_url.clone().unwrap_or_default()
            } else {
                String::new()
            };
            tabs.push(BrowserTab {
                target: BrowserTabTarget {
                    browser,
                    pid: browser_window.application.pid,
                    instance_id: instance_id.clone(),
                    window_id: window_id.clone(),
                    tab_id: format!("{TAB_ID_PREFIX}{index}"),
                },
                window_title: browser_window.title.clone(),
                title,
                url,
                active,
                incognito,
                window_index: window_index as u32,
                tab_index: index as u32,
            });
        }
    }
    Ok(BrowserTabsSnapshot {
        browser,
        availability: BrowserTabsAvailability::Ready,
        tabs,
    })
}

fn resolve_target_tab(
    automation: &IUIAutomation,
    target: &BrowserTabTarget,
) -> Result<(HWND, IUIAutomationElement)> {
    let raw_hwnd = target
        .window_id
        .parse::<usize>()
        .context("invalid browser window id")?;
    let hwnd = HWND(std::ptr::without_provenance_mut(raw_hwnd));
    let application =
        shell::window_application(hwnd.0).context("browser window no longer exists")?;
    ensure!(
        application.pid == target.pid
            && target
                .browser
                .bundle_ids()
                .contains(&application.bundle_id.as_str()),
        "browser window changed"
    );
    let tab_index: usize = target
        .tab_id
        .strip_prefix(TAB_ID_PREFIX)
        .and_then(|value| value.parse().ok())
        .context("invalid browser tab id")?;
    let root = unsafe { automation.ElementFromHandle(hwnd) }
        .context("browser window is unavailable to UI Automation")?;
    let tab_condition = unsafe {
        automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TabItemControlTypeId.0),
        )
    }
    .context("could not build tab query")?;
    let found = unsafe { root.FindAll(TreeScope_Descendants, &tab_condition) }
        .context("could not enumerate browser tabs")?;
    let count = unsafe { found.Length() }.unwrap_or(0).max(0) as usize;
    ensure!(tab_index < count, "browser tab no longer exists");
    let element =
        unsafe { found.GetElement(tab_index as i32) }.context("browser tab element unavailable")?;
    Ok((hwnd, element))
}

pub(super) fn activate_tab(target: &BrowserTabTarget) -> Result<()> {
    let _apartment = Apartment::open()?;
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .context("Windows UI Automation is unavailable")?;
    let (hwnd, tab) = resolve_target_tab(&automation, target)?;
    let pattern: IUIAutomationSelectionItemPattern = unsafe {
        tab.GetCurrentPatternAs(UIA_SelectionItemPatternId)
            .context("browser tab cannot be selected")?
    };
    unsafe { pattern.Select() }.context("failed to activate browser tab")?;
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

pub(super) fn close_tab(target: &BrowserTabTarget) -> Result<()> {
    let _apartment = Apartment::open()?;
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .context("Windows UI Automation is unavailable")?;
    let (_hwnd, tab) = resolve_target_tab(&automation, target)?;
    let button_condition = unsafe {
        automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_ButtonControlTypeId.0),
        )
    }
    .context("could not build close button query")?;
    let buttons = unsafe { tab.FindAll(TreeScope_Descendants, &button_condition) }
        .context("could not inspect tab buttons")?;
    let count = unsafe { buttons.Length() }.unwrap_or(0).max(0);
    for index in 0..count {
        let Ok(button) = (unsafe { buttons.GetElement(index) }) else {
            continue;
        };
        let name = unsafe { button.CurrentName() }
            .map(|value| value.to_string())
            .unwrap_or_default();
        let lower = name.to_ascii_lowercase();
        if lower.contains("close") || name.contains("关闭") || name.contains("關閉") {
            let invoke: IUIAutomationInvokePattern = unsafe {
                button
                    .GetCurrentPatternAs(UIA_InvokePatternId)
                    .context("browser tab close button is not invokable")?
            };
            unsafe { invoke.Invoke() }.context("failed to close browser tab")?;
            return Ok(());
        }
    }
    bail!("browser tab close button is unavailable")
}
