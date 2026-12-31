//! Applications: identity, localized names, launch and metadata.
mod bundle;
mod launch;
mod names;

use crate::{ApplicationInfo, BundleApplication};
use anyhow::Result;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use std::path::{Path, PathBuf};

pub(super) fn frontmost_application() -> Result<Option<ApplicationInfo>> {
    Ok(autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let application = workspace.frontmostApplication()?;
        let pid = application.processIdentifier();
        Some(ApplicationInfo {
            bundle_id: application
                .bundleIdentifier()
                .map(|value| value.to_string())
                .unwrap_or_default(),
            name: application
                .localizedName()
                .map(|value| value.to_string())
                .unwrap_or_else(|| "Unknown application".to_owned()),
            pid,
            instance_id: super::identity::instance(pid),
        })
    }))
}

pub(super) fn running_applications(bundle_id: &str) -> Result<Vec<ApplicationInfo>> {
    if bundle_id.is_empty() {
        return Ok(Vec::new());
    }
    if bundle_id.contains('\0') {
        anyhow::bail!("bundle identifier contains interior NUL");
    }
    Ok(autoreleasepool(|_| {
        let identifier = objc2_foundation::NSString::from_str(bundle_id);
        let applications =
            NSRunningApplication::runningApplicationsWithBundleIdentifier(&identifier);
        let mut items = Vec::new();
        for application in applications.iter() {
            if application.isTerminated() {
                continue;
            }
            let pid = application.processIdentifier();
            let Some(instance) = super::identity::instance(pid) else {
                continue;
            };
            items.push(ApplicationInfo {
                bundle_id: application
                    .bundleIdentifier()
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| bundle_id.to_owned()),
                name: application
                    .localizedName()
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "Unknown application".to_owned()),
                pid,
                instance_id: Some(instance),
            });
        }
        items
    }))
}

pub(super) fn activate_running_application(application: &ApplicationInfo) -> Result<()> {
    launch::activate_running_application(application)
}

pub(super) fn installed_applications(roots: &[PathBuf]) -> crate::InstalledApplications {
    let mut applications = Vec::new();
    let mut skipped = 0usize;
    for path in crate::catalog::discover(roots, &|path| {
        crate::ApplicationCatalog::is_application_entry(&super::MacOsPlatform, path)
    }) {
        match bundle_application(&path) {
            Ok(Some(application)) => applications.push(application),
            Ok(None) => skipped += 1,
            Err(error) => {
                skipped += 1;
                tracing::debug!(bundle = %path.display(), error = %error, "app_index_skip");
            }
        }
    }
    if skipped > 0 {
        tracing::info!(skipped, "app_index_incomplete");
    }
    crate::InstalledApplications {
        applications,
        skipped,
    }
}

pub(super) fn bundle_application(bundle: &Path) -> Result<Option<BundleApplication>> {
    bundle::read_bundle(bundle)
}

pub(super) fn launch_application(path: &str) -> Result<bool> {
    launch::launch_application(path)
}

pub(super) fn application_version(bundle_id: &str) -> Option<String> {
    bundle::application_version(bundle_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::MacOsPlatform;
    use crate::{ApplicationCatalog, ApplicationHost, MenuHost};

    #[test]
    fn bundle_metadata_is_reported_for_a_real_system_application() {
        let platform = MacOsPlatform;
        let finder = Path::new("/System/Library/CoreServices/Finder.app");
        if finder.is_dir() {
            let bundle = platform.bundle_application(finder).unwrap().unwrap();
            assert_eq!(bundle.bundle_id, "com.apple.finder");
            assert!(!bundle.name.is_empty());
            assert!(
                !bundle.name.to_lowercase().ends_with(".app"),
                "the title is the system display name, not the file name: {}",
                bundle.name
            );
        }
        let lark = Path::new("/Applications/Lark.app");
        if lark.exists() {
            let bundle = platform.bundle_application(lark).unwrap().unwrap();
            assert_eq!(
                bundle.localized_names.get("zh").map(String::as_str),
                Some("飞书"),
                "Chinese search/presentation metadata must be independent of the system language"
            );
        }
        // A plain directory is not an application.
        let plain = tempfile::tempdir().unwrap();
        assert!(platform.bundle_application(plain.path()).unwrap().is_none());
    }

    #[test]
    fn frontmost_application_carries_kernel_process_instance() {
        let platform = MacOsPlatform;
        let Some(app) = platform.frontmost_application().unwrap() else {
            return;
        };
        assert!(
            app.instance_id
                .as_deref()
                .is_some_and(|id| id.starts_with("proc:")),
            "pid reuse checks require kernel start time: {app:?}"
        );
        if platform.accessibility_trusted(false) {
            let mut rejected = app;
            rejected.instance_id = None;
            assert!(
                matches!(
                    platform.discover_menu_actions(&rejected).unwrap(),
                    crate::MenuDiscovery::Unavailable | crate::MenuDiscovery::TimedOut
                ),
                "a missing instance_id must not discover menus"
            );
        }
    }
}
