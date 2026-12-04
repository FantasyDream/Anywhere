//! Frontend-neutral composition and state that is shared by native UI hosts.
//!
//! Frontend bridges may convert these domain values to their own transport DTOs,
//! but business policy, storage ownership and document lifecycles stay here.

use crate::features::{
    application_history::{model::SourceMode, service::HistoryService},
    browser::service::BrowserWorkbenchService,
    clipboard::service::HistoryService as ClipboardService,
};
use crate::{
    application::{
        builtin_registry,
        settings_service::{ModuleStatus, SettingsChange, SettingsService},
        web_plugins::{
            WebDispatchOutcome, WebDocumentBinding, WebHostAction, WebMessageSource,
            WebPackageReview, WebPackageStatus, WebPackageStore,
        },
        Application,
    },
    persistence::usage::SqliteUsageRepository,
};
use anyhow::{Context, Result};
use anywhere_platform::Platform;
use anywhere_protocol::web_plugin::WebPlatform;
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

/// Filesystem roots owned by one frontend process.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimePaths {
    pub data_directory: PathBuf,
    pub bundled_plugin_directory: PathBuf,
}

impl RuntimePaths {
    pub fn new(
        data_directory: impl Into<PathBuf>,
        bundled_plugin_directory: impl Into<PathBuf>,
    ) -> Self {
        Self {
            data_directory: data_directory.into(),
            bundled_plugin_directory: bundled_plugin_directory.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeErrorKind {
    InvalidRequest,
    Unavailable,
    Stale,
    NotAllowed,
    NotFound,
    Busy,
    Io,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeError {
    pub kind: RuntimeErrorKind,
    pub code: &'static str,
    pub message: String,
}

impl RuntimeError {
    pub fn new(kind: RuntimeErrorKind, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            code,
            message: message.into(),
        }
    }

    pub fn internal(error: impl fmt::Display) -> Self {
        Self::new(
            RuntimeErrorKind::Internal,
            "runtime.internal",
            error.to_string(),
        )
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeError {}

pub type RuntimeResult<T> = std::result::Result<T, RuntimeError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebPackageOperation {
    Enable,
    Disable,
    Uninstall,
    Rollback,
}

/// Metadata needed by a native web surface after a document has been bound.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebDocumentView {
    pub binding: WebDocumentBinding,
    pub origin: String,
    pub entry: String,
    pub title: String,
    pub builtin: bool,
}

/// Owns the services shared by the product frontend in one process.
///
/// `SettingsService` and `WebPackageStore` are synchronous. Their standard
/// mutexes are never retained across an await point. Web document open/resume
/// has a separate asynchronous mutex, while dispatch clones the document
/// binding before awaiting application work.
pub struct ApplicationRuntime {
    application: Arc<Application>,
    settings: Arc<Mutex<SettingsService>>,
    clipboard: Arc<ClipboardService>,
    history: Arc<HistoryService>,
    browser: Arc<BrowserWorkbenchService>,
    web_packages: Arc<Mutex<Option<WebPackageStore>>>,
    web_platform: Option<WebPlatform>,
    document: Mutex<Option<WebDocumentBinding>>,
    opening: tokio::sync::Mutex<()>,
    paths: RuntimePaths,
}

fn resolve_web_platform(platform: &dyn anywhere_platform::Platform) -> Option<WebPlatform> {
    match platform.web_platform_id() {
        Some("macos") => Some(WebPlatform::Macos),
        Some("windows") => Some(WebPlatform::Windows),
        _ => None,
    }
}

impl ApplicationRuntime {
    pub fn open(paths: RuntimePaths) -> Result<Arc<Self>> {
        Self::open_with_platform(paths, anywhere_platform::native_platform()?)
    }

    pub fn open_with_platform(
        paths: RuntimePaths,
        platform: Arc<dyn Platform>,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&paths.data_directory)?;
        let mut diagnostics = Vec::new();
        let history = match SqliteUsageRepository::open(&paths.data_directory.join("usage.sqlite3"))
        {
            Ok(history) => {
                Box::new(history) as Box<dyn crate::core::ranking::usage::UsageRepository>
            }
            Err(error) => {
                tracing::error!(error = %error, "usage_history_unavailable");
                diagnostics.push(format!(
                    "Usage history is unavailable; this session will not be saved: {error:#}"
                ));
                Box::new(crate::core::ranking::usage::MemoryUsage::default())
            }
        };
        let application = Arc::new(Application::new(
            platform,
            builtin_registry(),
            history,
            diagnostics,
        ));
        let settings = SettingsService::open(
            paths.data_directory.join("extensions.json"),
            application.as_ref(),
        )?;
        application.configure_web_storage(
            crate::persistence::module_storage::ModuleStorageHost::open(
                &paths.data_directory.join("web-storage.sqlite3"),
            )?,
        )?;

        let web_platform = resolve_web_platform(application.platform());
        let web_packages = match web_platform {
            Some(platform) => {
                let store = match WebPackageStore::open_with_builtins(
                    paths.data_directory.join("web-packages"),
                    platform,
                    crate::application::web_plugins::BUILTIN_WEB_PACKAGES,
                    application.as_ref(),
                ) {
                    Ok(store) => Some(store),
                    Err(error) => {
                        tracing::warn!(%error, "web_packages_unavailable");
                        application.publish_web_catalog(Default::default())?;
                        None
                    }
                };
                Mutex::new(store)
            }
            None => Mutex::new(None),
        };

        Ok(Arc::new(Self {
            application,
            clipboard: settings.clipboard(),
            history: settings.application_history()?,
            browser: settings.browser()?,
            settings: Arc::new(Mutex::new(settings)),
            web_packages: Arc::new(web_packages),
            web_platform,
            document: Mutex::new(None),
            opening: tokio::sync::Mutex::new(()),
            paths,
        }))
    }

    pub fn tool_window(
        &self,
        handle: &str,
    ) -> Result<(Arc<Self>, anywhere_protocol::LauncherState, String)> {
        let document = self.document(handle)?;
        let (application, state, invocation) = self.application.tool_window(&document)?;
        Ok((
            Arc::new(Self {
                application,
                settings: self.settings.clone(),
                clipboard: self.clipboard.clone(),
                history: self.history.clone(),
                browser: self.browser.clone(),
                paths: self.paths.clone(),
                web_packages: self.web_packages.clone(),
                web_platform: self.web_platform,
                document: Default::default(),
                opening: Default::default(),
            }),
            state,
            invocation,
        ))
    }

    pub fn clipboard(&self) -> Arc<ClipboardService> {
        self.clipboard.clone()
    }

    pub fn history_reader(&self) -> Arc<HistoryService> {
        self.history.clone()
    }

    pub fn browser_workbench(&self) -> Arc<BrowserWorkbenchService> {
        self.browser.clone()
    }

    pub fn settings_statuses(&self) -> RuntimeResult<Vec<ModuleStatus>> {
        Ok(self.settings()?.statuses())
    }

    pub fn change_feature(&self, change: SettingsChange) -> Result<()> {
        self.settings()?.change(&self.application, change)?;
        Ok(())
    }

    pub fn configure_application_history(
        &self,
        id: &str,
        mode: SourceMode,
        path: Option<&str>,
    ) -> Result<()> {
        self.settings()?
            .configure_application_history(&self.application, id, mode, path)
    }

    pub fn configure_application_history_application(
        &self,
        id: &str,
        path: Option<&str>,
    ) -> Result<()> {
        self.settings()?
            .configure_application_history_application(&self.application, id, path)
    }

    pub fn set_application_history_action_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.settings()?
            .set_application_history_action_enabled(&self.application, id, enabled)
    }

    pub fn configure_browser(&self, chrome: Option<bool>, edge: Option<bool>) -> Result<()> {
        self.settings()?
            .configure_browser(&self.application, chrome, edge)
    }

    pub fn paths(&self) -> &RuntimePaths {
        &self.paths
    }

    pub fn application(&self) -> &Arc<Application> {
        &self.application
    }

    fn settings(&self) -> RuntimeResult<MutexGuard<'_, SettingsService>> {
        self.settings.lock().map_err(|_| {
            RuntimeError::new(
                RuntimeErrorKind::Unavailable,
                "settings.unavailable",
                "Settings service unavailable",
            )
        })
    }

    fn web_packages(&self) -> RuntimeResult<MutexGuard<'_, Option<WebPackageStore>>> {
        self.web_packages.lock().map_err(|_| {
            RuntimeError::new(
                RuntimeErrorKind::Unavailable,
                "web.store_unavailable",
                "Web package store unavailable",
            )
        })
    }

    pub fn document(&self, handle: &str) -> RuntimeResult<WebDocumentBinding> {
        self.document
            .lock()
            .map_err(|_| {
                RuntimeError::new(
                    RuntimeErrorKind::Unavailable,
                    "web.document_unavailable",
                    "Web document state unavailable",
                )
            })?
            .as_ref()
            .filter(|binding| binding.runtime_id() == handle)
            .cloned()
            .ok_or_else(|| {
                RuntimeError::new(
                    RuntimeErrorKind::Stale,
                    "web.document_expired",
                    "Web document expired",
                )
            })
    }

    pub fn web_package_statuses(&self) -> Result<Vec<WebPackageStatus>> {
        self.web_packages()?
            .as_ref()
            .context("Web tools are unavailable")
            .map(WebPackageStore::statuses)
    }

    pub fn inspect_web_package(&self, path: &Path) -> Result<WebPackageReview> {
        self.web_packages()?
            .as_mut()
            .context("Web tools are unavailable")?
            .inspect(path)
    }

    pub fn cancel_web_review(&self, token: &str) -> Result<()> {
        self.web_packages()?
            .as_mut()
            .context("Web tools are unavailable")?
            .cancel_review(token);
        Ok(())
    }

    pub fn approve_web_package(&self, token: &str) -> Result<Vec<WebPackageStatus>> {
        self.web_packages()?
            .as_mut()
            .context("Web tools are unavailable")?
            .approve(self.application.as_ref(), token)?;
        self.web_package_statuses()
    }

    pub fn change_web_package(
        &self,
        id: &str,
        operation: WebPackageOperation,
    ) -> Result<Vec<WebPackageStatus>> {
        {
            let mut packages = self.web_packages()?;
            let store = packages.as_mut().context("Web tools are unavailable")?;
            match operation {
                WebPackageOperation::Enable => {
                    store.set_enabled(self.application.as_ref(), id, true)?;
                }
                WebPackageOperation::Disable => {
                    store.set_enabled(self.application.as_ref(), id, false)?;
                }
                WebPackageOperation::Uninstall => {
                    store.uninstall(self.application.as_ref(), id)?;
                }
                WebPackageOperation::Rollback => {
                    store.rollback(self.application.as_ref(), id)?;
                }
            }
        }
        self.web_package_statuses()
    }

    pub async fn open_web_document(
        &self,
        invocation_id: &str,
        resume_handle: Option<&str>,
    ) -> Result<WebDocumentBinding> {
        let platform = self
            .web_platform
            .context("Web tools are not enabled on this platform")?;
        let _opening = self.opening.lock().await;
        let binding = match resume_handle {
            Some(handle) => self.application.resume_web_document(
                &self.document(handle).map_err(anyhow::Error::new)?,
                platform,
            )?,
            None => self
                .application
                .bind_web_document(invocation_id, platform)?,
        };
        *self
            .document
            .lock()
            .map_err(|_| anyhow::anyhow!("Web document state unavailable"))? =
            Some(binding.clone());
        Ok(binding)
    }

    pub async fn open_web_document_view(
        &self,
        invocation_id: &str,
        resume_handle: Option<&str>,
    ) -> Result<WebDocumentView> {
        let binding = self.open_web_document(invocation_id, resume_handle).await?;
        let invocation = self
            .application
            .web_invocation(&binding, None)
            .context("Web invocation unavailable")?;
        let package = self
            .web_package_statuses()?
            .into_iter()
            .find(|package| {
                package.id == invocation.plugin_id
                    && package.enabled
                    && package.digest == binding.content_digest()
            })
            .context("Web package unavailable")?;
        Ok(WebDocumentView {
            origin: binding.origin().into(),
            entry: package.entry,
            title: package.name,
            builtin: package.builtin,
            binding,
        })
    }

    pub fn close_web_document(&self, handle: &str) -> Result<()> {
        let binding = self.document(handle).map_err(anyhow::Error::new)?;
        self.application.close_web_document(&binding)?;
        let mut current = self
            .document
            .lock()
            .map_err(|_| anyhow::anyhow!("Web document state unavailable"))?;
        if current
            .as_ref()
            .is_some_and(|binding| binding.runtime_id() == handle)
        {
            *current = None;
        }
        Ok(())
    }

    pub async fn dispatch_web_frame(
        &self,
        handle: &str,
        origin: &str,
        main_frame: bool,
        frame: &str,
    ) -> Result<WebDispatchOutcome> {
        let binding = self.document(handle).map_err(anyhow::Error::new)?;
        Ok(self
            .application
            .dispatch_web_outcome(
                &binding,
                WebMessageSource {
                    runtime_id: binding.runtime_id(),
                    document_epoch: binding.document_epoch(),
                    origin,
                    main_frame,
                },
                frame,
            )
            .await)
    }

    /// Recheck the binding immediately before the frontend applies a window intent.
    pub fn validate_web_host_action(&self, action: &WebHostAction) -> Result<()> {
        let binding = self.document(&action.handle)?;
        anyhow::ensure!(
            binding.document_epoch() == action.document_epoch,
            "Web document changed"
        );
        self.application.validate_web_document(&binding, None)
    }

    pub fn web_resource(&self, handle: &str, path: &str) -> Result<Vec<u8>> {
        let binding = self.document(handle).map_err(anyhow::Error::new)?;
        self.application.validate_web_document(&binding, None)?;
        let bytes = self
            .web_packages()?
            .as_ref()
            .context("Web tools are unavailable")?
            .resource(binding.content_digest(), path)?;
        self.application.validate_web_document(&binding, None)?;
        Ok(bytes)
    }

    pub async fn wait_web_state(&self, handle: &str, after: u64) -> Result<Option<String>> {
        let binding = self.document(handle).map_err(anyhow::Error::new)?;
        self.application
            .wait_web_state(&binding, after)
            .await
            .map_err(|_| anyhow::anyhow!("Plugin state unavailable"))
    }

    pub async fn query_web_list(
        &self,
        invocation_id: &str,
        query: &str,
        revision: u64,
    ) -> Result<anywhere_protocol::web_plugin::WebListSnapshot> {
        self.application
            .query_web_list(invocation_id, query, revision)
            .await
    }

    pub async fn execute_web_list_action(
        &self,
        invocation_id: &str,
        revision: u64,
        item_id: &str,
        action_id: &str,
    ) -> Result<anywhere_protocol::web_plugin::WebListActionOutcome> {
        self.application
            .execute_web_list_action(invocation_id, revision, item_id, action_id)
            .await
    }

    pub fn close_web_list(&self, invocation_id: &str) -> Result<()> {
        self.application.close_web_list(invocation_id)
    }
}

pub fn canonical_existing(path: impl AsRef<Path>) -> Result<PathBuf> {
    let path = path.as_ref();
    path.canonicalize()
        .with_context(|| format!("path does not exist: {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_error_preserves_stable_code() {
        let error = RuntimeError::new(RuntimeErrorKind::Stale, "test.stale", "stale");
        assert_eq!(error.code, "test.stale");
        assert_eq!(error.kind, RuntimeErrorKind::Stale);
        let wrapped = anyhow::Error::new(error).context("frontend boundary");
        let restored = wrapped.downcast_ref::<RuntimeError>().unwrap();
        assert_eq!(restored.kind, RuntimeErrorKind::Stale);
        assert_eq!(restored.code, "test.stale");
    }

    #[tokio::test]
    async fn runtime_boots_with_an_injected_platform_and_publishes_settings() {
        use crate::application::source_catalog_tests::QuietPlatform;
        let root = tempfile::tempdir().unwrap();
        let platform: Arc<dyn Platform> = Arc::new(QuietPlatform);
        let runtime = ApplicationRuntime::open_with_platform(
            RuntimePaths::new(root.path().join("data"), root.path().join("plugins")),
            platform.clone(),
        )
        .unwrap();
        assert!(std::ptr::eq(
            runtime.application().platform(),
            platform.as_ref()
        ));
        assert!(runtime.web_package_statuses().is_err());
        assert!(runtime.clipboard().status().is_ok());
        assert!(!runtime.history_reader().sources().is_empty());
        assert!(Arc::ptr_eq(
            &runtime.browser_workbench(),
            &runtime.browser_workbench()
        ));
        let feature = runtime
            .settings_statuses()
            .unwrap()
            .into_iter()
            .find(|status| status.first_party && status.configurable)
            .unwrap();
        runtime
            .change_feature(SettingsChange::Enable {
                key: feature.key.clone(),
                enabled: !feature.enabled,
            })
            .unwrap();
        assert_ne!(
            runtime
                .settings_statuses()
                .unwrap()
                .into_iter()
                .find(|status| status.key == feature.key)
                .unwrap()
                .enabled,
            feature.enabled
        );
    }

    #[tokio::test]
    async fn runtime_can_activate_when_usage_storage_is_unavailable() {
        use crate::application::source_catalog_tests::QuietPlatform;
        let root = tempfile::tempdir().unwrap();
        let paths = RuntimePaths::new(root.path().join("data"), root.path().join("plugins"));
        std::fs::create_dir_all(paths.data_directory.join("usage.sqlite3")).unwrap();
        let runtime =
            ApplicationRuntime::open_with_platform(paths, Arc::new(QuietPlatform)).unwrap();
        let state = runtime.application().activate().await.unwrap().unwrap();
        assert!(state
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.starts_with("Usage history is unavailable")));
    }

    #[tokio::test]
    async fn runtime_supports_optional_web_platform_and_tool_window_shares_services() {
        use crate::application::source_catalog_tests::QuietPlatform;
        struct WebQuietPlatform;
        impl anywhere_platform::ApplicationCatalog for WebQuietPlatform {}
        impl anywhere_platform::ApplicationHost for WebQuietPlatform {
            fn frontmost_application(&self) -> Result<Option<anywhere_platform::ApplicationInfo>> {
                QuietPlatform.frontmost_application()
            }
            fn web_platform_id(&self) -> Option<&'static str> {
                Some(if cfg!(windows) { "windows" } else { "macos" })
            }
        }
        impl anywhere_platform::ContextReader for WebQuietPlatform {
            fn application_directory(
                &self,
                app: &anywhere_platform::ApplicationInfo,
            ) -> Result<Option<PathBuf>> {
                QuietPlatform.application_directory(app)
            }
        }
        impl anywhere_platform::ClipboardHost for WebQuietPlatform {
            fn copy_text(&self, text: &str) -> Result<()> {
                QuietPlatform.copy_text(text)
            }
        }
        impl anywhere_platform::FileSearchHost for WebQuietPlatform {}
        impl anywhere_platform::ResourceOpener for WebQuietPlatform {
            fn open_url(&self, value: &str) -> Result<()> {
                QuietPlatform.open_url(value)
            }
            fn open_file(&self, path: &Path) -> Result<()> {
                QuietPlatform.open_file(path)
            }
            fn reveal_file(&self, path: &Path) -> Result<()> {
                QuietPlatform.reveal_file(path)
            }
            fn open_directory(&self, path: &Path) -> Result<()> {
                QuietPlatform.open_directory(path)
            }
            fn open_terminal(&self, path: &Path) -> Result<()> {
                QuietPlatform.open_terminal(path)
            }
        }
        impl anywhere_platform::MenuHost for WebQuietPlatform {}
        impl anywhere_platform::GitHost for WebQuietPlatform {}
        impl anywhere_platform::BrowserWorkbenchHost for WebQuietPlatform {}

        let root = tempfile::tempdir().unwrap();
        let runtime = ApplicationRuntime::open_with_platform(
            RuntimePaths::new(root.path().join("data"), root.path().join("plugins")),
            Arc::new(WebQuietPlatform),
        )
        .unwrap();
        let statuses = runtime.web_package_statuses().unwrap();
        assert!(!statuses.is_empty());

        let session = runtime.application().begin_activation().unwrap();
        let state = runtime
            .application()
            .update_context_input(
                session,
                r#"{"ok":true}"#.into(),
                1,
                None,
                anywhere_protocol::InputMode::Content,
            )
            .await
            .unwrap()
            .unwrap();
        let action = state
            .candidates
            .iter()
            .find(|candidate| {
                candidate
                    .command_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with("web:"))
            })
            .expect("builtin web command");
        let executed = runtime
            .application()
            .execute(session, 1, action.id.clone())
            .await
            .unwrap();
        let Some(anywhere_protocol::HostView::WebPlugin { invocation_id }) = executed.view else {
            panic!("expected web plugin view");
        };
        let document = runtime
            .open_web_document_view(&invocation_id, None)
            .await
            .unwrap();
        let (tool, tool_state, tool_invocation) =
            runtime.tool_window(document.binding.runtime_id()).unwrap();
        assert_ne!(tool_invocation, invocation_id);
        assert_eq!(tool_state.session_id, session);
        assert!(Arc::ptr_eq(&tool.clipboard(), &runtime.clipboard()));
        assert!(Arc::ptr_eq(
            &tool.history_reader(),
            &runtime.history_reader()
        ));
        assert!(Arc::ptr_eq(
            &tool.browser_workbench(),
            &runtime.browser_workbench()
        ));
        assert!(!Arc::ptr_eq(tool.application(), runtime.application()));
    }

    #[test]
    fn runtime_paths_are_explicit() {
        let paths = RuntimePaths::new("/tmp/data", "/tmp/plugins");
        assert_eq!(paths.data_directory, PathBuf::from("/tmp/data"));
        assert_eq!(
            paths.bundled_plugin_directory,
            PathBuf::from("/tmp/plugins")
        );
    }
}
