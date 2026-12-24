//! Disk adapter for bounded Web package receipts and immutable resources. No catalog
//! publication, Application access, permission decisions or UI operations belong here.
use super::package_storage::PackageDir;
pub use super::package_storage::PackageResourceFile as WebResourceFile;
pub(crate) use super::package_storage::Receipt;
use anyhow::Result;
use anywhere_plugin::web::{VerifiedAsset, VerifiedWebPackage, MAX_ARCHIVE_BYTES, MAX_ASSET_BYTES};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

pub(crate) struct WebPackageRepository(PackageDir);

impl WebPackageRepository {
    pub fn open(
        root: PathBuf,
        builtin_ids: BTreeSet<String>,
    ) -> Result<(Self, BTreeMap<String, Receipt>)> {
        let dir = PackageDir::open(root, builtin_ids, "Web")?;
        let receipts = if let Some(bytes) = dir.read_ledger_bytes()? {
            let receipts: BTreeMap<String, Receipt> = serde_json::from_slice(&bytes)?;
            dir.validate_receipts(&receipts)?;
            receipts
        } else {
            BTreeMap::new()
        };
        Ok((Self(dir), receipts))
    }
    pub fn is_builtin(&self, id: &str) -> bool {
        self.0.is_builtin(id)
    }
    pub fn can_insert(&self, receipts: &BTreeMap<String, Receipt>, id: &str) -> bool {
        self.0.can_insert(receipts, id)
    }
    pub fn package(&self, digest: &str) -> Result<VerifiedWebPackage> {
        self.0.package(digest, MAX_ARCHIVE_BYTES as u64)
    }
    pub fn resource_file(&self, digest: &str, asset: &VerifiedAsset) -> WebResourceFile {
        self.0.resource_file(digest, asset)
    }
    pub fn save(&self, receipts: &BTreeMap<String, Receipt>) -> Result<()> {
        self.0.validate_count(receipts)?;
        self.0.save_ledger_bytes(&serde_json::to_vec(receipts)?)
    }
    pub fn stage(&self, package: &VerifiedWebPackage) -> Result<()> {
        let destination = self.0.root().join(package.digest());
        if destination.exists() {
            return self.validate_staged(package);
        }
        let stage = self.0.populate_stage(package, None, MAX_ASSET_BYTES)?;
        fs::rename(stage.path(), destination)?;
        let _ = stage.keep();
        Ok(())
    }
    /// Validate every cached asset before reusing an existing digest.
    pub fn validate_staged(&self, package: &VerifiedWebPackage) -> Result<()> {
        self.0.validate_staged(package, MAX_ARCHIVE_BYTES as u64)
    }

    pub fn collect_unused(&self, receipts: &BTreeMap<String, Receipt>) {
        self.0.collect_unused(receipts, false);
    }
}
