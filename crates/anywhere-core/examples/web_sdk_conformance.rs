//! Development-only harness for API 2 plugin/Rust conformance. No real OS clipboard or files.
use anyhow::{Context, Result};
use anywhere_core::{
    application::web_plugins::*,
    core::{action::descriptor::ActionRegistry, ranking::usage::MemoryUsage},
    persistence::module_storage::ModuleStorageHost,
    Application,
};
use anywhere_platform::{
    ApplicationCatalog, ApplicationHost, ApplicationInfo, ClipboardHost, ContextReader,
    FileSearchHost, GitHost, MenuHost, ResourceOpener,
};
use anywhere_protocol::{web_plugin::WebPlatform, HostView};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

struct SyntheticPlatform(Mutex<String>);
impl ApplicationCatalog for SyntheticPlatform {}
impl ApplicationHost for SyntheticPlatform {
    fn frontmost_application(&self) -> Result<Option<ApplicationInfo>> {
        Ok(None)
    }
}
impl ContextReader for SyntheticPlatform {
    fn application_directory(&self, _: &ApplicationInfo) -> Result<Option<PathBuf>> {
        Ok(None)
    }
}
impl ClipboardHost for SyntheticPlatform {
    fn copy_text(&self, text: &str) -> Result<()> {
        *self.0.lock().unwrap() = text.into();
        Ok(())
    }
    fn clipboard_text(&self) -> Result<Option<String>> {
        Ok(Some(self.0.lock().unwrap().clone()))
    }
}
impl FileSearchHost for SyntheticPlatform {}
impl ResourceOpener for SyntheticPlatform {
    fn open_url(&self, _: &str) -> Result<()> {
        anyhow::bail!("not available in conformance harness")
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        anyhow::bail!("not available in conformance harness")
    }
    fn reveal_file(&self, _: &Path) -> Result<()> {
        anyhow::bail!("not available in conformance harness")
    }
    fn open_directory(&self, _: &Path) -> Result<()> {
        anyhow::bail!("not available in conformance harness")
    }
    fn open_terminal(&self, _: &Path) -> Result<()> {
        anyhow::bail!("not available in conformance harness")
    }
}
impl MenuHost for SyntheticPlatform {}
impl GitHost for SyntheticPlatform {}
impl anywhere_platform::BrowserWorkbenchHost for SyntheticPlatform {}

#[tokio::main]
async fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [mode, path] = args.as_slice() {
        return match mode.as_str() {
            "--import" => check_runtime_import(Path::new(path)),
            "--background" => check_background(Path::new(path)).await,
            "--list" => check_list(Path::new(path)).await,
            _ => anyhow::bail!("unknown harness mode"),
        };
    }
    anyhow::bail!("expected --import PACKAGE, --background PACKAGE or --list PACKAGE")
}

fn check_runtime_import(path: &Path) -> Result<()> {
    use anywhere_core::application::frontend_runtime::{ApplicationRuntime, RuntimePaths};
    let data =
        std::env::var_os("ANYWHERE_DATA_DIR").context("isolated ANYWHERE_DATA_DIR is required")?;
    let data = std::path::PathBuf::from(data);
    anyhow::ensure!(
        data.is_absolute() && data.is_dir(),
        "isolated data directory is unavailable"
    );
    let runtime = ApplicationRuntime::open(RuntimePaths::new(&data, data.join("plugins")))?;
    let review = runtime.inspect_web_package(path)?;
    anyhow::ensure!(runtime
        .web_package_statuses()?
        .iter()
        .all(|entry| entry.id != review.id));
    let packages = runtime.approve_web_package(&review.token)?;
    anyhow::ensure!(packages
        .iter()
        .any(|entry| entry.id == review.id && entry.enabled && entry.available));
    println!("Isolated ApplicationRuntime approved {}", review.id);
    Ok(())
}

/// Execute the built TypeScript bundle through real package approval, Context,
/// Action qualification, QuickJS, the SDK adapter and the grant-checked broker.
async fn check_background(path: &Path) -> Result<()> {
    let platform = Arc::new(SyntheticPlatform(Mutex::new(String::new())));
    let app = Arc::new(Application::new(
        platform.clone(),
        ActionRegistry::default(),
        Box::<MemoryUsage>::default(),
        vec![],
    ));
    let root = tempfile::tempdir()?;
    let mut store = WebPackageStore::open(root.path().join("plugins"), WebPlatform::Macos, &app)?;
    let review = store.inspect(path)?;
    let plugin_id = review.id.clone();
    store.approve(&app, &review.token)?;
    let id = app.begin_activation()?;
    let state = app
        .update_context_input(
            id,
            r#"{"one":1,"two":2}"#.into(),
            1,
            None,
            anywhere_protocol::InputMode::Content,
        )
        .await?
        .context("background Context did not publish")?;
    let candidate = state
        .candidates
        .iter()
        .find(|candidate| {
            candidate.command_id.as_deref() == Some(&format!("web:{plugin_id}:copy-summary"))
        })
        .context("background action did not match derived Context")?;
    let output = app.execute(id, 1, candidate.id.clone()).await?;
    anyhow::ensure!(
        output.succeeded() && output.view.is_none() && output.close_window,
        "background command opened a page or failed: {:?}",
        output.error
    );
    let copied: Value = serde_json::from_str(&platform.0.lock().unwrap())?;
    anyhow::ensure!(
        copied == json!({"kind":"object", "count":2}),
        "SDK result did not survive the complete pipeline"
    );
    println!("TypeScript background SDK conformance passed (synthetic clipboard only)");
    Ok(())
}

/// Exercise a list starter through the same approval and QuickJS dispatch as the desktop.
async fn check_list(path: &Path) -> Result<()> {
    let platform = Arc::new(SyntheticPlatform(Mutex::new(String::new())));
    let app = Application::new(
        platform.clone(),
        ActionRegistry::default(),
        Box::<MemoryUsage>::default(),
        vec![],
    );
    app.configure_web_storage(ModuleStorageHost::memory()?)?;
    let root = tempfile::tempdir()?;
    let mut store = WebPackageStore::open(root.path().join("plugins"), WebPlatform::Macos, &app)?;
    let review = store.inspect(path)?;
    let command = review
        .commands
        .iter()
        .find(|command| command.runtime == anywhere_protocol::web_plugin::PluginRuntime::List)
        .context("missing list command")?;
    let command_id = format!("web:{}:{}", review.id, command.id);
    store.approve(&app, &review.token)?;
    let session = app
        .activate()
        .await?
        .context("activation failed")?
        .session_id;
    app.update_context_input(
        session,
        command.title.clone(),
        1,
        None,
        anywhere_protocol::InputMode::Search,
    )
    .await?;
    let state = app
        .latest_state(session)
        .context("missing launcher snapshot")?;
    let candidate = state
        .candidates
        .iter()
        .find(|item| item.command_id.as_deref() == Some(command_id.as_str()))
        .context("list command not found")?;
    let output = app.execute(session, 1, candidate.id.clone()).await?;
    let Some(HostView::WebList { invocation_id }) = output.view else {
        anyhow::bail!("expected a native list");
    };
    anyhow::ensure!(app
        .bind_web_document(&invocation_id, WebPlatform::Macos)
        .is_err());
    let first = app.query_web_list(&invocation_id, "", 1).await?;
    let item = first.items.first().context("empty list starter")?;
    let action = item.actions.first().context("missing list action")?;
    let next = app.query_web_list(&invocation_id, &item.title, 2).await?;
    anyhow::ensure!(next.items.len() == 1 && next.items[0].id == item.id);
    anyhow::ensure!(app
        .execute_web_list_action(&invocation_id, 1, &item.id, &action.id)
        .await
        .is_err());
    anyhow::ensure!(platform
        .clipboard_text()?
        .is_some_and(|text| text.is_empty()));
    app.execute_web_list_action(&invocation_id, 2, &item.id, &action.id)
        .await?;
    anyhow::ensure!(platform.clipboard_text()?.as_ref() == Some(&item.title));
    println!(
        "List SDK conformance passed (native view, stale action rejected, synthetic clipboard)"
    );
    Ok(())
}
