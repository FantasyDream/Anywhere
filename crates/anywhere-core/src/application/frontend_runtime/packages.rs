use super::{ApplicationRuntime, RuntimeError, RuntimeErrorKind, RuntimeResult};
use crate::application::{
    native_plugins::{NativePackageReview, NativePackageStatus, NativePackageStore},
    web_plugins::{WebPackageReview, WebPackageStatus, WebPackageStore},
};
use anyhow::{Context, Result};
use std::{path::Path, sync::MutexGuard};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageOperation {
    Enable,
    Disable,
    Uninstall,
    Rollback,
}

pub type WebPackageOperation = PackageOperation;
pub type NativePackageOperation = PackageOperation;

impl ApplicationRuntime {
    fn lock_package_store<'a, S>(
        store: &'a std::sync::Mutex<Option<S>>,
        code: &'static str,
        message: &'static str,
    ) -> RuntimeResult<MutexGuard<'a, Option<S>>> {
        store
            .lock()
            .map_err(|_| RuntimeError::new(RuntimeErrorKind::Unavailable, code, message))
    }

    pub(super) fn web_packages(&self) -> RuntimeResult<MutexGuard<'_, Option<WebPackageStore>>> {
        Self::lock_package_store(
            &self.shared.web_packages,
            "web.store_unavailable",
            "Web package store unavailable",
        )
    }

    fn native_packages(&self) -> RuntimeResult<MutexGuard<'_, Option<NativePackageStore>>> {
        Self::lock_package_store(
            &self.shared.native_packages,
            "native.store_unavailable",
            "Native package store unavailable",
        )
    }

    fn with_native_store<T>(
        &self,
        run: impl FnOnce(&mut NativePackageStore) -> Result<T>,
    ) -> Result<T> {
        let mut packages = self.native_packages()?;
        run(packages.as_mut().context("Native tools are unavailable")?)
    }

    fn with_web_store<T>(&self, run: impl FnOnce(&mut WebPackageStore) -> Result<T>) -> Result<T> {
        let mut packages = self.web_packages()?;
        run(packages.as_mut().context("Web tools are unavailable")?)
    }

    pub fn native_package_statuses(&self) -> Result<Vec<NativePackageStatus>> {
        self.native_packages()?
            .as_ref()
            .context("Native tools are unavailable")
            .map(NativePackageStore::statuses)
    }

    pub fn inspect_native_package(&self, path: &Path) -> Result<NativePackageReview> {
        self.with_native_store(|store| store.inspect(path))
    }

    pub fn cancel_native_review(&self, token: &str) -> Result<()> {
        self.with_native_store(|store| {
            store.cancel_review(token);
            Ok(())
        })
    }

    pub fn approve_native_package(&self, token: &str) -> Result<Vec<NativePackageStatus>> {
        self.with_native_store(|store| {
            store.approve(self.application.as_ref(), token)?;
            Ok(store.statuses())
        })
    }

    pub fn change_native_package(
        &self,
        id: &str,
        source_id: &str,
        digest: &str,
        operation: NativePackageOperation,
    ) -> Result<Vec<NativePackageStatus>> {
        self.with_native_store(|store| {
            // The visible row may predate another operation that refreshed the store.
            anyhow::ensure!(
                store.matches_installation(id, source_id, digest),
                "Native plugin installation changed. Refresh the list and try again."
            );
            match operation {
                PackageOperation::Enable | PackageOperation::Disable => store.set_enabled(
                    &self.application,
                    id,
                    operation == PackageOperation::Enable,
                )?,
                PackageOperation::Uninstall => store.uninstall(self.application.as_ref(), id)?,
                PackageOperation::Rollback => store.rollback(self.application.as_ref(), id)?,
            }
            Ok(store.statuses())
        })
    }

    pub fn web_package_statuses(&self) -> Result<Vec<WebPackageStatus>> {
        self.web_packages()?
            .as_ref()
            .context("Web tools are unavailable")
            .map(WebPackageStore::statuses)
    }

    pub fn inspect_web_package(&self, path: &Path) -> Result<WebPackageReview> {
        self.with_web_store(|store| store.inspect(path))
    }

    pub fn cancel_web_review(&self, token: &str) -> Result<()> {
        self.with_web_store(|store| {
            store.cancel_review(token);
            Ok(())
        })
    }

    pub fn approve_web_package(&self, token: &str) -> Result<Vec<WebPackageStatus>> {
        self.with_web_store(|store| {
            store.approve(self.application.as_ref(), token)?;
            Ok(store.statuses())
        })
    }

    pub fn change_web_package(
        &self,
        id: &str,
        source_id: &str,
        digest: &str,
        operation: WebPackageOperation,
    ) -> Result<Vec<WebPackageStatus>> {
        self.with_web_store(|store| {
            anyhow::ensure!(
                store.matches_installation(id, source_id, digest),
                "Web plugin installation changed. Refresh the list and try again."
            );
            match operation {
                PackageOperation::Enable | PackageOperation::Disable => store.set_enabled(
                    &self.application,
                    id,
                    operation == PackageOperation::Enable,
                )?,
                PackageOperation::Uninstall => store.uninstall(self.application.as_ref(), id)?,
                PackageOperation::Rollback => store.rollback(self.application.as_ref(), id)?,
            }
            Ok(store.statuses())
        })
    }
}
