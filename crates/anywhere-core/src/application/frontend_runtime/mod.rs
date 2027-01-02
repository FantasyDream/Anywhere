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
    native_plugins::NativePackageStore, settings_service::SettingsService,
    web_plugins::WebPackageStore, Application,
};
use crate::features::{
    application_history::service::HistoryService, browser::service::BrowserWorkbenchService,
    clipboard::service::HistoryService as ClipboardService,
};
pub use error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
pub use packages::{NativePackageOperation, WebPackageOperation};
use std::{
    path::PathBuf,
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
    native_packages: Mutex<Option<NativePackageStore>>,
    paths: RuntimePaths,
}

/// One window's application session and shared process services.
pub struct ApplicationRuntime {
    application: Arc<Application>,
    shared: Arc<SharedServices>,
}

impl ApplicationRuntime {
    fn new_window(application: Arc<Application>, shared: Arc<SharedServices>) -> Self {
        Self {
            application,
            shared,
        }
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

#[cfg(test)]
mod tests;
