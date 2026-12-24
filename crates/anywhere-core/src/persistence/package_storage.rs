//! Shared disk primitives for bounded plugin package receipts and immutable resources.
use anyhow::{ensure, Context, Result};
use anywhere_plugin::archive::{PackageManifest, VerifiedAsset, VerifiedPackage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const MAX_THIRD_PARTY_RECEIPTS: usize = 64;
pub(crate) const MAX_RECEIPTS_BYTES: usize = 256 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    pub id: String,
    pub digest: String,
    pub source: String,
    pub enabled: bool,
    pub previous: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PackageResourceFile {
    root: PathBuf,
    path: PathBuf,
    size: u64,
    sha256: String,
    label: &'static str,
}

impl PackageResourceFile {
    pub fn read(&self) -> Result<Vec<u8>> {
        let bytes = read_regular_within(&self.path, Some(&self.root), self.size, self.label)?;
        ensure!(
            bytes.len() as u64 == self.size && hex::encode(Sha256::digest(&bytes)) == self.sha256,
            "{} resource changed",
            self.label
        );
        Ok(bytes)
    }
}

pub(crate) struct PackageDir {
    root: PathBuf,
    builtin_ids: BTreeSet<String>,
    label: &'static str,
}

impl PackageDir {
    pub fn open(root: PathBuf, builtin_ids: BTreeSet<String>, label: &'static str) -> Result<Self> {
        fs::create_dir_all(&root)?;
        let root = fs::canonicalize(root)?;
        Ok(Self {
            root,
            builtin_ids,
            label,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_builtin(&self, id: &str) -> bool {
        self.builtin_ids.contains(id)
    }

    pub fn can_insert(&self, receipts: &BTreeMap<String, Receipt>, id: &str) -> bool {
        self.is_builtin(id)
            || receipts.contains_key(id)
            || self.third_party_count(receipts) < MAX_THIRD_PARTY_RECEIPTS
    }

    fn third_party_count(&self, receipts: &BTreeMap<String, Receipt>) -> usize {
        receipts.keys().filter(|id| !self.is_builtin(id)).count()
    }

    pub fn validate_count(&self, receipts: &BTreeMap<String, Receipt>) -> Result<()> {
        ensure!(
            self.third_party_count(receipts) <= MAX_THIRD_PARTY_RECEIPTS,
            "too many {} receipts",
            self.label
        );
        Ok(())
    }

    pub fn validate_receipts(&self, receipts: &BTreeMap<String, Receipt>) -> Result<()> {
        self.validate_count(receipts)?;
        for (id, item) in receipts {
            ensure!(
                id == &item.id
                    && valid_digest(&item.digest)
                    && item.previous.as_ref().is_none_or(|p| valid_digest(p)),
                "invalid {} receipt",
                self.label
            );
        }
        Ok(())
    }

    pub fn read_ledger_bytes(&self) -> Result<Option<Vec<u8>>> {
        let path = self.root.join("receipts.json");
        if !path.exists() {
            return Ok(None);
        }
        read_regular(&path, MAX_RECEIPTS_BYTES as u64, self.label).map(Some)
    }

    pub fn save_ledger_bytes(&self, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() <= MAX_RECEIPTS_BYTES,
            "{} receipts exceed size limit",
            self.label
        );
        anywhere_platform::private_storage::replace_file(&self.root.join("receipts.json"), bytes)
    }

    pub fn package<M: PackageManifest>(
        &self,
        digest: &str,
        max_archive_bytes: u64,
    ) -> Result<VerifiedPackage<M>> {
        let path = self.root.join(digest).join("package.awplugin");
        VerifiedPackage::<M>::read(std::io::Cursor::new(read_regular(
            &path,
            max_archive_bytes,
            self.label,
        )?))
    }

    pub fn resource_file(&self, digest: &str, asset: &VerifiedAsset) -> PackageResourceFile {
        PackageResourceFile {
            root: self.root.clone(),
            path: self.root.join(digest).join("assets").join(asset.path()),
            size: asset.size(),
            sha256: asset.sha256(),
            label: self.label,
        }
    }

    pub fn populate_stage<M: PackageManifest>(
        &self,
        package: &VerifiedPackage<M>,
        prefix: Option<&str>,
        max_asset_bytes: u64,
    ) -> Result<tempfile::TempDir> {
        let stage = match prefix {
            Some(prefix) => tempfile::Builder::new()
                .prefix(prefix)
                .tempdir_in(&self.root)?,
            None => tempfile::tempdir_in(&self.root)?,
        };
        let mut archive = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(stage.path().join("package.awplugin"))?;
        package.write_archive(&mut archive)?;
        archive.sync_all()?;
        // Close staged files before publishing the directory on Windows.
        drop(archive);
        for asset in package.assets() {
            let path = stage.path().join("assets").join(asset.path());
            fs::create_dir_all(
                path.parent()
                    .with_context(|| format!("invalid {} resource parent", self.label))?,
            )?;
            let bytes = package.read_asset(asset.path(), max_asset_bytes)?;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)?;
            file.write_all(&bytes)?;
        }
        Ok(stage)
    }

    pub fn validate_staged<M: PackageManifest>(
        &self,
        package: &VerifiedPackage<M>,
        max_archive_bytes: u64,
    ) -> Result<()> {
        let installed: VerifiedPackage<M> = self.package(package.digest(), max_archive_bytes)?;
        ensure!(
            installed.digest() == package.digest(),
            "cached {} package changed",
            self.label
        );
        for asset in package.assets() {
            self.resource_file(package.digest(), asset).read()?;
        }
        Ok(())
    }

    pub fn collect_unused(&self, receipts: &BTreeMap<String, Receipt>, require_dir: bool) {
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if valid_digest(&name)
                    && !receipts
                        .values()
                        .any(|r| r.digest == name || r.previous.as_ref() == Some(&name))
                {
                    if require_dir
                        && !fs::symlink_metadata(entry.path())
                            .is_ok_and(|metadata| metadata.file_type().is_dir())
                    {
                        continue;
                    }
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
    }
}

pub(crate) fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(crate) fn read_regular(path: &Path, limit: u64, label: &str) -> Result<Vec<u8>> {
    read_regular_within(path, None, limit, label)
}

pub(crate) fn read_regular_within(
    path: &Path,
    stop_at: Option<&Path>,
    limit: u64,
    label: &str,
) -> Result<Vec<u8>> {
    // Never follow an installed symlink, including a substituted parent directory.
    for ancestor in path.ancestors() {
        ensure!(
            !fs::symlink_metadata(ancestor)?.file_type().is_symlink(),
            "{label} links are unsupported"
        );
        if stop_at == Some(ancestor) {
            break;
        }
    }
    let file = fs::File::open(path)?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && metadata.len() <= limit,
        "{label} resource exceeds limit"
    );
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "{label} resource exceeds limit"
    );
    Ok(bytes)
}

pub(crate) fn open_local_package_file(path: &Path, label: &str) -> Result<fs::File> {
    ensure!(path.is_file(), "choose a local {label} file");
    let source = fs::File::open(path)?;
    ensure!(
        source.metadata()?.is_file(),
        "{label} source is not a regular file"
    );
    Ok(source)
}

pub(crate) fn upsert_builtin_receipt(
    receipts: &mut BTreeMap<String, Receipt>,
    id: &str,
    digest: String,
) -> bool {
    if let Some(existing) = receipts.get_mut(id) {
        if existing.digest != digest || existing.previous.is_some() {
            existing.digest = digest;
            existing.previous = None;
            return true;
        }
        return false;
    }
    receipts.insert(
        id.to_owned(),
        Receipt {
            id: id.to_owned(),
            digest,
            source: format!("builtin:{id}"),
            enabled: true,
            previous: None,
        },
    );
    true
}

pub(crate) fn diff_permissions<P: Clone>(
    previous: &[P],
    current: &[P],
    name: impl Fn(&P) -> &'static str,
    same: impl Fn(&P, &P) -> bool,
) -> (Vec<P>, Vec<P>, Vec<(P, P)>) {
    let mut added = Vec::new();
    let mut scopes = Vec::new();
    for permission in current {
        match previous
            .iter()
            .find(|existing| name(existing) == name(permission))
        {
            None => added.push(permission.clone()),
            Some(existing) if !same(existing, permission) => {
                scopes.push((existing.clone(), permission.clone()));
            }
            _ => {}
        }
    }
    let removed = previous
        .iter()
        .filter(|existing| {
            current
                .iter()
                .all(|permission| name(permission) != name(existing))
        })
        .cloned()
        .collect();
    (added, removed, scopes)
}
