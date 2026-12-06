use super::*;
use crate::application::settings_service::SettingsChange;
use anywhere_platform::Platform;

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
    assert!(tool.document(document.binding.runtime_id()).is_err());
    let child = tool
        .open_web_document(&tool_invocation, None)
        .await
        .unwrap();
    assert!(runtime.document(child.runtime_id()).is_err());
    tool.close_web_document(child.runtime_id()).unwrap();
    assert_eq!(
        runtime.document(document.binding.runtime_id()).unwrap(),
        document.binding
    );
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
