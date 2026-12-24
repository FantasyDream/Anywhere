use super::*;
use crate::application::settings_service::SettingsChange;
use anywhere_platform::Platform;
use std::path::Path;

struct WebQuietPlatform;
impl anywhere_platform::ApplicationCatalog for WebQuietPlatform {}
impl anywhere_platform::ApplicationHost for WebQuietPlatform {
    fn frontmost_application(&self) -> Result<Option<anywhere_platform::ApplicationInfo>> {
        crate::application::source_catalog_tests::QuietPlatform.frontmost_application()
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
        crate::application::source_catalog_tests::QuietPlatform.application_directory(app)
    }
}
impl anywhere_platform::ClipboardHost for WebQuietPlatform {
    fn copy_text(&self, text: &str) -> Result<()> {
        crate::application::source_catalog_tests::QuietPlatform.copy_text(text)
    }
}
impl anywhere_platform::FileSearchHost for WebQuietPlatform {}
impl anywhere_platform::ResourceOpener for WebQuietPlatform {
    fn open_url(&self, value: &str) -> Result<()> {
        crate::application::source_catalog_tests::QuietPlatform.open_url(value)
    }
    fn open_file(&self, path: &Path) -> Result<()> {
        crate::application::source_catalog_tests::QuietPlatform.open_file(path)
    }
    fn reveal_file(&self, path: &Path) -> Result<()> {
        crate::application::source_catalog_tests::QuietPlatform.reveal_file(path)
    }
    fn open_directory(&self, path: &Path) -> Result<()> {
        crate::application::source_catalog_tests::QuietPlatform.open_directory(path)
    }
    fn open_terminal(&self, path: &Path) -> Result<()> {
        crate::application::source_catalog_tests::QuietPlatform.open_terminal(path)
    }
}
impl anywhere_platform::MenuHost for WebQuietPlatform {}
impl anywhere_platform::GitHost for WebQuietPlatform {}
impl anywhere_platform::BrowserWorkbenchHost for WebQuietPlatform {}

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
    let runtime = ApplicationRuntime::open_with_platform(paths, Arc::new(QuietPlatform)).unwrap();
    let state = runtime.application().activate().await.unwrap().unwrap();
    assert!(state
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.starts_with("Usage history is unavailable")));
}

#[tokio::test]
async fn runtime_supports_optional_web_platform_and_native_tool_window_shares_services() {
    let root = tempfile::tempdir().unwrap();
    let runtime = ApplicationRuntime::open_with_platform(
        RuntimePaths::new(root.path().join("data"), root.path().join("plugins")),
        Arc::new(WebQuietPlatform),
    )
    .unwrap();
    assert!(runtime.web_package_statuses().unwrap().is_empty());
    let statuses = runtime.native_package_statuses().unwrap();
    assert!(statuses
        .iter()
        .any(|status| status.id == "dev.anywhere.json-workspace"));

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
                .is_some_and(|id| id == "native:dev.anywhere.json-workspace:open")
        })
        .expect("builtin native command");
    let executed = runtime
        .application()
        .execute(session, 1, action.id.clone())
        .await
        .unwrap();
    let Some(anywhere_protocol::HostView::NativeTool { id, input }) = executed.view else {
        panic!("expected native workspace view");
    };
    assert_eq!(id, "plugin.workspace");
    let snapshot = runtime
        .application()
        .native_workspace_snapshot(&input)
        .unwrap();
    assert_eq!(snapshot.session_id, session);
    assert_eq!(snapshot.command_title, "JSON Workspace");
    let (child, child_snapshot) = runtime
        .application()
        .native_workspace_tool_window(&input)
        .unwrap();
    assert_ne!(child_snapshot.session_id, session);
    assert!(!Arc::ptr_eq(&child, runtime.application()));
    assert_eq!(
        child.native_workspace_snapshot(&input).unwrap().input,
        snapshot.input
    );
    let app = runtime.application();
    let ticket = &child_snapshot.invocation_id;
    // Bound the wait so re-locking a shared broker fails instead of hanging CI.
    let publish = |native: bool| {
        let (tx, rx) = std::sync::mpsc::channel();
        let publisher = app.clone();
        std::thread::spawn(move || {
            let result = if native {
                publisher.publish_native_catalog(Default::default())
            } else {
                publisher.publish_web_catalog(Default::default())
            };
            tx.send(result).unwrap();
        });
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("catalog publication blocked")
            .unwrap();
    };
    publish(false);
    assert_eq!(
        child.native_workspace_snapshot(ticket).unwrap(),
        child_snapshot
    );
    app.begin_activation().unwrap();
    assert!(app.native_workspace_snapshot(&input).is_err());
    assert_eq!(
        child.native_workspace_snapshot(ticket).unwrap(),
        child_snapshot
    );
    publish(true);
    assert!(child.native_workspace_snapshot(ticket).is_err());
    assert!(!child.is_session_active(child_snapshot.session_id));
}

#[tokio::test]
async fn builtin_native_json_workspace_runs_javascript_and_degrades_large_highlights() {
    use crate::application::native_plugins::ComputeTrigger;
    use anywhere_protocol::native_bridge::{NativeSelection, NativeSelectionDirection};

    let root = tempfile::tempdir().unwrap();
    let runtime = ApplicationRuntime::open_with_platform(
        RuntimePaths::new(root.path().join("data"), root.path().join("plugins")),
        Arc::new(WebQuietPlatform),
    )
    .unwrap();
    let app = runtime.application();
    let session = app.begin_activation().unwrap();
    let state = app
        .update_context_input(
            session,
            r#"{"users":[{"name":"Ada"},{"name":"林"}]}"#.into(),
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
                .is_some_and(|id| id == "native:dev.anywhere.json-workspace:open")
        })
        .expect("builtin native command");
    let executed = app.execute(session, 1, action.id.clone()).await.unwrap();
    let Some(anywhere_protocol::HostView::NativeTool { input, .. }) = executed.view else {
        panic!("expected native workspace view");
    };

    app.native_workspace_set_formula(&input, "this.users.length")
        .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(snapshot.output.as_deref(), Some("2"));
    assert!(!snapshot.spans.is_empty());
    assert!(!snapshot.output_spans.is_empty());

    app.native_workspace_set_formula(&input, "this.users.map(x => x.name)")
        .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(
        snapshot.output.as_deref(),
        Some("[\n  \"Ada\",\n  \"林\"\n]")
    );

    app.native_workspace_set_formula(&input, "").unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(snapshot.output.as_deref(), Some(snapshot.input.as_str()));
    assert!(!snapshot.spans.is_empty());
    assert!(!snapshot.output_spans.is_empty());

    let large = format!(
        "[{}]",
        (0..1801)
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    app.native_workspace_edit(
        &input,
        large,
        NativeSelection {
            start: 0,
            end: 0,
            direction: NativeSelectionDirection::None,
        },
    )
    .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert!(snapshot.spans.is_empty());
    assert!(snapshot.output_spans.is_empty());
    assert!(snapshot
        .output
        .as_deref()
        .is_some_and(|output| output.starts_with("[\n  0,") && output.ends_with("1800\n]")));
}

#[tokio::test]
async fn runtime_disables_legacy_web_json_when_builtin_native_json_is_present() {
    use crate::application::web_plugins::WebPackageStore;
    use crate::core::{action::descriptor::ActionRegistry, ranking::usage::MemoryUsage};
    use anywhere_protocol::web_plugin::WebPlatform;

    const LEGACY_JSON: &[u8] =
        include_bytes!("../web_plugins/fixtures/json-workspace-v0.7.4.awplugin");

    let root = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::new(root.path().join("data"), root.path().join("plugins"));
    let web_platform = if cfg!(windows) {
        WebPlatform::Windows
    } else {
        WebPlatform::Macos
    };
    {
        let app = Arc::new(Application::new(
            Arc::new(WebQuietPlatform),
            ActionRegistry::default(),
            Box::<MemoryUsage>::default(),
            Vec::new(),
        ));
        let _legacy = WebPackageStore::open_with_builtins(
            paths.data_directory.join("web-packages"),
            web_platform,
            &[LEGACY_JSON],
            &app,
        )
        .unwrap();
    }
    let runtime =
        ApplicationRuntime::open_with_platform(paths, Arc::new(WebQuietPlatform)).unwrap();
    let legacy = runtime
        .web_package_statuses()
        .unwrap()
        .into_iter()
        .find(|status| status.id == "dev.anywhere.json-workspace")
        .expect("legacy Web receipt remains visible for migration");
    assert!(!legacy.enabled);
    for (source, digest) in [
        ("reinstalled", legacy.digest.as_str()),
        (legacy.source_id.as_str(), "updated"),
    ] {
        assert!(runtime
            .change_web_package(&legacy.id, source, digest, WebPackageOperation::Uninstall)
            .is_err_and(|error| error.to_string().contains("installation changed")));
    }
    assert_eq!(runtime.web_package_statuses().unwrap().len(), 1);
    let registry = runtime.application().resolver.base_registry();
    assert!(registry
        .get("web:dev.anywhere.json-workspace:open")
        .is_none());
    assert!(registry
        .get("native:dev.anywhere.json-workspace:open")
        .is_some());
    assert!(runtime
        .native_package_statuses()
        .unwrap()
        .iter()
        .any(|status| status.id == "dev.anywhere.json-workspace" && status.enabled));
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

#[tokio::test]
async fn web_ui_disabled_rejects_web_documents_while_preserving_packages() {
    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::new(dir.path().join("data"), dir.path().join("plugins"));
    let runtime =
        ApplicationRuntime::open_with_platform(paths, Arc::new(WebQuietPlatform)).unwrap();
    runtime.set_web_ui_supported(false);
    assert!(!runtime.supports_web_ui());
    let err = runtime
        .open_web_document("invocation-ignored", None)
        .await
        .expect_err("web document must fail when web UI is disabled");
    assert!(err.to_string().contains("WebView-free"));
    assert!(runtime.web_package_statuses().is_ok());
}
