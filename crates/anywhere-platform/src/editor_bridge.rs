//! Bounded reader and validator for local editor companion workspace reports.
use crate::{paths, ApplicationInfo};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BRIDGE_FILES: usize = 64;
const MAX_BRIDGE_FILE_BYTES: usize = 32 * 1024;
const MAX_WORKSPACE_ROOTS: usize = 32;
const MAX_SESSION_ID_BYTES: usize = 128;
const FOCUS_GRACE_MS: i64 = 2_500;
const FUTURE_CLOCK_SKEW_MS: i64 = 5_000;

pub(crate) const BRIDGE_PROTOCOL_VERSION: u32 = 1;
pub(crate) const COMPANION_ADAPTER_ID: &str = "vscode-companion";
pub(crate) const BRIDGE_ENV_DIR: &str = "ANYWHERE_EDITOR_CONTEXT_DIR";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditorBridgeReport {
    pub protocol_version: u32,
    pub adapter_id: String,
    pub session_id: String,
    pub bundle_id: String,
    pub extension_pid: i32,
    #[serde(default)]
    pub parent_pid: Option<i32>,
    #[serde(default)]
    pub window_focused: bool,
    #[serde(default)]
    pub focus_generation: u64,
    #[serde(default)]
    pub focused_at_ms: Option<i64>,
    #[serde(default)]
    pub focus_lost_at_ms: Option<i64>,
    #[serde(default)]
    pub remote_name: Option<String>,
    #[serde(default)]
    pub workspace_name: Option<String>,
    #[serde(default)]
    pub workspace_file: Option<String>,
    #[serde(default)]
    pub workspace_roots: Vec<String>,
    #[serde(default)]
    pub active_file_path: Option<String>,
    #[serde(default)]
    pub window_title_hint: Option<String>,
    #[serde(default)]
    pub unavailable_reason: Option<String>,
    pub observed_at_ms: i64,
    pub expires_at_ms: i64,
}

pub(crate) fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(i64::MAX)
}

pub(crate) fn sessions_directory() -> Option<PathBuf> {
    let override_dir = std::env::var_os(BRIDGE_ENV_DIR);
    resolve_sessions_directory(override_dir.as_deref(), paths::configuration_directory())
}

pub(crate) fn resolve_sessions_directory(
    env_override: Option<&OsStr>,
    configuration_directory: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(raw) = env_override {
        if raw.is_empty() {
            return None;
        }
        let path = PathBuf::from(raw);
        let has_parent_ref = path
            .components()
            .any(|component| component == Component::ParentDir);
        if !path.is_absolute() || path.parent().is_none() || has_parent_ref {
            return None;
        }
        return Some(path);
    }
    configuration_directory.map(|dir| dir.join("Anywhere").join("editor-context").join("sessions"))
}

pub(crate) fn read_directory_for_application(
    application: &ApplicationInfo,
    focused_window_title: Option<&str>,
    verify_process: impl Fn(&EditorBridgeReport, &ApplicationInfo) -> bool,
) -> Option<PathBuf> {
    let dir = sessions_directory()?;
    read_directory_from_dir(
        &dir,
        application,
        now_ms(),
        focused_window_title,
        verify_process,
    )
}

pub(crate) fn read_directory_from_dir(
    dir: &Path,
    application: &ApplicationInfo,
    now_ms: i64,
    focused_window_title: Option<&str>,
    verify_process: impl Fn(&EditorBridgeReport, &ApplicationInfo) -> bool,
) -> Option<PathBuf> {
    let reports = read_reports(dir);
    resolve_directory_from_reports(
        application,
        &reports,
        now_ms,
        focused_window_title,
        verify_process,
    )
}

fn read_reports(dir: &Path) -> Vec<EditorBridgeReport> {
    let Ok(dir_meta) = std::fs::symlink_metadata(dir) else {
        return Vec::new();
    };
    if !dir_meta.is_dir() || !is_private_metadata(&dir_meta) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut reports = Vec::new();
    for entry in entries.take(MAX_BRIDGE_FILES) {
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') || !file_name.ends_with(".json") {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() || !is_private_metadata(&meta) {
            continue;
        }
        let Ok(file) = paths::open_regular_read(&path) else {
            continue;
        };
        if let Some(report) = parse_report_file(file) {
            reports.push(report);
        }
    }
    reports
}

fn parse_report_file(file: File) -> Option<EditorBridgeReport> {
    let mut buffer = Vec::new();
    let mut bounded = file.take((MAX_BRIDGE_FILE_BYTES + 1) as u64);
    if bounded.read_to_end(&mut buffer).is_err() || buffer.len() > MAX_BRIDGE_FILE_BYTES {
        return None;
    }
    serde_json::from_slice(&buffer).ok()
}

#[cfg(unix)]
fn is_private_metadata(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    let current_uid = unsafe { libc::geteuid() };
    metadata.uid() == current_uid && (metadata.mode() & 0o022) == 0
}

#[cfg(not(unix))]
fn is_private_metadata(_metadata: &std::fs::Metadata) -> bool {
    true
}

pub(crate) fn resolve_directory_from_reports(
    application: &ApplicationInfo,
    reports: &[EditorBridgeReport],
    now_ms: i64,
    focused_window_title: Option<&str>,
    verify_process: impl Fn(&EditorBridgeReport, &ApplicationInfo) -> bool,
) -> Option<PathBuf> {
    if !crate::editor_context::supports_editor_bridge(&application.bundle_id) {
        return None;
    }
    let eligible: Vec<&EditorBridgeReport> = reports
        .iter()
        .filter(|report| is_eligible_report(report, application, now_ms, &verify_process))
        .collect();
    let selected = select_focused_report(&eligible, now_ms, focused_window_title)?;
    extract_workspace_directory(selected)
}

fn is_eligible_report(
    report: &EditorBridgeReport,
    application: &ApplicationInfo,
    now_ms: i64,
    verify_process: &impl Fn(&EditorBridgeReport, &ApplicationInfo) -> bool,
) -> bool {
    report.protocol_version == BRIDGE_PROTOCOL_VERSION
        && report.adapter_id == COMPANION_ADAPTER_ID
        && !report.session_id.is_empty()
        && report.session_id.len() <= MAX_SESSION_ID_BYTES
        && report.bundle_id == application.bundle_id
        && report.extension_pid > 0
        && report.expires_at_ms > now_ms
        && report.observed_at_ms <= now_ms.saturating_add(FUTURE_CLOCK_SKEW_MS)
        && verify_process(report, application)
}

fn select_focused_report<'a>(
    candidates: &[&'a EditorBridgeReport],
    now_ms: i64,
    focused_window_title: Option<&str>,
) -> Option<&'a EditorBridgeReport> {
    let active: Vec<&'a EditorBridgeReport> = candidates
        .iter()
        .copied()
        .filter(|report| report.window_focused && report.focus_lost_at_ms.is_none())
        .collect();
    if !active.is_empty() {
        return pick_unique_report(&active, focused_window_title, true, |report| {
            (
                report.focused_at_ms.unwrap_or(report.observed_at_ms),
                report.focus_generation,
            )
        });
    }
    let recent: Vec<&'a EditorBridgeReport> = candidates
        .iter()
        .copied()
        .filter(|report| {
            !report.window_focused
                && report.focus_lost_at_ms.is_some_and(|lost_at| {
                    lost_at <= now_ms.saturating_add(FUTURE_CLOCK_SKEW_MS)
                        && now_ms.saturating_sub(lost_at) <= FOCUS_GRACE_MS
                })
        })
        .collect();
    if recent.is_empty() {
        return None;
    }
    pick_unique_report(&recent, focused_window_title, false, |report| {
        (
            report.focus_lost_at_ms.unwrap_or(i64::MIN),
            report.focus_generation,
        )
    })
}

fn focused_workspace_title(title: &str) -> Option<&str> {
    if title.trim().is_empty()
        || title.contains(['\n', '\r'])
        || matches!(
            title,
            "Visual Studio Code"
                | "Visual Studio Code - Insiders"
                | "Cursor"
                | "Windsurf"
                | "VSCodium"
        )
    {
        return None;
    }
    let segments: Vec<&str> = if title.contains(" — ") {
        title.split(" — ").collect()
    } else if title.contains(" – ") {
        title.split(" – ").collect()
    } else if title.contains(" - ") {
        let stripped = [
            " - Visual Studio Code - Insiders",
            " - Visual Studio Code",
            " - Cursor",
            " - Windsurf",
            " - VSCodium",
        ]
        .iter()
        .find_map(|suffix| title.strip_suffix(suffix));
        if let Some(prefix) = stripped {
            return prefix.rsplit(" - ").next().filter(|part| !part.is_empty());
        }
        title.split(" - ").collect()
    } else {
        return None;
    };
    if segments.len() < 2 {
        return None;
    }
    segments
        .get(segments.len() - 2)
        .copied()
        .filter(|segment| !segment.is_empty())
}

fn pick_unique_report<'a>(
    candidates: &[&'a EditorBridgeReport],
    focused_window_title: Option<&str>,
    allow_untitled_fallback: bool,
    rank: impl Fn(&EditorBridgeReport) -> (i64, u64),
) -> Option<&'a EditorBridgeReport> {
    if let Some(title) = focused_window_title.filter(|title| !title.is_empty()) {
        let workspace_title = focused_workspace_title(title)?;
        let title_matches: Vec<&'a EditorBridgeReport> = candidates
            .iter()
            .copied()
            .filter(|report| {
                report
                    .workspace_name
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .is_some_and(|name| name == workspace_title)
            })
            .collect();
        if title_matches.is_empty() {
            return None;
        }
        if title_matches.len() == 1 {
            return Some(title_matches[0]);
        }
        return pick_highest_ranked(&title_matches, rank);
    }
    if !allow_untitled_fallback {
        return None;
    }
    if candidates.len() == 1 {
        return Some(candidates[0]);
    }
    pick_highest_ranked(candidates, rank)
}

fn pick_highest_ranked<'a>(
    candidates: &[&'a EditorBridgeReport],
    rank: impl Fn(&EditorBridgeReport) -> (i64, u64),
) -> Option<&'a EditorBridgeReport> {
    let mut ranked: Vec<((i64, u64), &'a EditorBridgeReport)> = candidates
        .iter()
        .copied()
        .map(|report| (rank(report), report))
        .collect();
    ranked.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    if ranked.len() >= 2 && ranked[0].0 == ranked[1].0 {
        return None;
    }
    Some(ranked[0].1)
}

fn extract_workspace_directory(report: &EditorBridgeReport) -> Option<PathBuf> {
    if report.unavailable_reason.is_some() {
        return None;
    }
    if report
        .remote_name
        .as_deref()
        .is_some_and(|name| !name.trim().is_empty())
    {
        return None;
    }
    if report.workspace_roots.is_empty() || report.workspace_roots.len() > MAX_WORKSPACE_ROOTS {
        return None;
    }
    let mut roots: Vec<PathBuf> = Vec::with_capacity(report.workspace_roots.len());
    for raw in &report.workspace_roots {
        if raw.is_empty() || raw.contains('\0') {
            return None;
        }
        let path = Path::new(raw);
        if !path.is_absolute() {
            return None;
        }
        let canonical = path.canonicalize().ok()?;
        if !canonical.is_dir() {
            return None;
        }
        if !roots.iter().any(|known| known == &canonical) {
            roots.push(canonical);
        }
    }
    match roots.as_slice() {
        [] => None,
        [single] => Some(single.clone()),
        _ => resolve_multi_root(&roots, report.active_file_path.as_deref()),
    }
}

fn resolve_multi_root(roots: &[PathBuf], active_file_path: Option<&str>) -> Option<PathBuf> {
    let raw = active_file_path?.trim();
    if raw.is_empty() || raw.contains('\0') {
        return None;
    }
    let file = Path::new(raw);
    if !file.is_absolute() {
        return None;
    }
    let canonical_file = file.canonicalize().ok()?;
    let mut matches: Vec<(usize, &PathBuf)> = roots
        .iter()
        .filter(|root| canonical_file.starts_with(root))
        .map(|root| (root.components().count(), root))
        .collect();
    if matches.is_empty() {
        return None;
    }
    matches.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    if matches.len() >= 2 && matches[0].0 == matches[1].0 {
        return None;
    }
    Some(matches[0].1.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vscode_app() -> ApplicationInfo {
        ApplicationInfo {
            bundle_id: "com.microsoft.VSCode".into(),
            name: "Visual Studio Code".into(),
            pid: 4200,
            instance_id: Some("proc:100:1".into()),
        }
    }

    fn report_for(session_id: &str, root: &Path) -> EditorBridgeReport {
        EditorBridgeReport {
            protocol_version: BRIDGE_PROTOCOL_VERSION,
            adapter_id: COMPANION_ADAPTER_ID.into(),
            session_id: session_id.into(),
            bundle_id: "com.microsoft.VSCode".into(),
            extension_pid: 4201,
            parent_pid: Some(4200),
            window_focused: true,
            focus_generation: 1,
            focused_at_ms: Some(1_000),
            focus_lost_at_ms: None,
            remote_name: None,
            workspace_name: root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            workspace_file: None,
            workspace_roots: vec![root.to_string_lossy().into_owned()],
            active_file_path: None,
            window_title_hint: None,
            unavailable_reason: None,
            observed_at_ms: 1_000,
            expires_at_ms: 100_000,
        }
    }

    fn always_same_process(report: &EditorBridgeReport, app: &ApplicationInfo) -> bool {
        report.parent_pid == Some(app.pid) || report.extension_pid == app.pid
    }

    #[test]
    fn env_override_rejects_relative_or_parent_traversal_paths() {
        let base = Some(PathBuf::from("/tmp/config"));
        assert_eq!(
            resolve_sessions_directory(None, base.clone()),
            Some(PathBuf::from(
                "/tmp/config/Anywhere/editor-context/sessions"
            ))
        );
        assert!(resolve_sessions_directory(Some(OsStr::new("")), base.clone()).is_none());
        assert!(
            resolve_sessions_directory(Some(OsStr::new("relative/dir")), base.clone()).is_none()
        );
        assert!(resolve_sessions_directory(Some(OsStr::new("/tmp/../escape")), base).is_none());
        let valid = tempfile::tempdir().unwrap();
        assert_eq!(
            resolve_sessions_directory(Some(valid.path().as_os_str()), None),
            Some(valid.path().to_path_buf())
        );
    }

    #[test]
    fn multi_window_focus_grace_and_remote_and_multi_root_contracts_are_enforced() {
        let temp = tempfile::tempdir().unwrap();
        let alpha = temp.path().join("alpha");
        let beta = temp.path().join("beta");
        let outside = temp.path().join("outside");
        std::fs::create_dir(&alpha).unwrap();
        std::fs::create_dir(&beta).unwrap();
        std::fs::create_dir(&outside).unwrap();
        let alpha_canon = alpha.canonicalize().unwrap();
        let beta_canon = beta.canonicalize().unwrap();
        let beta_file = beta.join("main.rs");
        std::fs::write(&beta_file, "fn main() {}").unwrap();
        let app = vscode_app();

        // Two unfocused reports: only the one deactivated within FOCUS_GRACE_MS wins.
        let mut stale_a = report_for("win-a", &alpha);
        stale_a.window_focused = false;
        stale_a.focus_lost_at_ms = Some(10_000);
        let mut recent_b = report_for("win-b", &beta);
        recent_b.window_focused = false;
        recent_b.focus_lost_at_ms = Some(19_000);
        recent_b.focus_generation = 2;

        let dir = temp.path().join("sessions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("win-a.json"),
            serde_json::to_vec(&stale_a).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.join("win-b.json"),
            serde_json::to_vec(&recent_b).unwrap(),
        )
        .unwrap();

        assert_eq!(
            read_directory_from_dir(
                &dir,
                &app,
                20_000,
                Some("main.rs — beta — Visual Studio Code"),
                always_same_process
            ),
            Some(beta_canon.clone())
        );
        // Without a reliable focused window title, unfocused grace-period reports are not guessed.
        assert_eq!(
            read_directory_from_dir(&dir, &app, 20_000, None, always_same_process),
            None
        );
        // Past the focus grace window, neither stale unfocused window is guessed.
        assert_eq!(
            read_directory_from_dir(&dir, &app, 25_000, None, always_same_process),
            None
        );

        // Multi-root workspace never guesses roots[0] without an active file inside one root.
        let mut multi = report_for("win-multi", &alpha);
        multi.workspace_roots = vec![
            alpha.to_string_lossy().into_owned(),
            beta.to_string_lossy().into_owned(),
        ];
        multi.active_file_path = None;
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[multi.clone()],
                2_000,
                None,
                always_same_process
            ),
            None
        );
        // An active file outside all declared roots also refuses to pick roots[0].
        let outside_file = outside.join("notes.md");
        std::fs::write(&outside_file, "hi").unwrap();
        multi.active_file_path = Some(outside_file.to_string_lossy().into_owned());
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[multi.clone()],
                2_000,
                None,
                always_same_process
            ),
            None
        );
        // An active file inside beta resolves specifically to beta.
        multi.active_file_path = Some(beta_file.to_string_lossy().into_owned());
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[multi.clone()],
                2_000,
                None,
                always_same_process
            ),
            Some(beta_canon)
        );

        // Broken multi-root entry fails closed instead of downgrading to the remaining root.
        multi.workspace_roots = vec![
            temp.path().join("missing").to_string_lossy().into_owned(),
            alpha.to_string_lossy().into_owned(),
        ];
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[multi.clone()],
                2_000,
                None,
                always_same_process
            ),
            None
        );

        // Remote SSH/WSL reports never turn into a local directory.
        let mut remote = report_for("win-remote", &alpha);
        remote.remote_name = Some("ssh-remote".into());
        assert_eq!(
            resolve_directory_from_reports(&app, &[remote], 2_000, None, always_same_process),
            None
        );

        // Unrelated PID or mismatched bundle ID is rejected even when focused.
        let mut other_pid = report_for("win-other", &alpha);
        other_pid.parent_pid = Some(9999);
        other_pid.extension_pid = 9998;
        assert_eq!(
            resolve_directory_from_reports(&app, &[other_pid], 2_000, None, always_same_process),
            None
        );
        let mut wrong_bundle = report_for("win-cursor", &alpha);
        wrong_bundle.bundle_id = "com.todesktop.230313mzl4w4u92".into();
        assert_eq!(
            resolve_directory_from_reports(&app, &[wrong_bundle], 2_000, None, always_same_process,),
            None
        );

        // Tie between two equally active windows without title disambiguation refuses to guess.
        let mut tie_a = report_for("tie-a", &alpha);
        tie_a.focused_at_ms = Some(5_000);
        let mut tie_b = report_for("tie-b", &beta);
        tie_b.focused_at_ms = Some(5_000);
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[tie_a.clone(), tie_b.clone()],
                6_000,
                None,
                always_same_process,
            ),
            None
        );
        // With an OS focused window title matching alpha uniquely, alpha wins.
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[tie_a, tie_b],
                6_000,
                Some("README.md — alpha — Visual Studio Code"),
                always_same_process,
            ),
            Some(alpha_canon)
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlink_and_world_writable_bridge_entries_are_rejected() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let app = vscode_app();
        let report = report_for("win-1", &workspace);

        let dir = temp.path().join("sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let valid_file = temp.path().join("outside.json");
        std::fs::write(&valid_file, serde_json::to_vec(&report).unwrap()).unwrap();
        symlink(&valid_file, dir.join("sym.json")).unwrap();
        assert_eq!(
            read_directory_from_dir(&dir, &app, 2_000, None, always_same_process),
            None
        );

        let shared_file = dir.join("world.json");
        std::fs::write(&shared_file, serde_json::to_vec(&report).unwrap()).unwrap();
        std::fs::set_permissions(&shared_file, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert_eq!(
            read_directory_from_dir(&dir, &app, 2_000, None, always_same_process),
            None
        );
    }

    #[test]
    fn corrupt_and_oversized_files_do_not_hide_valid_cursor_and_nested_multi_root_reports() {
        let temp = tempfile::tempdir().unwrap();
        let monorepo = temp.path().join("monorepo");
        let app_pkg = monorepo.join("packages").join("web");
        std::fs::create_dir_all(&app_pkg).unwrap();
        let nested_file = app_pkg.join("index.ts");
        std::fs::write(&nested_file, "export {};\n").unwrap();
        let app_pkg_canon = app_pkg.canonicalize().unwrap();

        let dir = temp.path().join("sessions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("00-corrupt.json"), b"{not json").unwrap();
        std::fs::write(
            dir.join("01-oversized.json"),
            vec![b' '; MAX_BRIDGE_FILE_BYTES + 128],
        )
        .unwrap();

        let mut cursor_report = report_for("cursor-win", &monorepo);
        cursor_report.bundle_id = "com.todesktop.230313mzl4w4u92".into();
        cursor_report.workspace_roots = vec![
            monorepo.to_string_lossy().into_owned(),
            app_pkg.to_string_lossy().into_owned(),
        ];
        cursor_report.active_file_path = Some(nested_file.to_string_lossy().into_owned());
        std::fs::write(
            dir.join("02-cursor.json"),
            serde_json::to_vec(&cursor_report).unwrap(),
        )
        .unwrap();

        let cursor_app = ApplicationInfo {
            bundle_id: "com.todesktop.230313mzl4w4u92".into(),
            name: "Cursor".into(),
            pid: 4200,
            instance_id: Some("proc:100:1".into()),
        };
        assert_eq!(
            read_directory_from_dir(&dir, &cursor_app, 2_000, None, always_same_process),
            Some(app_pkg_canon)
        );
    }

    #[test]
    fn unavailable_current_window_prevents_falling_back_to_other_window_in_grace_period() {
        let temp = tempfile::tempdir().unwrap();
        let alpha = temp.path().join("alpha");
        let beta = temp.path().join("beta");
        std::fs::create_dir(&alpha).unwrap();
        std::fs::create_dir(&beta).unwrap();
        let app = vscode_app();

        // Window B was recently unfocused (within FOCUS_GRACE_MS) with a valid project.
        let mut window_b = report_for("win-b", &beta);
        window_b.window_focused = false;
        window_b.focus_lost_at_ms = Some(19_500);
        window_b.focus_generation = 2;

        // Window A is currently focused and atomically published an unavailable state
        // (e.g. >32 roots) -> must NOT fall back to Window B.
        let mut window_a_focused = report_for("win-a", &alpha);
        window_a_focused.window_focused = true;
        window_a_focused.focus_lost_at_ms = None;
        window_a_focused.focused_at_ms = Some(20_000);
        window_a_focused.workspace_roots.clear();
        window_a_focused.unavailable_reason = Some("too_many_workspace_roots".into());
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[window_a_focused.clone(), window_b.clone()],
                20_500,
                None,
                always_same_process
            ),
            None
        );

        // Even after Window A loses focus to Anywhere (defocused more recently than Window B),
        // it still shadows Window B and returns None instead of guessing beta.
        let mut window_a_unfocused = window_a_focused;
        window_a_unfocused.window_focused = false;
        window_a_unfocused.focus_lost_at_ms = Some(20_100);
        window_a_unfocused.focus_generation = 3;
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[window_a_unfocused, window_b.clone()],
                20_500,
                None,
                always_same_process
            ),
            None
        );

        // If Window A failed to publish its unavailable report and removed its session file,
        // a focused window title identifying Window A must prevent falling back to Window B
        // during Window B's 2.5s focus grace period.
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                std::slice::from_ref(&window_b),
                20_500,
                Some("Workspace (Workspace) — Visual Studio Code"),
                always_same_process
            ),
            None
        );

        // Even if Window A failed both publish and removeSession (leaving a stale report for
        // an older workspace "legacy"), a focused window title for the new workspace prevents
        // selecting either the stale report or Window B.
        let mut stale_a = report_for("win-a", &alpha);
        stale_a.workspace_name = Some("legacy".into());
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[stale_a, window_b],
                20_500,
                Some("too-many-roots — Visual Studio Code"),
                always_same_process
            ),
            None
        );
    }

    #[test]
    fn title_matching_rejects_substrings_filename_collisions_untitled_and_tied_same_name_projects()
    {
        let temp = tempfile::tempdir().unwrap();
        let one_api = temp.path().join("one").join("api");
        let two_api = temp.path().join("two").join("api");
        let other = temp.path().join("other");
        std::fs::create_dir_all(&one_api).unwrap();
        std::fs::create_dir_all(&two_api).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let two_api_canon = two_api.canonicalize().unwrap();
        let app = vscode_app();

        // Unfocused window named "api" in grace period.
        let mut recent_api = report_for("win-one-api", &one_api);
        recent_api.window_focused = false;
        recent_api.focus_lost_at_ms = Some(19_500);
        recent_api.focus_generation = 2;

        // 1. Name containment, filename collisions, remote, and untitled titles must NOT match "api".
        for title in [
            None,
            Some(""),
            Some("Visual Studio Code"),
            Some("Visual Studio Code - Insiders"),
            Some("Untitled-1 — Visual Studio Code"),
            Some("api-client — Visual Studio Code"),
            Some("main.rs — api-client — Visual Studio Code"),
            Some("api.rs — other — Visual Studio Code"),
            Some("api — other — Visual Studio Code"),
            Some("api.rs — Visual Studio Code"),
            Some("main.rs — api [SSH: host] — Visual Studio Code"),
        ] {
            assert_eq!(
                resolve_directory_from_reports(
                    &app,
                    std::slice::from_ref(&recent_api),
                    20_000,
                    title,
                    always_same_process,
                ),
                None,
                "title={title:?}"
            );
        }

        // Exact workspace segment match in grace period resolves cleanly.
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                std::slice::from_ref(&recent_api),
                20_000,
                Some("lib.rs — api — Visual Studio Code"),
                always_same_process,
            ),
            Some(one_api.canonicalize().unwrap())
        );

        // 2. Same-name projects (/one/api vs /two/api): tied unfocused windows refuse to guess.
        let mut recent_two_api_tied = report_for("win-two-api", &two_api);
        recent_two_api_tied.window_focused = false;
        recent_two_api_tied.focus_lost_at_ms = Some(19_500);
        recent_two_api_tied.focus_generation = 2;
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[recent_api.clone(), recent_two_api_tied.clone()],
                20_000,
                Some("lib.rs — api — Visual Studio Code"),
                always_same_process,
            ),
            None
        );

        // Strictly newer focus_lost_at_ms or active focus breaks same-name tie deterministically.
        recent_two_api_tied.focus_lost_at_ms = Some(19_800);
        recent_two_api_tied.focus_generation = 3;
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[recent_api.clone(), recent_two_api_tied],
                20_000,
                Some("lib.rs — api — Visual Studio Code"),
                always_same_process,
            ),
            Some(two_api_canon.clone())
        );

        let mut active_two_api = report_for("win-two-api", &two_api);
        active_two_api.window_focused = true;
        active_two_api.focused_at_ms = Some(20_000);
        assert_eq!(
            resolve_directory_from_reports(
                &app,
                &[recent_api, active_two_api],
                20_000,
                Some("lib.rs - api - Visual Studio Code - Insiders"),
                always_same_process,
            ),
            Some(two_api_canon)
        );
    }
}
