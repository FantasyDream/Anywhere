//! Frontend-neutral composition and state that is shared by native UI hosts.
//!
//! Frontend bridges may convert these domain values to their own transport DTOs,
//! but business policy, storage ownership and document lifecycles stay here.

mod bootstrap;
mod documents;
mod error;
mod packages;
mod settings;

use crate::application::{
    settings_service::SettingsService,
    web_plugins::{WebDocumentBinding, WebPackageStore},
    Application,
};
use crate::features::{
    application_history::service::HistoryService, browser::service::BrowserWorkbenchService,
    clipboard::service::HistoryService as ClipboardService,
};
use anyhow::{Context, Result};
use anywhere_protocol::web_plugin::WebPlatform;
pub use documents::WebDocumentView;
pub use error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
pub use packages::WebPackageOperation;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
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

/// Services and configuration shared for the lifetime of the frontend process.
struct SharedServices {
    settings: Mutex<SettingsService>,
    clipboard: Arc<ClipboardService>,
    history: Arc<HistoryService>,
    browser: Arc<BrowserWorkbenchService>,
    web_packages: Mutex<Option<WebPackageStore>>,
    web_platform: Option<WebPlatform>,
    paths: RuntimePaths,
}

/// One window's application session and active Web document.
/// Opening and resuming are serialized per window. Dispatch copies the binding
/// before awaiting application work.
pub struct ApplicationRuntime {
    application: Arc<Application>,
    shared: Arc<SharedServices>,
    document: Mutex<Option<WebDocumentBinding>>,
    opening: tokio::sync::Mutex<()>,
}

impl ApplicationRuntime {
    fn new_window(application: Arc<Application>, shared: Arc<SharedServices>) -> Self {
        Self {
            application,
            shared,
            document: Default::default(),
            opening: Default::default(),
        }
    }

    pub fn tool_window(
        &self,
        handle: &str,
    ) -> Result<(Arc<Self>, Arc<anywhere_protocol::LauncherState>, String)> {
        let document = self.document(handle)?;
        let (application, state, invocation) = self.application.tool_window(&document)?;
        Ok((
            Arc::new(Self::new_window(application, self.shared.clone())),
            state,
            invocation,
        ))
    }

    pub fn clipboard(&self) -> Arc<ClipboardService> {
        self.shared.clipboard.clone()
    }

    pub fn history_reader(&self) -> Arc<HistoryService> {
        self.shared.history.clone()
    }

    pub fn browser_workbench(&self) -> Arc<BrowserWorkbenchService> {
        self.shared.browser.clone()
    }

    pub fn paths(&self) -> &RuntimePaths {
        &self.shared.paths
    }

    pub fn application(&self) -> &Arc<Application> {
        &self.application
    }
}

pub fn canonical_existing(path: impl AsRef<Path>) -> Result<PathBuf> {
    let path = path.as_ref();
    path.canonicalize()
        .with_context(|| format!("path does not exist: {}", path.display()))
}

#[cfg(test)]
mod tests;
