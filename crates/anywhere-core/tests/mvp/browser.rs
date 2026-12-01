use crate::support::*;
use anywhere_core::{
    application::settings_service::SettingsService,
    core::ranking::usage::MemoryUsage,
    features::browser::model::{
        BrowserAvailabilityState, BrowserMode, BrowserQueryRequest, BrowserWorkbenchInput,
    },
};
use anywhere_platform::{
    ApplicationCatalog, ApplicationHost, BrowserKind, BrowserTab, BrowserTabTarget,
    BrowserTabsAvailability, BrowserTabsSnapshot, BrowserWorkbenchHost, BundleApplication,
    ClipboardHost, ContextReader, FileSearchHost, GitHost, InstalledApplications, MenuHost,
    ResourceOpener,
};
use rusqlite::Connection;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

struct FakeBrowserPlatform {
    chrome_root: PathBuf,
    edge_root: PathBuf,
    tabs: Mutex<Vec<BrowserTab>>,
    activated: Mutex<Vec<BrowserTabTarget>>,
    closed: Mutex<Vec<BrowserTabTarget>>,
    opened: Mutex<Vec<(BrowserKind, Option<String>, String)>>,
}

impl FakeBrowserPlatform {
    fn new(base: &Path) -> Self {
        Self {
            chrome_root: base.join("chrome-user-data"),
            edge_root: base.join("edge-user-data"),
            tabs: Mutex::default(),
            activated: Mutex::default(),
            closed: Mutex::default(),
            opened: Mutex::default(),
        }
    }
}

impl ApplicationCatalog for FakeBrowserPlatform {
    fn application_roots(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn is_application_entry(&self, _: &Path) -> bool {
        false
    }
    fn installed_applications(&self) -> InstalledApplications {
        InstalledApplications::default()
    }
    fn bundle_application(&self, _: &Path) -> anyhow::Result<Option<BundleApplication>> {
        Ok(None)
    }
}
impl ApplicationHost for FakeBrowserPlatform {
    fn frontmost_application(&self) -> anyhow::Result<Option<anywhere_platform::ApplicationInfo>> {
        Ok(None)
    }
    fn launch_application(&self, _: &str) -> anyhow::Result<bool> {
        Ok(false)
    }
    fn application_icon(&self, _: &str, _: u32) -> anyhow::Result<Option<Vec<u8>>> {
        Ok(None)
    }
}
impl ContextReader for FakeBrowserPlatform {
    fn application_directory(
        &self,
        _: &anywhere_platform::ApplicationInfo,
    ) -> anyhow::Result<Option<PathBuf>> {
        Ok(None)
    }
}
impl ClipboardHost for FakeBrowserPlatform {
    fn copy_text(&self, _: &str) -> anyhow::Result<()> {
        Ok(())
    }
}
impl FileSearchHost for FakeBrowserPlatform {}
impl ResourceOpener for FakeBrowserPlatform {
    fn open_url(&self, _: &str) -> anyhow::Result<()> {
        Ok(())
    }
    fn open_file(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn reveal_file(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn open_directory(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn open_terminal(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
}
impl MenuHost for FakeBrowserPlatform {}
impl GitHost for FakeBrowserPlatform {}
impl BrowserWorkbenchHost for FakeBrowserPlatform {
    fn browser_user_data_roots(&self, browser: BrowserKind) -> Vec<PathBuf> {
        match browser {
            BrowserKind::Chrome => vec![self.chrome_root.clone()],
            BrowserKind::Edge => vec![self.edge_root.clone()],
        }
    }

    fn browser_live_tabs(&self, browser: BrowserKind) -> anyhow::Result<BrowserTabsSnapshot> {
        let tabs: Vec<_> = self
            .tabs
            .lock()
            .unwrap()
            .iter()
            .filter(|tab| tab.target.browser == browser)
            .cloned()
            .collect();
        let availability = if tabs.is_empty() {
            BrowserTabsAvailability::NotRunning
        } else {
            BrowserTabsAvailability::Ready
        };
        Ok(BrowserTabsSnapshot {
            browser,
            availability,
            tabs,
        })
    }

    fn activate_browser_tab(&self, target: &BrowserTabTarget) -> anyhow::Result<()> {
        let exists = self
            .tabs
            .lock()
            .unwrap()
            .iter()
            .any(|tab| &tab.target == target);
        anyhow::ensure!(exists, "tab target vanished");
        self.activated.lock().unwrap().push(target.clone());
        Ok(())
    }

    fn close_browser_tab(&self, target: &BrowserTabTarget) -> anyhow::Result<()> {
        let mut tabs = self.tabs.lock().unwrap();
        let before = tabs.len();
        tabs.retain(|tab| &tab.target != target);
        anyhow::ensure!(tabs.len() + 1 == before, "tab target vanished");
        self.closed.lock().unwrap().push(target.clone());
        Ok(())
    }

    fn open_url_in_browser_profile(
        &self,
        browser: BrowserKind,
        profile_id: Option<&str>,
        url: &str,
    ) -> anyhow::Result<()> {
        self.opened
            .lock()
            .unwrap()
            .push((browser, profile_id.map(str::to_owned), url.to_owned()));
        Ok(())
    }
}

#[tokio::test]
async fn uninstalled_browser_actions_stay_hidden_until_manually_enabled_and_launch_workbench() {
    let tmp = tempfile::tempdir().unwrap();
    let platform = Arc::new(FakeBrowserPlatform::new(tmp.path()));
    let app = anywhere_core::application::Application::new(
        platform,
        anywhere_core::application::builtin_registry(),
        Box::<MemoryUsage>::default(),
        vec![],
    );
    let mut settings = SettingsService::open(tmp.path().join("extensions.json"), &app).unwrap();

    let id = app.activate().await.unwrap().unwrap().session_id;
    let initial = settled(&app, id, 0).await;
    let action_id = "core.browser.chrome.bookmarks";
    assert!(app
        .resolve_action_binding(id, initial.revision, action_id)
        .is_err());

    settings
        .configure_browser(&app, Some(true), Some(false))
        .unwrap();
    app.deactivate(id).unwrap();

    let id = app.activate().await.unwrap().unwrap().session_id;
    settled(&app, id, 0).await;
    let found = app
        .update_input(id, "Chrome Bookmarks".into(), 1)
        .await
        .unwrap()
        .unwrap();
    let candidate = found
        .candidates
        .iter()
        .find(|row| row.command_id.as_deref() == Some(action_id))
        .expect("manual browser override exposes Chrome Bookmarks");
    let result = app
        .execute(id, found.revision, candidate.id.clone())
        .await
        .unwrap();
    let Some(anywhere_protocol::HostView::NativeTool { id: page_id, input }) = result.view else {
        panic!("expected Browser Workbench HostView::NativeTool");
    };
    assert_eq!(page_id, "browser.workbench");
    let parsed: BrowserWorkbenchInput = serde_json::from_str(&input).unwrap();
    assert_eq!(parsed.browser, BrowserKind::Chrome);
    assert_eq!(parsed.mode, BrowserMode::Bookmarks);

    // Turning Edge override off keeps Edge hidden.
    assert!(app
        .resolve_action_binding(id, found.revision, "core.browser.edge.tabs")
        .is_err());
}

#[tokio::test]
async fn browser_workbench_queries_tabs_bookmarks_and_wal_history_with_profile_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let platform = Arc::new(FakeBrowserPlatform::new(tmp.path()));

    let p_default = platform.chrome_root.join("Default");
    let p_work = platform.chrome_root.join("Profile 1");
    std::fs::create_dir_all(&p_default).unwrap();
    std::fs::create_dir_all(&p_work).unwrap();
    std::fs::write(
        platform.chrome_root.join("Local State"),
        br#"{"profile":{"info_cache":{"Default":{"name":"Personal"},"Profile 1":{"name":"Work"}}}}"#,
    )
    .unwrap();
    let bookmarks_json = br#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"folder","name":"Team","children":[{"type":"url","id":"1","guid":"g1","name":"Shared Docs","url":"https://docs.example.com/handbook"}]}]}}}"#;
    std::fs::write(p_default.join("Bookmarks"), bookmarks_json).unwrap();
    std::fs::write(p_work.join("Bookmarks"), bookmarks_json).unwrap();

    // Open WAL History writer simulating live browser activity.
    let history_conn = Connection::open(p_work.join("History")).unwrap();
    history_conn
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    history_conn
        .execute_batch(
            "CREATE TABLE urls(id INTEGER PRIMARY KEY AUTOINCREMENT, url LONGVARCHAR, title LONGVARCHAR, visit_count INTEGER NOT NULL, last_visit_time INTEGER NOT NULL);
             CREATE TABLE visits(id INTEGER PRIMARY KEY AUTOINCREMENT, url INTEGER NOT NULL, visit_time INTEGER NOT NULL);",
        )
        .unwrap();
    history_conn
        .execute(
            "INSERT INTO urls(url, title, visit_count, last_visit_time) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                "https://zhihu.com/p/1",
                "浏览器架构笔记",
                7_i64,
                13_380_000_000_000_000_i64
            ],
        )
        .unwrap();

    let tab_a = BrowserTabTarget {
        browser: BrowserKind::Chrome,
        pid: 888,
        instance_id: "proc:888:1".into(),
        window_id: "1".into(),
        tab_id: "201".into(),
    };
    let tab_b = BrowserTabTarget {
        tab_id: "202".into(),
        ..tab_a.clone()
    };
    *platform.tabs.lock().unwrap() = vec![
        BrowserTab {
            target: tab_a.clone(),
            window_title: "Work".into(),
            title: "Shared Docs".into(),
            url: "https://docs.example.com/handbook".into(),
            active: false,
            incognito: false,
            window_index: 1,
            tab_index: 1,
        },
        BrowserTab {
            target: tab_b.clone(),
            window_title: "Work".into(),
            title: "Shared Docs".into(),
            url: "https://docs.example.com/handbook".into(),
            active: true,
            incognito: false,
            window_index: 1,
            tab_index: 2,
        },
    ];

    let app_instance = anywhere_core::application::Application::new(
        platform.clone(),
        anywhere_core::application::builtin_registry(),
        Box::<MemoryUsage>::default(),
        vec![],
    );
    let mut settings =
        SettingsService::open(tmp.path().join("extensions.json"), &app_instance).unwrap();
    settings
        .configure_browser(&app_instance, Some(true), Some(true))
        .unwrap();
    let service = settings.browser().unwrap();
    let mut roots = BTreeMap::new();
    roots.insert(BrowserKind::Chrome, vec![platform.chrome_root.clone()]);
    service.set_user_data_roots(Some(roots));

    let session = service.open_session().unwrap();

    // Tabs keep both duplicate-URL tabs distinct.
    let tabs_snap = service
        .query(BrowserQueryRequest {
            session,
            revision: 1,
            browser: BrowserKind::Chrome,
            mode: BrowserMode::Tabs,
            profile_id: None,
            query: "shared".into(),
        })
        .unwrap();
    assert!(matches!(
        tabs_snap.availability,
        BrowserAvailabilityState::Ready
    ));
    assert_eq!(tabs_snap.items.len(), 2);

    // Bookmarks keep identical URL across Personal and Work profiles and preserve folder path.
    let bm_snap = service
        .query(BrowserQueryRequest {
            session,
            revision: 2,
            browser: BrowserKind::Chrome,
            mode: BrowserMode::Bookmarks,
            profile_id: None,
            query: "team".into(),
        })
        .unwrap();
    assert_eq!(bm_snap.items.len(), 2);
    let work_bm = bm_snap
        .items
        .iter()
        .find(|item| item.profile_id.as_deref() == Some("Profile 1"))
        .unwrap();
    service
        .open_entry(
            BrowserKind::Chrome,
            work_bm.profile_id.as_deref(),
            &work_bm.url,
        )
        .unwrap();
    assert_eq!(
        platform.opened.lock().unwrap().as_slice(),
        &[(
            BrowserKind::Chrome,
            Some("Profile 1".into()),
            "https://docs.example.com/handbook".into()
        )]
    );

    // History queries live WAL SQLite with pinyin matching and no persistent mirror.
    let hist_snap = service
        .query(BrowserQueryRequest {
            session,
            revision: 3,
            browser: BrowserKind::Chrome,
            mode: BrowserMode::History,
            profile_id: None,
            query: "liulanqi".into(),
        })
        .unwrap();
    assert_eq!(hist_snap.items.len(), 1);
    assert_eq!(hist_snap.items[0].profile_name.as_deref(), Some("Work"));

    // Closing single tab closes only tab_a and leaves tab_b intact.
    service.close_tab(&tab_a).unwrap();
    assert_eq!(
        platform.closed.lock().unwrap().as_slice(),
        std::slice::from_ref(&tab_a)
    );
    service.activate_tab(&tab_b).unwrap();
    assert_eq!(platform.activated.lock().unwrap().as_slice(), &[tab_b]);

    // Windows / unsupported tabs degrades honestly while Bookmarks/History stay usable.
    let edge_tabs = service
        .query(BrowserQueryRequest {
            session,
            revision: 4,
            browser: BrowserKind::Edge,
            mode: BrowserMode::Tabs,
            profile_id: None,
            query: String::new(),
        })
        .unwrap();
    assert_eq!(edge_tabs.availability, BrowserAvailabilityState::NotRunning);

    drop(history_conn);
}
