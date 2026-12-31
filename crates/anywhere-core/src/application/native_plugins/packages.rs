//! Native package approval, catalog preparation and installation lifecycle.
//!
//! Disk mechanics stay in `persistence::native_packages`; this module owns
//! approval, enable/disable, rollback and atomic publication into Application.

use super::catalog::{NativePackageApproval, NativePluginCatalog};
use crate::{
    persistence::{
        native_packages::{
            NativePackageLedger, NativePackageLock, NativePackageRepository, NativeResourceFile,
            Receipt,
        },
        package_storage::{diff_permissions, open_local_package_file, upsert_builtin_receipt},
    },
    Application,
};
use anyhow::{bail, ensure, Context, Result};
use anywhere_plugin::native::VerifiedNativePackage;
use anywhere_protocol::native_plugin::{
    NativeCommand, NativeCommandRuntime, NativePermission, NativePlatform,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePackageStatus {
    pub id: String,
    pub source_id: String,
    pub name: String,
    pub version: String,
    pub digest: String,
    pub entry: String,
    pub enabled: bool,
    pub available: bool,
    pub permissions: Vec<NativePermission>,
    pub storage_keys: Vec<String>,
    pub rollback: bool,
    pub builtin: bool,
    pub open_action_id: Option<String>,
}

#[derive(Debug)]
pub struct NativePackageReview {
    pub token: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub digest: String,
    pub permissions: Vec<NativePermission>,
    pub updating: bool,
    pub commands: Vec<NativeCommand>,
    pub command_count: usize,
    pub resolver_count: usize,
    pub workspace_count: usize,
    pub background_action_count: usize,
    pub permissions_added: Vec<NativePermission>,
    pub permissions_removed: Vec<NativePermission>,
    pub permission_scopes: Vec<(NativePermission, NativePermission)>,
    pub same_version: Option<SameNativePackageVersion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SameNativePackageVersion {
    Enabled,
    Disabled,
}

struct Pending {
    reviewed_receipt: Option<Receipt>,
    token: String,
    package: VerifiedNativePackage,
}

pub struct NativePackageStore {
    repository: NativePackageRepository,
    platform: NativePlatform,
    receipts: BTreeMap<String, Receipt>,
    pending_storage_cleanups: BTreeSet<String>,
    pending: Option<Pending>,
    statuses: Vec<NativePackageStatus>,
    assets: BTreeMap<(String, String), NativeResourceFile>,
}

impl NativePackageStore {
    pub fn open(root: PathBuf, platform: NativePlatform, app: &Application) -> Result<Self> {
        Self::open_with_builtins(root, platform, &[], app)
    }

    pub fn open_with_builtins(
        root: PathBuf,
        platform: NativePlatform,
        builtins: &[&[u8]],
        app: &Application,
    ) -> Result<Self> {
        let mut packages = Vec::new();
        let mut builtin_ids = BTreeSet::new();
        for (index, archive) in builtins.iter().enumerate() {
            let package = match VerifiedNativePackage::read(std::io::Cursor::new(*archive)) {
                Ok(package) => package,
                Err(error) => {
                    tracing::warn!(
                        builtin_index = index,
                        %error,
                        "native_builtin_archive_unavailable"
                    );
                    continue;
                }
            };
            if package.manifest().platforms.contains(&platform) {
                builtin_ids.insert(package.manifest().id.clone());
                packages.push(package);
            }
        }
        let (repository, _) = NativePackageRepository::open(root, builtin_ids)?;
        let lock = repository.lock()?;
        let ledger = repository.reload_ledger_locked(&lock)?;
        let mut receipts = ledger.receipts;
        let pending_storage_cleanups = ledger.pending_storage_cleanups;
        let mut changed = false;
        for package in packages {
            let id = package.manifest().id.clone();
            let digest = package.digest().to_owned();
            if let Err(error) = repository.stage_builtin_locked(&package, &lock) {
                tracing::warn!(plugin_id = %id, %error, "native_builtin_stage_unavailable");
                continue;
            }
            changed |= upsert_builtin_receipt(&mut receipts, &id, digest);
        }
        let mut store = Self {
            repository,
            platform,
            receipts,
            pending_storage_cleanups,
            pending: None,
            statuses: Vec::new(),
            assets: BTreeMap::new(),
        };
        let prepared = store.prepare(&store.receipts)?;
        store.publish(app, prepared)?;
        if changed {
            let ledger = NativePackageLedger {
                receipts: store.receipts.clone(),
                pending_storage_cleanups: store.pending_storage_cleanups.clone(),
            };
            store.repository.save(&ledger)?;
        }
        store
            .repository
            .collect_unused_locked(&store.receipts, &lock);
        store.flush_pending_storage_cleanups_locked(app, &lock);
        drop(lock);
        Ok(store)
    }

    pub fn statuses(&self) -> Vec<NativePackageStatus> {
        self.statuses.clone()
    }

    #[cfg(test)]
    pub(super) fn source_id(&self, id: &str) -> Option<String> {
        self.receipts.get(id).map(|receipt| receipt.source.clone())
    }

    pub(crate) fn matches_installation(&self, id: &str, source_id: &str, digest: &str) -> bool {
        self.receipts
            .get(id)
            .is_some_and(|receipt| receipt.source == source_id && receipt.digest == digest)
    }

    pub fn inspect(&mut self, path: &Path) -> Result<NativePackageReview> {
        ensure!(
            self.pending.is_none(),
            "finish or cancel the pending native package review"
        );
        let source = open_local_package_file(path, "native package")?;
        let package = VerifiedNativePackage::read(source)?;
        ensure!(
            package.manifest().platforms.contains(&self.platform),
            "unsupported native plugin platform"
        );
        let package_id = &package.manifest().id;
        let lock = self.repository.lock()?;
        let ledger = self.repository.reload_ledger_locked(&lock)?;
        let installed = ledger.receipts.get(package_id);
        ensure!(
            !self.repository.is_builtin(package_id)
                || installed.is_some_and(|receipt| receipt.digest == package.digest()),
            "built-in native plugin cannot be overwritten"
        );
        ensure!(
            self.repository.can_insert(&ledger.receipts, package_id),
            "too many native plugins"
        );
        // Compare permissions against the same installation the review will authorize.
        let previous_status = installed
            .map(|receipt| self.prepare(&BTreeMap::from([(package_id.clone(), receipt.clone())])))
            .transpose()?
            .and_then(|mut prepared| prepared.statuses.pop());
        drop(lock);
        let token = super::token()?;
        let manifest = package.manifest();
        let previous = previous_status
            .as_ref()
            .filter(|status| status.available)
            .map_or(&[][..], |status| status.permissions.as_slice());
        let (permissions_added, permissions_removed, permission_scopes) = diff_permissions(
            previous,
            &manifest.permissions,
            NativePermission::name,
            same_permission,
        );
        let workspace_count = manifest
            .commands
            .iter()
            .filter(|command| command.runtime == NativeCommandRuntime::Workspace)
            .count();
        let background_action_count = manifest
            .commands
            .iter()
            .filter(|command| command.runtime == NativeCommandRuntime::Background)
            .count();
        let review = NativePackageReview {
            token: token.clone(),
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            digest: package.digest().into(),
            permissions: manifest.permissions.clone(),
            updating: installed.is_some_and(|receipt| receipt.digest != package.digest()),
            commands: manifest.commands.iter().take(8).cloned().collect(),
            command_count: manifest.commands.len(),
            resolver_count: manifest.resolvers.len(),
            workspace_count,
            background_action_count,
            permissions_added,
            permissions_removed,
            permission_scopes,
            same_version: installed
                .filter(|receipt| receipt.digest == package.digest())
                .map(|receipt| {
                    if receipt.enabled {
                        SameNativePackageVersion::Enabled
                    } else {
                        SameNativePackageVersion::Disabled
                    }
                }),
        };
        self.pending = Some(Pending {
            token,
            package,
            reviewed_receipt: installed.cloned(),
        });
        Ok(review)
    }

    pub fn cancel_review(&mut self, token: &str) {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.token == token)
        {
            self.pending = None;
        }
    }

    pub fn approve(&mut self, app: &Application, token: &str) -> Result<()> {
        ensure!(
            self.pending
                .as_ref()
                .is_some_and(|pending| pending.token == token),
            "native package review expired"
        );
        let pending = self
            .pending
            .take()
            .context("native package review expired")?;
        let package = pending.package;
        let id = package.manifest().id.clone();
        let digest = package.digest().to_owned();
        let lock = self.repository.lock()?;
        let (ledger, baseline) = self.load_locked(&lock)?;
        let old = ledger.receipts.get(&id).cloned();
        if old != pending.reviewed_receipt {
            self.adopt_locked(app, ledger, baseline, &lock)?;
            bail!("native package review expired: installation changed");
        }
        if !self.repository.can_insert(&ledger.receipts, &id) {
            self.adopt_locked(app, ledger, baseline, &lock)?;
            bail!("too many native plugins");
        }
        if let Some(current) = old.as_ref().filter(|receipt| receipt.digest == digest) {
            if let Err(error) = self
                .repository
                .validate_staged(&package)
                .context("cached native plugin is unavailable; roll back or uninstall before importing again")
            {
                self.adopt_locked(app, ledger, baseline, &lock)?;
                return Err(error);
            }
            if current.enabled {
                self.adopt_locked(app, ledger, baseline, &lock)?;
                return Ok(());
            }
            return self.set_enabled_loaded_locked(app, &id, true, ledger, baseline, &lock);
        }
        let source = match old.as_ref() {
            Some(receipt) => receipt.source.clone(),
            None => super::token()?,
        };
        let previous = old.as_ref().map(|receipt| receipt.digest.clone());
        if let Err(error) = self.repository.stage_locked(&package, &lock) {
            self.restore_baseline_locked(app, ledger, baseline, &lock)?;
            return Err(error);
        }
        let receipt = Receipt {
            id: id.clone(),
            digest,
            source,
            enabled: true,
            previous,
        };
        let mut next = ledger.receipts.clone();
        next.insert(id, receipt);
        let pending_storage_cleanups = ledger.pending_storage_cleanups.clone();
        self.commit_change_locked(app, ledger, baseline, next, pending_storage_cleanups, &lock)
    }

    pub fn set_enabled(&mut self, app: &Application, id: &str, enabled: bool) -> Result<()> {
        let lock = self.repository.lock()?;
        let (ledger, baseline) = self.load_target_locked(app, id, &lock)?;
        self.set_enabled_loaded_locked(app, id, enabled, ledger, baseline, &lock)
    }

    fn set_enabled_loaded_locked(
        &mut self,
        app: &Application,
        id: &str,
        enabled: bool,
        ledger: NativePackageLedger,
        baseline: PreparedCatalog,
        lock: &NativePackageLock,
    ) -> Result<()> {
        let Some(current) = ledger.receipts.get(id).cloned() else {
            self.adopt_locked(app, ledger, baseline, lock)?;
            bail!("native plugin not installed");
        };
        if current.enabled == enabled {
            self.adopt_locked(app, ledger, baseline, lock)?;
            return Ok(());
        }
        let mut next = ledger.receipts.clone();
        next.get_mut(id).expect("receipt checked above").enabled = enabled;
        let pending_storage_cleanups = ledger.pending_storage_cleanups.clone();
        self.commit_change_locked(app, ledger, baseline, next, pending_storage_cleanups, lock)
    }

    pub fn uninstall(&mut self, app: &Application, id: &str) -> Result<()> {
        ensure!(
            !self.repository.is_builtin(id),
            "built-in native plugin cannot be uninstalled"
        );
        let lock = self.repository.lock()?;
        let (ledger, baseline) = self.load_target_locked(app, id, &lock)?;
        let mut next = ledger.receipts.clone();
        let removed = next.remove(id).context("native plugin not installed")?;
        let namespace = super::storage_namespace(&removed.id, &removed.source);
        let mut pending = ledger.pending_storage_cleanups.clone();
        pending.insert(namespace);
        self.commit_change_locked(app, ledger, baseline, next, pending, &lock)
    }

    pub fn rollback(&mut self, app: &Application, id: &str) -> Result<()> {
        ensure!(
            !self.repository.is_builtin(id),
            "built-in native plugin cannot be rolled back"
        );
        let lock = self.repository.lock()?;
        let (ledger, baseline) = self.load_target_locked(app, id, &lock)?;
        let current = ledger
            .receipts
            .get(id)
            .context("native plugin not installed")?;
        let Some(previous) = current.previous.clone() else {
            self.adopt_locked(app, ledger, baseline, &lock)?;
            bail!("no approved native plugin version to restore");
        };
        if let Err(error) = self.validate_rollback_target(current, &previous) {
            self.adopt_locked(app, ledger, baseline, &lock)?;
            return Err(error);
        }
        let mut next = ledger.receipts.clone();
        let receipt = next.get_mut(id).context("native plugin not installed")?;
        receipt.previous = Some(std::mem::replace(&mut receipt.digest, previous));
        let pending_storage_cleanups = ledger.pending_storage_cleanups.clone();
        self.commit_change_locked(app, ledger, baseline, next, pending_storage_cleanups, &lock)
    }

    fn load_target_locked(
        &mut self,
        app: &Application,
        id: &str,
        lock: &NativePackageLock,
    ) -> Result<(NativePackageLedger, PreparedCatalog)> {
        let (ledger, baseline) = self.load_locked(lock)?;
        let Some(current) = ledger.receipts.get(id) else {
            self.adopt_locked(app, ledger, baseline, lock)?;
            bail!("native plugin not installed");
        };
        if !self.matches_installation(id, &current.source, &current.digest) {
            self.adopt_locked(app, ledger, baseline, lock)?;
            bail!("native plugin installation changed; refresh before retrying");
        }
        Ok((ledger, baseline))
    }

    fn load_locked(
        &self,
        lock: &NativePackageLock,
    ) -> Result<(NativePackageLedger, PreparedCatalog)> {
        let ledger = self.repository.reload_ledger_locked(lock)?;
        let baseline = self.prepare(&ledger.receipts)?;
        Ok((ledger, baseline))
    }

    fn adopt_locked(
        &mut self,
        app: &Application,
        ledger: NativePackageLedger,
        prepared: PreparedCatalog,
        lock: &NativePackageLock,
    ) -> Result<()> {
        let catalog_changed = self.receipts != ledger.receipts
            || self.statuses != prepared.statuses
            || self.assets != prepared.assets;
        if catalog_changed {
            self.publish(app, prepared)?;
            self.receipts = ledger.receipts;
            self.repository.collect_unused_locked(&self.receipts, lock);
        }
        let pending_changed = self.pending_storage_cleanups != ledger.pending_storage_cleanups;
        self.pending_storage_cleanups = ledger.pending_storage_cleanups;
        if pending_changed {
            self.flush_pending_storage_cleanups_locked(app, lock);
        }
        Ok(())
    }

    fn commit_change_locked(
        &mut self,
        app: &Application,
        previous: NativePackageLedger,
        baseline: PreparedCatalog,
        next: BTreeMap<String, Receipt>,
        pending_storage_cleanups: BTreeSet<String>,
        lock: &NativePackageLock,
    ) -> Result<()> {
        let prepared = match self.prepare(&next) {
            Ok(prepared) => prepared,
            Err(error) => {
                self.restore_baseline_locked(app, previous, baseline, lock)?;
                return Err(error);
            }
        };
        if let Err(error) =
            self.validate_change(&previous.receipts, &baseline.statuses, &next, &prepared)
        {
            self.restore_baseline_locked(app, previous, baseline, lock)?;
            return Err(error);
        }
        let ledger = NativePackageLedger {
            receipts: next.clone(),
            pending_storage_cleanups: pending_storage_cleanups.clone(),
        };
        if let Err(error) = self.repository.save(&ledger) {
            self.restore_baseline_locked(app, previous, baseline, lock)?;
            return Err(error);
        }
        if let Err(error) = self.publish(app, prepared) {
            self.repository
                .save(&previous)
                .context("restoring native plugin receipts")?;
            self.restore_baseline_locked(app, previous, baseline, lock)?;
            return Err(error);
        }
        let invalidate_pending = self.pending.as_ref().is_some_and(|pending| {
            let id = &pending.package.manifest().id;
            previous
                .receipts
                .get(id)
                .map(|receipt| (&receipt.digest, receipt.enabled))
                != next
                    .get(id)
                    .map(|receipt| (&receipt.digest, receipt.enabled))
        });
        self.receipts = next;
        self.pending_storage_cleanups = pending_storage_cleanups;
        if invalidate_pending {
            self.pending = None;
        }
        self.repository.collect_unused_locked(&self.receipts, lock);
        self.flush_pending_storage_cleanups_locked(app, lock);
        Ok(())
    }

    fn restore_baseline_locked(
        &mut self,
        app: &Application,
        previous: NativePackageLedger,
        baseline: PreparedCatalog,
        lock: &NativePackageLock,
    ) -> Result<()> {
        let result = self.adopt_locked(app, previous, baseline, lock);
        self.repository.collect_unused_locked(&self.receipts, lock);
        result
    }

    fn validate_change(
        &self,
        previous_receipts: &BTreeMap<String, Receipt>,
        baseline_statuses: &[NativePackageStatus],
        next: &BTreeMap<String, Receipt>,
        prepared: &PreparedCatalog,
    ) -> Result<()> {
        let previously_available: BTreeSet<&str> = baseline_statuses
            .iter()
            .filter(|status| status.available)
            .map(|status| status.id.as_str())
            .collect();
        for status in &prepared.statuses {
            let old = previous_receipts.get(&status.id);
            let digest_changed = old.is_none_or(|old| old.digest != status.digest);
            let enabling = status.enabled && old.is_none_or(|old| !old.enabled);
            if status.available {
                continue;
            }
            if prepared.capacity_conflicts.contains(&status.id)
                && previously_available.contains(status.id.as_str())
                && next.contains_key(&status.id)
            {
                bail!("native plugin change would make {} unavailable", status.id);
            }
            if digest_changed || enabling {
                bail!("native plugin is unavailable; restore or uninstall it");
            }
        }
        Ok(())
    }

    fn flush_pending_storage_cleanups_locked(
        &mut self,
        app: &Application,
        _lock: &NativePackageLock,
    ) {
        if self.pending_storage_cleanups.is_empty() {
            return;
        }
        let mut remaining = BTreeSet::new();
        for namespace in &self.pending_storage_cleanups {
            if let Err(error) = app.clear_native_storage_namespace(namespace) {
                tracing::warn!(
                    %namespace,
                    %error,
                    "native_plugin_storage_cleanup_failed"
                );
                remaining.insert(namespace.clone());
            }
        }
        if remaining == self.pending_storage_cleanups {
            return;
        }
        let ledger = NativePackageLedger {
            receipts: self.receipts.clone(),
            pending_storage_cleanups: remaining.clone(),
        };
        match self.repository.save(&ledger) {
            Ok(()) => self.pending_storage_cleanups = remaining,
            Err(error) => tracing::warn!(
                %error,
                "native_plugin_storage_cleanup_ledger_update_failed"
            ),
        }
    }

    fn prepare(&self, receipts: &BTreeMap<String, Receipt>) -> Result<PreparedCatalog> {
        let mut catalog = NativePluginCatalog::default();
        let mut statuses = Vec::new();
        let mut assets = BTreeMap::new();
        let mut capacity_conflicts = BTreeSet::new();
        let mut ordered: Vec<&Receipt> = receipts.values().collect();
        ordered.sort_by_key(|receipt| !self.repository.is_builtin(&receipt.id));
        for receipt in ordered {
            match self.prepare_one(receipt, &mut catalog, &mut assets, &mut capacity_conflicts) {
                Ok(status) => statuses.push(status),
                Err(error) => {
                    tracing::warn!(
                        plugin_id = %receipt.id,
                        %error,
                        "native_plugin_package_unavailable"
                    );
                    statuses.push(self.unavailable_status(receipt));
                }
            }
        }
        Ok(PreparedCatalog {
            catalog,
            statuses,
            assets,
            capacity_conflicts,
        })
    }

    fn prepare_one(
        &self,
        receipt: &Receipt,
        catalog: &mut NativePluginCatalog,
        assets: &mut BTreeMap<(String, String), NativeResourceFile>,
        capacity_conflicts: &mut BTreeSet<String>,
    ) -> Result<NativePackageStatus> {
        let builtin = self.repository.is_builtin(&receipt.id);
        let package = self
            .repository
            .package(&receipt.digest)
            .and_then(|package| {
                ensure!(
                    package.digest() == receipt.digest && package.manifest().id == receipt.id,
                    "installed native plugin changed"
                );
                Ok(package)
            })?;
        let manifest = package.manifest();
        let entry = package
            .assets()
            .find(|asset| asset.path() == manifest.entry)
            .context("native entry resource missing")?;
        let entry_file = self.repository.resource_file(&receipt.digest, entry);
        let prepared = NativePluginCatalog::prepare(
            self.platform,
            [(
                package.clone(),
                NativePackageApproval {
                    plugin_id: receipt.id.clone(),
                    content_digest: receipt.digest.clone(),
                    permissions: manifest.permissions.clone(),
                    source_id: receipt.source.clone(),
                },
                entry_file,
            )],
        )?;
        let status = NativePackageStatus {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            entry: manifest.entry.clone(),
            digest: receipt.digest.clone(),
            source_id: receipt.source.clone(),
            enabled: receipt.enabled,
            available: true,
            permissions: manifest.permissions.clone(),
            storage_keys: manifest.storage_keys.clone(),
            rollback: !builtin && receipt.previous.is_some(),
            builtin,
            open_action_id: receipt
                .enabled
                .then(|| {
                    manifest
                        .commands
                        .iter()
                        .find(|command| {
                            command.runtime == NativeCommandRuntime::Workspace
                                && command.input_policy.allows_blank_input()
                        })
                        .map(|command| format!("native:{}:{}", manifest.id, command.id))
                })
                .flatten(),
        };
        if !receipt.enabled {
            return Ok(status);
        }
        if let Err(error) = catalog.merge(prepared) {
            tracing::warn!(
                plugin_id = %receipt.id,
                %error,
                "native_plugin_catalog_conflict"
            );
            capacity_conflicts.insert(receipt.id.clone());
            return Ok(self.unavailable_status(receipt));
        }
        for asset in package
            .assets()
            .filter(|asset| asset.path() != "manifest.json")
        {
            assets.insert(
                (receipt.digest.clone(), asset.path().into()),
                self.repository.resource_file(&receipt.digest, asset),
            );
        }
        Ok(status)
    }

    fn unavailable_status(&self, receipt: &Receipt) -> NativePackageStatus {
        let builtin = self.repository.is_builtin(&receipt.id);
        NativePackageStatus {
            id: receipt.id.clone(),
            name: receipt.id.clone(),
            version: String::new(),
            entry: String::new(),
            digest: receipt.digest.clone(),
            source_id: receipt.source.clone(),
            enabled: receipt.enabled,
            available: false,
            permissions: Vec::new(),
            storage_keys: Vec::new(),
            rollback: !builtin && receipt.previous.is_some(),
            builtin,
            open_action_id: None,
        }
    }

    fn validate_rollback_target(&self, receipt: &Receipt, digest: &str) -> Result<()> {
        let package = self
            .repository
            .package(digest)
            .context("approved native plugin version is unavailable")?;
        ensure!(
            package.digest() == digest && package.manifest().id == receipt.id,
            "approved native plugin version changed"
        );
        self.repository.validate_staged(&package)?;
        let manifest = package.manifest();
        let entry = package
            .assets()
            .find(|asset| asset.path() == manifest.entry)
            .context("native entry resource missing")?;
        let entry_file = self.repository.resource_file(digest, entry);
        let approval = NativePackageApproval {
            plugin_id: receipt.id.clone(),
            content_digest: digest.to_owned(),
            permissions: manifest.permissions.clone(),
            source_id: receipt.source.clone(),
        };
        NativePluginCatalog::prepare(self.platform, [(package, approval, entry_file)])?;
        Ok(())
    }

    fn publish(&mut self, app: &Application, prepared: PreparedCatalog) -> Result<()> {
        let installed_ids = prepared
            .statuses
            .iter()
            .map(|status| status.id.clone())
            .collect();
        app.publish_native_catalog_with_installed(prepared.catalog, installed_ids)?;
        self.assets = prepared.assets;
        self.statuses = prepared.statuses;
        Ok(())
    }

    pub fn resource_file(&self, digest: &str, path: &str) -> Result<NativeResourceFile> {
        self.assets
            .get(&(digest.to_owned(), path.to_owned()))
            .cloned()
            .context("native plugin resource is not approved")
    }

    pub fn resource(&self, digest: &str, path: &str) -> Result<Vec<u8>> {
        self.resource_file(digest, path)?.read()
    }
}

struct PreparedCatalog {
    catalog: NativePluginCatalog,
    statuses: Vec<NativePackageStatus>,
    assets: BTreeMap<(String, String), NativeResourceFile>,
    capacity_conflicts: BTreeSet<String>,
}

fn same_permission(old: &NativePermission, new: &NativePermission) -> bool {
    match (old, new) {
        (
            NativePermission::ContextRead { types: old },
            NativePermission::ContextRead { types: new },
        )
        | (NativePermission::Https { domains: old }, NativePermission::Https { domains: new })
        | (
            NativePermission::LocalStorage { keys: old },
            NativePermission::LocalStorage { keys: new },
        ) => old.len() == new.len() && old.iter().all(|item| new.contains(item)),
        _ => old == new,
    }
}

#[cfg(test)]
mod tests;
