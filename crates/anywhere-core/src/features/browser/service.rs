//! Domain orchestration for Browser Workbench queries, cancellation, and revalidated control.
use super::model::{
    BrowserAvailabilityState, BrowserEntryKind, BrowserHistoryQueryResult, BrowserHistoryReader,
    BrowserItem, BrowserMode, BrowserProfileSummary, BrowserQueryRequest, BrowserWorkbenchSnapshot,
};
use crate::core::search::query::{MatchLevel, Query, SearchFields};
use anyhow::{bail, ensure, Context, Result};
use anywhere_platform::{
    browser::{
        discover_profiles_at, sanitize_tab_display_url, valid_profile_dir_name, valid_target_id,
        validate_browser_url,
    },
    BrowserKind, BrowserProfile, BrowserTabTarget, BrowserTabsAvailability, Platform,
};
use std::{
    collections::{BTreeMap, BinaryHeap},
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
            BrowserMode::Tabs => self.query_tabs(&request)?,
            BrowserMode::Bookmarks | BrowserMode::History => self.query_profiles(&request, &token),
        };

        // Profile readers may return early with partial results on cancellation.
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

    fn query_profiles(
        &self,
        request: &BrowserQueryRequest,
        cancelled: &Arc<AtomicBool>,
    ) -> BrowserWorkbenchSnapshot {
        let mut profiles = Vec::new();
        for root in self.roots_for(request.browser) {
            if cancelled.load(Ordering::Relaxed) {
                return empty_snapshot(request, BrowserAvailabilityState::Stale);
            }
            profiles.extend(discover_profiles_at(&root, request.browser));
        }
        let bookmarks = request.mode == BrowserMode::Bookmarks;
        profiles.retain(|profile| {
            if bookmarks {
                profile.bookmarks_path.is_some()
            } else {
                profile.history_path.is_some()
            }
        });
        if profiles.is_empty() {
            return empty_snapshot(request, BrowserAvailabilityState::NoProfiles);
        }
        let mut snapshot = empty_snapshot(request, BrowserAvailabilityState::Ready);
        snapshot.profiles = profiles
            .iter()
            .map(|profile| BrowserProfileSummary {
                id: profile.id.clone(),
                display_name: profile.display_name.clone(),
            })
            .collect();
        if let Some(id) = &request.profile_id {
            profiles.retain(|profile| &profile.id == id);
            if profiles.is_empty() {
                snapshot.availability = BrowserAvailabilityState::Unavailable {
                    reason: format!("Selected profile \"{id}\" is unavailable."),
                };
                return snapshot;
            }
        }
        if bookmarks {
            Self::query_bookmarks(&profiles, &mut snapshot, cancelled);
        } else {
            self.query_history(&profiles, &mut snapshot, cancelled);
        }
        snapshot
    }

    fn query_bookmarks(
        profiles: &[BrowserProfile],
        snapshot: &mut BrowserWorkbenchSnapshot,
        cancelled: &AtomicBool,
    ) {
        struct RankedBookmark {
            score: i32,
            index: usize,
            bookmark: anywhere_platform::BrowserBookmark,
        }
        impl PartialEq for RankedBookmark {
            fn eq(&self, other: &Self) -> bool {
                self.score == other.score && self.index == other.index
            }
        }
        impl Eq for RankedBookmark {}
        impl PartialOrd for RankedBookmark {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for RankedBookmark {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                // Worst match sorts Greater so BinaryHeap keeps the best top-K.
                other
                    .score
                    .cmp(&self.score)
                    .then_with(|| self.index.cmp(&other.index))
            }
        }

        let parsed = Query::parse(&snapshot.query);
        let empty_query = parsed.is_empty();
        let mut top: BinaryHeap<RankedBookmark> = BinaryHeap::with_capacity(MAX_BOOKMARK_ITEMS + 1);

        let mut global_index = 0usize;

        for profile in profiles {
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            if empty_query && top.len() >= MAX_BOOKMARK_ITEMS {
                snapshot.truncated = true;
                break;
            }
            let Some(bookmarks_path) = &profile.bookmarks_path else {
                continue;
            };
            let visit_result = anywhere_platform::browser::visit_profile_bookmarks(
                profile,
                bookmarks_path,
                &mut |bookmark| {
                    if cancelled.load(Ordering::Relaxed) {
                        return false;
                    }
                    if empty_query && top.len() >= MAX_BOOKMARK_ITEMS {
                        snapshot.truncated = true;
                        return false;
                    }
                    let index = global_index;
                    global_index += 1;
                    let score = if empty_query {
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
                            return true;
                        };
                        level.score(true)
                    };
                    let entry = RankedBookmark {
                        score,
                        index,
                        bookmark,
                    };
                    if top.len() < MAX_BOOKMARK_ITEMS {
                        top.push(entry);
                    } else {
                        snapshot.truncated = true;
                        if let Some(worst) = top.peek() {
                            if entry < *worst {
                                top.pop();
                                top.push(entry);
                            }
                        }
                    }
                    true
                },
            );
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            match visit_result {
                Ok(report) => {
                    if report.truncated {
                        snapshot.truncated = true;
                        if !empty_query {
                            snapshot.warnings.push(format!(
                                "{} bookmarks ({}): scan limit ({}) reached; results may be incomplete",
                                snapshot.browser.display_name(),
                                profile.id,
                                anywhere_platform::browser::MAX_BOOKMARKS_PER_PROFILE,
                            ));
                        }
                    }
                }
                Err(error) => {
                    snapshot.warnings.push(format!(
                        "{} bookmarks ({}): {error}",
                        snapshot.browser.display_name(),
                        profile.id
                    ));
                }
            }
        }

        snapshot.items = top
            .into_sorted_vec()
            .into_iter()
            .map(|entry| bookmark_to_item(entry.index, entry.bookmark))
            .collect();
    }

    fn query_history(
        &self,
        profiles: &[BrowserProfile],
        snapshot: &mut BrowserWorkbenchSnapshot,
        cancelled: &Arc<AtomicBool>,
    ) {
        let result = match self.history_reader.query_history(
            profiles,
            &snapshot.query,
            MAX_HISTORY_ITEMS,
            cancelled.clone(),
        ) {
            Ok(result) => result,
            Err(error) => {
                snapshot.availability = BrowserAvailabilityState::Unavailable {
                    reason: error.to_string(),
                };
                return;
            }
        };
        snapshot.truncated = result.truncated;
        snapshot.warnings = result.warnings;
        snapshot.items = result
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

fn bookmark_to_item(index: usize, bookmark: anywhere_platform::BrowserBookmark) -> BrowserItem {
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
    }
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

    #[test]
    fn missing_selected_profile_never_falls_back_in_bookmarks_or_history() {
        struct FixedHistoryReader;
        impl BrowserHistoryReader for FixedHistoryReader {
            fn query_history(
                &self,
                profiles: &[anywhere_platform::BrowserProfile],
                _: &str,
                _: usize,
                _: Arc<AtomicBool>,
            ) -> Result<BrowserHistoryQueryResult> {
                Ok(BrowserHistoryQueryResult {
                    hits: profiles
                        .iter()
                        .map(
                            |profile| crate::features::browser::model::BrowserHistoryHit {
                                browser: profile.browser,
                                profile_id: profile.id.clone(),
                                profile_name: profile.display_name.clone(),
                                title: format!("History {}", profile.id),
                                url: "https://example.org/hist".into(),
                                visit_count: 1,
                                last_visit_unix_ms: 1000,
                            },
                        )
                        .collect(),
                    truncated: false,
                    warnings: Vec::new(),
                })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("Default");
        std::fs::create_dir_all(&default).unwrap();
        std::fs::write(
            default.join("Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","id":"1","name":"Default Bookmark","url":"https://example.org/default"}]}}}"#,
        )
        .unwrap();
        std::fs::write(default.join("History"), b"sqlite-placeholder").unwrap();

        let service = BrowserWorkbenchService::new(Arc::new(BrowserMockPlatform::default()))
            .with_history_reader(Arc::new(FixedHistoryReader))
            .with_user_data_roots(BTreeMap::from([(
                BrowserKind::Chrome,
                vec![dir.path().to_owned()],
            )]))
            .with_installed_applications(true, false);

        for mode in [BrowserMode::Bookmarks, BrowserMode::History] {
            let missing = service
                .query(BrowserQueryRequest {
                    session: service.open_session().unwrap(),
                    revision: 1,
                    browser: BrowserKind::Chrome,
                    mode,
                    profile_id: Some("Profile 1".into()),
                    query: String::new(),
                })
                .unwrap();
            assert!(
                matches!(
                    missing.availability,
                    BrowserAvailabilityState::Unavailable { .. }
                ),
                "{mode:?}: {:?}",
                missing.availability
            );
            assert_eq!(missing.selected_profile_id.as_deref(), Some("Profile 1"));
            assert!(missing.items.is_empty(), "{mode:?}");
            assert_eq!(missing.profiles.len(), 1);
            assert_eq!(missing.profiles[0].id, "Default");

            let all = service
                .query(BrowserQueryRequest {
                    session: service.open_session().unwrap(),
                    revision: 2,
                    browser: BrowserKind::Chrome,
                    mode,
                    profile_id: None,
                    query: String::new(),
                })
                .unwrap();
            assert_eq!(all.availability, BrowserAvailabilityState::Ready);
            assert_eq!(all.selected_profile_id, None);
            assert_eq!(all.items.len(), 1);
        }
    }

    #[test]
    fn bookmark_top_k_preserves_order_and_truncation_flag() {
        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("Default");
        std::fs::create_dir_all(&default).unwrap();
        let children: Vec<String> = (0..320)
            .map(|i| {
                let title = if i >= 300 {
                    "alpha".to_owned()
                } else {
                    format!("item alpha {i}")
                };
                format!(
                    r#"{{"type":"url","id":"{i}","name":"{title}","url":"https://example.org/{i}"}}"#
                )
            })
            .collect();
        std::fs::write(
            default.join("Bookmarks"),
            format!(
                r#"{{"roots":{{"bookmark_bar":{{"type":"folder","name":"Bar","children":[{}]}}}}}}"#,
                children.join(",")
            ),
        )
        .unwrap();

        let service = BrowserWorkbenchService::new(Arc::new(BrowserMockPlatform::default()))
            .with_user_data_roots(BTreeMap::from([(
                BrowserKind::Chrome,
                vec![dir.path().to_owned()],
            )]))
            .with_installed_applications(true, false);

        let empty = service
            .query(BrowserQueryRequest {
                session: service.open_session().unwrap(),
                revision: 1,
                browser: BrowserKind::Chrome,
                mode: BrowserMode::Bookmarks,
                profile_id: None,
                query: String::new(),
            })
            .unwrap();
        assert!(empty.truncated);
        assert_eq!(empty.items.len(), MAX_BOOKMARK_ITEMS);
        assert_eq!(empty.items[0].url, "https://example.org/0");
        assert_eq!(
            empty.items[MAX_BOOKMARK_ITEMS - 1].url,
            format!("https://example.org/{}", MAX_BOOKMARK_ITEMS - 1)
        );

        let ranked = service
            .query(BrowserQueryRequest {
                session: service.open_session().unwrap(),
                revision: 2,
                browser: BrowserKind::Chrome,
                mode: BrowserMode::Bookmarks,
                profile_id: None,
                query: "alpha".into(),
            })
            .unwrap();
        assert!(ranked.truncated);
        assert_eq!(ranked.items.len(), MAX_BOOKMARK_ITEMS);
        assert_eq!(ranked.items[0].title, "alpha");
        assert_eq!(ranked.items[0].url, "https://example.org/300");
        assert_eq!(ranked.items[19].url, "https://example.org/319");
        assert_eq!(ranked.items[20].url, "https://example.org/0");
    }

    #[test]
    fn bookmark_profile_limit_reports_truncation_and_warning() {
        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("Default");
        let second = dir.path().join("Profile 1");
        std::fs::create_dir_all(&default).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let limit = anywhere_platform::browser::MAX_BOOKMARKS_PER_PROFILE;
        let mut children = String::with_capacity(limit * 84);
        for i in 0..=limit {
            if i > 0 {
                children.push(',');
            }
            use std::fmt::Write;
            let _ = write!(
                children,
                r#"{{"type":"url","id":"{i}","name":"Item {i}","url":"https://example.org/{i}"}}"#
            );
        }
        std::fs::write(
            default.join("Bookmarks"),
            format!(
                r#"{{"roots":{{"bookmark_bar":{{"type":"folder","name":"Bar","children":[{children}]}}}}}}"#
            ),
        )
        .unwrap();
        // Corrupt second profile must not be parsed during empty query once top-K is already full.
        std::fs::write(second.join("Bookmarks"), "{not valid json").unwrap();

        let service = BrowserWorkbenchService::new(Arc::new(BrowserMockPlatform::default()))
            .with_user_data_roots(BTreeMap::from([(
                BrowserKind::Chrome,
                vec![dir.path().to_owned()],
            )]))
            .with_installed_applications(true, false);

        let keyword = service
            .query(BrowserQueryRequest {
                session: service.open_session().unwrap(),
                revision: 1,
                browser: BrowserKind::Chrome,
                mode: BrowserMode::Bookmarks,
                profile_id: Some("Default".into()),
                query: limit.to_string(),
            })
            .unwrap();
        assert!(keyword.truncated);
        assert!(keyword.items.is_empty());
        assert_eq!(keyword.warnings.len(), 1);
        assert!(keyword.warnings[0].contains("scan limit"));

        let empty = service
            .query(BrowserQueryRequest {
                session: service.open_session().unwrap(),
                revision: 2,
                browser: BrowserKind::Chrome,
                mode: BrowserMode::Bookmarks,
                profile_id: None,
                query: String::new(),
            })
            .unwrap();
        assert!(empty.truncated);
        assert_eq!(empty.items.len(), MAX_BOOKMARK_ITEMS);
        assert!(empty.warnings.is_empty());
    }
}
