//! One current-tab URL snapshot from the captured foreground browser. Core
//! freezes its identity before the launcher takes focus; this adapter never
//! activates or searches other browsers.
use super::native::launcher_application_identity_matches;
use crate::{ApplicationInfo, ContextReadError};
use anyhow::Result;
use std::{ffi::CString, time::Duration};

const SAFARI_BUNDLE_ID: &str = "com.apple.Safari";
const CHROME_BUNDLE_ID: &str = "com.google.Chrome";
const EDGE_BUNDLE_ID: &str = "com.microsoft.edgemac";
const MAX_URL_BYTES: usize = 8 * 1024;
// A first Automation prompt can outlive the ordinary fast-path read. The caller
// runs this off the first-snapshot path; it still needs a finite process deadline.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(15);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Browser {
    Safari,
    Chrome,
    Edge,
}

impl Browser {
    fn for_bundle_id(bundle_id: &str) -> Option<Self> {
        match bundle_id {
            SAFARI_BUNDLE_ID => Some(Self::Safari),
            CHROME_BUNDLE_ID => Some(Self::Chrome),
            EDGE_BUNDLE_ID => Some(Self::Edge),
            _ => None,
        }
    }

    fn script(self) -> &'static str {
        match self {
            Self::Safari => include_str!("../../native/safari_url.applescript"),
            Self::Chrome => include_str!("../../native/chrome_url.applescript"),
            Self::Edge => include_str!("../../native/edge_url.applescript"),
        }
    }
}

pub(super) fn supports(bundle_id: &str) -> bool {
    Browser::for_bundle_id(bundle_id).is_some()
}

pub(super) fn current_url(application: &ApplicationInfo) -> Result<Option<String>> {
    let Some(browser) = Browser::for_bundle_id(&application.bundle_id) else {
        return Ok(None);
    };
    if application.pid <= 0 || application.instance_id.as_deref().is_none_or(str::is_empty) {
        return Err(ContextReadError::Unavailable.into());
    }
    if !same_running_instance(application) {
        return Err(ContextReadError::ApplicationChanged.into());
    }
    let result = super::automation::read(
        browser.script(),
        application,
        CAPTURE_TIMEOUT,
        MAX_URL_BYTES as u32,
    );
    // The sender addresses this PID. A quit or PID reuse during the event still
    // invalidates its reply, regardless of which bundle happens to be running.
    if !same_running_instance(application) {
        return Err(ContextReadError::ApplicationChanged.into());
    }
    let response = result?;
    Ok(validate_url(&response))
}

fn same_running_instance(application: &ApplicationInfo) -> bool {
    let Some(instance) = application
        .instance_id
        .as_deref()
        .filter(|id| !id.is_empty())
    else {
        return false;
    };
    if application.pid <= 0 || !supports(&application.bundle_id) {
        return false;
    }
    let Ok(bundle) = CString::new(application.bundle_id.as_str()) else {
        return false;
    };
    let Ok(instance) = CString::new(instance) else {
        return false;
    };
    // SAFETY: both strings remain alive for this synchronous FFI call. The native
    // side only checks the running application's bundle, PID, and process start.
    unsafe {
        launcher_application_identity_matches(application.pid, bundle.as_ptr(), instance.as_ptr())
            == 1
    }
}

fn validate_url(output: &str) -> Option<String> {
    let output = output.strip_suffix('\n').unwrap_or(output);
    let output = output.strip_suffix('\r').unwrap_or(output);
    if output.is_empty() || output == "missing value" {
        return None;
    }
    if output.len() > MAX_URL_BYTES
        || output
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return None;
    }
    let Ok(url) = url::Url::parse(output) else {
        return None;
    };
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    Some(output.to_owned())
}

const CHROME_TABS_SCRIPT: &str = include_str!("../../native/chrome_tabs.applescript");
const EDGE_TABS_SCRIPT: &str = include_str!("../../native/edge_tabs.applescript");
const TAB_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);
const TAB_LIST_CAPACITY: u32 = 512 * 1024;
const TAB_ACTION_CAPACITY: u32 = 1024;

fn tabs_script(browser: crate::BrowserKind) -> &'static str {
    match browser {
        crate::BrowserKind::Chrome => CHROME_TABS_SCRIPT,
        crate::BrowserKind::Edge => EDGE_TABS_SCRIPT,
    }
}

pub(super) fn running_instances(
    browser: crate::BrowserKind,
) -> Result<Vec<crate::RunningBrowserInstance>> {
    let mut instances = Vec::new();
    for bundle_id in browser.bundle_ids() {
        for application in super::application::running_applications(bundle_id)? {
            instances.push(crate::RunningBrowserInstance {
                browser,
                application,
            });
        }
    }
    Ok(instances)
}

pub(super) fn live_tabs(browser: crate::BrowserKind) -> Result<crate::BrowserTabsSnapshot> {
    let instances = running_instances(browser)?;
    if instances.is_empty() {
        return Ok(crate::BrowserTabsSnapshot {
            browser,
            availability: crate::BrowserTabsAvailability::NotRunning,
            tabs: Vec::new(),
        });
    }
    let script = tabs_script(browser);
    let mut tabs = Vec::new();
    let mut permission_denied = false;
    let mut any_ready = false;
    let mut last_error: Option<String> = None;

    for instance in &instances {
        match super::automation::run_subroutine(
            script,
            "list_tabs",
            &[],
            &instance.application,
            TAB_TIMEOUT,
            TAB_LIST_CAPACITY,
        ) {
            Ok(reply) => {
                any_ready = true;
                tabs.extend(parse_live_tabs(browser, &instance.application, &reply));
            }
            Err(error) => {
                if error.downcast_ref::<crate::ContextReadError>()
                    == Some(&crate::ContextReadError::PermissionDenied)
                {
                    permission_denied = true;
                } else {
                    last_error = Some(error.to_string());
                }
            }
        }
    }

    let availability = if any_ready {
        crate::BrowserTabsAvailability::Ready
    } else if permission_denied {
        crate::BrowserTabsAvailability::PermissionDenied
    } else if let Some(reason) = last_error {
        crate::BrowserTabsAvailability::Unavailable { reason }
    } else {
        crate::BrowserTabsAvailability::NotRunning
    };

    Ok(crate::BrowserTabsSnapshot {
        browser,
        availability,
        tabs,
    })
}

pub(super) fn parse_live_tabs(
    browser: crate::BrowserKind,
    application: &ApplicationInfo,
    raw: &str,
) -> Vec<crate::BrowserTab> {
    let Some(instance_id) = application
        .instance_id
        .as_deref()
        .filter(|id| !id.is_empty())
    else {
        return Vec::new();
    };
    let mut tabs = Vec::new();
    for record in raw.trim_end_matches('\n').split('\x1e') {
        if record.is_empty() {
            continue;
        }
        let fields: Vec<&str> = record.split('\x1f').collect();
        if fields.len() < 9 {
            continue;
        }
        let window_id = fields[0].trim();
        let tab_id = fields[4].trim();
        if !crate::browser::valid_target_id(window_id) || !crate::browser::valid_target_id(tab_id) {
            continue;
        }
        let window_index = fields[1].trim().parse::<u32>().unwrap_or(0);
        let incognito = fields[2].trim().eq_ignore_ascii_case("incognito");
        let window_title = fields[3].trim().to_owned();
        let tab_index = fields[5].trim().parse::<u32>().unwrap_or(0);
        let active = fields[6].trim() == "1";
        let raw_title = fields[7].trim();
        let url = crate::browser::sanitize_tab_display_url(fields[8]).unwrap_or_default();
        let title = if raw_title.is_empty() {
            if url.is_empty() {
                "Tab".to_owned()
            } else {
                url.clone()
            }
        } else {
            raw_title.to_owned()
        };
        tabs.push(crate::BrowserTab {
            target: crate::BrowserTabTarget {
                browser,
                pid: application.pid,
                instance_id: instance_id.to_owned(),
                window_id: window_id.to_owned(),
                tab_id: tab_id.to_owned(),
            },
            window_title,
            title,
            url,
            active,
            incognito,
            window_index,
            tab_index,
        });
    }
    tabs
}

fn verified_running_target(target: &crate::BrowserTabTarget) -> Result<ApplicationInfo> {
    anyhow::ensure!(
        target.pid > 0
            && !target.instance_id.is_empty()
            && crate::browser::valid_target_id(&target.window_id)
            && crate::browser::valid_target_id(&target.tab_id),
        "invalid browser tab target identity"
    );
    running_instances(target.browser)?
        .into_iter()
        .map(|item| item.application)
        .find(|app| {
            app.pid == target.pid && app.instance_id.as_deref() == Some(target.instance_id.as_str())
        })
        .ok_or_else(|| anyhow::anyhow!("browser instance restarted or exited"))
}

pub(super) fn activate_tab(target: &crate::BrowserTabTarget) -> Result<()> {
    let application = verified_running_target(target)?;
    let reply = super::automation::run_subroutine(
        tabs_script(target.browser),
        "activate_tab",
        &[&target.window_id, &target.tab_id],
        &application,
        TAB_TIMEOUT,
        TAB_ACTION_CAPACITY,
    )?;
    anyhow::ensure!(reply.trim() == "1", "browser tab no longer exists");
    super::application::activate_running_application(&application)
}

pub(super) fn close_tab(target: &crate::BrowserTabTarget) -> Result<()> {
    let application = verified_running_target(target)?;
    let reply = super::automation::run_subroutine(
        tabs_script(target.browser),
        "close_tab",
        &[&target.window_id, &target.tab_id],
        &application,
        TAB_TIMEOUT,
        TAB_ACTION_CAPACITY,
    )?;
    anyhow::ensure!(reply.trim() == "1", "browser tab no longer exists");
    Ok(())
}

pub(super) fn open_url_in_profile(
    browser: crate::BrowserKind,
    profile_id: Option<&str>,
    url: &str,
) -> Result<()> {
    let roots = crate::ApplicationCatalog::application_roots(&super::MacOsPlatform);
    let installed = super::application::installed_applications(&roots);
    let app_path = installed
        .applications
        .into_iter()
        .find(|app| browser.bundle_ids().contains(&app.bundle_id.as_str()))
        .and_then(|app| app.path)
        .map(std::path::PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("{} is not installed", browser.display_name()))?;
    super::shell::open_url_in_browser_profile(&app_path, profile_id, url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_tab_rows_and_preserves_window_tab_identities() {
        let app = ApplicationInfo {
            bundle_id: CHROME_BUNDLE_ID.into(),
            name: "Google Chrome".into(),
            pid: 4242,
            instance_id: Some("proc:4242:100".into()),
        };
        let raw = concat!(
            "101\x1f1\x1fnormal\x1fDocs\x1f555\x1f1\x1f1\x1fRust Book\x1fhttps://doc.rust-lang.org/book/\x1e",
            "101\x1f1\x1fnormal\x1fDocs\x1f556\x1f2\x1f0\x1fDuplicate URL\x1fhttps://doc.rust-lang.org/book/\x1e",
            "102\x1f2\x1fincognito\x1fPrivate\x1f701\x1f1\x1f0\x1fUnsafe\x1fjavascript:alert(1)\x1e",
            "bad\"id\x1f1\x1fnormal\x1fX\x1f9\x1f1\x1f0\x1fSkip\x1fhttps://example.com\n"
        );
        let parsed = parse_live_tabs(crate::BrowserKind::Chrome, &app, raw);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].target.window_id, "101");
        assert_eq!(parsed[0].target.tab_id, "555");
        assert!(parsed[0].active);
        assert_eq!(parsed[1].target.tab_id, "556");
        assert!(!parsed[1].active);
        assert_eq!(parsed[1].url, parsed[0].url);
        assert!(parsed[2].incognito);
        assert_eq!(parsed[2].url, "");
    }

    #[test]
    fn only_web_urls_are_context_and_exact_query_is_preserved() {
        let raw = "https://example.org/search?q=a%20b&token=private\n";
        assert_eq!(validate_url(raw).as_deref(), Some(&raw[..raw.len() - 1]));
        for raw in [
            "file:///tmp/a",
            "javascript:alert(1)",
            "about:blank",
            "chrome://settings",
            "edge://settings",
            "not a URL",
        ] {
            assert!(validate_url(raw).is_none(), "{raw}");
        }
        assert!(validate_url("https://example.org/a\nb").is_none());
        assert!(validate_url(&format!(
            "https://example.org/{}",
            "x".repeat(MAX_URL_BYTES)
        ))
        .is_none());
    }

    #[test]
    fn unsupported_or_unidentified_app_never_requests_automation() {
        let app = ApplicationInfo {
            bundle_id: "org.mozilla.firefox".into(),
            name: "Firefox".into(),
            pid: 1,
            instance_id: Some("fake".into()),
        };
        assert!(current_url(&app).unwrap().is_none());
        for bundle_id in [SAFARI_BUNDLE_ID, CHROME_BUNDLE_ID, EDGE_BUNDLE_ID] {
            assert!(supports(bundle_id));
            let unidentified = ApplicationInfo {
                bundle_id: bundle_id.into(),
                instance_id: None,
                ..app.clone()
            };
            assert_eq!(
                current_url(&unidentified)
                    .unwrap_err()
                    .downcast_ref::<ContextReadError>(),
                Some(&ContextReadError::Unavailable)
            );
        }
        assert!(!supports(&app.bundle_id));
    }
}
