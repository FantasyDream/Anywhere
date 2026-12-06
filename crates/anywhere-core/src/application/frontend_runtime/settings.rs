use super::{ApplicationRuntime, RuntimeError, RuntimeErrorKind, RuntimeResult};
use crate::application::settings_service::{ModuleStatus, SettingsChange, SettingsService};
use crate::features::application_history::model::SourceMode;
use anyhow::Result;
use std::sync::MutexGuard;

impl ApplicationRuntime {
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

    fn settings(&self) -> RuntimeResult<MutexGuard<'_, SettingsService>> {
        self.shared.settings.lock().map_err(|_| {
            RuntimeError::new(
                RuntimeErrorKind::Unavailable,
                "settings.unavailable",
                "Settings service unavailable",
            )
        })
    }
}
