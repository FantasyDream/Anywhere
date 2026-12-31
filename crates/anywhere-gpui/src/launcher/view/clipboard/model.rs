use crate::host::{ClipboardItem, ClipboardSnapshot};
use std::cell::RefCell;

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceReturnOrigin {
    pub screen: crate::launcher::view::Screen,
    pub query: String,
    pub kind_filter: ClipboardKindFilter,
    pub item_id: Option<i64>,
    pub browsing: bool,
    pub scroll_offset_y: f32,
}

#[derive(Debug, Default)]
pub(super) struct VisibleIndexCache {
    key: Option<(ClipboardKindFilter, usize, usize)>,
    indices: Vec<usize>,
}

impl Clone for VisibleIndexCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ClipboardKindFilter {
    #[default]
    All,
    Text,
    Link,
    Image,
    File,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClipboardActionKind {
    Copy,
    CopyAndReturn,
    Preview,
    OpenInJsonWorkspace,
    Delete,
    Refresh,
    Details,
}

impl ClipboardKindFilter {
    pub fn matches(self, kind: &str) -> bool {
        match self {
            Self::All => true,
            Self::Text => matches!(kind, "text" | "rich_text" | "color"),
            Self::Link => kind == "link",
            Self::Image => kind == "image",
            Self::File => matches!(kind, "file" | "files"),
        }
    }
}

pub fn item_supports_json_workspace(item: &ClipboardItem) -> bool {
    matches!(item.kind.as_str(), "text" | "rich_text" | "link" | "color")
        && !item.summary.trim().is_empty()
}

pub fn clipboard_actions_for(
    screen: crate::launcher::view::Screen,
    target: Option<&ClipboardItem>,
    show_inspector: bool,
) -> Vec<ClipboardActionKind> {
    let Some(item) = target else {
        return vec![ClipboardActionKind::Refresh];
    };
    let mut actions = vec![ClipboardActionKind::Copy];
    if screen == crate::launcher::view::Screen::ClipboardShelf {
        actions.push(ClipboardActionKind::CopyAndReturn);
    }
    actions.push(ClipboardActionKind::Preview);
    if item_supports_json_workspace(item) {
        actions.push(ClipboardActionKind::OpenInJsonWorkspace);
    }
    actions.push(ClipboardActionKind::Delete);
    actions.push(ClipboardActionKind::Refresh);
    if screen == crate::launcher::view::Screen::Clipboard && !show_inspector {
        actions.push(ClipboardActionKind::Details);
    }
    actions
}

#[derive(Clone, Debug, Default)]
pub struct ClipboardPageModel {
    pub query: String,
    pub kind_filter: ClipboardKindFilter,
    pub selected: usize,
    pub browsing: bool,
    pub loading: bool,
    pub status: Option<ClipboardSnapshot>,
    pub query_generation: u64,
    pub operation_generation: u64,
    pub actions_open: bool,
    pub action_target: Option<i64>,
    pub action_selected: usize,
    pub delete_pending: Option<i64>,
    pub delete_confirm_selected: bool,
    pub copied_item: Option<i64>,
    pub space_edit: Option<(String, usize)>,
    pub(super) visible_cache: RefCell<VisibleIndexCache>,
}

impl ClipboardPageModel {
    fn cache_key(&self) -> (ClipboardKindFilter, usize, usize) {
        let items = self.items();
        (self.kind_filter, items.as_ptr() as usize, items.len())
    }

    fn ensure_visible_indices(&self) {
        let key = self.cache_key();
        let mut cache = self.visible_cache.borrow_mut();
        if cache.key == Some(key) {
            return;
        }
        cache.indices.clear();
        for (idx, item) in self.items().iter().enumerate() {
            if self.kind_filter.matches(&item.kind) {
                cache.indices.push(idx);
            }
        }
        cache.key = Some(key);
    }

    pub fn apply(&mut self, snapshot: ClipboardSnapshot) {
        self.loading = false;
        let previous = self.selected_id();
        self.status = Some(snapshot);
        self.visible_cache.borrow_mut().key = None;
        self.ensure_visible_indices();
        let selected = previous.and_then(|id| self.visible_position(id));
        self.selected = selected.unwrap_or(0);
        if self.browsing && selected.is_none() {
            self.browsing = false;
        }
    }

    pub fn set_kind_filter(&mut self, filter: ClipboardKindFilter) {
        if self.kind_filter == filter {
            return;
        }
        let previous = self.selected_id();
        self.kind_filter = filter;
        self.visible_cache.borrow_mut().key = None;
        self.ensure_visible_indices();
        let selected = previous.and_then(|id| self.visible_position(id));
        self.selected = selected.unwrap_or(0);
        if selected.is_none() && self.visible_item(0).is_none() {
            self.browsing = false;
        }
    }

    pub fn restore_origin_selection(&mut self, item_id: Option<i64>, browsing: bool) {
        let len = self.visible_len();
        if len == 0 {
            self.selected = 0;
            self.browsing = false;
            return;
        }
        if let Some(pos) = item_id.and_then(|id| self.visible_position(id)) {
            self.selected = pos;
            self.browsing = browsing;
        } else {
            self.selected = self.selected.min(len.saturating_sub(1));
            self.browsing = false;
        }
    }

    pub fn loading(&mut self) {
        self.loading = true;
    }

    pub fn notice_text(&self, locale: crate::l10n::Locale) -> Option<String> {
        use crate::l10n;
        use anywhere_core::features::clipboard::service::HistoryNotice;
        Some(match self.status.as_ref()?.notice? {
            HistoryNotice::FeatureDisabled => l10n::history_feature_disabled(locale),
            HistoryNotice::StorageUnavailable => l10n::history_storage_unavailable(locale),
            HistoryNotice::AccessRequired => l10n::history_access_required(locale),
            HistoryNotice::ItemTooLarge => l10n::history_item_too_large(locale),
            HistoryNotice::ReadFailed => l10n::history_read_failed(locale),
            HistoryNotice::CaptureUnavailable => l10n::history_capture_unavailable(locale),
            HistoryNotice::MonitoringUnavailable => l10n::history_monitoring_unavailable(locale),
            HistoryNotice::Paused => l10n::history_recording_paused(locale),
        })
    }

    pub fn items(&self) -> &[ClipboardItem] {
        self.status
            .as_ref()
            .map(|snapshot| snapshot.items.as_slice())
            .unwrap_or_default()
    }

    pub fn visible_len(&self) -> usize {
        self.ensure_visible_indices();
        self.visible_cache.borrow().indices.len()
    }

    pub fn visible_item(&self, index: usize) -> Option<&ClipboardItem> {
        self.ensure_visible_indices();
        let item_idx = *self.visible_cache.borrow().indices.get(index)?;
        self.items().get(item_idx)
    }

    pub fn visible_position(&self, item_id: i64) -> Option<usize> {
        self.ensure_visible_indices();
        let items = self.items();
        self.visible_cache
            .borrow()
            .indices
            .iter()
            .position(|&idx| items.get(idx).is_some_and(|item| item.id == item_id))
    }

    pub fn selected_id(&self) -> Option<i64> {
        self.selected_item().map(|item| item.id)
    }

    pub fn selected_item(&self) -> Option<&ClipboardItem> {
        if !self.browsing {
            return None;
        }
        self.visible_item(self.selected)
    }

    pub fn select_next(&mut self) {
        let len = self.visible_len();
        if len > 0 {
            self.selected = if self.browsing {
                (self.selected + 1).min(len.saturating_sub(1))
            } else {
                0
            };
            self.browsing = true;
        }
    }

    pub fn select_previous(&mut self) {
        if self.visible_len() > 0 {
            self.selected = if !self.browsing || self.selected == 0 {
                0
            } else {
                self.selected - 1
            };
            self.browsing = true;
        }
    }

    pub fn reset_selection(&mut self) {
        self.selected = 0;
        self.browsing = false;
    }
}
