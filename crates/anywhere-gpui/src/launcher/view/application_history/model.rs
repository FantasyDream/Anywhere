use crate::host::{AppHistoryItem, AppHistoryObjectAction, AppHistorySnapshot, AppHistorySource};
use anywhere_core::features::application_history::model::Notice as HistoryNotice;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct AppHistoryPageModel {
    pub query: String,
    pub session_id: Option<u64>,
    pub sources: Vec<AppHistorySource>,
    pub selected_source: Option<String>,
    pub items: Vec<AppHistoryItem>,
    distinct_locations: HashMap<String, String>,
    pub selected: usize,
    pub notice: Option<HistoryNotice>,
    pub failed_sources: bool,
    pub loading: bool,
    pub object_actions: Vec<AppHistoryObjectAction>,
    pub object_actions_active: bool,
    pub object_actions_loading: bool,
    pub page_actions_open: bool,
    pub fallback_actions_open: bool,
    pub fallback_action_selected: usize,
    pub object_action_selected: usize,
    object_actions_item_id: Option<String>,
    object_actions_revision: Option<u32>,
    object_actions_request: u64,
    pub session_generation: u64,
    pub query_generation: u64,
    reset_selection_on_next_snapshot: bool,
}

impl AppHistoryPageModel {
    pub(crate) fn release_workspace(&mut self) {
        *self = Self {
            session_generation: self.session_generation,
            query_generation: self.query_generation,
            object_actions_request: self.object_actions_request,
            ..Default::default()
        };
    }

    pub fn begin_open(&mut self) {
        self.query.clear();
        self.reset_selection_on_next_snapshot = true;
        self.items.clear();
        self.distinct_locations.clear();
        self.selected = 0;
        self.loading = true;
        self.notice = None;
        self.failed_sources = false;
        self.page_actions_open = false;
        self.fallback_actions_open = false;
        self.fallback_action_selected = 0;
        self.invalidate_object_actions();
    }

    pub fn reset_selection(&mut self) {
        self.reset_selection_on_next_snapshot = true;
    }

    pub fn set_query(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.reset_selection_on_next_snapshot = true;
        }
    }

    pub fn apply_sources(&mut self, session_id: Option<u64>, sources: Vec<AppHistorySource>) {
        if let Some(session_id) = session_id {
            self.session_id = Some(session_id);
        }
        self.sources = sources;
        self.invalidate_object_actions();
        let previous_source = self.selected_source.clone();
        let current = self.selected_source.as_deref();
        if !self
            .sources
            .iter()
            .any(|source| Some(source.id.as_str()) == current && source.action_enabled)
        {
            self.selected_source = self
                .sources
                .iter()
                .find(|source| source.action_enabled)
                .map(|source| source.id.clone());
        }
        if self.selected_source != previous_source {
            self.reset_selection_on_next_snapshot = true;
        }
    }

    pub fn apply(&mut self, snapshot: AppHistorySnapshot) {
        self.loading = false;
        let previous_object_key = if self.reset_selection_on_next_snapshot
            || self.selected_source.as_deref() != Some(snapshot.source_id.as_str())
        {
            None
        } else {
            self.selected_item().map(|item| item.object_key.clone())
        };
        self.distinct_locations = history_location_overrides(&snapshot.items);
        self.items = snapshot.items;
        self.selected_source = Some(snapshot.source_id);
        self.selected = previous_object_key
            .and_then(|object_key| {
                self.items
                    .iter()
                    .position(|item| item.object_key == object_key)
            })
            .unwrap_or(0);
        self.reset_selection_on_next_snapshot = false;
        self.failed_sources = !snapshot.failed_sources.is_empty();
        self.notice = snapshot.notice;
        self.page_actions_open = false;
        self.fallback_actions_open = false;
        self.fallback_action_selected = 0;
        self.invalidate_object_actions();
    }

    pub fn select_next(&mut self) {
        if !self.items.is_empty() {
            self.selected = (self.selected + 1).min(self.items.len().saturating_sub(1));
            self.invalidate_object_actions();
        }
    }

    pub fn select_previous(&mut self) {
        if !self.items.is_empty() {
            self.selected = self.selected.saturating_sub(1);
            self.invalidate_object_actions();
        }
    }

    pub fn selected_item(&self) -> Option<&AppHistoryItem> {
        self.items.get(self.selected)
    }

    pub(crate) fn item_for_action(&self) -> Option<&AppHistoryItem> {
        (!self.loading).then(|| self.selected_item()).flatten()
    }

    pub(crate) fn select_rendered_item(&mut self, index: usize, id: &str) -> bool {
        if self.loading || self.items.get(index).is_none_or(|item| item.id != id) {
            return false;
        }
        self.selected = index;
        true
    }

    pub(crate) fn distinct_location(&self, id: &str) -> Option<&str> {
        self.distinct_locations.get(id).map(String::as_str)
    }

    pub(crate) fn action_menu_generation(&self) -> u64 {
        self.object_actions_request
    }

    pub fn fail(&mut self) {
        self.loading = false;
        self.items.clear();
        self.distinct_locations.clear();
        self.selected = 0;
        self.page_actions_open = false;
        self.fallback_actions_open = false;
        self.fallback_action_selected = 0;
        self.invalidate_object_actions();
    }

    pub fn notice_text(&self, locale: crate::l10n::Locale) -> Option<String> {
        if self.failed_sources {
            return Some(crate::l10n::app_history_read_failed(locale));
        }
        self.notice.map(|notice| match notice {
            HistoryNotice::Disabled => crate::l10n::app_history_disabled(locale),
            HistoryNotice::Unconfigured => crate::l10n::app_history_unconfigured(locale),
            HistoryNotice::ReadFailed => crate::l10n::app_history_read_failed(locale),
            HistoryNotice::Busy => crate::l10n::app_history_busy(locale),
            HistoryNotice::Stale => crate::l10n::app_history_expired(locale),
        })
    }

    pub fn begin_object_actions_request(&mut self, item_id: String, revision: u32) -> u64 {
        self.page_actions_open = false;
        self.fallback_actions_open = false;
        self.fallback_action_selected = 0;
        self.object_actions_request = self.object_actions_request.wrapping_add(1);
        self.object_actions_item_id = Some(item_id);
        self.object_actions_revision = Some(revision);
        self.object_actions.clear();
        self.object_actions_active = true;
        self.object_actions_loading = true;
        self.object_action_selected = 0;
        self.object_actions_request
    }

    pub fn apply_object_actions(
        &mut self,
        request: u64,
        item_id: &str,
        revision: u32,
        actions: Vec<AppHistoryObjectAction>,
    ) -> bool {
        if request != self.object_actions_request
            || self.object_actions_item_id.as_deref() != Some(item_id)
            || self.object_actions_revision != Some(revision)
            || self.selected_item().map(|item| item.id.as_str()) != Some(item_id)
        {
            return false;
        }
        self.object_actions = actions;
        self.object_actions_loading = false;
        self.object_action_selected = self
            .object_actions
            .iter()
            .position(|action| action.enabled)
            .unwrap_or(0);
        true
    }

    pub fn fail_object_actions(&mut self, request: u64) -> bool {
        if request != self.object_actions_request {
            return false;
        }
        self.invalidate_object_actions();
        true
    }

    fn step_object_action(&mut self, forward: bool) {
        let count =
            self.object_actions.len() + 1 + usize::from(self.object_actions_fallback_copy());
        for _ in 0..count {
            self.object_action_selected =
                super::super::page_state::step_wrapped(self.object_action_selected, count, forward);
            if self.object_action_selected >= self.object_actions.len()
                || self.object_actions[self.object_action_selected].enabled
            {
                return;
            }
        }
    }

    pub fn select_object_action_next(&mut self) {
        self.step_object_action(true);
    }

    pub fn select_object_action_previous(&mut self) {
        self.step_object_action(false);
    }

    pub fn object_actions_fallback_copy(&self) -> bool {
        self.object_actions.is_empty()
            && !self.object_actions_loading
            && self.selected_item().is_some()
    }

    pub fn selected_object_action(&self) -> Option<&AppHistoryObjectAction> {
        self.object_actions.get(self.object_action_selected)
    }

    pub fn close_object_actions(&mut self) {
        self.invalidate_object_actions();
    }

    fn invalidate_object_actions(&mut self) {
        self.object_actions_request = self.object_actions_request.wrapping_add(1);
        self.object_actions_item_id = None;
        self.object_actions_revision = None;
        self.object_actions.clear();
        self.object_actions_active = false;
        self.object_actions_loading = false;
        self.fallback_actions_open = false;
        self.fallback_action_selected = 0;
        self.object_action_selected = 0;
    }
}

fn history_location_overrides(items: &[AppHistoryItem]) -> HashMap<String, String> {
    use crate::launcher::presentation::format_path_middle_truncated;

    let mut by_title = HashMap::<&str, Vec<&AppHistoryItem>>::new();
    for item in items.iter().filter(|item| item.kind != "remote") {
        by_title.entry(&item.title).or_default().push(item);
    }
    let mut locations = HashMap::new();
    for same_title in by_title.into_values().filter(|group| group.len() > 1) {
        let mut by_preview = HashMap::<String, Vec<&AppHistoryItem>>::new();
        for item in same_title {
            by_preview
                .entry(format_path_middle_truncated(&item.value))
                .or_default()
                .push(item);
        }
        for collision in by_preview.into_values().filter(|group| group.len() > 1) {
            add_distinct_history_locations(&collision, &mut locations);
        }
    }
    locations
}

fn add_distinct_history_locations(
    items: &[&AppHistoryItem],
    locations: &mut HashMap<String, String>,
) {
    let paths: Vec<Vec<&str>> = items
        .iter()
        .map(|item| {
            item.value
                .split(std::path::is_separator)
                .filter(|part| !part.is_empty())
                .collect()
        })
        .collect();
    let [first, rest @ ..] = paths.as_slice() else {
        return;
    };
    // Keep the entire middle where these paths differ. Compacting it again can
    // turn different workspaces back into identical subtitles.
    let prefix = rest.iter().fold(first.len(), |prefix, path| {
        first[..prefix]
            .iter()
            .zip(path)
            .take_while(|(a, b)| a == b)
            .count()
    });
    let suffix = rest.iter().fold(first.len() - prefix, |suffix, path| {
        first
            .iter()
            .rev()
            .take(suffix)
            .zip(path[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count()
    });
    for (item, path) in items.iter().zip(&paths) {
        let distinct = &path[prefix..path.len() - suffix];
        if distinct.is_empty() {
            continue;
        }
        let leading = if prefix > 0 { "… › " } else { "" };
        let trailing = if suffix > 0 { " › …" } else { "" };
        locations.insert(
            item.id.clone(),
            format!("{leading}{}{trailing}", distinct.join(" › ")),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_object_actions_dismisses_competing_menus() {
        let mut model = AppHistoryPageModel {
            page_actions_open: true,
            fallback_actions_open: true,
            fallback_action_selected: 1,
            ..Default::default()
        };

        let request = model.begin_object_actions_request("history-item".into(), 7);

        assert_eq!(request, 1);
        assert!(model.object_actions_active);
        assert!(model.object_actions_loading);
        assert!(!model.page_actions_open);
        assert!(!model.fallback_actions_open);
        assert_eq!(model.fallback_action_selected, 0);
    }
}
