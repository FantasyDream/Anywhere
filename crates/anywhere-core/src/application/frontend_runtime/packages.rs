use super::{ApplicationRuntime, RuntimeError, RuntimeErrorKind, RuntimeResult};
use crate::application::web_plugins::{WebPackageReview, WebPackageStatus, WebPackageStore};
use anyhow::{Context, Result};
use std::{path::Path, sync::MutexGuard};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebPackageOperation {
    Enable,
    Disable,
    Uninstall,
    Rollback,
}

impl ApplicationRuntime {
    pub(super) fn web_packages(&self) -> RuntimeResult<MutexGuard<'_, Option<WebPackageStore>>> {
        self.shared.web_packages.lock().map_err(|_| {
            RuntimeError::new(
                RuntimeErrorKind::Unavailable,
                "web.store_unavailable",
                "Web package store unavailable",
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
}
