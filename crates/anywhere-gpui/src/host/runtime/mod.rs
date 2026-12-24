use super::runtime_support::{
    app_history_object_action, app_history_sources_from, apply_preferences,
    clipboard_snapshot_from, execution_detail, execution_row, reconcile_access_at_startup,
    settings_snapshot_from, web_document, web_packages_from,
};
use super::{
    directory_access::DirectoryAccess,
    dto::{
        ActivationInput, AppHistoryItem, AppHistoryObjectAction, AppHistorySnapshot,
        AppHistorySource, ClipboardSnapshot, ExecutionDetail, ExecutionRow, NativePackage,
        PreviewFile, ShortcutCatalogAction, WebDocument, WebPackage, WebPackageReview,
    },
    login_item, ActionShortcutBinding, HostPreferences, ProductPaths,
};
use crate::settings::SettingsSnapshot;
use anyhow::{Context, Result};
use anywhere_core::application::frontend_runtime::{ApplicationRuntime, RuntimePaths};
use anywhere_core::application::{BindingResolution, ShortcutRoute};
use anywhere_core::features::application_history::model::{SourceMode, Target};
use anywhere_protocol::{ActionResult, GroupId, InputMode, LauncherState, Revision, SessionId};
use std::path::PathBuf;
#[cfg(test)]
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, Mutex,
};

mod actions;
mod app_history;
mod browser;
mod clipboard;
mod launcher;
mod native;
mod plugin_workspace;
mod settings;
mod tasks;
mod web;

pub use native::InspectedPackage;
pub(crate) use plugin_workspace::PluginWorkspacePasteDelivery;

pub type HostRequest<Reply, Failure = String> =
    tokio::sync::oneshot::Receiver<Result<Reply, Failure>>;

pub use settings::SettingsFailure;

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SettingsDiagnosticsSnapshot {
    pub snapshot_reads: u64,
    pub snapshot_builds: u64,
    pub preferences_reads: u64,
    pub presentation_reads: u64,
}

#[cfg(test)]
#[derive(Default)]
struct SettingsDiagnostics {
    snapshot_reads: AtomicU64,
    snapshot_builds: AtomicU64,
    preferences_reads: AtomicU64,
    presentation_reads: AtomicU64,
}

#[cfg(test)]
impl SettingsDiagnostics {
    fn snapshot(&self) -> SettingsDiagnosticsSnapshot {
        SettingsDiagnosticsSnapshot {
            snapshot_reads: self.snapshot_reads.load(Ordering::Relaxed),
            snapshot_builds: self.snapshot_builds.load(Ordering::Relaxed),
            preferences_reads: self.preferences_reads.load(Ordering::Relaxed),
            presentation_reads: self.presentation_reads.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LauncherDiagnosticsSnapshot {
    pub wait_command_binding_calls: u64,
    pub execute_calls: Vec<(Revision, String)>,
    pub disposed_plugin_workspaces: Vec<String>,
}

#[cfg(test)]
#[derive(Default)]
struct LauncherDiagnostics {
    wait_command_binding_calls: AtomicU64,
    execute_calls: Mutex<Vec<(Revision, String)>>,
    disposed_plugin_workspaces: Mutex<Vec<String>>,
}

#[cfg(test)]
impl LauncherDiagnostics {
    fn snapshot(&self) -> LauncherDiagnosticsSnapshot {
        LauncherDiagnosticsSnapshot {
            wait_command_binding_calls: self.wait_command_binding_calls.load(Ordering::Relaxed),
            execute_calls: self
                .execute_calls
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default(),
            disposed_plugin_workspaces: self
                .disposed_plugin_workspaces
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default(),
        }
    }
}

pub enum BrowserActionResult {
    Opened,
    Copied,
    Closed(String),
}

/// Owns the Tokio runtime and the shared, frontend-neutral application runtime.
/// GPUI never runs blocking Core or platform work on its render thread.
pub struct LiveLauncher {
    runtime: Option<tokio::runtime::Runtime>,
    runtime_owner: Option<Arc<LiveLauncher>>,
    application: Arc<ApplicationRuntime>,
    native_application: Option<Arc<anywhere_core::application::Application>>,
    session_id: AtomicU32,
    preferences_path: PathBuf,
    explicit_data_directory: bool,
    directory_access: Arc<DirectoryAccess>,
    search_access_error: Arc<Mutex<Option<String>>>,
    preferences_write: Arc<tokio::sync::Mutex<()>>,
    preferences_cache: Arc<Mutex<HostPreferences>>,
    settings_cache: Arc<Mutex<SettingsSnapshot>>,
    #[cfg(test)]
    settings_diagnostics: Arc<SettingsDiagnostics>,
    #[cfg(test)]
    launcher_diagnostics: Arc<LauncherDiagnostics>,
    #[cfg(test)]
    synchronous_requests: Arc<AtomicBool>,
}

impl LiveLauncher {
    pub fn open() -> Result<Self> {
        let paths = ProductPaths::discover()?;
        Self::open_with_isolation(&paths.runtime_paths(), paths.explicit_data_directory)
    }

    pub fn open_at(paths: RuntimePaths) -> Result<Self> {
        Self::open_with_isolation(&paths, true)
    }

    fn open_with_isolation(paths: &RuntimePaths, explicit_data_directory: bool) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(16)
            .thread_keep_alive(std::time::Duration::from_secs(15))
            .thread_name("anywhere-core")
            .enable_all()
            .build()
            .context("create Core runtime")?;
        Self::open_with_runtime(paths, explicit_data_directory, runtime)
    }

    #[cfg(test)]
    pub(crate) fn open_at_with_manual_runtime(paths: RuntimePaths) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("create test Core runtime")?;
        Self::open_with_runtime(&paths, true, runtime)
    }

    #[cfg(test)]
    pub(crate) fn drive_runtime_for_test(&self, duration: std::time::Duration) {
        self.runtime()
            .block_on(async move { tokio::time::sleep(duration).await });
    }

    #[cfg(test)]
    pub(crate) fn enable_synchronous_requests_for_test(&self) {
        self.synchronous_requests.store(true, Ordering::Release);
    }

    #[cfg(test)]
    pub(crate) fn enter_runtime_for_test<Output>(
        &self,
        operation: impl FnOnce() -> Output,
    ) -> Output {
        let _entered = self.runtime().enter();
        operation()
    }

    fn open_with_runtime(
        paths: &RuntimePaths,
        explicit_data_directory: bool,
        runtime: tokio::runtime::Runtime,
    ) -> Result<Self> {
        let application = {
            let _entered = runtime.enter();
            let application = ApplicationRuntime::open(paths.clone())?;
            application.set_web_ui_supported(cfg!(feature = "legacy-webview"));
            application
        };
        let preferences_path = paths.data_directory.join("settings.json");
        let preferences = HostPreferences::load(&preferences_path)?;
        let directory_access = Arc::new(DirectoryAccess::new(
            paths
                .data_directory
                .join("search-access")
                .join("bookmarks.json"),
        ));
        let (authorized_roots, access_error) =
            reconcile_access_at_startup(&directory_access, &preferences);
        apply_preferences(&application, &preferences, &authorized_roots)?;
        {
            let _entered = runtime.enter();
            configure_application_search_paths(&application, &preferences);
        }
        #[cfg(test)]
        let settings_diagnostics = Arc::new(SettingsDiagnostics::default());
        let settings_cache = settings_snapshot_from(&application)?;
        #[cfg(test)]
        settings_diagnostics
            .snapshot_builds
            .fetch_add(1, Ordering::Relaxed);
        Ok(Self {
            runtime: Some(runtime),
            runtime_owner: None,
            application,
            native_application: None,
            session_id: AtomicU32::new(0),
            preferences_path,
            explicit_data_directory,
            directory_access,
            search_access_error: Arc::new(Mutex::new(access_error)),
            preferences_write: Arc::new(tokio::sync::Mutex::new(())),
            preferences_cache: Arc::new(Mutex::new(preferences)),
            settings_cache: Arc::new(Mutex::new(settings_cache)),
            #[cfg(test)]
            settings_diagnostics,
            #[cfg(test)]
            launcher_diagnostics: Arc::new(LauncherDiagnostics::default()),
            #[cfg(test)]
            synchronous_requests: Arc::new(AtomicBool::new(false)),
        })
    }

    pub(crate) fn tool_window(
        self: &Arc<Self>,
        handle: &str,
    ) -> Result<(Arc<Self>, Arc<LauncherState>, String)> {
        let (application, state, invocation) = self.application.tool_window(handle)?;
        let window = self.fork_child(application, None, state.session_id);
        Ok((window, state, invocation))
    }

    pub(crate) fn standalone_tool_window(self: &Arc<Self>) -> Result<Arc<Self>> {
        let application = self.window_application();
        let (child_application, session_id) = application.standalone_tool_session()?;
        Ok(self.fork_child(
            self.application.clone(),
            Some(child_application),
            session_id,
        ))
    }

    pub(super) fn fork_child(
        self: &Arc<Self>,
        application: Arc<ApplicationRuntime>,
        native_application: Option<Arc<anywhere_core::Application>>,
        session_id: SessionId,
    ) -> Arc<Self> {
        Arc::new(Self {
            runtime: None,
            runtime_owner: Some(self.clone()),
            application,
            native_application,
            session_id: AtomicU32::new(session_id),
            preferences_path: self.preferences_path.clone(),
            explicit_data_directory: self.explicit_data_directory,
            directory_access: self.directory_access.clone(),
            search_access_error: self.search_access_error.clone(),
            preferences_write: self.preferences_write.clone(),
            preferences_cache: self.preferences_cache.clone(),
            settings_cache: self.settings_cache.clone(),
            #[cfg(test)]
            settings_diagnostics: self.settings_diagnostics.clone(),
            #[cfg(test)]
            launcher_diagnostics: self.launcher_diagnostics.clone(),
            #[cfg(test)]
            synchronous_requests: self.synchronous_requests.clone(),
        })
    }

    pub fn session_id(&self) -> SessionId {
        self.session_id.load(Ordering::Acquire)
    }

    pub fn data_directory(&self) -> &std::path::Path {
        &self.application.paths().data_directory
    }

    pub fn app_history_adapters_directory(&self) -> PathBuf {
        self.data_directory().join("application-history-sources")
    }

    pub(crate) fn web_runtime(&self) -> Arc<ApplicationRuntime> {
        self.application.clone()
    }

    pub fn preferences(&self) -> Result<HostPreferences> {
        #[cfg(test)]
        self.settings_diagnostics
            .preferences_reads
            .fetch_add(1, Ordering::Relaxed);
        anywhere_core::core::sync::lock_state(&self.preferences_cache, "preferences_cache")
            .map(|preferences| preferences.clone())
    }

    pub fn presentation_preferences(&self) -> Result<super::PresentationPreferences> {
        #[cfg(test)]
        self.settings_diagnostics
            .presentation_reads
            .fetch_add(1, Ordering::Relaxed);
        anywhere_core::core::sync::lock_state(&self.preferences_cache, "preferences_cache")
            .map(|preferences| preferences.presentation())
    }

    #[cfg(test)]
    pub fn settings_diagnostics(&self) -> SettingsDiagnosticsSnapshot {
        self.settings_diagnostics.snapshot()
    }

    #[cfg(test)]
    pub fn launcher_diagnostics(&self) -> LauncherDiagnosticsSnapshot {
        self.launcher_diagnostics.snapshot()
    }

    pub fn search_access_error(&self) -> Option<String> {
        anywhere_core::core::sync::lock_state(&self.search_access_error, "search_access_error")
            .ok()
            .and_then(|error| error.clone())
    }

    fn request<Reply: Send + 'static>(
        &self,
        operation: impl std::future::Future<Output = anyhow::Result<Reply>> + Send + 'static,
    ) -> HostRequest<Reply> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.runtime().spawn(async move {
            let _ = sender.send(operation.await.map_err(|error| format!("{error:#}")));
        });
        receiver
    }

    fn blocking_request<Reply: Send + 'static>(
        &self,
        operation: impl FnOnce() -> anyhow::Result<Reply> + Send + 'static,
    ) -> HostRequest<Reply> {
        #[cfg(test)]
        if self.synchronous_requests.load(Ordering::Acquire) {
            let result = operation().map_err(|error| {
                let locale = anywhere_core::core::sync::lock_state(
                    &self.preferences_cache,
                    "preferences_cache",
                )
                .map(|preferences| preferences.ui_language.locale())
                .unwrap_or(crate::l10n::Locale::En);
                super::directory_access::localized_error(&error, locale)
            });
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let _ = sender.send(result);
            return receiver;
        }
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let preferences = self.preferences_cache.clone();
        self.runtime().spawn_blocking(move || {
            let result = operation().map_err(|error| {
                let locale =
                    anywhere_core::core::sync::lock_state(&preferences, "preferences_cache")
                        .map(|preferences| preferences.ui_language.locale())
                        .unwrap_or(crate::l10n::Locale::En);
                super::directory_access::localized_error(&error, locale)
            });
            let _ = sender.send(result);
        });
        receiver
    }

    fn runtime(&self) -> &tokio::runtime::Runtime {
        self.runtime.as_ref().unwrap_or_else(|| {
            self.runtime_owner
                .as_ref()
                .expect("tool runtime owner")
                .runtime()
        })
    }
}

fn configure_application_search_paths(
    application: &ApplicationRuntime,
    preferences: &HostPreferences,
) {
    if !crate::platform::capabilities::APPLICATION_SEARCH_FILE_EXTENSIONS.is_empty() {
        application
            .application()
            .configure_application_search_paths(
                preferences
                    .application_search_paths
                    .iter()
                    .map(PathBuf::from)
                    .collect(),
            );
    }
}

impl Drop for LiveLauncher {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // Application shutdown must not block the AppKit/GPUI main thread
            // while long-running Core work or native helpers finish.
            runtime.shutdown_background();
        }
    }
}
