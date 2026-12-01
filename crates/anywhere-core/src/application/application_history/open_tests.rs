//! Open dispatch tests deliberately never launch an application or touch the OS clipboard.
use super::SourceCatalog;
use crate::{
    features::application_history::{model::*, service::HistoryService},
    persistence::module_storage::ModuleStorageHost,
};
use anyhow::{bail, Result};
use anywhere_platform::{
    ApplicationCatalog, ApplicationHost, ApplicationInfo, BundleApplication, ClipboardHost,
    ContextReader, FileSearchHost, GitHost, InstalledApplications, MenuHost, ResourceOpener,
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

struct OpenRecorder {
    apps: Vec<BundleApplication>,
    opened: Mutex<Vec<(PathBuf, PathBuf)>>,
    copied: Mutex<Vec<String>>,
    urls: Mutex<Vec<(PathBuf, String)>>,
}
impl OpenRecorder {
    fn new(ids: &[(&str, &str)]) -> Self {
        Self {
            apps: ids
                .iter()
                .map(|(id, path)| BundleApplication {
                    bundle_id: (*id).into(),
                    canonical_bundle_id: None,
                    name: (*id).into(),
                    path: Some((*path).into()),
                    localized_names: Default::default(),
                    aliases: vec![],
                    icon: None,
                })
                .collect(),
            opened: Default::default(),
            copied: Default::default(),
            urls: Default::default(),
        }
    }
}
impl ApplicationCatalog for OpenRecorder {
    fn installed_applications(&self) -> InstalledApplications {
        InstalledApplications {
            applications: self.apps.clone(),
            skipped: 0,
        }
    }
}
impl ApplicationHost for OpenRecorder {
    fn frontmost_application(&self) -> Result<Option<ApplicationInfo>> {
        Ok(None)
    }
}
impl ContextReader for OpenRecorder {
    fn application_directory(&self, _: &ApplicationInfo) -> Result<Option<PathBuf>> {
        Ok(None)
    }
}
impl ClipboardHost for OpenRecorder {
    fn copy_text(&self, text: &str) -> Result<()> {
        self.copied.lock().unwrap().push(text.into());
        Ok(())
    }
}
impl FileSearchHost for OpenRecorder {}
impl ResourceOpener for OpenRecorder {
    fn open_url(&self, _: &str) -> Result<()> {
        bail!("default URL opening must not be used")
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        bail!("default file opening must not be used")
    }
    fn reveal_file(&self, _: &Path) -> Result<()> {
        bail!("reveal must not be used")
    }
    fn open_directory(&self, _: &Path) -> Result<()> {
        bail!("default folder opening must not be used")
    }
    fn open_terminal(&self, _: &Path) -> Result<()> {
        bail!("terminal must not be used")
    }
    fn open_file_in_application(&self, application: &Path, target: &Path) -> Result<()> {
        self.opened
            .lock()
            .unwrap()
            .push((application.into(), target.into()));
        Ok(())
    }
    fn open_url_in_application(&self, application: &Path, url: &str) -> Result<()> {
        self.urls
            .lock()
            .unwrap()
            .push((application.into(), url.into()));
        Ok(())
    }
}
impl MenuHost for OpenRecorder {}
impl GitHost for OpenRecorder {}
impl anywhere_platform::BrowserWorkbenchHost for OpenRecorder {}
fn service() -> HistoryService {
    let storage = ModuleStorageHost::memory()
        .unwrap()
        .bind("application_history")
        .unwrap();
    HistoryService::new(
        Ok(storage),
        SourceCatalog::bundled_with_config_directory(None).unwrap(),
    )
    .with_installed_applications([
        "com.jetbrains.intellij".into(),
        "com.microsoft.VSCode".into(),
        "md.obsidian".into(),
    ])
}
fn write_idea(source: &Path, project: &Path) {
    std::fs::write(source, format!("<application><component name=\"RecentProjectsManager\"><option name=\"recentPaths\"><list><option value=\"{}\"/></list></option></component></application>", project.display())).unwrap();
}

#[test]
fn obsidian_opens_the_exact_registered_vault_in_the_selected_app_and_revalidates_it() {
    let temp = tempfile::tempdir().unwrap();
    let vault = temp.path().join("合成仓库");
    std::fs::create_dir(&vault).unwrap();
    let source = temp.path().join("obsidian.json");
    let write = |id: &str| {
        std::fs::write(
            &source,
            json!({"vaults":{id:{"path":vault,"ts":1700000000000_i64}}}).to_string(),
        )
        .unwrap()
    };
    write("0123456789abcdef");
    let service = service();
    service
        .configure_mode("obsidian", SourceMode::Custom, source.to_str())
        .unwrap();
    let row = service.search(0, "", "obsidian").unwrap().items[0].clone();
    let platform = OpenRecorder::new(&[("md.obsidian", "/mock/Obsidian.app")]);
    service.use_item(&row.id, false, &platform).unwrap();
    assert_eq!(
        *platform.urls.lock().unwrap(),
        vec![(
            PathBuf::from("/mock/Obsidian.app"),
            "obsidian://open?vault=0123456789abcdef".into()
        )]
    );
    assert!(platform.opened.lock().unwrap().is_empty());
    write("fedcba9876543210");
    assert!(service.use_item(&row.id, false, &platform).is_err());
    assert_eq!(platform.urls.lock().unwrap().len(), 1);
    let row = service.search(0, "", "obsidian").unwrap().items[0].clone();
    let duplicate = OpenRecorder::new(&[
        ("md.obsidian", "/mock/A.app"),
        ("md.obsidian", "/mock/B.app"),
    ]);
    assert!(service.use_item(&row.id, false, &duplicate).is_err());
    assert!(duplicate.urls.lock().unwrap().is_empty());
}

#[test]
fn each_local_kind_dispatches_to_its_source_app_without_using_default_openers() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let idea = root.join("IDEA 测试 项目");
    let folder = root.join("VS Code 目录");
    let file = root.join("文本 文件.txt");
    let workspace = root.join("Team A").join("多根.code-workspace");
    let other_workspace = root.join("Team B").join("多根.code-workspace");
    std::fs::create_dir(&idea).unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&file, "synthetic fixture").unwrap();
    for path in [&workspace, &other_workspace] {
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        std::fs::write(path, "{\"folders\":[]}").unwrap();
    }
    let xml = root.join("recentProjects.xml");
    write_idea(&xml, &idea);
    let db_path = root.join("state.vscdb");
    let db = rusqlite::Connection::open(&db_path).unwrap();
    db.execute_batch("CREATE TABLE ItemTable(key TEXT PRIMARY KEY,value TEXT)")
        .unwrap();
    let uri = |path: &Path| url::Url::from_file_path(path).unwrap().to_string();
    let document = json!({"entries":[
        {"folderUri":uri(&folder)}, {"fileUri":uri(&file)},
        {"workspace":{"configPath":uri(&workspace)}},
        {"workspace":{"configPath":uri(&other_workspace)}},
        {"folderUri":"vscode-remote://ssh-remote+synthetic/project"}
    ]});
    db.execute(
        "INSERT INTO ItemTable VALUES (?1,?2)",
        rusqlite::params!["history.recentlyOpenedPathsList", document.to_string()],
    )
    .unwrap();
    let service = service();
    service
        .configure_mode("idea", SourceMode::Custom, Some(xml.to_str().unwrap()))
        .unwrap();
    service
        .configure_mode(
            "vscode",
            SourceMode::Custom,
            Some(db_path.to_str().unwrap()),
        )
        .unwrap();
    let platform = OpenRecorder::new(&[
        ("com.jetbrains.intellij", "/mock/IDEA.app"),
        ("com.microsoft.VSCode", "/mock/Code.app"),
    ]);
    for source in ["idea", "vscode"] {
        let rows = service.search(0, "", source).unwrap().items;
        for item in rows.iter() {
            if matches!(item.entry.target, Target::Remote { .. }) {
                assert!(service.use_item(&item.id, false, &platform).is_err());
                service.use_item(&item.id, true, &platform).unwrap();
            } else {
                service.use_item(&item.id, false, &platform).unwrap();
            }
        }
    }
    assert_eq!(
        platform
            .opened
            .lock()
            .unwrap()
            .iter()
            .map(|(application, target)| (application.clone(), target.canonicalize().unwrap()))
            .collect::<Vec<_>>(),
        [
            (PathBuf::from("/mock/IDEA.app"), idea),
            (PathBuf::from("/mock/Code.app"), folder),
            (PathBuf::from("/mock/Code.app"), file),
            (PathBuf::from("/mock/Code.app"), workspace),
            (PathBuf::from("/mock/Code.app"), other_workspace),
        ]
    );
    assert_eq!(
        *platform.copied.lock().unwrap(),
        ["vscode-remote://ssh-remote+synthetic/project"]
    );
    let initial = service.search(0, "多根", "vscode").unwrap();
    let [first, second] = initial.items.as_ref() else {
        panic!("expected both same-named workspace entries");
    };
    assert_eq!(first.entry.title, second.entry.title);
    assert_ne!(first.id, second.id);
    service.search(0, "多根", "vscode").unwrap();
    assert!(service.use_item(&first.id, false, &platform).is_err());
    assert_eq!(platform.opened.lock().unwrap().len(), 5);
}

#[test]
fn ambiguous_apps_changed_targets_and_revoked_sources_fail_before_dispatch() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let project = root.join("project");
    let changed = root.join("other-project");
    std::fs::create_dir(&project).unwrap();
    std::fs::create_dir(&changed).unwrap();
    let xml = root.join("recentProjects.xml");
    write_idea(&xml, &project);
    let service = service();
    service
        .configure_mode("idea", SourceMode::Custom, Some(xml.to_str().unwrap()))
        .unwrap();
    let row = service.search(0, "", "idea").unwrap().items[0].clone();
    for apps in [
        vec![],
        vec![
            ("com.jetbrains.intellij", "/mock/One.app"),
            ("com.jetbrains.intellij.ce", "/mock/Two.app"),
        ],
    ] {
        let platform = OpenRecorder::new(&apps);
        assert!(service.use_item(&row.id, false, &platform).is_err());
        assert!(platform.opened.lock().unwrap().is_empty());
    }
    let platform = OpenRecorder::new(&[("com.jetbrains.intellij", "/mock/IDEA.app")]);
    write_idea(&xml, &changed);
    assert!(service.use_item(&row.id, false, &platform).is_err());
    write_idea(&xml, &project);
    // It still has the same source identity, but is no longer a directory.
    std::fs::remove_dir(&project).unwrap();
    std::fs::write(&project, "changed type").unwrap();
    assert!(service.use_item(&row.id, false, &platform).is_err());
    service
        .configure_mode("idea", SourceMode::Disabled, None)
        .unwrap();
    assert!(service.use_item(&row.id, false, &platform).is_err());
    assert!(platform.opened.lock().unwrap().is_empty());
}

#[test]
fn selected_installation_resolves_multiple_instances_without_guessing_and_preserves_setting() {
    use std::sync::Arc;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let project = root.join("multi-install-project");
    std::fs::create_dir(&project).unwrap();
    let xml = root.join("recentProjects.xml");
    write_idea(&xml, &project);
    let intellij = root.join("mock").join("IntelliJ IDEA.app");
    let intellij_ce = root.join("mock").join("IntelliJ IDEA CE.app");
    let missing = root.join("mock").join("Missing.app");
    let intellij_text = intellij.to_string_lossy().into_owned();
    let intellij_ce_text = intellij_ce.to_string_lossy().into_owned();

    let apps = Arc::new(Mutex::new(vec![
        BundleApplication {
            bundle_id: "com.jetbrains.intellij".into(),
            canonical_bundle_id: None,
            name: "IntelliJ IDEA".into(),
            path: Some(intellij_text.clone()),
            ..Default::default()
        },
        BundleApplication {
            bundle_id: "windows.shortcut:idea-dup".into(),
            canonical_bundle_id: Some("com.jetbrains.intellij".into()),
            name: "IntelliJ IDEA".into(),
            path: Some(intellij_text),
            ..Default::default()
        },
        BundleApplication {
            bundle_id: "windows.shortcut:idea-ce".into(),
            canonical_bundle_id: Some("com.jetbrains.intellij.ce".into()),
            name: "IntelliJ IDEA CE".into(),
            path: Some(intellij_ce_text.clone()),
            ..Default::default()
        },
    ]));
    let lookup_apps = apps.clone();
    let storage = ModuleStorageHost::memory()
        .unwrap()
        .bind("application_history")
        .unwrap();
    let service = HistoryService::new(
        Ok(storage),
        SourceCatalog::bundled_with_config_directory(None).unwrap(),
    )
    .with_installed_applications(["com.jetbrains.intellij".into()])
    .with_application_lookup(Arc::new(move |_| lookup_apps.lock().unwrap().clone()));
    service
        .configure_mode("idea", SourceMode::Custom, xml.to_str())
        .unwrap();
    service.refresh().unwrap();

    let status = service
        .sources()
        .into_iter()
        .find(|s| s.descriptor.id == "idea")
        .unwrap();
    assert_eq!(status.installations.len(), 2);
    assert_eq!(status.installations[0].path, intellij);
    assert_eq!(status.installations[1].path, intellij_ce);
    assert_eq!(
        status.installations[1].bundle_id,
        "com.jetbrains.intellij.ce"
    );

    let row = service.search(0, "", "idea").unwrap().items[0].clone();
    let recorder = OpenRecorder::new(&[]);
    assert!(service.use_item(&row.id, false, &recorder).is_err());
    assert!(service
        .configure_application_path("idea", Some("IDEA.app"))
        .is_err());
    let invalid = format!("{intellij_ce_text}\0.app");
    assert!(service
        .configure_application_path("idea", Some(&invalid))
        .is_err());
    assert!(service
        .configure_application_path("idea", Some(&missing.to_string_lossy()))
        .is_err());

    service
        .configure_application_path("idea", Some(&intellij_ce_text))
        .unwrap();
    // Changing the selected installation invalidates earlier row identities.
    assert!(service.use_item(&row.id, false, &recorder).is_err());
    let row = service.search(0, "", "idea").unwrap().items[0].clone();
    service.use_item(&row.id, false, &recorder).unwrap();
    assert_eq!(
        *recorder.opened.lock().unwrap(),
        vec![(intellij_ce.clone(), project.clone())]
    );

    service.set_action_enabled("idea", true).unwrap();
    service
        .configure_mode("idea", SourceMode::Custom, xml.to_str())
        .unwrap();
    let preserved = service
        .sources()
        .into_iter()
        .find(|s| s.descriptor.id == "idea")
        .unwrap();
    assert_eq!(preserved.application_path, Some(intellij_ce.clone()));

    // Removing the configured installation fails closed instead of falling back.
    apps.lock()
        .unwrap()
        .retain(|app| app.path.as_deref() != Some(&intellij_ce_text));
    assert!(service.use_item(&row.id, false, &recorder).is_err());
    assert_eq!(recorder.opened.lock().unwrap().len(), 1);

    // Clearing the explicit selection restores the ambiguity guard.
    apps.lock().unwrap().push(BundleApplication {
        bundle_id: "com.jetbrains.intellij.ce".into(),
        canonical_bundle_id: None,
        name: "IntelliJ IDEA CE".into(),
        path: Some(intellij_ce_text),
        ..Default::default()
    });
    service.configure_application_path("idea", None).unwrap();
    let row = service.search(0, "", "idea").unwrap().items[0].clone();
    assert!(service.use_item(&row.id, false, &recorder).is_err());
    assert_eq!(recorder.opened.lock().unwrap().len(), 1);
}

#[test]
fn selected_obsidian_installation_matches_canonical_bundle_id() {
    use std::sync::Arc;
    let temp = tempfile::tempdir().unwrap();
    let vault = temp.path().join("Vault");
    std::fs::create_dir(&vault).unwrap();
    let source = temp.path().join("obsidian.json");
    let canonical = temp.path().join("Applications").join("Obsidian.app");
    let portable = temp.path().join("Portable").join("Obsidian.exe");
    let canonical_text = canonical.to_string_lossy().into_owned();
    let portable_text = portable.to_string_lossy().into_owned();
    std::fs::write(
        &source,
        json!({"vaults":{"0123456789abcdef":{"path":vault,"ts":1700000000000_i64}}}).to_string(),
    )
    .unwrap();
    let apps = vec![
        BundleApplication {
            bundle_id: "md.obsidian".into(),
            canonical_bundle_id: None,
            name: "Obsidian".into(),
            path: Some(canonical_text),
            ..Default::default()
        },
        BundleApplication {
            bundle_id: "windows.shortcut:obsidian-portable".into(),
            canonical_bundle_id: Some("md.obsidian".into()),
            name: "Obsidian Portable".into(),
            path: Some(portable_text.clone()),
            ..Default::default()
        },
    ];
    let storage = ModuleStorageHost::memory()
        .unwrap()
        .bind("application_history")
        .unwrap();
    let service = HistoryService::new(
        Ok(storage),
        SourceCatalog::bundled_with_config_directory(None).unwrap(),
    )
    .with_installed_applications(["md.obsidian".into()])
    .with_application_lookup(Arc::new(move |_| apps.clone()));
    service
        .configure_mode("obsidian", SourceMode::Custom, source.to_str())
        .unwrap();
    service
        .configure_application_path("obsidian", Some(&portable_text))
        .unwrap();
    let row = service.search(0, "", "obsidian").unwrap().items[0].clone();
    let recorder = OpenRecorder::new(&[]);
    service.use_item(&row.id, false, &recorder).unwrap();
    assert_eq!(
        *recorder.urls.lock().unwrap(),
        vec![(portable, "obsidian://open?vault=0123456789abcdef".into())]
    );
}
