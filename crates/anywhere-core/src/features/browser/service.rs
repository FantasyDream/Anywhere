//! Domain orchestration for Browser Workbench queries, cancellation, and revalidated control.
use super::model::{
    BrowserAvailabilityState, BrowserEntryKind, BrowserHistoryQueryResult, BrowserHistoryReader,
    BrowserItem, BrowserMode, BrowserProfileSummary, BrowserQueryRequest, BrowserWorkbenchSnapshot,
};
use crate::core::search::query::{MatchLevel, Query, SearchFields};
use anyhow::{bail, ensure, Context, Result};
use anywhere_platform::{
    browser::{
        discover_profiles_at, read_browser_user_data, sanitize_tab_display_url,
        valid_profile_dir_name, valid_target_id, validate_browser_url,
    },
    BrowserKind, BrowserTabTarget, BrowserTabsAvailability, Platform,
};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

const MAX_BOOKMARK_ITEMS: usize = 250;
const MAX_HISTORY_ITEMS: usize = 150;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct BrowserOverrides {
    chrome: Option<bool>,
    edge: Option<bool>,
}

struct UnavailableHistoryReader;

impl BrowserHistoryReader for UnavailableHistoryReader {
    fn query_history(
        &self,
        _: &[anywhere_platform::BrowserProfile],
        _: &str,
        _: usize,
        _: Arc<AtomicBool>,
    ) -> Result<BrowserHistoryQueryResult> {
        bail!("browser history reader unavailable")
    }
}

#[derive(Default)]
struct QuerySession {
    epoch: u64,
    revision: Option<u64>,
    cancel: Option<Arc<AtomicBool>>,
}

impl QuerySession {
    fn cancel_query(&mut self) {
        if let Some(token) = self.cancel.take() {
            token.store(true, Ordering::Release);
        }
    }
}

pub struct BrowserWorkbenchService {
    platform: Arc<dyn Platform>,
    history_reader: Arc<dyn BrowserHistoryReader>,
    overrides: Mutex<BrowserOverrides>,
    installed: Mutex<(bool, bool)>,
    feature_enabled: AtomicBool,
    roots_override: Mutex<Option<BTreeMap<BrowserKind, Vec<PathBuf>>>>,
    query_session: Mutex<QuerySession>,
}

impl BrowserWorkbenchService {
    pub fn new(platform: Arc<dyn Platform>) -> Self {
        Self {
            platform,
            history_reader: Arc::new(UnavailableHistoryReader),
            overrides: Mutex::default(),
            installed: Mutex::default(),
            feature_enabled: AtomicBool::new(true),
            roots_override: Mutex::default(),
            query_session: Mutex::default(),
        }
    }

    pub fn with_history_reader(mut self, reader: Arc<dyn BrowserHistoryReader>) -> Self {
        self.history_reader = reader;
        self
    }

    pub fn with_installed_applications(self, chrome_installed: bool, edge_installed: bool) -> Self {
        if let Ok(mut guard) = self.installed.lock() {
            *guard = (chrome_installed, edge_installed);
        }
        self
    }

    pub fn with_user_data_roots(self, roots: BTreeMap<BrowserKind, Vec<PathBuf>>) -> Self {
        if let Ok(mut guard) = self.roots_override.lock() {
            *guard = Some(roots);
        }
        self
    }

    pub fn set_user_data_roots(&self, roots: Option<BTreeMap<BrowserKind, Vec<PathBuf>>>) {
        if let Ok(mut guard) = self.roots_override.lock() {
            *guard = roots;
        }
    }

    pub fn set_installed_applications(&self, chrome_installed: bool, edge_installed: bool) {
        if let Ok(mut guard) = self.installed.lock() {
            *guard = (chrome_installed, edge_installed);
        }
    }

    pub fn set_browser_overrides(&self, chrome: Option<bool>, edge: Option<bool>) -> Result<bool> {
        let mut guard = crate::core::sync::lock_state(&self.overrides, "browser_overrides")?;
        let previous = *guard;
        *guard = BrowserOverrides { chrome, edge };
        Ok(previous != *guard)
    }

    pub fn browser_status(&self, browser: BrowserKind) -> (bool, Option<bool>, bool) {
        let (chrome_inst, edge_inst) = self.installed.lock().map(|g| *g).unwrap_or((false, false));
        let overrides = self.overrides.lock().map(|g| *g).unwrap_or_default();
        let (installed, manual) = match browser {
            BrowserKind::Chrome => (chrome_inst, overrides.chrome),
            BrowserKind::Edge => (edge_inst, overrides.edge),
        };
        let enabled = manual.unwrap_or(installed);
        (installed, manual, enabled)
    }

    pub fn set_feature_enabled(&self, enabled: bool) {
        self.feature_enabled.store(enabled, Ordering::Release);
        if !enabled {
            self.cancel_in_flight();
        }
    }

    pub fn is_browser_enabled(&self, browser: BrowserKind) -> bool {
        self.feature_enabled.load(Ordering::Acquire) && self.browser_status(browser).2
    }

    pub fn disabled_action_ids(&self, feature_enabled: bool) -> Vec<String> {
        let mut hidden = Vec::new();
        for browser in BrowserKind::ALL {
            if !feature_enabled || !self.browser_status(browser).2 {
                for mode in BrowserMode::ALL {
                    hidden.push(format!("core.browser.{}.{}", browser.id(), mode.id()));
                }
            }
        }
        hidden
    }

    pub fn open_session(&self) -> Result<u64> {
        let mut state = crate::core::sync::lock_state(&self.query_session, "browser_query")?;
        state.cancel_query();
        state.epoch = state.epoch.wrapping_add(1);
        state.revision = None;
        Ok(state.epoch)
    }

    pub fn cancel_session(&self, session: u64) {
        let mut state = crate::core::sync::lock_for_revoke(&self.query_session, "browser_query");
        if state.epoch == session {
            state.cancel_query();
            state.epoch = state.epoch.wrapping_add(1);
            state.revision = None;
        }
    }

    pub fn cancel_in_flight(&self) {
        crate::core::sync::lock_for_revoke(&self.query_session, "browser_query").cancel_query();
    }

    fn begin_query_token(&self, session: u64, revision: u64) -> Option<Arc<AtomicBool>> {
        let mut state = self.query_session.lock().ok()?;
        if state.epoch != session || state.revision.is_some_and(|current| current >= revision) {
            return None;
        }
        state.cancel_query();
        let token = Arc::new(AtomicBool::new(false));
        state.revision = Some(revision);
        state.cancel = Some(token.clone());
        Some(token)
    }

    fn roots_for(&self, browser: BrowserKind) -> Vec<PathBuf> {
        if let Ok(guard) = self.roots_override.lock() {
            if let Some(custom) = guard.as_ref() {
                return custom.get(&browser).cloned().unwrap_or_default();
            }
        }
        self.platform.browser_user_data_roots(browser)
    }

    pub fn query(&self, request: BrowserQueryRequest) -> Result<BrowserWorkbenchSnapshot> {
        let Some(token) = self.begin_query_token(request.session, request.revision) else {
            return Ok(empty_snapshot(&request, BrowserAvailabilityState::Stale));
        };
        if !self.is_browser_enabled(request.browser) {
            return Ok(empty_snapshot(&request, BrowserAvailabilityState::Disabled));
        }

        let snapshot = match request.mode {
            BrowserMode::Tabs => self.query_tabs(&request),
            BrowserMode::Bookmarks => self.query_bookmarks(&request, &token),
            BrowserMode::History => self.query_history(&request, &token),
        }?;

        if token.load(Ordering::Acquire) {
            return Ok(empty_snapshot(&request, BrowserAvailabilityState::Stale));
        }
        Ok(snapshot)
    }

    fn query_tabs(&self, request: &BrowserQueryRequest) -> Result<BrowserWorkbenchSnapshot> {
        let raw = self.platform.browser_live_tabs(request.browser)?;
        let availability = match raw.availability {
            BrowserTabsAvailability::Ready => BrowserAvailabilityState::Ready,
            BrowserTabsAvailability::NotRunning => BrowserAvailabilityState::NotRunning,
            BrowserTabsAvailability::PermissionDenied => BrowserAvailabilityState::PermissionDenied,
            BrowserTabsAvailability::UnsupportedPlatform => {
                BrowserAvailabilityState::UnsupportedPlatform
            }
            BrowserTabsAvailability::Unavailable { reason } => {
                BrowserAvailabilityState::Unavailable { reason }
            }
        };
        let parsed = Query::parse(&request.query);
        let mut ranked: Vec<(i32, bool, u32, u32, BrowserItem)> = Vec::new();
        for tab in raw.tabs {
            let score = if parsed.is_empty() {
                0
            } else {
                let fields = SearchFields::new(
                    &tab.title,
                    &[tab.url.clone(), tab.window_title.clone()],
                    &[],
                );
                let Some(level) = fields.matched(&parsed) else {
                    continue;
                };
                level.score(true)
            };
            let location = if tab.incognito {
                "Incognito".to_owned()
            } else if tab.window_title.is_empty() {
                request.browser.display_name().to_owned()
            } else {
                tab.window_title.clone()
            };
            let subtitle = if tab.url.is_empty() {
                location.clone()
            } else {
                format!("{location} · {}", tab.url)
            };
            let id = format!(
                "tab:{}:{}:{}",
                tab.target.pid, tab.target.window_id, tab.target.tab_id
            );
            ranked.push((
                score,
                tab.active,
                tab.window_index,
                tab.tab_index,
                BrowserItem {
                    id,
                    kind: BrowserEntryKind::Tab,
                    browser: tab.target.browser,
                    title: tab.title,
                    url: tab.url,
                    subtitle,
                    location_label: location,
                    profile_id: None,
                    profile_name: None,
                    active: tab.active,
                    incognito: tab.incognito,
                    visit_count: 0,
                    timestamp_ms: 0,
                    tab_target: Some(tab.target),
                },
            ));
        }

        ranked.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.2.cmp(&right.2))
                .then_with(|| right.1.cmp(&left.1))
                .then_with(|| left.3.cmp(&right.3))
                .then_with(|| left.4.id.cmp(&right.4.id))
        });

        Ok(BrowserWorkbenchSnapshot {
            revision: request.revision,
            browser: request.browser,
            mode: request.mode,
            query: request.query.clone(),
            availability,
            truncated: false,
            warnings: Vec::new(),
            profiles: Vec::new(),
            selected_profile_id: None,
            items: ranked.into_iter().map(|row| row.4).collect(),
        })
    }

    fn query_bookmarks(
        &self,
        request: &BrowserQueryRequest,
        cancelled: &Arc<AtomicBool>,
    ) -> Result<BrowserWorkbenchSnapshot> {
        let mut profiles = Vec::new();
        let mut warnings = Vec::new();
        let mut all_bookmarks = Vec::new();
        for root in self.roots_for(request.browser) {
            if cancelled.load(Ordering::Relaxed) {
                return Ok(empty_snapshot(request, BrowserAvailabilityState::Stale));
            }
            let data = read_browser_user_data(&root, request.browser);
            profiles.extend(data.profiles);
            warnings.extend(data.warnings);
            all_bookmarks.extend(data.bookmarks);
        }

        let profile_summaries: Vec<BrowserProfileSummary> = profiles
            .iter()
            .filter(|profile| profile.bookmarks_path.is_some())
            .map(|profile| BrowserProfileSummary {
                id: profile.id.clone(),
                display_name: profile.display_name.clone(),
            })
            .collect();

        if profile_summaries.is_empty() && all_bookmarks.is_empty() {
            return Ok(BrowserWorkbenchSnapshot {
                availability: BrowserAvailabilityState::NoProfiles,
                warnings,
                ..empty_snapshot(request, BrowserAvailabilityState::NoProfiles)
            });
        }

        let selected_profile = request
            .profile_id
            .as_deref()
            .filter(|id| profile_summaries.iter().any(|profile| profile.id == *id));
        let parsed = Query::parse(&request.query);
        let mut ranked: Vec<(i32, usize, BrowserItem)> = Vec::new();

        for (index, bookmark) in all_bookmarks.into_iter().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                return Ok(empty_snapshot(request, BrowserAvailabilityState::Stale));
            }
            if selected_profile.is_some_and(|id| bookmark.profile_id != id) {
                continue;
            }
            let score = if parsed.is_empty() {
                MatchLevel::Exact.score(true)
            } else {
                let fields = SearchFields::new(
                    &bookmark.title,
                    &[
                        bookmark.url.clone(),
                        bookmark.folder_path.clone(),
                        bookmark.profile_name.clone(),
                    ],
                    &[],
                );
                let Some(level) = fields.matched(&parsed) else {
                    continue;
                };
                level.score(true)
            };
            let subtitle = if bookmark.folder_path.is_empty() {
                format!("{} · {}", bookmark.profile_name, bookmark.url)
            } else {
                format!(
                    "{} · {} · {}",
                    bookmark.profile_name, bookmark.folder_path, bookmark.url
                )
            };
            let location_label = if bookmark.folder_path.is_empty() {
                bookmark.profile_name.clone()
            } else {
                format!("{} · {}", bookmark.profile_name, bookmark.folder_path)
            };
            ranked.push((
                score,
                index,
                BrowserItem {
                    id: format!(
                        "bm:{}:{}:{}",
                        bookmark.profile_id, bookmark.bookmark_id, index
                    ),
                    kind: BrowserEntryKind::Bookmark,
                    browser: bookmark.browser,
                    title: bookmark.title,
                    url: bookmark.url,
                    subtitle,
                    location_label,
                    profile_id: Some(bookmark.profile_id),
                    profile_name: Some(bookmark.profile_name),
                    active: false,
                    incognito: false,
                    visit_count: 0,
                    timestamp_ms: 0,
                    tab_target: None,
                },
            ));
        }

        ranked.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));

        let truncated = ranked.len() > MAX_BOOKMARK_ITEMS;
        let items = ranked
            .into_iter()
            .take(MAX_BOOKMARK_ITEMS)
            .map(|row| row.2)
            .collect();

        Ok(BrowserWorkbenchSnapshot {
            revision: request.revision,
            browser: request.browser,
            mode: request.mode,
            query: request.query.clone(),
            availability: BrowserAvailabilityState::Ready,
            truncated,
            warnings,
            profiles: profile_summaries,
            selected_profile_id: selected_profile.map(str::to_owned),
            items,
        })
    }

    fn query_history(
        &self,
        request: &BrowserQueryRequest,
        cancelled: &Arc<AtomicBool>,
    ) -> Result<BrowserWorkbenchSnapshot> {
        let mut profiles = Vec::new();
        for root in self.roots_for(request.browser) {
            if cancelled.load(Ordering::Relaxed) {
                return Ok(empty_snapshot(request, BrowserAvailabilityState::Stale));
            }
            profiles.extend(discover_profiles_at(&root, request.browser));
        }
        let history_profiles: Vec<_> = profiles
            .into_iter()
            .filter(|profile| profile.history_path.is_some())
            .collect();
        let profile_summaries: Vec<BrowserProfileSummary> = history_profiles
            .iter()
            .map(|profile| BrowserProfileSummary {
                id: profile.id.clone(),
                display_name: profile.display_name.clone(),
            })
            .collect();

        if history_profiles.is_empty() {
            return Ok(empty_snapshot(
                request,
                BrowserAvailabilityState::NoProfiles,
            ));
        }

        let selected_profile = request
            .profile_id
            .as_deref()
            .filter(|id| profile_summaries.iter().any(|profile| profile.id == *id));
        let filtered_profiles: Vec<_> = if let Some(id) = selected_profile {
            history_profiles
                .into_iter()
                .filter(|profile| profile.id == id)
                .collect()
        } else {
            history_profiles
        };

        let result = match self.history_reader.query_history(
            &filtered_profiles,
            &request.query,
            MAX_HISTORY_ITEMS,
            cancelled.clone(),
        ) {
            Ok(res) => res,
            Err(_) if cancelled.load(Ordering::Relaxed) => {
                return Ok(empty_snapshot(request, BrowserAvailabilityState::Stale));
            }
            Err(error) => {
                return Ok(BrowserWorkbenchSnapshot {
                    availability: BrowserAvailabilityState::Unavailable {
                        reason: error.to_string(),
                    },
                    profiles: profile_summaries,
                    selected_profile_id: selected_profile.map(str::to_owned),
                    ..empty_snapshot(
                        request,
                        BrowserAvailabilityState::Unavailable {
                            reason: String::new(),
                        },
                    )
                });
            }
        };

        let items = result
            .hits
            .into_iter()
            .enumerate()
            .map(|(index, hit)| {
                let subtitle = format!("{} · {}", hit.profile_name, hit.url);
                let id = format!(
                    "hist:{}:{}:{}",
                    hit.profile_id, hit.last_visit_unix_ms, index
                );
                BrowserItem {
                    id,
                    kind: BrowserEntryKind::History,
                    browser: hit.browser,
                    title: hit.title,
                    url: hit.url,
                    subtitle,
                    location_label: hit.profile_name.clone(),
                    profile_id: Some(hit.profile_id),
                    profile_name: Some(hit.profile_name),
                    active: false,
                    incognito: false,
                    visit_count: hit.visit_count,
                    timestamp_ms: hit.last_visit_unix_ms,
                    tab_target: None,
                }
            })
            .collect();

        Ok(BrowserWorkbenchSnapshot {
            revision: request.revision,
            browser: request.browser,
            mode: request.mode,
            query: request.query.clone(),
            availability: BrowserAvailabilityState::Ready,
            truncated: result.truncated,
            warnings: result.warnings,
            profiles: profile_summaries,
            selected_profile_id: selected_profile.map(str::to_owned),
            items,
        })
    }

    pub fn activate_tab(&self, target: &BrowserTabTarget) -> Result<()> {
        validate_tab_target(target)?;
        ensure!(
            self.is_browser_enabled(target.browser),
            "browser workbench disabled for {}",
            target.browser.display_name()
        );
        self.platform.activate_browser_tab(target)
    }

    pub fn close_tab(&self, target: &BrowserTabTarget) -> Result<()> {
        validate_tab_target(target)?;
        ensure!(
            self.is_browser_enabled(target.browser),
            "browser workbench disabled for {}",
            target.browser.display_name()
        );
        self.platform.close_browser_tab(target)
    }

    pub fn open_entry(
        &self,
        browser: BrowserKind,
        profile_id: Option<&str>,
        url: &str,
    ) -> Result<()> {
        ensure!(
            self.is_browser_enabled(browser),
            "browser workbench disabled for {}",
            browser.display_name()
        );
        let validated = validate_browser_url(url).context("unsupported browser URL")?;
        if let Some(profile) = profile_id {
            ensure!(
                valid_profile_dir_name(profile),
                "invalid browser profile directory"
            );
        }
        self.platform
            .open_url_in_browser_profile(browser, profile_id, &validated)
    }

    pub fn open_in_default_browser(&self, url: &str) -> Result<()> {
        let validated = validate_browser_url(url).context("unsupported browser URL")?;
        self.platform.open_url(&validated)
    }

    pub fn copy_url(&self, url: &str) -> Result<()> {
        let sanitized = sanitize_tab_display_url(url).context("unsupported URL for clipboard")?;
        self.platform.copy_text(&sanitized)
    }
}

fn validate_tab_target(target: &BrowserTabTarget) -> Result<()> {
    if target.pid <= 0
        || target.instance_id.trim().is_empty()
        || !valid_target_id(&target.window_id)
        || !valid_target_id(&target.tab_id)
    {
        bail!("invalid live browser tab identity");
    }
    Ok(())
}

fn empty_snapshot(
    request: &BrowserQueryRequest,
    availability: BrowserAvailabilityState,
) -> BrowserWorkbenchSnapshot {
    BrowserWorkbenchSnapshot {
        revision: request.revision,
        browser: request.browser,
        mode: request.mode,
        query: request.query.clone(),
        availability,
        truncated: false,
        warnings: Vec::new(),
        profiles: Vec::new(),
        selected_profile_id: request.profile_id.clone(),
        items: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anywhere_platform::{
        ApplicationCatalog, ApplicationHost, BrowserTab, BrowserTabsSnapshot, BrowserWorkbenchHost,
        ClipboardHost, ContextReader, FileSearchHost, GitHost, InstalledApplications, MenuHost,
        ResourceOpener,
    };

    #[derive(Default)]
    struct BrowserMockPlatform {
        tabs: Mutex<Vec<BrowserTab>>,
        activated: Mutex<Vec<BrowserTabTarget>>,
        closed: Mutex<Vec<BrowserTabTarget>>,
        opened_in_profile: Mutex<Vec<(BrowserKind, Option<String>, String)>>,
    }

    impl ApplicationCatalog for BrowserMockPlatform {
        fn application_roots(&self) -> Vec<PathBuf> {
            Vec::new()
        }
        fn is_application_entry(&self, _: &std::path::Path) -> bool {
            false
        }
        fn installed_applications(&self) -> InstalledApplications {
            InstalledApplications::default()
        }
        fn bundle_application(
            &self,
            _: &std::path::Path,
        ) -> Result<Option<anywhere_platform::BundleApplication>> {
            Ok(None)
        }
    }
    impl ApplicationHost for BrowserMockPlatform {
        fn frontmost_application(&self) -> Result<Option<anywhere_platform::ApplicationInfo>> {
            Ok(None)
        }
        fn launch_application(&self, _: &str) -> Result<bool> {
            Ok(false)
        }
        fn application_icon(&self, _: &str, _: u32) -> Result<Option<Vec<u8>>> {
            Ok(None)
        }
    }
    impl ContextReader for BrowserMockPlatform {
        fn application_directory(
            &self,
            _: &anywhere_platform::ApplicationInfo,
        ) -> Result<Option<PathBuf>> {
            Ok(None)
        }
    }
    impl ClipboardHost for BrowserMockPlatform {
        fn copy_text(&self, _: &str) -> Result<()> {
            Ok(())
        }
    }
    impl FileSearchHost for BrowserMockPlatform {}
    impl ResourceOpener for BrowserMockPlatform {
        fn open_url(&self, _: &str) -> Result<()> {
            Ok(())
        }
        fn open_file(&self, _: &std::path::Path) -> Result<()> {
            Ok(())
        }
        fn reveal_file(&self, _: &std::path::Path) -> Result<()> {
            Ok(())
        }
        fn open_directory(&self, _: &std::path::Path) -> Result<()> {
            Ok(())
        }
        fn open_terminal(&self, _: &std::path::Path) -> Result<()> {
            Ok(())
        }
    }
    impl MenuHost for BrowserMockPlatform {}
    impl GitHost for BrowserMockPlatform {}
    impl BrowserWorkbenchHost for BrowserMockPlatform {
        fn browser_live_tabs(&self, browser: BrowserKind) -> Result<BrowserTabsSnapshot> {
            Ok(BrowserTabsSnapshot {
                browser,
                availability: BrowserTabsAvailability::Ready,
                tabs: self.tabs.lock().unwrap().clone(),
            })
        }

        fn activate_browser_tab(&self, target: &BrowserTabTarget) -> Result<()> {
            let exists = self
                .tabs
                .lock()
                .unwrap()
                .iter()
                .any(|tab| &tab.target == target);
            ensure!(exists, "tab target vanished");
            self.activated.lock().unwrap().push(target.clone());
            Ok(())
        }

        fn close_browser_tab(&self, target: &BrowserTabTarget) -> Result<()> {
            let mut tabs = self.tabs.lock().unwrap();
            let before = tabs.len();
            tabs.retain(|tab| &tab.target != target);
            ensure!(tabs.len() + 1 == before, "tab target vanished");
            self.closed.lock().unwrap().push(target.clone());
            Ok(())
        }

        fn open_url_in_browser_profile(
            &self,
            browser: BrowserKind,
            profile_id: Option<&str>,
            url: &str,
        ) -> Result<()> {
            self.opened_in_profile.lock().unwrap().push((
                browser,
                profile_id.map(str::to_owned),
                url.to_owned(),
            ));
            Ok(())
        }
    }

    #[test]
    fn duplicate_urls_in_live_tabs_retain_exact_window_and_tab_ids() {
        let platform = Arc::new(BrowserMockPlatform::default());
        let first = BrowserTabTarget {
            browser: BrowserKind::Chrome,
            pid: 500,
            instance_id: "proc:500:1".into(),
            window_id: "10".into(),
            tab_id: "100".into(),
        };
        let second = BrowserTabTarget {
            tab_id: "101".into(),
            ..first.clone()
        };
        *platform.tabs.lock().unwrap() = vec![
            BrowserTab {
                target: first.clone(),
                window_title: "Main".into(),
                title: "Docs".into(),
                url: "https://example.org/docs".into(),
                active: false,
                incognito: false,
                window_index: 1,
                tab_index: 1,
            },
            BrowserTab {
                target: second.clone(),
                window_title: "Main".into(),
                title: "Docs".into(),
                url: "https://example.org/docs".into(),
                active: true,
                incognito: false,
                window_index: 1,
                tab_index: 2,
            },
        ];

        let service =
            BrowserWorkbenchService::new(platform.clone()).with_installed_applications(true, false);
        let session = service.open_session().unwrap();
        let snap = service
            .query(BrowserQueryRequest {
                session,
                revision: 1,
                browser: BrowserKind::Chrome,
                mode: BrowserMode::Tabs,
                profile_id: None,
                query: "docs".into(),
            })
            .unwrap();
        assert_eq!(snap.items.len(), 2);

        service.close_tab(&first).unwrap();
        assert_eq!(
            platform.closed.lock().unwrap().as_slice(),
            std::slice::from_ref(&first)
        );
        // Closing `first` a second time must fail rather than touching `second`.
        assert!(service.close_tab(&first).is_err());
        service.activate_tab(&second).unwrap();
        assert_eq!(platform.activated.lock().unwrap().as_slice(), &[second]);
    }

    #[test]
    fn late_query_and_old_session_cannot_cancel_current_revision() {
        let service = BrowserWorkbenchService::new(Arc::new(BrowserMockPlatform::default()));
        let first = service.open_session().unwrap();
        let first_token = service.begin_query_token(first, 9).unwrap();
        let current = service.open_session().unwrap();
        assert!(first_token.load(Ordering::Acquire));
        let current_token = service.begin_query_token(current, 2).unwrap();
        assert!(service.begin_query_token(current, 1).is_none());
        assert!(service.begin_query_token(current, 2).is_none());
        assert!(service.begin_query_token(first, 10).is_none());
        service.cancel_session(first);
        assert!(!current_token.load(Ordering::Acquire));
        let next_token = service.begin_query_token(current, 3).unwrap();
        assert!(current_token.load(Ordering::Acquire));
        service.cancel_session(current);
        assert!(next_token.load(Ordering::Acquire));
    }

    #[test]
    fn manual_override_precedes_installation_state() {
        let platform = Arc::new(BrowserMockPlatform::default());
        let service =
            BrowserWorkbenchService::new(platform).with_installed_applications(false, true);
        assert!(!service.is_browser_enabled(BrowserKind::Chrome));
        assert!(service.is_browser_enabled(BrowserKind::Edge));
        assert!(service
            .set_browser_overrides(Some(true), Some(false))
            .unwrap());
        assert!(service.is_browser_enabled(BrowserKind::Chrome));
        assert!(!service.is_browser_enabled(BrowserKind::Edge));
    }
}
