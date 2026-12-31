//! Reads bounded project-window metadata and local editor companion reports.
use super::{ax::query_editor_project_window, identity};
use crate::{
    editor_bridge::{self, EditorBridgeReport},
    editor_context, ApplicationInfo, ContextReadError,
};
use anyhow::Result;
use std::path::PathBuf;

pub(super) fn application_directory(application: &ApplicationInfo) -> Result<Option<PathBuf>> {
    if editor_context::supports_window_project(&application.bundle_id) {
        return idea_window_directory(application);
    }
    if editor_context::supports_editor_bridge(&application.bundle_id) {
        return bridge_directory(application);
    }
    Ok(None)
}

fn require_bound_identity(application: &ApplicationInfo) -> Result<()> {
    if application.pid <= 0 || application.instance_id.as_deref().is_none_or(str::is_empty) {
        return Err(ContextReadError::ApplicationChanged.into());
    }
    Ok(())
}

fn idea_window_directory(application: &ApplicationInfo) -> Result<Option<PathBuf>> {
    require_bound_identity(application)?;
    let value = query_editor_project_window(application)?;
    match value.get("status").and_then(|v| v.as_str()) {
        Some("ok") => {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            Ok(value
                .get("title")
                .and_then(|v| v.as_str())
                .and_then(|title| editor_context::idea_project_directory(title, home.as_deref())))
        }
        Some("no_window" | "unsupported") => Ok(None),
        Some("untrusted") => Err(ContextReadError::PermissionDenied.into()),
        Some("timeout") => Err(ContextReadError::TimedOut.into()),
        Some("changed") => Err(ContextReadError::ApplicationChanged.into()),
        Some("too_large") => Err(ContextReadError::TooLarge.into()),
        _ => Err(ContextReadError::Unavailable.into()),
    }
}

fn bridge_directory(application: &ApplicationInfo) -> Result<Option<PathBuf>> {
    require_bound_identity(application)?;
    if identity::status(application) != 1 {
        return Err(ContextReadError::ApplicationChanged.into());
    }
    let focused_title = query_editor_project_window(application)
        .ok()
        .filter(|value| value.get("status").and_then(|v| v.as_str()) == Some("ok"))
        .and_then(|value| {
            value
                .get("title")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        });
    let resolved = editor_bridge::read_directory_for_application(
        application,
        focused_title.as_deref(),
        macos_process_belongs_to,
    );
    if identity::status(application) != 1 {
        return Err(ContextReadError::ApplicationChanged.into());
    }
    Ok(resolved)
}

fn macos_process_belongs_to(report: &EditorBridgeReport, application: &ApplicationInfo) -> bool {
    identity::belongs_to(report.extension_pid, application.pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_capture_rejects_unbound_identity_and_unsupported_apps() {
        let mut app = ApplicationInfo {
            bundle_id: "com.jetbrains.intellij".into(),
            name: "IDEA".into(),
            pid: 1,
            instance_id: None,
        };
        assert_eq!(
            application_directory(&app)
                .unwrap_err()
                .downcast_ref::<ContextReadError>(),
            Some(&ContextReadError::ApplicationChanged)
        );
        app.bundle_id = "com.microsoft.VSCode".into();
        assert_eq!(
            application_directory(&app)
                .unwrap_err()
                .downcast_ref::<ContextReadError>(),
            Some(&ContextReadError::ApplicationChanged)
        );
        app.bundle_id = "com.openai.codex".into();
        assert!(application_directory(&app).unwrap().is_none());
    }

    #[test]
    fn process_ancestry_matches_self_and_rejects_unrelated_or_missing_pids() {
        let self_pid = i32::try_from(std::process::id()).unwrap();
        assert!(identity::belongs_to(self_pid, self_pid));
        assert!(!identity::belongs_to(0, self_pid));
        assert!(!identity::belongs_to(self_pid, 0));
        assert!(!identity::belongs_to(i32::MAX, self_pid));
    }
}
