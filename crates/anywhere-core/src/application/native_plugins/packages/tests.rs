use super::NativePackageStore;
use crate::{
    application::{native_plugins::storage_namespace, Application},
    core::{action::descriptor::ActionRegistry, ranking::usage::MemoryUsage},
    persistence::{module_storage::ModuleStorageHost, native_packages::NativePackageRepository},
};
use anyhow::Result;
use anywhere_plugin::native::VerifiedNativePackage;
use anywhere_protocol::native_plugin::NativePlatform;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    io::{Cursor, Write},
    path::Path,
    sync::Arc,
};
use zip::{write::SimpleFileOptions, ZipWriter};

#[derive(Default)]
struct TestPlatform;

impl anywhere_platform::ApplicationCatalog for TestPlatform {}
impl anywhere_platform::ApplicationHost for TestPlatform {
    fn frontmost_application(&self) -> Result<Option<anywhere_platform::ApplicationInfo>> {
        Ok(None)
    }
}
impl anywhere_platform::ContextReader for TestPlatform {
    fn application_directory(
        &self,
        _: &anywhere_platform::ApplicationInfo,
    ) -> Result<Option<std::path::PathBuf>> {
        Ok(None)
    }
}
impl anywhere_platform::ClipboardHost for TestPlatform {
    fn copy_text(&self, _: &str) -> Result<()> {
        Ok(())
    }
}
impl anywhere_platform::FileSearchHost for TestPlatform {}
impl anywhere_platform::ResourceOpener for TestPlatform {
    fn open_url(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn reveal_file(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn open_directory(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn open_terminal(&self, _: &Path) -> Result<()> {
        Ok(())
    }
}
impl anywhere_platform::MenuHost for TestPlatform {}
impl anywhere_platform::GitHost for TestPlatform {}
impl anywhere_platform::BrowserWorkbenchHost for TestPlatform {}

fn app_with(storage: ModuleStorageHost) -> Arc<Application> {
    let app = Arc::new(Application::new(
        Arc::new(TestPlatform),
        ActionRegistry::default(),
        Box::<MemoryUsage>::default(),
        Vec::new(),
    ));
    app.configure_native_storage(storage).unwrap();
    app.begin_activation().unwrap();
    app
}

fn app_without_storage() -> Arc<Application> {
    let app = Arc::new(Application::new(
        Arc::new(TestPlatform),
        ActionRegistry::default(),
        Box::<MemoryUsage>::default(),
        Vec::new(),
    ));
    app.begin_activation().unwrap();
    app
}

fn native_package(id: &str, command_count: usize, storage: bool) -> VerifiedNativePackage {
    let commands: Vec<Value> = (0..command_count)
        .map(|index| {
            json!({
                "id": format!("c{index}"),
                "title": format!("Command {index}"),
                "accepts": [],
                "inputPolicy": "none",
                "entrypoint": format!("c{index}"),
                "runtime": "background"
            })
        })
        .collect();
    let (permissions, storage_keys) = if storage {
        (
            json!([{"name": "storage.local", "keys": ["indent"]}]),
            json!(["indent"]),
        )
    } else {
        (json!([]), json!([]))
    };
    let manifest = json!({
        "schemaVersion": 1,
        "id": id,
        "name": "Native Package",
        "version": "1.0.0",
        "apiVersion": "1",
        "platforms": ["macos"],
        "entry": "bundle.mjs",
        "permissions": permissions,
        "storageKeys": storage_keys,
        "resolvers": [],
        "commands": commands,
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
    VerifiedNativePackage::read(Cursor::new(zip.finish().unwrap().into_inner())).unwrap()
}

fn inspect_and_approve(
    store: &mut NativePackageStore,
    app: &Application,
    root: &Path,
    name: &str,
    package: &VerifiedNativePackage,
) -> Result<()> {
    let path = root.join(format!("{name}.awplugin"));
    package.write_archive(std::fs::File::create(&path)?)?;
    let review = store.inspect(&path)?;
    store.approve(app, &review.token)
}

#[test]
fn install_cannot_make_existing_plugin_unavailable() {
    let root = tempfile::tempdir().unwrap();
    let app = app_with(ModuleStorageHost::memory().unwrap());
    let store_path = root.path().join("native-store");
    let mut store =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app).unwrap();
    for index in 0..7 {
        let package = native_package(&format!("dev.example.z{index}"), 32, false);
        inspect_and_approve(
            &mut store,
            &app,
            root.path(),
            &format!("z{index}"),
            &package,
        )
        .unwrap();
    }
    let last = native_package("dev.example.z7", 26, false);
    inspect_and_approve(&mut store, &app, root.path(), "z7", &last).unwrap();
    assert_eq!(store.statuses().len(), 8);
    assert!(store.statuses().iter().all(|status| status.available));

    let ledger_path = store_path.join("receipts.json");
    let ledger_before = std::fs::read(&ledger_path).unwrap();
    let displacing = native_package("dev.example.a", 10, false);
    let digest_dir = store_path.join(displacing.digest());
    let error = inspect_and_approve(&mut store, &app, root.path(), "a", &displacing).unwrap_err();
    assert!(format!("{error:#}").contains("dev.example.z7"), "{error:#}");
    assert!(!digest_dir.exists());
    assert_eq!(std::fs::read(&ledger_path).unwrap(), ledger_before);
    assert_eq!(store.statuses().len(), 8);
    assert!(store.statuses().iter().all(|status| status.available));
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.a:c0")
        .is_none());
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.z7:c0")
        .is_some());
}

#[test]
fn uninstall_save_failure_preserves_receipt_and_storage() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("module-storage");
    std::fs::create_dir_all(&data).unwrap();
    let database = data.join("modules.sqlite3");
    let storage = ModuleStorageHost::open(&database).unwrap();
    let app = app_with(storage.clone());
    let store_path = root.path().join("native-store");
    let mut store =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app).unwrap();
    let package = native_package("dev.example.keep", 1, true);
    inspect_and_approve(&mut store, &app, root.path(), "keep", &package).unwrap();
    let source = store.source_id("dev.example.keep").unwrap();
    let namespace = storage_namespace("dev.example.keep", &source);
    storage
        .bind_with_quota(&namespace, 64 * 1024, 16)
        .unwrap()
        .put("indent", b"4")
        .unwrap();

    let ledger_path = store_path.join("receipts.json");
    let original_ledger = std::fs::read(&ledger_path).unwrap();
    std::fs::remove_file(&ledger_path).unwrap();
    std::fs::create_dir(&ledger_path).unwrap();
    std::fs::write(ledger_path.join("blocker"), b"x").unwrap();

    assert!(store.uninstall(&app, "dev.example.keep").is_err());
    assert!(store
        .statuses()
        .iter()
        .any(|status| status.id == "dev.example.keep" && status.available));
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.keep:c0")
        .is_some());
    assert_eq!(
        storage
            .bind_with_quota(&namespace, 64 * 1024, 16)
            .unwrap()
            .get("indent")
            .unwrap(),
        Some(b"4".to_vec())
    );

    std::fs::remove_dir_all(&ledger_path).unwrap();
    std::fs::write(&ledger_path, original_ledger).unwrap();
    store.uninstall(&app, "dev.example.keep").unwrap();
    assert!(store.statuses().is_empty());
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.keep:c0")
        .is_none());
    assert_eq!(
        storage
            .bind_with_quota(&namespace, 64 * 1024, 16)
            .unwrap()
            .get("indent")
            .unwrap(),
        None
    );
}

#[cfg(unix)]
#[test]
fn uninstall_cleanup_failure_commits_and_retries_on_reopen() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("module-storage");
    std::fs::create_dir_all(&data).unwrap();
    let database = data.join("modules.sqlite3");
    let storage = ModuleStorageHost::open(&database).unwrap();
    let app = app_with(storage.clone());
    let store_path = root.path().join("native-store");
    let mut store =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app).unwrap();
    let package = native_package("dev.example.retry", 1, true);
    inspect_and_approve(&mut store, &app, root.path(), "retry", &package).unwrap();
    let source = store.source_id("dev.example.retry").unwrap();
    let namespace = storage_namespace("dev.example.retry", &source);
    storage
        .bind_with_quota(&namespace, 64 * 1024, 16)
        .unwrap()
        .put("indent", b"4")
        .unwrap();

    let moved = root.path().join("module-storage-moved");
    std::fs::rename(&data, &moved).unwrap();
    storage.reopen().unwrap_err();

    store.uninstall(&app, "dev.example.retry").unwrap();
    assert!(store.statuses().is_empty());
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.retry:c0")
        .is_none());
    drop(store);

    let (_, ledger) = NativePackageRepository::open(store_path.clone(), BTreeSet::new()).unwrap();
    assert!(ledger.receipts.is_empty());
    assert!(ledger.pending_storage_cleanups.contains(&namespace));

    std::fs::rename(&moved, &data).unwrap();
    let healthy = ModuleStorageHost::open(&database).unwrap();
    app.configure_native_storage(healthy.clone()).unwrap();
    let store = NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app).unwrap();
    assert!(store.statuses().is_empty());
    drop(store);
    let (_, ledger) = NativePackageRepository::open(store_path, BTreeSet::new()).unwrap();
    assert!(ledger.receipts.is_empty());
    assert!(ledger.pending_storage_cleanups.is_empty());
    assert_eq!(
        healthy
            .bind_with_quota(&namespace, 64 * 1024, 16)
            .unwrap()
            .get("indent")
            .unwrap(),
        None
    );
}

#[test]
fn multiple_instances_merge_latest_ledger_and_preserve_installed_cache() {
    let root = tempfile::tempdir().unwrap();
    let store_path = root.path().join("native-store");
    let app_a = app_with(ModuleStorageHost::memory().unwrap());
    let app_b = app_with(ModuleStorageHost::memory().unwrap());
    let mut first =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app_a).unwrap();
    let mut second =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app_b).unwrap();
    let x = native_package("dev.example.multi-x", 1, false);
    let y = native_package("dev.example.multi-y", 1, false);

    inspect_and_approve(&mut first, &app_a, root.path(), "multi-x", &x).unwrap();
    inspect_and_approve(&mut second, &app_b, root.path(), "multi-y", &y).unwrap();

    let statuses = second.statuses();
    assert_eq!(statuses.len(), 2);
    assert!(statuses.iter().all(|status| status.available));
    assert!(app_b
        .resolver
        .base_registry()
        .get("native:dev.example.multi-x:c0")
        .is_some());
    assert!(app_b
        .resolver
        .base_registry()
        .get("native:dev.example.multi-y:c0")
        .is_some());
    assert!(store_path
        .join(x.digest())
        .join("package.awplugin")
        .is_file());
    assert!(store_path
        .join(y.digest())
        .join("package.awplugin")
        .is_file());

    first
        .set_enabled(&app_a, "dev.example.multi-x", false)
        .unwrap();
    let (_, ledger) = NativePackageRepository::open(store_path.clone(), BTreeSet::new()).unwrap();
    assert_eq!(ledger.receipts.len(), 2);
    assert!(!ledger.receipts["dev.example.multi-x"].enabled);
    assert!(ledger.receipts["dev.example.multi-y"].enabled);
    assert!(first
        .statuses()
        .iter()
        .any(|status| status.id == "dev.example.multi-y" && status.available));
    assert!(first
        .statuses()
        .iter()
        .any(|status| status.id == "dev.example.multi-x" && !status.enabled));
    assert!(app_a
        .resolver
        .base_registry()
        .get("native:dev.example.multi-y:c0")
        .is_some());

    second.uninstall(&app_b, "dev.example.multi-y").unwrap();
    let (_, ledger) = NativePackageRepository::open(store_path.clone(), BTreeSet::new()).unwrap();
    assert_eq!(ledger.receipts.len(), 1);
    assert!(ledger.receipts.contains_key("dev.example.multi-x"));
    assert!(!ledger.receipts["dev.example.multi-x"].enabled);
    assert!(!ledger.receipts.contains_key("dev.example.multi-y"));
    assert_eq!(second.statuses().len(), 1);
    assert_eq!(second.statuses()[0].id, "dev.example.multi-x");
    assert!(!second.statuses()[0].enabled);
    assert!(second.statuses()[0].available);
    assert!(app_b
        .resolver
        .base_registry()
        .get("native:dev.example.multi-y:c0")
        .is_none());
    assert!(store_path
        .join(x.digest())
        .join("package.awplugin")
        .is_file());
    assert!(!store_path.join(y.digest()).exists());

    first
        .set_enabled(&app_a, "dev.example.multi-x", false)
        .unwrap();
    assert_eq!(first.statuses().len(), 1);
    assert_eq!(first.statuses()[0].id, "dev.example.multi-x");
    assert!(first.statuses()[0].available);
    assert!(app_a
        .resolver
        .base_registry()
        .get("native:dev.example.multi-y:c0")
        .is_none());

    first.uninstall(&app_a, "dev.example.multi-x").unwrap();
    let (_, ledger) = NativePackageRepository::open(store_path, BTreeSet::new()).unwrap();
    assert!(ledger.receipts.is_empty());
}

#[test]
fn stale_instance_capacity_check_uses_reloaded_baseline() {
    let root = tempfile::tempdir().unwrap();
    let store_path = root.path().join("native-store");
    let app_a = app_with(ModuleStorageHost::memory().unwrap());
    let app_b = app_with(ModuleStorageHost::memory().unwrap());
    let mut first =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app_a).unwrap();
    let mut second =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app_b).unwrap();
    for index in 0..7 {
        let package = native_package(&format!("dev.example.z{index}"), 32, false);
        inspect_and_approve(
            &mut first,
            &app_a,
            root.path(),
            &format!("z{index}"),
            &package,
        )
        .unwrap();
    }
    let last = native_package("dev.example.z7", 26, false);
    inspect_and_approve(&mut first, &app_a, root.path(), "z7", &last).unwrap();
    assert!(second.statuses().is_empty());

    let displacing = native_package("dev.example.a", 10, false);
    let error =
        inspect_and_approve(&mut second, &app_b, root.path(), "a", &displacing).unwrap_err();
    assert!(format!("{error:#}").contains("dev.example.z7"), "{error:#}");
    let statuses = second.statuses();
    assert_eq!(statuses.len(), 8);
    assert!(statuses.iter().all(|status| status.available));
    assert!(app_b
        .resolver
        .base_registry()
        .get("native:dev.example.z7:c0")
        .is_some());
    assert!(app_b
        .resolver
        .base_registry()
        .get("native:dev.example.a:c0")
        .is_none());
    assert!(!store_path.join(displacing.digest()).exists());

    let unavailable_target = native_package("dev.example.zz", 10, false);
    let error = inspect_and_approve(&mut second, &app_b, root.path(), "zz", &unavailable_target)
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("native plugin is unavailable"),
        "{error:#}"
    );
    assert!(!store_path.join(unavailable_target.digest()).exists());
    let (_, ledger) = NativePackageRepository::open(store_path, BTreeSet::new()).unwrap();
    assert_eq!(ledger.receipts.len(), 8);
    assert!(!ledger.receipts.contains_key("dev.example.a"));
    assert!(!ledger.receipts.contains_key("dev.example.zz"));
}

#[test]
fn stale_instance_rollback_keeps_other_instance_packages_and_cache() {
    let root = tempfile::tempdir().unwrap();
    let store_path = root.path().join("native-store");
    let app_a = app_with(ModuleStorageHost::memory().unwrap());
    let app_b = app_with(ModuleStorageHost::memory().unwrap());
    let mut first =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app_a).unwrap();
    let mut second =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app_b).unwrap();
    let old = native_package("dev.example.rollback-x", 1, false);
    let current = native_package("dev.example.rollback-x", 2, false);
    let other = native_package("dev.example.rollback-y", 1, false);

    inspect_and_approve(&mut first, &app_a, root.path(), "old", &old).unwrap();
    inspect_and_approve(&mut first, &app_a, root.path(), "current", &current).unwrap();
    inspect_and_approve(&mut second, &app_b, root.path(), "other", &other).unwrap();

    first.rollback(&app_a, "dev.example.rollback-x").unwrap();

    let (_, ledger) = NativePackageRepository::open(store_path.clone(), BTreeSet::new()).unwrap();
    assert_eq!(ledger.receipts.len(), 2);
    assert_eq!(
        ledger.receipts["dev.example.rollback-x"].digest,
        old.digest()
    );
    assert_eq!(
        ledger.receipts["dev.example.rollback-x"]
            .previous
            .as_deref(),
        Some(current.digest())
    );
    assert!(ledger.receipts.contains_key("dev.example.rollback-y"));
    for digest in [old.digest(), current.digest(), other.digest()] {
        assert!(store_path.join(digest).join("package.awplugin").is_file());
    }
    let statuses = first.statuses();
    assert_eq!(statuses.len(), 2);
    assert!(statuses.iter().all(|status| status.available));
    assert!(app_a
        .resolver
        .base_registry()
        .get("native:dev.example.rollback-x:c0")
        .is_some());
    assert!(app_a
        .resolver
        .base_registry()
        .get("native:dev.example.rollback-x:c1")
        .is_none());
    assert!(app_a
        .resolver
        .base_registry()
        .get("native:dev.example.rollback-y:c0")
        .is_some());
}

#[test]
fn stale_instance_preserves_another_instances_pending_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let store_path = root.path().join("native-store");
    let app_a = app_without_storage();
    let app_b = app_without_storage();
    let mut first =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app_a).unwrap();
    let mut second =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app_b).unwrap();
    let x = native_package("dev.example.pending-x", 1, false);
    let y = native_package("dev.example.pending-y", 1, false);

    inspect_and_approve(&mut first, &app_a, root.path(), "pending-x", &x).unwrap();
    let source = first.source_id("dev.example.pending-x").unwrap();
    let namespace = storage_namespace("dev.example.pending-x", &source);
    first.uninstall(&app_a, "dev.example.pending-x").unwrap();

    inspect_and_approve(&mut second, &app_b, root.path(), "pending-y", &y).unwrap();

    let (_, ledger) = NativePackageRepository::open(store_path, BTreeSet::new()).unwrap();
    assert!(ledger.receipts.contains_key("dev.example.pending-y"));
    assert!(!ledger.receipts.contains_key("dev.example.pending-x"));
    assert!(ledger.pending_storage_cleanups.contains(&namespace));
}

#[test]
fn corrupt_plugin_does_not_block_unrelated_package_operations() {
    let root = tempfile::tempdir().unwrap();
    let store_path = root.path().join("native-store");
    let app = app_with(ModuleStorageHost::memory().unwrap());
    let mut store =
        NativePackageStore::open(store_path.clone(), NativePlatform::Macos, &app).unwrap();
    let broken = native_package("dev.example.broken", 1, false);
    let healthy = native_package("dev.example.healthy", 1, false);
    let added = native_package("dev.example.added", 1, false);
    inspect_and_approve(&mut store, &app, root.path(), "broken", &broken).unwrap();
    inspect_and_approve(&mut store, &app, root.path(), "healthy", &healthy).unwrap();

    std::fs::write(
        store_path.join(broken.digest()).join("package.awplugin"),
        b"corrupt",
    )
    .unwrap();

    inspect_and_approve(&mut store, &app, root.path(), "added", &added).unwrap();
    let statuses = store.statuses();
    assert!(statuses
        .iter()
        .any(|status| status.id == "dev.example.broken" && !status.available));
    assert!(statuses
        .iter()
        .any(|status| status.id == "dev.example.healthy" && status.available));
    assert!(statuses
        .iter()
        .any(|status| status.id == "dev.example.added" && status.available));
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.broken:c0")
        .is_none());
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.added:c0")
        .is_some());

    let error =
        inspect_and_approve(&mut store, &app, root.path(), "broken-again", &broken).unwrap_err();
    assert!(
        format!("{error:#}").contains("cached native plugin is unavailable"),
        "{error:#}"
    );
    store
        .set_enabled(&app, "dev.example.broken", false)
        .unwrap();
    let error = store
        .set_enabled(&app, "dev.example.broken", true)
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("native plugin is unavailable"),
        "{error:#}"
    );

    store.uninstall(&app, "dev.example.healthy").unwrap();
    assert!(store
        .statuses()
        .iter()
        .all(|status| status.id != "dev.example.healthy"));
    assert!(store
        .statuses()
        .iter()
        .any(|status| status.id == "dev.example.added" && status.available));
    assert!(store_path
        .join(added.digest())
        .join("package.awplugin")
        .is_file());

    store.uninstall(&app, "dev.example.broken").unwrap();
    let statuses = store.statuses();
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].id, "dev.example.added");
    assert!(statuses[0].available);
}

#[test]
fn stale_uninstall_and_review_cannot_target_reinstalled_identical_package() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("store");
    let storage = ModuleStorageHost::memory().unwrap();
    let a = app_with(storage.clone());
    let b = app_with(storage.clone());
    let id = "dev.example.reinstall";
    let package = native_package(id, 1, true);
    let mut first = NativePackageStore::open(path.clone(), NativePlatform::Macos, &a).unwrap();
    inspect_and_approve(&mut first, &a, root.path(), "initial", &package).unwrap();
    let original = first.source_id(id).unwrap();
    let review = first
        .inspect(&root.path().join("initial.awplugin"))
        .unwrap();
    let mut second = NativePackageStore::open(path.clone(), NativePlatform::Macos, &b).unwrap();
    second.uninstall(&b, id).unwrap();
    inspect_and_approve(&mut second, &b, root.path(), "again", &package).unwrap();
    let source = second.source_id(id).unwrap();
    assert_ne!(original, source);
    assert_eq!(first.statuses()[0].source_id, original);
    assert_eq!(second.statuses()[0].source_id, source);
    let namespace = storage_namespace(id, &source);
    let data = storage.bind_with_quota(&namespace, 64 * 1024, 16).unwrap();
    data.put("indent", b"2").unwrap();

    assert!(first.uninstall(&a, id).is_err());
    assert!(first.approve(&a, &review.token).is_err());
    let (_, ledger) = NativePackageRepository::open(path.clone(), BTreeSet::new()).unwrap();
    assert_eq!(ledger.receipts[id].source, source);
    assert!(!ledger.pending_storage_cleanups.contains(&namespace));
    assert!(path
        .join(package.digest())
        .join("package.awplugin")
        .is_file());
    assert_eq!(data.get("indent").unwrap(), Some(b"2".to_vec()));
}

#[test]
fn stale_review_and_uninstall_preserve_concurrent_update_and_rollback_point() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("store");
    let a = app_without_storage();
    let b = app_without_storage();
    let id = "dev.example.concurrent";
    let mut first = NativePackageStore::open(path.clone(), NativePlatform::Macos, &a).unwrap();
    let mut second = NativePackageStore::open(path.clone(), NativePlatform::Macos, &b).unwrap();
    let initial = native_package(id, 1, true);
    let pending = native_package(id, 2, false);
    let newer = native_package(id, 3, false);
    inspect_and_approve(&mut second, &b, root.path(), "initial", &initial).unwrap();
    let archive = root.path().join("pending.awplugin");
    pending
        .write_archive(std::fs::File::create(&archive).unwrap())
        .unwrap();
    let review = first.inspect(&archive).unwrap();
    assert!(review.updating);
    assert_eq!(review.permissions_removed.len(), 1);
    let observer_app = app_without_storage();
    let mut observer =
        NativePackageStore::open(path.clone(), NativePlatform::Macos, &observer_app).unwrap();
    inspect_and_approve(&mut second, &b, root.path(), "newer", &newer).unwrap();

    assert!(first.approve(&a, &review.token).is_err());
    assert!(observer.uninstall(&observer_app, id).is_err());
    let (_, ledger) = NativePackageRepository::open(path.clone(), BTreeSet::new()).unwrap();
    assert_eq!(ledger.receipts[id].digest, newer.digest());
    assert_eq!(
        ledger.receipts[id].previous.as_deref(),
        Some(initial.digest())
    );
    assert!(!path.join(pending.digest()).exists());
    assert!(path.join(initial.digest()).is_dir());
    assert!(path.join(newer.digest()).is_dir());
}

#[test]
fn inspect_and_approval_check_current_receipt_capacity() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("store");
    let (repository, mut ledger) =
        NativePackageRepository::open(path.clone(), BTreeSet::new()).unwrap();
    // Disabled receipts occupy slots even when their archives are missing.
    for index in 0..64 {
        let id = format!("dev.example.slot{index}");
        ledger.receipts.insert(
            id.clone(),
            super::Receipt {
                id,
                digest: format!("{index:064x}"),
                source: format!("source{index}"),
                enabled: false,
                previous: None,
            },
        );
    }
    repository.save(&ledger).unwrap();
    let a = app_with(ModuleStorageHost::memory().unwrap());
    let b = app_with(ModuleStorageHost::memory().unwrap());
    let mut first = NativePackageStore::open(path.clone(), NativePlatform::Macos, &a).unwrap();
    let mut second = NativePackageStore::open(path.clone(), NativePlatform::Macos, &b).unwrap();
    let candidate = native_package("dev.example.candidate", 1, false);
    let archive = root.path().join("candidate.awplugin");
    candidate
        .write_archive(std::fs::File::create(&archive).unwrap())
        .unwrap();
    assert!(first
        .statuses()
        .iter()
        .any(|status| !status.available && status.source_id == "source0"));
    assert!(first.inspect(&archive).is_err());
    second.uninstall(&b, "dev.example.slot0").unwrap();
    let review = first.inspect(&archive).unwrap();
    let other = native_package("dev.example.other", 1, false);
    inspect_and_approve(&mut second, &b, root.path(), "other", &other).unwrap();
    let error = first.approve(&a, &review.token).unwrap_err();
    assert!(error.to_string().contains("too many native plugins"));
    assert!(!path.join(candidate.digest()).exists());
    second.uninstall(&b, "dev.example.slot1").unwrap();
    inspect_and_approve(&mut first, &a, root.path(), "candidate", &candidate).unwrap();
    let (_, ledger) = NativePackageRepository::open(path, BTreeSet::new()).unwrap();
    assert_eq!(ledger.receipts.len(), 64);
    assert_eq!(ledger.receipts["dev.example.other"].digest, other.digest());
    assert_eq!(
        ledger.receipts["dev.example.candidate"].digest,
        candidate.digest()
    );
}

#[test]
fn stale_enable_and_rollback_reject_only_the_replaced_target() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("store");
    let writer_app = app_with(ModuleStorageHost::memory().unwrap());
    let mut writer =
        NativePackageStore::open(path.clone(), NativePlatform::Macos, &writer_app).unwrap();
    let id = "dev.example.target";
    let old = native_package(id, 1, false);
    let new = native_package(id, 2, false);
    inspect_and_approve(&mut writer, &writer_app, root.path(), "old", &old).unwrap();
    let source = writer.source_id(id).unwrap();
    let toggle_app = app_without_storage();
    let rollback_app = app_without_storage();
    let mut toggle =
        NativePackageStore::open(path.clone(), NativePlatform::Macos, &toggle_app).unwrap();
    let mut rollback =
        NativePackageStore::open(path.clone(), NativePlatform::Macos, &rollback_app).unwrap();
    assert!(toggle.matches_installation(id, &source, old.digest()));
    writer.uninstall(&writer_app, id).unwrap();
    inspect_and_approve(&mut writer, &writer_app, root.path(), "reinstalled", &old).unwrap();
    assert!(!writer.matches_installation(id, &source, old.digest()));
    assert!(toggle.set_enabled(&toggle_app, id, false).is_err());
    let replacement = writer.source_id(id).unwrap();
    assert!(toggle.matches_installation(id, &replacement, old.digest()));
    inspect_and_approve(&mut writer, &writer_app, root.path(), "new", &new).unwrap();
    assert!(toggle.set_enabled(&toggle_app, id, false).is_err());
    assert!(rollback.rollback(&rollback_app, id).is_err());
    let (_, ledger) = NativePackageRepository::open(path, BTreeSet::new()).unwrap();
    assert!(ledger.receipts[id].enabled);
    assert_eq!(ledger.receipts[id].digest, new.digest());
    assert_eq!(ledger.receipts[id].previous.as_deref(), Some(old.digest()));
    assert!(rollback.matches_installation(id, &replacement, new.digest()));
    rollback.rollback(&rollback_app, id).unwrap();
    assert!(rollback.matches_installation(id, &replacement, old.digest()));
}
