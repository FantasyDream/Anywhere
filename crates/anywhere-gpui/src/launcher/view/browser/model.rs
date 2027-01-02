use crate::host::{
    BrowserKind, BrowserWorkbenchAvailability, BrowserWorkbenchEntryKind, BrowserWorkbenchItem,
    BrowserWorkbenchMode, BrowserWorkbenchProfile, BrowserWorkbenchViewSnapshot,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserRowAction {
    ActivateTab,
    CloseTab,
    OpenInProfile,
    OpenInDefault,
    CopyUrl,
}

#[derive(Clone, Debug)]
pub struct BrowserClosePrompt {
    pub item: BrowserWorkbenchItem,
    pub buttons: [gpui_kit::FocusHandle; 2],
}

#[derive(Clone, Debug)]
pub struct BrowserPageModel {
    pub session_id: Option<u64>,
    pub browser: BrowserKind,
    pub mode: BrowserWorkbenchMode,
    pub supports_live_tabs: bool,
    pub profile_id: Option<String>,
    pub profiles: Vec<BrowserWorkbenchProfile>,
    pub query: String,
    pub revision: u64,
    pub loading: bool,
    pub availability: BrowserWorkbenchAvailability,
    pub truncated: bool,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    pub items: Vec<BrowserWorkbenchItem>,
    pub selected: usize,
    pub actions_open: bool,
    pub action_selected: usize,
    pub close_confirmation: Option<BrowserClosePrompt>,
}

impl Default for BrowserPageModel {
    fn default() -> Self {
        let supports_live_tabs = crate::platform::capabilities::BROWSER_LIVE_TABS;
        Self {
            session_id: None,
            browser: BrowserKind::Chrome,
            mode: if supports_live_tabs {
                BrowserWorkbenchMode::Tabs
            } else {
                BrowserWorkbenchMode::Bookmarks
            },
            supports_live_tabs,
            profile_id: None,
            profiles: Vec::new(),
            query: String::new(),
            revision: 0,
            loading: false,
            availability: BrowserWorkbenchAvailability::Ready,
            truncated: false,
            warnings: Vec::new(),
            error: None,
            items: Vec::new(),
            selected: 0,
            actions_open: false,
            action_selected: 0,
            close_confirmation: None,
        }
    }
}

impl BrowserPageModel {
    fn reset_overlays(&mut self) {
        self.close_actions();
        self.close_confirmation = None;
    }

    pub fn begin_open(&mut self, browser: BrowserKind, mode: BrowserWorkbenchMode) {
        let supports_live_tabs = self.supports_live_tabs;
        let effective_mode = if !supports_live_tabs && mode == BrowserWorkbenchMode::Tabs {
            BrowserWorkbenchMode::Bookmarks
        } else {
            mode
        };
        *self = Self {
            browser,
            mode: effective_mode,
            supports_live_tabs,
            revision: self.revision.wrapping_add(1),
            loading: true,
            ..Self::default()
        };
    }

    pub fn available_modes(&self) -> Vec<BrowserWorkbenchMode> {
        if self.supports_live_tabs
            && self.availability != BrowserWorkbenchAvailability::UnsupportedPlatform
        {
            vec![
                BrowserWorkbenchMode::Tabs,
                BrowserWorkbenchMode::Bookmarks,
                BrowserWorkbenchMode::History,
            ]
        } else {
            vec![
                BrowserWorkbenchMode::Bookmarks,
                BrowserWorkbenchMode::History,
            ]
        }
    }

    pub fn close(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.session_id = None;
        self.loading = false;
        self.error = None;
        self.items.clear();
        self.profiles.clear();
        self.warnings.clear();
        self.selected = 0;
        self.reset_overlays();
    }

    pub fn next_query_revision(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.reset_overlays();
        self.loading = true;
        self.error = None;
        self.revision
    }

    pub fn set_query(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.reset_overlays();
        }
    }

    pub fn set_browser(&mut self, browser: BrowserKind) -> bool {
        if self.browser == browser {
            return false;
        }
        self.browser = browser;
        self.profile_id = None;
        self.profiles.clear();
        self.items.clear();
        self.selected = 0;
        self.reset_overlays();
        true
    }

    fn reset_results(&mut self) {
        self.items.clear();
        self.truncated = false;
        self.warnings.clear();
        self.selected = 0;
        self.reset_overlays();
    }

    pub fn set_mode(&mut self, mode: BrowserWorkbenchMode) -> bool {
        if self.mode == mode {
            return false;
        }
        self.mode = mode;
        self.reset_results();
        true
    }

    pub fn set_profile_id(&mut self, profile_id: Option<String>) -> bool {
        if self.profile_id == profile_id {
            return false;
        }
        self.profile_id = profile_id;
        self.reset_results();
        true
    }

    pub fn apply_snapshot(&mut self, snapshot: BrowserWorkbenchViewSnapshot) -> bool {
        if snapshot.revision != self.revision
            || snapshot.browser != self.browser
            || snapshot.mode != self.mode
        {
            return false;
        }
        if matches!(snapshot.availability, BrowserWorkbenchAvailability::Stale) {
            return false;
        }
        self.selected = super::super::page_state::preserve_selected_id(
            &snapshot.items,
            self.selected_item().map(|item| item.id.as_str()),
            |item| &item.id,
        );
        self.availability = snapshot.availability;
        self.truncated = snapshot.truncated;
        self.warnings = snapshot.warnings;
        if snapshot.mode != BrowserWorkbenchMode::Tabs {
            self.profiles = snapshot.profiles;
            self.profile_id = snapshot.selected_profile_id;
        }
        self.items = snapshot.items;
        self.loading = false;
        self.error = None;
        self.action_selected = 0;
        true
    }

    pub fn fail(&mut self, revision: u64, message: String) -> bool {
        if revision != self.revision {
            return false;
        }
        self.loading = false;
        self.error = Some(message);
        self.actions_open = false;
        true
    }

    pub fn remove_closed_tab(&mut self, item_id: &str) -> bool {
        let Some(pos) = self.items.iter().position(|item| item.id == item_id) else {
            return false;
        };
        self.items.remove(pos);
        if pos < self.selected {
            self.selected -= 1;
        } else if self.selected >= self.items.len() {
            self.selected = self.items.len().saturating_sub(1);
        }
        self.reset_overlays();
        true
    }

    pub fn can_execute(&self, revision: u64) -> bool {
        self.revision == revision && !self.loading && self.error.is_none()
    }

    pub fn selected_item(&self) -> Option<&BrowserWorkbenchItem> {
        self.items.get(self.selected)
    }

    pub fn step_row(&mut self, down: bool) -> usize {
        let next = super::super::page_state::step_clamped(self.selected, self.items.len(), down);
        if next != self.selected {
            self.selected = next;
            self.close_actions();
        }
        next
    }

    pub fn select_rendered_item(&mut self, revision: u64, index: usize, id: &str) -> bool {
        if self.can_execute(revision) && self.items.get(index).is_some_and(|item| item.id == id) {
            self.selected = index;
            self.action_selected = 0;
            true
        } else {
            false
        }
    }

    pub fn actions_for_selected(&self) -> Vec<BrowserRowAction> {
        if !self.can_execute(self.revision) {
            return Vec::new();
        }
        let Some(item) = self.selected_item() else {
            return Vec::new();
        };
        use BrowserRowAction::*;
        let mut actions = Vec::with_capacity(3);
        actions.extend(match item.kind {
            BrowserWorkbenchEntryKind::Tab => [ActivateTab, CloseTab],
            BrowserWorkbenchEntryKind::Bookmark | BrowserWorkbenchEntryKind::History => {
                [OpenInProfile, OpenInDefault]
            }
        });
        if item.url.starts_with("http://") || item.url.starts_with("https://") {
            actions.push(CopyUrl);
        }
        actions
    }

    pub fn primary_action(&self) -> Option<BrowserRowAction> {
        self.actions_for_selected().into_iter().next()
    }

    pub fn selected_action(&self) -> Option<BrowserRowAction> {
        let actions = self.actions_for_selected();
        actions
            .get(self.action_selected)
            .copied()
            .or_else(|| actions.into_iter().next())
    }

    pub fn open_actions(&mut self) {
        if !self.actions_for_selected().is_empty() {
            self.actions_open = true;
            self.action_selected = 0;
        }
    }

    pub fn close_actions(&mut self) {
        self.actions_open = false;
        self.action_selected = 0;
    }

    pub fn step_action(&mut self, down: bool) -> usize {
        let count = self.actions_for_selected().len();
        self.action_selected =
            super::super::page_state::step_wrapped(self.action_selected, count, down);
        self.action_selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::BrowserTabTarget;

    fn tab_item(id: &str, tab_id: &str, url: &str) -> BrowserWorkbenchItem {
        BrowserWorkbenchItem {
            id: id.into(),
            kind: BrowserWorkbenchEntryKind::Tab,
            browser: BrowserKind::Chrome,
            title: "Docs".into(),
            url: url.into(),
            subtitle: format!("Main · {url}"),
            location_label: "Main".into(),
            profile_id: None,
            profile_name: None,
            active: false,
            incognito: false,
            visit_count: 0,
            timestamp_ms: 0,
            tab_target: Some(BrowserTabTarget {
                browser: BrowserKind::Chrome,
                pid: 42,
                instance_id: "proc:42:1".into(),
                window_id: "1".into(),
                tab_id: tab_id.into(),
            }),
        }
    }

    #[test]
    fn stale_revisions_and_switched_modes_are_dropped_cleanly() {
        let mut model = BrowserPageModel {
            supports_live_tabs: true,
            ..BrowserPageModel::default()
        };
        model.begin_open(BrowserKind::Chrome, BrowserWorkbenchMode::Tabs);
        let rev1 = model.next_query_revision();
        assert!(model.set_mode(BrowserWorkbenchMode::Bookmarks));
        let rev2 = model.next_query_revision();

        let stale = BrowserWorkbenchViewSnapshot {
            revision: rev1,
            browser: BrowserKind::Chrome,
            mode: BrowserWorkbenchMode::Tabs,
            query: String::new(),
            availability: BrowserWorkbenchAvailability::Ready,
            truncated: false,
            warnings: vec![],
            profiles: vec![],
            selected_profile_id: None,
            items: vec![tab_item("t1", "100", "https://example.org")],
        };
        assert!(!model.apply_snapshot(stale));

        let fresh = BrowserWorkbenchViewSnapshot {
            revision: rev2,
            browser: BrowserKind::Chrome,
            mode: BrowserWorkbenchMode::Bookmarks,
            query: String::new(),
            availability: BrowserWorkbenchAvailability::Ready,
            truncated: false,
            warnings: vec![],
            profiles: vec![],
            selected_profile_id: None,
            items: vec![],
        };
        assert!(model.apply_snapshot(fresh));
    }

    #[test]
    fn profile_change_revokes_previous_rows_while_loading_and_after_failure() {
        let mut model = BrowserPageModel::default();
        model.begin_open(BrowserKind::Chrome, BrowserWorkbenchMode::Bookmarks);
        let old = model.next_query_revision();
        let mut item = tab_item("bookmark", "1", "https://example.org");
        item.kind = BrowserWorkbenchEntryKind::Bookmark;
        item.profile_id = Some("Default".into());
        assert!(model.apply_snapshot(BrowserWorkbenchViewSnapshot {
            revision: old,
            browser: BrowserKind::Chrome,
            mode: BrowserWorkbenchMode::Bookmarks,
            query: String::new(),
            availability: BrowserWorkbenchAvailability::Ready,
            truncated: false,
            warnings: vec![],
            profiles: vec![],
            selected_profile_id: None,
            items: vec![item],
        }));
        assert_eq!(
            model.primary_action(),
            Some(BrowserRowAction::OpenInProfile)
        );
        assert!(model.set_profile_id(Some("Profile 1".into())));
        let pending = model.next_query_revision();
        assert!(model.primary_action().is_none());
        assert!(!model.select_rendered_item(old, 0, "bookmark"));
        assert!(!model.select_rendered_item(pending, 0, "bookmark"));
        assert!(model.fail(pending, "fixture failure".into()));
        assert!(model.primary_action().is_none());
    }

    #[test]
    fn closing_single_duplicate_url_tab_keeps_peer_tab() {
        let mut model = BrowserPageModel {
            supports_live_tabs: true,
            ..BrowserPageModel::default()
        };
        model.begin_open(BrowserKind::Chrome, BrowserWorkbenchMode::Tabs);
        let rev = model.next_query_revision();
        assert!(model.apply_snapshot(BrowserWorkbenchViewSnapshot {
            revision: rev,
            browser: BrowserKind::Chrome,
            mode: BrowserWorkbenchMode::Tabs,
            query: String::new(),
            availability: BrowserWorkbenchAvailability::Ready,
            truncated: false,
            warnings: vec![],
            profiles: vec![],
            selected_profile_id: None,
            items: vec![
                tab_item("tab:42:1:10", "10", "https://example.org"),
                tab_item("tab:42:1:11", "11", "https://example.org"),
            ],
        }));
        assert!(model.remove_closed_tab("tab:42:1:10"));
        assert_eq!(model.items.len(), 1);
        assert_eq!(model.items[0].id, "tab:42:1:11");
    }

    #[test]
    fn closing_tab_above_selection_keeps_selected_tab() {
        let mut model = BrowserPageModel {
            supports_live_tabs: true,
            ..BrowserPageModel::default()
        };
        model.begin_open(BrowserKind::Chrome, BrowserWorkbenchMode::Tabs);
        let rev = model.next_query_revision();
        assert!(model.apply_snapshot(BrowserWorkbenchViewSnapshot {
            revision: rev,
            browser: BrowserKind::Chrome,
            mode: BrowserWorkbenchMode::Tabs,
            query: String::new(),
            availability: BrowserWorkbenchAvailability::Ready,
            truncated: false,
            warnings: vec![],
            profiles: vec![],
            selected_profile_id: None,
            items: vec![
                tab_item("tab:42:1:10", "10", "https://example.org/one"),
                tab_item("tab:42:1:11", "11", "https://example.org/two"),
                tab_item("tab:42:1:12", "12", "https://example.org/three"),
            ],
        }));
        model.selected = 1;

        assert!(model.remove_closed_tab("tab:42:1:10"));

        assert_eq!(model.selected, 0);
        assert_eq!(
            model.selected_item().map(|item| item.id.as_str()),
            Some("tab:42:1:11")
        );
    }
}
