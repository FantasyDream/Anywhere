//! Disk adapter for bounded native plugin receipts and immutable resources.
use super::package_storage::PackageDir;
pub use super::package_storage::PackageResourceFile as NativeResourceFile;
pub(crate) use super::package_storage::Receipt;
use anyhow::{ensure, Result};
use anywhere_plugin::native::{
    VerifiedAsset, VerifiedNativePackage, MAX_ARCHIVE_BYTES, MAX_ASSET_BYTES,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

const MAX_PENDING_STORAGE_CLEANUPS: usize = 256;
const STAGE_PREFIX: &str = ".native-package-stage-";
const STAGE_LOCK_FILE: &str = ".native-package-stage.lock";
const STAGE_LOCK_RETRY: Duration = Duration::from_millis(10);

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NativePackageLedger {
    pub receipts: BTreeMap<String, Receipt>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub pending_storage_cleanups: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredLedger {
    Current(NativePackageLedger),
    Legacy(BTreeMap<String, Receipt>),
}

pub(crate) struct NativePackageRepository(PackageDir);

pub(crate) struct NativePackageLock {
    file: File,
}

impl NativePackageRepository {
    pub fn open(
        root: PathBuf,
        builtin_ids: BTreeSet<String>,
    ) -> Result<(Self, NativePackageLedger)> {
        let repository = Self(PackageDir::open(root, builtin_ids, "native plugin")?);
        repository.collect_stale_stages();
        let ledger = repository.load_ledger()?;
        repository.validate_ledger(&ledger)?;
        Ok((repository, ledger))
    }

    fn load_ledger(&self) -> Result<NativePackageLedger> {
        let Some(bytes) = self.0.read_ledger_bytes()? else {
            return Ok(NativePackageLedger::default());
        };
        let stored: StoredLedger = serde_json::from_slice(&bytes)?;
        Ok(match stored {
            StoredLedger::Current(ledger) => ledger,
            StoredLedger::Legacy(receipts) => NativePackageLedger {
                receipts,
                pending_storage_cleanups: BTreeSet::new(),
            },
        })
    }

    pub fn is_builtin(&self, id: &str) -> bool {
        self.0.is_builtin(id)
    }

    pub fn can_insert(&self, receipts: &BTreeMap<String, Receipt>, id: &str) -> bool {
        self.0.can_insert(receipts, id)
    }

    fn validate_ledger(&self, ledger: &NativePackageLedger) -> Result<()> {
        self.0.validate_receipts(&ledger.receipts)?;
        ensure!(
            ledger.pending_storage_cleanups.len() <= MAX_PENDING_STORAGE_CLEANUPS,
            "too many native plugin storage cleanups"
        );
        for namespace in &ledger.pending_storage_cleanups {
            ensure!(
                !namespace.is_empty()
                    && namespace.len() <= 256
                    && namespace.bytes().all(|byte| byte.is_ascii_graphic()),
                "invalid native plugin storage cleanup"
            );
        }
        Ok(())
    }

    pub fn package(&self, digest: &str) -> Result<VerifiedNativePackage> {
        self.0.package(digest, MAX_ARCHIVE_BYTES as u64)
    }

    pub fn resource_file(&self, digest: &str, asset: &VerifiedAsset) -> NativeResourceFile {
        self.0.resource_file(digest, asset)
    }

    pub fn save(&self, ledger: &NativePackageLedger) -> Result<()> {
        self.validate_ledger(ledger)?;
        self.0.save_ledger_bytes(&serde_json::to_vec(ledger)?)
    }

    pub(crate) fn lock(&self) -> Result<NativePackageLock> {
        NativePackageLock::acquire(self.0.root())
    }

    pub(crate) fn reload_ledger_locked(
        &self,
        _lock: &NativePackageLock,
    ) -> Result<NativePackageLedger> {
        let ledger = self.load_ledger()?;
        self.validate_ledger(&ledger)?;
        Ok(ledger)
    }

    pub(crate) fn stage_locked(
        &self,
        package: &VerifiedNativePackage,
        _lock: &NativePackageLock,
    ) -> Result<()> {
        clean_stale_stages(self.0.root());
        let destination = self.0.root().join(package.digest());
        match fs::symlink_metadata(&destination) {
            Ok(_) => self.validate_staged(package),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.stage_new(package, &destination)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn stage_builtin_locked(
        &self,
        package: &VerifiedNativePackage,
        _lock: &NativePackageLock,
    ) -> Result<()> {
        clean_stale_stages(self.0.root());
        let destination = self.0.root().join(package.digest());
        match fs::symlink_metadata(&destination) {
            Ok(metadata) => {
                if self.validate_staged(package).is_ok() {
                    return Ok(());
                }
                ensure!(
                    !metadata.file_type().is_symlink()
                        && (metadata.file_type().is_dir() || metadata.file_type().is_file()),
                    "built-in native plugin cache is not a regular directory or file"
                );
                self.stage_replacing(package, &destination)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.stage_new(package, &destination)
            }
            Err(error) => Err(error.into()),
        }
    }

    fn stage_new(&self, package: &VerifiedNativePackage, destination: &Path) -> Result<()> {
        let stage = self
            .0
            .populate_stage(package, Some(STAGE_PREFIX), MAX_ASSET_BYTES)?;
        fs::rename(stage.path(), destination)?;
        let _ = stage.keep();
        Ok(())
    }

    fn stage_replacing(&self, package: &VerifiedNativePackage, destination: &Path) -> Result<()> {
        let stage = self
            .0
            .populate_stage(package, Some(STAGE_PREFIX), MAX_ASSET_BYTES)?;
        let backup = tempfile::Builder::new()
            .prefix(STAGE_PREFIX)
            .tempdir_in(self.0.root())?;
        let corrupt = backup.path().join("corrupt");
        fs::rename(destination, &corrupt)?;
        match fs::rename(stage.path(), destination) {
            Ok(()) => {
                let _ = stage.keep();
                Ok(())
            }
            Err(error) => {
                let _ = fs::rename(&corrupt, destination);
                Err(error.into())
            }
        }
    }

    pub fn validate_staged(&self, package: &VerifiedNativePackage) -> Result<()> {
        self.0.validate_staged(package, MAX_ARCHIVE_BYTES as u64)
    }

    #[cfg(test)]
    pub fn collect_unused(&self, receipts: &BTreeMap<String, Receipt>) {
        let Ok(Some(lock)) = NativePackageLock::try_acquire(self.0.root()) else {
            return;
        };
        self.collect_unused_locked(receipts, &lock);
    }

    pub(crate) fn collect_unused_locked(
        &self,
        receipts: &BTreeMap<String, Receipt>,
        _lock: &NativePackageLock,
    ) {
        clean_stale_stages(self.0.root());
        let Ok(persisted) = self
            .load_ledger()
            .and_then(|ledger| self.validate_ledger(&ledger).map(|()| ledger))
        else {
            return;
        };
        let mut protected = receipts.clone();
        protected.extend(persisted.receipts);
        self.0.collect_unused(&protected, true);
    }

    fn collect_stale_stages(&self) {
        let Ok(Some(_lock)) = NativePackageLock::try_acquire(self.0.root()) else {
            return;
        };
        clean_stale_stages(self.0.root());
    }
}

impl NativePackageLock {
    fn acquire(root: &Path) -> Result<Self> {
        let file = open_stage_lock(root)?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { file }),
                Err(TryLockError::WouldBlock) => thread::sleep(STAGE_LOCK_RETRY),
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
    }

    fn try_acquire(root: &Path) -> Result<Option<Self>> {
        let file = open_stage_lock(root)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

impl Drop for NativePackageLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn open_stage_lock(root: &Path) -> Result<File> {
    let path = root.join(STAGE_LOCK_FILE);
    let file = anywhere_platform::private_storage::open_private_file(&path)?;
    ensure!(
        file.metadata()?.is_file(),
        "native plugin staging lock is not a regular file"
    );
    Ok(file)
}

fn clean_stale_stages(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGE_PREFIX)
        {
            continue;
        }
        if !fs::symlink_metadata(entry.path()).is_ok_and(|metadata| metadata.file_type().is_dir()) {
            continue;
        }
        let _ = fs::remove_dir_all(entry.path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Cursor, Write};
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn create_directory(path: &Path) {
        fs::create_dir_all(path).unwrap();
        fs::write(path.join("marker"), b"keep").unwrap();
    }

    fn minimal_package() -> anywhere_plugin::native::VerifiedNativePackage {
        let manifest = json!({
            "schemaVersion": 1,
            "id": "dev.example.lock",
            "name": "Lock Example",
            "version": "1.0.0",
            "apiVersion": "1",
            "platforms": ["macos"],
            "entry": "bundle.mjs",
            "permissions": [],
            "storageKeys": [],
            "resolvers": [],
            "commands": [{
                "id": "run",
                "title": "Run",
                "accepts": [],
                "inputPolicy": "none",
                "entrypoint": "run",
                "runtime": "background"
            }]
        });
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in [
            ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
            (
                "bundle.mjs",
                b"export default { async __anywhereDispatch() { return {}; } };".to_vec(),
            ),
        ] {
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(&bytes).unwrap();
        }
        anywhere_plugin::native::VerifiedNativePackage::read(Cursor::new(
            zip.finish().unwrap().into_inner(),
        ))
        .unwrap()
    }

    #[test]
    fn open_removes_only_abandoned_regular_stage_directories() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("packages");
        fs::create_dir_all(&root).unwrap();
        let abandoned = root.join(format!("{STAGE_PREFIX}abandoned"));
        create_directory(&abandoned);
        let stage_file = root.join(format!("{STAGE_PREFIX}file"));
        fs::write(&stage_file, b"not a directory").unwrap();
        let digest = root.join("a".repeat(64));
        create_directory(&digest);
        let unrelated = root.join("notes");
        create_directory(&unrelated);
        let receipts = root.join("receipts.json");
        fs::write(&receipts, b"{}").unwrap();
        #[cfg(unix)]
        let linked_target = root.join("linked-target");
        #[cfg(unix)]
        {
            create_directory(&linked_target);
            std::os::unix::fs::symlink(&linked_target, root.join(format!("{STAGE_PREFIX}symlink")))
                .unwrap();
        }

        let (repository, loaded) =
            NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();

        assert!(loaded.receipts.is_empty());
        assert!(loaded.pending_storage_cleanups.is_empty());
        assert!(!abandoned.exists());
        assert!(stage_file.is_file());
        assert!(digest.join("marker").is_file());
        assert!(unrelated.join("marker").is_file());
        assert_eq!(fs::read(&receipts).unwrap(), b"{}");
        assert!(repository.0.root().join(STAGE_LOCK_FILE).is_file());
        #[cfg(unix)]
        {
            let link = root.join(format!("{STAGE_PREFIX}symlink"));
            assert!(fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink());
            assert!(linked_target.join("marker").is_file());
        }
    }

    #[test]
    fn active_stage_lock_preserves_all_cleanup_targets() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("packages");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let stale = root.join(format!("{STAGE_PREFIX}active"));
        create_directory(&stale);
        let unused_digest = root.join("b".repeat(64));
        create_directory(&unused_digest);

        let active = NativePackageLock::acquire(&root).unwrap();
        let (repository, ledger) =
            NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        assert!(stale.join("marker").is_file());

        repository.collect_unused(&ledger.receipts);
        assert!(stale.join("marker").is_file());
        assert!(unused_digest.join("marker").is_file());

        drop(active);
        repository.collect_unused(&ledger.receipts);
        assert!(!stale.exists());
        assert!(!unused_digest.exists());
    }

    #[test]
    fn collect_unused_preserves_referenced_and_unrelated_entries() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("packages");
        fs::create_dir_all(&root).unwrap();
        let current = "c".repeat(64);
        let previous = "d".repeat(64);
        let unused = "e".repeat(64);
        for digest in [&current, &previous, &unused] {
            create_directory(&root.join(digest));
        }
        let unrelated = root.join("unrelated");
        create_directory(&unrelated);
        let receipts_file = root.join("receipts.json");
        fs::write(&receipts_file, b"{}").unwrap();
        let stale = root.join(format!("{STAGE_PREFIX}stale"));
        create_directory(&stale);
        let (repository, _) = NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        let mut receipts = BTreeMap::new();
        receipts.insert(
            "dev.example.keep".to_owned(),
            Receipt {
                id: "dev.example.keep".to_owned(),
                digest: current.clone(),
                source: "test".to_owned(),
                enabled: true,
                previous: Some(previous.clone()),
            },
        );
        let new_stale = root.join(format!("{STAGE_PREFIX}new-stale"));
        create_directory(&new_stale);

        repository.collect_unused(&receipts);

        assert!(root.join(current).join("marker").is_file());
        assert!(root.join(previous).join("marker").is_file());
        assert!(!root.join(unused).exists());
        assert!(unrelated.join("marker").is_file());
        assert_eq!(fs::read(&receipts_file).unwrap(), b"{}");
        assert!(!new_stale.exists());
    }

    #[test]
    fn legacy_receipt_map_loads_and_pending_storage_cleanups_roundtrip() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("packages");
        fs::create_dir_all(&root).unwrap();
        let digest = "a".repeat(64);
        let legacy = BTreeMap::from([(
            "dev.example.legacy".to_owned(),
            Receipt {
                id: "dev.example.legacy".to_owned(),
                digest: digest.clone(),
                source: "legacy-source".to_owned(),
                enabled: true,
                previous: None,
            },
        )]);
        fs::write(
            root.join("receipts.json"),
            serde_json::to_vec(&legacy).unwrap(),
        )
        .unwrap();

        let (repository, mut ledger) =
            NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        assert_eq!(ledger.receipts.len(), 1);
        assert_eq!(ledger.receipts["dev.example.legacy"].digest, digest);
        assert!(ledger.pending_storage_cleanups.is_empty());

        let namespace = format!("native.{}", "b".repeat(64));
        ledger.pending_storage_cleanups.insert(namespace.clone());
        repository.save(&ledger).unwrap();

        let (_, loaded) = NativePackageRepository::open(root, BTreeSet::new()).unwrap();
        assert_eq!(loaded.receipts.len(), 1);
        assert_eq!(loaded.receipts["dev.example.legacy"].digest, digest);
        assert!(loaded.pending_storage_cleanups.contains(&namespace));
    }

    #[test]
    fn package_lock_preserves_staged_digest_until_commit_or_release() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("packages");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let package = minimal_package();
        let digest_dir = root.join(package.digest());
        let (repository, _) = NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();

        let lock = repository.lock().unwrap();
        repository.stage_locked(&package, &lock).unwrap();
        assert!(digest_dir.join("package.awplugin").is_file());

        let (other, _) = NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        other.collect_unused(&BTreeMap::new());
        assert!(
            digest_dir.join("package.awplugin").is_file(),
            "another instance must not reclaim a staged package while the installer holds the lock"
        );

        drop(lock);
        other.collect_unused(&BTreeMap::new());
        assert!(!digest_dir.exists());
    }

    #[test]
    fn persisted_ledger_protects_committed_digest_from_stale_instance_cleanup() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("packages");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let package = minimal_package();
        let digest_dir = root.join(package.digest());
        let (repository, _) = NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        let lock = repository.lock().unwrap();
        repository.stage_locked(&package, &lock).unwrap();
        let mut ledger = NativePackageLedger::default();
        ledger.receipts.insert(
            "dev.example.lock".to_owned(),
            Receipt {
                id: "dev.example.lock".to_owned(),
                digest: package.digest().to_owned(),
                source: "instance-a".to_owned(),
                enabled: true,
                previous: None,
            },
        );
        repository.save(&ledger).unwrap();
        drop(lock);

        let (stale_instance, _) =
            NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        stale_instance.collect_unused(&BTreeMap::new());
        assert!(
            digest_dir.join("package.awplugin").is_file(),
            "cleanup must protect packages committed by another instance"
        );

        repository.save(&NativePackageLedger::default()).unwrap();
        stale_instance.collect_unused(&BTreeMap::new());
        assert!(!digest_dir.exists());
    }

    #[test]
    fn reload_after_lock_keeps_another_instance_commit_and_pending_cleanup() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("packages");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();

        let (first, stale) = NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        assert!(stale.receipts.is_empty());

        let external_digest = "a".repeat(64);
        let external_namespace = format!("native.{}", "b".repeat(64));
        let mut committed = NativePackageLedger::default();
        committed.receipts.insert(
            "dev.example.external".to_owned(),
            Receipt {
                id: "dev.example.external".to_owned(),
                digest: external_digest.clone(),
                source: "instance-b".to_owned(),
                enabled: true,
                previous: None,
            },
        );
        committed
            .pending_storage_cleanups
            .insert(external_namespace.clone());
        let (second, _) = NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        let second_lock = second.lock().unwrap();
        second.save(&committed).unwrap();
        drop(second_lock);

        let first_lock = first.lock().unwrap();
        let refreshed = first.reload_ledger_locked(&first_lock).unwrap();
        assert_eq!(refreshed.receipts.len(), 1);
        assert_eq!(
            refreshed.receipts["dev.example.external"].digest,
            external_digest
        );
        assert!(refreshed
            .pending_storage_cleanups
            .contains(&external_namespace));

        let own_digest = "c".repeat(64);
        let mut merged = refreshed;
        merged.receipts.insert(
            "dev.example.own".to_owned(),
            Receipt {
                id: "dev.example.own".to_owned(),
                digest: own_digest,
                source: "instance-a".to_owned(),
                enabled: true,
                previous: None,
            },
        );
        first.save(&merged).unwrap();
        drop(first_lock);

        let (_, loaded) = NativePackageRepository::open(root, BTreeSet::new()).unwrap();
        assert!(loaded.receipts.contains_key("dev.example.external"));
        assert!(loaded.receipts.contains_key("dev.example.own"));
        assert!(loaded
            .pending_storage_cleanups
            .contains(&external_namespace));
    }

    #[cfg(unix)]
    #[test]
    fn collect_unused_never_follows_symlinks() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("packages");
        fs::create_dir_all(&root).unwrap();
        let (repository, _) = NativePackageRepository::open(root.clone(), BTreeSet::new()).unwrap();
        let target = temporary.path().join("outside");
        create_directory(&target);
        let digest_link = root.join("f".repeat(64));
        std::os::unix::fs::symlink(&target, &digest_link).unwrap();
        let stage_link = root.join(format!("{STAGE_PREFIX}linked"));
        std::os::unix::fs::symlink(&target, &stage_link).unwrap();

        repository.collect_unused(&BTreeMap::new());

        assert!(fs::symlink_metadata(&digest_link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(fs::symlink_metadata(&stage_link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(target.join("marker").is_file());
    }
}
