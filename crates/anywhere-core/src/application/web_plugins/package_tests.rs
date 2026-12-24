use super::{tests::*, *};
use crate::{application::web_plugins::WebPackageStore, Application};
use anywhere_protocol::web_plugin::WebPlatform;
use std::{
    fs,
    path::{Path, PathBuf},
};
const WEB_TEST_BUILTIN_PACKAGE: &[u8] = include_bytes!("fixtures/json-workspace-v0.7.4.awplugin");
const WEB_TEST_BUILTINS: &[&[u8]] = &[WEB_TEST_BUILTIN_PACKAGE];
fn archive(package: &anywhere_plugin::web::VerifiedWebPackage, path: &std::path::Path) {
    package
        .write_archive(fs::File::create(path).unwrap())
        .unwrap();
}
fn fixture() -> (tempfile::TempDir, Application) {
    (tempfile::tempdir().unwrap(), app())
}
fn open_store(location: impl Into<PathBuf>, app: &Application) -> WebPackageStore {
    WebPackageStore::open(location.into(), WebPlatform::Macos, app).unwrap()
}
fn open_builtin_store(location: impl Into<PathBuf>, app: &Application) -> WebPackageStore {
    WebPackageStore::open_with_builtins(location.into(), WebPlatform::Macos, WEB_TEST_BUILTINS, app)
        .unwrap()
}
fn approve_file(store: &mut WebPackageStore, app: &Application, path: &Path) -> WebPackageReview {
    let review = store.inspect(path).unwrap();
    store.approve(app, &review.token).unwrap();
    review
}
#[test]
fn import_approves_exact_snapshot_persists_and_serves_only_verified_assets() {
    let (root, app) = fixture();
    let file = root.path().join("source.awplugin");
    let package = package(serde_json::json!([]), serde_json::json!([]), "<p>old</p>");
    archive(&package, &file);
    let location = root.path().join("managed");
    let mut store = open_store(location.clone(), &app);
    let review = store.inspect(&file).unwrap();
    fs::write(&file, b"changed after review").unwrap();
    assert!(store.approve(&app, "wrong token").is_err());
    store.approve(&app, &review.token).unwrap();
    assert!(store.approve(&app, &review.token).is_err());
    assert_eq!(
        store.resource(package.digest(), "index.html").unwrap(),
        b"<p>old</p>"
    );
    assert!(store
        .resource(package.digest(), "../receipts.json")
        .is_err());
    drop(store);
    let mut store = open_store(location.clone(), &app);
    assert_eq!(store.statuses().len(), 1);
    fs::write(
        location.join(package.digest()).join("assets/index.html"),
        b"tampered",
    )
    .unwrap();
    assert!(store.resource(package.digest(), "index.html").is_err());
    store.set_enabled(&app, &review.id, false).unwrap();
    assert!(store.resource(package.digest(), "index.html").is_err());
    store.uninstall(&app, &review.id).unwrap();
    assert!(store.statuses().is_empty());
    assert!(!location.join(package.digest()).exists());
}

#[test]
fn review_cancellation_only_retires_the_matching_token() {
    let (root, app) = fixture();
    let path = root.path().join("import.awplugin");
    archive(
        &package(serde_json::json!([]), serde_json::json!([]), "body"),
        &path,
    );
    let mut store = open_store(root.path().join("store"), &app);
    let old = store.inspect(&path).unwrap();
    assert!(store.inspect(&path).is_err());
    store.cancel_review(&old.token);
    let current = store.inspect(&path).unwrap();
    assert_ne!(old.token, current.token);
    store.cancel_review(&old.token);
    store.cancel_review("unknown");
    assert!(store.approve(&app, &old.token).is_err());
    store.approve(&app, &current.token).unwrap();
    assert_eq!(store.statuses().len(), 1);

    let cancelled = store.inspect(&path).unwrap();
    store.cancel_review(&cancelled.token);
    store.cancel_review(&cancelled.token);
    assert!(store.approve(&app, &cancelled.token).is_err());
    let next = store.inspect(&path).unwrap();
    store.cancel_review(&cancelled.token);
    store.approve(&app, &next.token).unwrap();
}

#[test]
fn another_inspection_requires_the_previous_review_to_be_cancelled() {
    let (root, app) = fixture();
    let mut store = open_store(root.path().join("store"), &app);
    let path = root.path().join("import.awplugin");
    archive(
        &package(serde_json::json!([]), serde_json::json!([]), "body"),
        &path,
    );
    let review = store.inspect(&path).unwrap();
    fs::write(&path, b"not a package").unwrap();
    assert!(store.inspect(&path).is_err());
    store.cancel_review(&review.token);
    assert!(store.inspect(&path).is_err());
    assert!(store.approve(&app, &review.token).is_err());
    assert!(store.statuses().is_empty());
}
#[test]
fn repeated_import_preserves_the_rollback_point_after_restart() {
    let (root, app) = fixture();
    let path = root.path().join("import.awplugin");
    let mut store = open_store(root.path().join("store"), &app);
    let old = package(serde_json::json!([]), serde_json::json!([]), "old");
    archive(&old, &path);
    approve_file(&mut store, &app, &path);
    let next = package(
        serde_json::json!([{"name":"clipboard.writeText"}]),
        serde_json::json!([]),
        "new",
    );
    archive(&next, &path);
    let review = store.inspect(&path).unwrap();
    assert!(review.updating);
    assert_eq!(store.resource(old.digest(), "index.html").unwrap(), b"old");
    store.approve(&app, &review.token).unwrap();
    assert!(store.resource(old.digest(), "index.html").is_err());
    assert_eq!(store.resource(next.digest(), "index.html").unwrap(), b"new");
    let repeated = store.inspect(&path).unwrap();
    store.approve(&app, &repeated.token).unwrap();
    drop(store);
    let mut store = open_store(root.path().join("store"), &app);
    store.rollback(&app, &review.id).unwrap();
    assert_eq!(store.resource(old.digest(), "index.html").unwrap(), b"old");
    assert!(store.resource(next.digest(), "index.html").is_err());
}

#[test]
fn same_digest_review_can_reenable_a_disabled_package_and_keep_rollback() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let path = root.path().join("import.awplugin");
    let mut store = open_store(location.clone(), &app);
    let old = package(serde_json::json!([]), serde_json::json!([]), "old");
    let updated = package(serde_json::json!([]), serde_json::json!([]), "updated");
    for package in [&old, &updated] {
        archive(package, &path);
        approve_file(&mut store, &app, &path);
    }
    let id = &updated.manifest().id;
    store.set_enabled(&app, id, false).unwrap();
    let review = store.inspect(&path).unwrap();
    store.cancel_review(&review.token);
    assert!(!store.statuses()[0].enabled);
    approve_file(&mut store, &app, &path);
    drop(store);
    let mut store = open_store(location, &app);
    assert!(store.statuses()[0].enabled);
    store.rollback(&app, id).unwrap();
    assert_eq!(store.resource(old.digest(), "index.html").unwrap(), b"old");
}
#[test]
fn persistence_failure_restores_existing_catalog_and_permissions() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let mut store = open_store(location.clone(), &app);
    let path = root.path().join("import.awplugin");
    let package = package(serde_json::json!([]), serde_json::json!([]), "old");
    archive(&package, &path);
    let review = approve_file(&mut store, &app, &path);
    fs::remove_file(location.join("receipts.json")).unwrap();
    fs::create_dir(location.join("receipts.json")).unwrap();
    assert!(store.set_enabled(&app, &review.id, false).is_err());
    assert!(store.statuses()[0].enabled);
    assert_eq!(
        store.resource(package.digest(), "index.html").unwrap(),
        b"old"
    );
}

#[tokio::test]
async fn failed_package_save_does_not_revoke_an_open_document() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let mut store = open_store(location.clone(), &app);
    let path = root.path().join("import.awplugin");
    let package = package(
        serde_json::json!([]),
        serde_json::json!(["core.text"]),
        "body",
    );
    archive(&package, &path);
    let review = approve_file(&mut store, &app, &path);
    app.begin_activation().unwrap();
    let invocation = {
        let mut web = app.web_plugins.lock().unwrap();
        let registry = web.catalog.append_to(&Default::default(), true).unwrap();
        start(&mut web, &reference(&registry), &context("input"))
    };
    let binding = app
        .bind_web_document(&invocation, WebPlatform::Macos)
        .unwrap();
    app.validate_web_document(&binding, source(&binding))
        .unwrap();
    fs::remove_file(location.join("receipts.json")).unwrap();
    fs::create_dir(location.join("receipts.json")).unwrap();
    assert!(store.set_enabled(&app, &review.id, false).is_err());
    app.validate_web_document(&binding, source(&binding))
        .unwrap();
    assert_eq!(
        store.resource(package.digest(), "index.html").unwrap(),
        b"body"
    );
    app.close_web_document(&binding).unwrap();
    assert!(app
        .validate_web_document(&binding, source(&binding))
        .is_err());
}
#[cfg(test)]
#[cfg(unix)]
#[test]
fn substituted_resource_symlinks_are_rejected() {
    use std::os::unix::fs::symlink;
    let (root, app) = fixture();
    let location = root.path().join("store");
    let path = root.path().join("import.awplugin");
    let package = package(serde_json::json!([]), serde_json::json!([]), "same bytes");
    archive(&package, &path);
    let mut store = open_store(location.clone(), &app);
    approve_file(&mut store, &app, &path);
    let resource = location.join(package.digest()).join("assets/index.html");
    let outside = root.path().join("outside");
    fs::write(&outside, b"same bytes").unwrap();
    fs::remove_file(&resource).unwrap();
    symlink(&outside, &resource).unwrap();
    assert!(store.resource(package.digest(), "index.html").is_err());
}
#[tokio::test(start_paused = true)]
async fn retained_document_preserves_origin_but_invalidates_old_epoch() {
    let package = package(
        serde_json::json!([]),
        serde_json::json!(["core.text"]),
        "body",
    );
    let mut service = WebPluginService::default();
    service.replace_catalog(catalog(&package));
    let registry = service
        .catalog
        .append_to(&Default::default(), true)
        .unwrap();
    let command = reference(&registry);
    let invocation = start(&mut service, &command, &context("text"));
    let old = service.bind(&invocation, WebPlatform::Macos).unwrap();
    service.suspend();
    let next = service.resume(&old, WebPlatform::Macos).unwrap();
    assert_eq!(old.origin(), next.origin());
    assert_ne!(old.runtime_id(), next.runtime_id());
    assert!(service.invocation(&old, source(&old)).is_err());
    assert!(service.invocation(&next, source(&next)).is_ok());
    service.suspend();
    tokio::time::advance(std::time::Duration::from_secs(15)).await;
    assert!(service.resume(&next, WebPlatform::Macos).is_err());
}

#[tokio::test]
async fn unchanged_enable_preserves_document_and_execution_catalog() {
    let (root, app) = fixture();
    let mut store = open_store(root.path().join("store"), &app);
    let path = root.path().join("import.awplugin");
    let package = package(
        serde_json::json!([]),
        serde_json::json!(["core.text"]),
        "body",
    );
    archive(&package, &path);
    let review = approve_file(&mut store, &app, &path);
    app.begin_activation().unwrap();
    let invocation = {
        let mut web = app.web_plugins.lock().unwrap();
        let registry = web.catalog.append_to(&Default::default(), true).unwrap();
        start(&mut web, &reference(&registry), &context("input"))
    };
    let binding = app
        .bind_web_document(&invocation, WebPlatform::Macos)
        .unwrap();
    store.set_enabled(&app, &review.id, true).unwrap();
    let repeated = store.inspect(&path).unwrap();
    store.approve(&app, &repeated.token).unwrap();
    app.validate_web_document(&binding, source(&binding))
        .unwrap();
    assert!(store.set_enabled(&app, "missing", true).is_err());
}

#[test]
fn reinstall_cannot_silently_reuse_damaged_extracted_assets() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let mut store = open_store(location.clone(), &app);
    let path = root.path().join("import.awplugin");
    let package = package(serde_json::json!([]), serde_json::json!([]), "body");
    archive(&package, &path);
    approve_file(&mut store, &app, &path);
    fs::write(
        location.join(package.digest()).join("assets/index.html"),
        b"broken",
    )
    .unwrap();
    let review = store.inspect(&path).unwrap();
    assert!(store.approve(&app, &review.token).is_err());
    assert!(store.resource(package.digest(), "index.html").is_err());
    let staged = location.join(package.digest());
    fs::remove_dir_all(&staged).unwrap();
    let review = store.inspect(&path).unwrap();
    assert!(store.approve(&app, &review.token).is_err());
    assert!(
        !staged.exists(),
        "repeat approval must not repair a missing cache"
    );
    // Normal uninstall/reinstall removes the damaged cache and restores verified bytes.
    store.uninstall(&app, &review.id).unwrap();
    approve_file(&mut store, &app, &path);
    assert_eq!(
        store.resource(package.digest(), "index.html").unwrap(),
        b"body"
    );
}

#[test]
fn corrupt_disabled_package_is_isolated_and_can_be_removed_after_restart() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let file = root.path().join("import.awplugin");
    let mut store = open_store(location.clone(), &app);
    let bad = package_named(
        "dev.example.bad",
        serde_json::json!([]),
        serde_json::json!([]),
        "bad",
    );
    let good = package_named(
        "dev.example.good",
        serde_json::json!([]),
        serde_json::json!([]),
        "good",
    );
    for package in [&bad, &good] {
        archive(package, &file);
        approve_file(&mut store, &app, &file);
    }
    store.set_enabled(&app, "dev.example.bad", false).unwrap();
    fs::write(
        location.join(bad.digest()).join("package.awplugin"),
        b"corrupt",
    )
    .unwrap();
    drop(store);
    let mut store = open_store(location, &app);
    assert_eq!(store.statuses().iter().filter(|s| s.available).count(), 1);
    assert!(store.resource(good.digest(), "index.html").is_ok());
    assert!(store.set_enabled(&app, "dev.example.bad", true).is_err());
    store.set_enabled(&app, "dev.example.good", false).unwrap();
    store.uninstall(&app, "dev.example.bad").unwrap();
    assert_eq!(store.statuses().len(), 1);
}

#[test]
fn corrupt_enabled_package_can_be_disabled_or_rolled_back() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let file = root.path().join("import.awplugin");
    let mut store = open_store(location.clone(), &app);
    let old = package(serde_json::json!([]), serde_json::json!([]), "old");
    let new = package(serde_json::json!([]), serde_json::json!([]), "new");
    for package in [&old, &new] {
        archive(package, &file);
        approve_file(&mut store, &app, &file);
    }
    fs::write(
        location.join(new.digest()).join("package.awplugin"),
        b"corrupt",
    )
    .unwrap();
    drop(store);
    let mut store = open_store(location, &app);
    assert!(!store.statuses()[0].available);
    assert!(store.resource(new.digest(), "index.html").is_err());
    store.set_enabled(&app, "dev.example.tool", false).unwrap();
    store.rollback(&app, "dev.example.tool").unwrap();
    store.set_enabled(&app, "dev.example.tool", true).unwrap();
    assert_eq!(store.resource(old.digest(), "index.html").unwrap(), b"old");
}

#[test]
fn builtin_web_package_reopens_same_bytes_and_rejects_changed_bytes() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let mut store = open_builtin_store(location.clone(), &app);
    let statuses = store.statuses();
    let json = statuses
        .iter()
        .find(|status| status.id == "dev.anywhere.json-workspace")
        .expect("built-in json-workspace must be registered");
    assert!(json.builtin);
    assert!(json.enabled);
    assert!(json.available);
    assert!(!json.rollback);
    assert!(app
        .resolver
        .base_registry()
        .get("web:dev.anywhere.json-workspace:open")
        .is_some());

    let file = root.path().join("installed-json-workspace.awplugin");
    fs::write(&file, WEB_TEST_BUILTIN_PACKAGE).unwrap();
    let review = store.inspect(&file).unwrap();
    assert_eq!(review.same_version, Some(SameWebPackageVersion::Enabled));
    store.approve(&app, &review.token).unwrap();

    store
        .set_enabled(&app, "dev.anywhere.json-workspace", false)
        .unwrap();
    assert!(app
        .resolver
        .base_registry()
        .get("web:dev.anywhere.json-workspace:open")
        .is_none());
    drop(store);

    let mut store = open_builtin_store(location.clone(), &app);
    let reloaded = store
        .statuses()
        .into_iter()
        .find(|status| status.id == "dev.anywhere.json-workspace")
        .unwrap();
    assert!(reloaded.builtin);
    assert!(!reloaded.enabled);
    assert!(!reloaded.rollback);

    let review = store.inspect(&file).unwrap();
    assert_eq!(review.same_version, Some(SameWebPackageVersion::Disabled));
    store.approve(&app, &review.token).unwrap();
    assert!(store
        .statuses()
        .iter()
        .find(|status| status.id == "dev.anywhere.json-workspace")
        .is_some_and(|status| status.enabled));

    let changed = package_named(
        "dev.anywhere.json-workspace",
        serde_json::json!([]),
        serde_json::json!([]),
        "changed",
    );
    archive(&changed, &file);
    assert_eq!(
        store.inspect(&file).err().unwrap().to_string(),
        "built-in Web package cannot be overwritten"
    );
    assert!(store
        .uninstall(&app, "dev.anywhere.json-workspace")
        .is_err());
    assert!(store.rollback(&app, "dev.anywhere.json-workspace").is_err());
}

#[test]
fn installed_native_package_supersedes_legacy_web_json_regardless_of_open_order() {
    use crate::application::native_plugins::{NativePackageStore, BUILTIN_NATIVE_PACKAGES};
    use anywhere_protocol::native_plugin::NativePlatform;

    let native_id = "dev.anywhere.json-workspace";
    let web_open = format!("web:{native_id}:open");
    let native_open = format!("native:{native_id}:open");
    let web_provider = format!("web.{native_id}.");
    let native_provider = format!("native.{native_id}.");
    let legacy_file = |root: &std::path::Path| {
        let path = root.join("legacy-json-workspace.awplugin");
        fs::write(&path, WEB_TEST_BUILTIN_PACKAGE).unwrap();
        path
    };

    // Web catalog first, then native builtin publication.
    {
        let (root, app) = fixture();
        let web_location = root.path().join("web");
        let web = open_builtin_store(web_location.clone(), &app);
        assert!(app.resolver.base_registry().get(&web_open).is_some());
        drop(web);

        let native = NativePackageStore::open_with_builtins(
            root.path().join("native"),
            NativePlatform::Macos,
            BUILTIN_NATIVE_PACKAGES,
            &app,
        )
        .unwrap();
        assert!(native
            .statuses()
            .iter()
            .any(|status| status.id == native_id && status.enabled));
        let registry = app.resolver.base_registry();
        assert!(registry.get(&native_open).is_some());
        assert!(registry.get(&web_open).is_none());
        let providers = app.resolver.catalog.providers().unwrap();
        assert!(providers
            .ids()
            .iter()
            .any(|id| id.starts_with(&native_provider)));
        assert!(!providers
            .ids()
            .iter()
            .any(|id| id.starts_with(&web_provider)));
        drop(providers);

        let mut web = open_builtin_store(web_location, &app);
        let status = web
            .statuses()
            .into_iter()
            .find(|status| status.id == native_id)
            .unwrap();
        assert!(!status.enabled);
        assert!(app.resolver.base_registry().get(&web_open).is_none());
        assert!(app.resolver.base_registry().get(&native_open).is_some());
        assert!(web.set_enabled(&app, native_id, true).is_err());
        let file = legacy_file(root.path());
        let review = web.inspect(&file).unwrap();
        let error = web.approve(&app, &review.token).unwrap_err().to_string();
        assert!(error.contains("native plugin"), "{error}");
    }

    // Native builtin first, then the legacy Web receipt is opened.
    {
        let (root, app) = fixture();
        let native = NativePackageStore::open_with_builtins(
            root.path().join("native"),
            NativePlatform::Macos,
            BUILTIN_NATIVE_PACKAGES,
            &app,
        )
        .unwrap();
        assert!(native
            .statuses()
            .iter()
            .any(|status| status.id == native_id));
        drop(native);

        let web_location = root.path().join("web");
        let mut web = open_builtin_store(web_location.clone(), &app);
        let status = web
            .statuses()
            .into_iter()
            .find(|status| status.id == native_id)
            .unwrap();
        assert!(!status.enabled);
        assert!(app.resolver.base_registry().get(&web_open).is_none());
        assert!(app.resolver.base_registry().get(&native_open).is_some());
        let file = legacy_file(root.path());
        let review = web.inspect(&file).unwrap();
        assert!(web.approve(&app, &review.token).is_err());
        drop(web);

        let reopened = open_builtin_store(web_location, &app);
        assert!(reopened
            .statuses()
            .iter()
            .find(|status| status.id == native_id)
            .is_some_and(|status| !status.enabled));
        assert!(app.resolver.base_registry().get(&web_open).is_none());
        assert!(app.resolver.base_registry().get(&native_open).is_some());
    }
}

#[test]
fn builtin_web_migration_keeps_a_full_third_party_ledger_readable() {
    let root = tempfile::tempdir().unwrap();
    let location = root.path().join("store");
    fs::create_dir(&location).unwrap();
    let app = app();
    let mut receipts = serde_json::Map::new();
    for index in 0..64 {
        let id = format!("dev.example.package-{index}");
        receipts.insert(
            id.clone(),
            serde_json::json!({
                "id": id, "digest": format!("{index:064x}"), "source": id,
                "enabled": false, "previous": null
            }),
        );
    }
    let ledger = location.join("receipts.json");
    fs::write(&ledger, serde_json::to_vec(&receipts).unwrap()).unwrap();
    for _ in 0..2 {
        let store = open_builtin_store(location.clone(), &app);
        let statuses = store.statuses();
        assert_eq!(statuses.iter().filter(|status| !status.builtin).count(), 64);
        assert!(statuses
            .iter()
            .any(|status| status.builtin && status.available));
    }
    let extra = root.path().join("extra.awplugin");
    archive(
        &package(serde_json::json!([]), serde_json::json!([]), "extra"),
        &extra,
    );
    let mut store = open_builtin_store(location.clone(), &app);
    assert_eq!(
        store.inspect(&extra).err().unwrap().to_string(),
        "too many Web packages"
    );
    store.uninstall(&app, "dev.example.package-0").unwrap();
    let review = store.inspect(&extra).unwrap();
    store.approve(&app, &review.token).unwrap();
    drop(store);
    let reopened = open_builtin_store(location, &app);
    assert!(reopened
        .statuses()
        .iter()
        .any(|status| status.id == review.id && status.available));
}

#[test]
fn builtin_web_migration_preserves_prior_manual_source_and_enabled_state() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let file = root.path().join("manual-json.awplugin");
    let manual = package_named(
        "dev.anywhere.json-workspace",
        serde_json::json!([]),
        serde_json::json!([]),
        "manual",
    );
    archive(&manual, &file);

    let mut store = open_store(location.clone(), &app);
    approve_file(&mut store, &app, &file);
    store
        .set_enabled(&app, "dev.anywhere.json-workspace", false)
        .unwrap();
    drop(store);

    let before_json: serde_json::Value =
        serde_json::from_slice(&fs::read(location.join("receipts.json")).unwrap()).unwrap();
    let original_source = before_json["dev.anywhere.json-workspace"]["source"]
        .as_str()
        .unwrap()
        .to_owned();

    let store = open_builtin_store(location.clone(), &app);
    let status = store
        .statuses()
        .into_iter()
        .find(|status| status.id == "dev.anywhere.json-workspace")
        .unwrap();
    assert!(status.builtin);
    assert!(status.available);
    assert!(!status.enabled);
    assert!(!status.rollback);
    assert_ne!(status.digest, manual.digest());

    let after_json: serde_json::Value =
        serde_json::from_slice(&fs::read(location.join("receipts.json")).unwrap()).unwrap();
    assert_eq!(
        after_json["dev.anywhere.json-workspace"]["source"]
            .as_str()
            .unwrap(),
        original_source
    );
    assert!(after_json["dev.anywhere.json-workspace"]["previous"].is_null());
}

#[tokio::test]
async fn standalone_tool_window_allows_builtin_and_third_party_web_plugins() {
    let (root, app) = fixture();
    let location = root.path().join("store");
    let mut store = open_builtin_store(location, &app);
    let third_party = package_named(
        "dev.example.third-party-pad",
        serde_json::json!([]),
        serde_json::json!([]),
        "<p>third-party</p>",
    );
    let file = root.path().join("third-party.awplugin");
    archive(&third_party, &file);
    approve_file(&mut store, &app, &file);

    let session_id = app.begin_activation().unwrap();
    let mut ctx = crate::core::context::ResolvedContext::new(
        crate::features::tools::ENTRY_CONTEXT,
        crate::core::context::ContextValue::Text(String::new().into()),
        anywhere_protocol::ContextSource::SelectedText,
        "test",
    );
    ctx.session_id = session_id;

    let registry = app.resolver.base_registry();
    let builtin_action = registry
        .get("web:dev.anywhere.json-workspace:open")
        .unwrap();
    let crate::core::action::descriptor::ActionExecutor::WebCommand(builtin_cmd) =
        &builtin_action.executor
    else {
        panic!("expected built-in Web command");
    };
    let builtin_invocation = start(&mut app.web_plugins.lock().unwrap(), builtin_cmd, &ctx);
    let builtin_binding = app
        .bind_web_document(&builtin_invocation, WebPlatform::Macos)
        .unwrap();
    let (builtin_tool, builtin_state, builtin_child_invocation) =
        app.tool_window(&builtin_binding).unwrap();
    let builtin_child_binding = builtin_tool
        .bind_web_document(&builtin_child_invocation, WebPlatform::Macos)
        .unwrap();
    assert!(builtin_tool.is_session_active(builtin_state.session_id));
    assert!(builtin_tool
        .web_invocation(&builtin_child_binding, source(&builtin_child_binding))
        .is_ok());

    let third_action = registry
        .get("web:dev.example.third-party-pad:open")
        .unwrap();
    let crate::core::action::descriptor::ActionExecutor::WebCommand(third_cmd) =
        &third_action.executor
    else {
        panic!("expected third-party Web command");
    };
    let third_invocation = start(&mut app.web_plugins.lock().unwrap(), third_cmd, &ctx);
    let third_binding = app
        .bind_web_document(&third_invocation, WebPlatform::Macos)
        .unwrap();
    let (tool, state, child_invocation) = app.tool_window(&third_binding).unwrap();
    let child_binding = tool
        .bind_web_document(&child_invocation, WebPlatform::Macos)
        .unwrap();
    assert!(tool.is_session_active(state.session_id));
    assert!(tool
        .web_invocation(&child_binding, source(&child_binding))
        .is_ok());
}
