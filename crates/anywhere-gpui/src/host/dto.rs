pub use anywhere_core::application::native_plugins::{
    NativePackageStatus as NativePackage, NativeWorkspaceVersion as PluginWorkspaceVersion,
    SameNativePackageVersion as NativePackageSameVersion,
};
pub use anywhere_core::application::ActivationInput;
pub use anywhere_core::features::application_history::model::SourceInstallation as AppHistoryInstallation;
pub use anywhere_core::features::browser::model::{
    BrowserAvailabilityState as BrowserWorkbenchAvailability,
    BrowserEntryKind as BrowserWorkbenchEntryKind, BrowserItem as BrowserWorkbenchItem,
    BrowserMode as BrowserWorkbenchMode, BrowserProfileSummary as BrowserWorkbenchProfile,
    BrowserQueryRequest as BrowserWorkbenchQueryRequest,
    BrowserWorkbenchInput as BrowserWorkbenchRouteInput,
    BrowserWorkbenchSnapshot as BrowserWorkbenchViewSnapshot,
};
pub use anywhere_core::features::clipboard::history::HistoryItem as ClipboardItem;
pub use anywhere_core::features::preview::PreviewResource as PreviewFile;
use anywhere_core::features::{
    application_history::model::{Notice as HistoryNotice, SourceMode},
    clipboard::service::HistoryNotice as ClipboardNotice,
};
pub use anywhere_platform::{BrowserKind, BrowserTabTarget};
pub use anywhere_protocol::native_bridge::{
    NativeDiagnostic as PluginWorkspaceDiagnostic,
    NativeDiagnosticTarget as PluginWorkspaceDiagnosticTarget,
    NativeHighlightSpan as PluginWorkspaceSpan, NativeSelection as PluginWorkspaceSelection,
    NativeSelectionDirection as PluginWorkspaceSelectionDirection,
    NativeTokenKind as PluginWorkspaceTokenKind,
};
pub use anywhere_protocol::native_plugin::{
    NativeAction as PluginWorkspaceAction, NativeActionKind as PluginWorkspaceActionKind,
    NativeCommandRuntime as NativePackageCommandRuntime, NativeMode as PluginWorkspaceMode,
    NativePermission as NativePackagePermission, NativeWorkspacePage as PluginWorkspacePage,
};
use anywhere_protocol::ExecutionSessionStatus;
use gpui_kit::SharedString;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    pub recording: bool,
    pub recording_enabled: bool,
    pub available: bool,
    pub paused_until_ms: Option<i64>,
    pub retention_days: u32,
    pub storage_usage: Option<(u32, u32)>,
    pub notice: Option<ClipboardNotice>,
    pub items: Vec<ClipboardItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppHistorySource {
    pub id: String,
    pub title: String,
    pub file_hint: String,
    pub action_enabled: bool,
    pub path: Option<PathBuf>,
    pub mode: SourceMode,
    pub application_path: Option<PathBuf>,
    pub installations: Vec<AppHistoryInstallation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppHistoryItem {
    pub id: String,
    pub object_key: String,
    pub source_id: String,
    pub title: String,
    pub value: String,
    pub kind: &'static str,
    pub can_open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppHistoryObjectAction {
    pub id: String,
    pub title: String,
    pub localized_titles: std::collections::BTreeMap<String, String>,
    pub enabled: bool,
}

pub use anywhere_core::application::ShortcutAction as ShortcutCatalogAction;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppHistorySnapshot {
    pub source_id: String,
    pub items: Vec<AppHistoryItem>,
    pub failed_sources: Vec<String>,
    pub notice: Option<HistoryNotice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionRow {
    pub id: String,
    pub title: String,
    pub directory: String,
    pub command: String,
    pub status: ExecutionSessionStatus,
    pub output_revision: i64,
    pub exit_code: Option<i32>,
    pub started_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    pub output_truncated: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionDetail {
    pub row: ExecutionRow,
    pub stdout: SharedString,
    pub stderr: SharedString,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebPackage {
    pub source_id: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub digest: String,
    pub entry: String,
    pub enabled: bool,
    pub available: bool,
    pub rollback: bool,
    pub builtin: bool,
    pub permission_count: usize,
    pub diagnostics: Vec<String>,
    pub open_action_id: Option<String>,
}

pub use anywhere_core::application::native_plugins::NativePackageReview;
pub use anywhere_core::application::web_plugins::WebPackageReview;
pub use anywhere_protocol::native_plugin::NativeCommand as NativePackageCommand;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebDocument {
    pub handle: String,
    pub origin: String,
    pub entry: String,
    pub title: String,
    pub builtin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginWorkspace {
    pub invocation_id: String,
    pub session_id: u32,
    pub title: String,
    pub localized_titles: BTreeMap<String, String>,
    pub page: PluginWorkspacePage,
    pub generation: u64,
    pub content_version: u64,
    pub input: String,
    pub output: Option<String>,
    pub mode: String,
    pub formula: String,
    pub formulas: BTreeMap<String, String>,
    pub indentation: u8,
    pub selection: PluginWorkspaceSelection,
    pub spans: Vec<PluginWorkspaceSpan>,
    pub output_spans: Vec<PluginWorkspaceSpan>,
    pub count: Option<u32>,
    pub diagnostics: Vec<PluginWorkspaceDiagnostic>,
    pub busy_action_id: Option<String>,
    pub composing: bool,
    pub edited: bool,
    pub cleared: bool,
    pub can_copy_result: bool,
    pub can_open_standalone: bool,
}
