mod rows;
pub use rows::LauncherRows;

use crate::l10n::Locale;
use anywhere_protocol::{
    AvailabilityState, CandidateKind, CandidateList, CandidatePresentation,
    ContextCapturePresentation, ContextPresentation, ContextSource, FileObjectKind,
    FileSearchProgress, LauncherState, Scope, DIRECTORY, FILE,
};
use gpui_kit::SharedString;
use std::{collections::HashSet, sync::Arc};

const MAX_HOME_ROWS: usize = 5;
const MAX_QUERY_ROWS: usize = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherScope {
    pub id: String,
    pub label: String,
    pub is_current_app: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherRow {
    pub id: SharedString,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub subtitle_is_path: bool,
    pub shortcut: Option<SharedString>,
    pub icon: String,
    pub kind: CandidateKind,
    pub enabled: bool,
    pub is_menu: bool,
    pub menu_path: Vec<String>,
    pub command_id: Option<String>,
    pub file_kind: Option<FileObjectKind>,
    pub source_label: Option<SharedString>,
    pub icon_identity: Option<String>,
    pub execution_context_id: Option<String>,
    pub primary_action: bool,
}

impl LauncherRow {
    fn from_protocol(
        candidate: &CandidatePresentation,
        state: Option<&LauncherState>,
        locale: Locale,
    ) -> Self {
        let localized = match locale {
            Locale::En => candidate.localized_titles.get("en"),
            Locale::Zh => candidate.localized_titles.get("zh"),
        };
        let menu = candidate.menu_path.join(" › ");
        let subtitle = if candidate.availability.is_executable() {
            (!menu.is_empty())
                .then_some(menu)
                .or_else(|| candidate.subtitle.clone())
                .filter(|value| {
                    !value.trim().is_empty()
                        && value != &candidate.title
                        && !looks_like_bundle_id(value)
                })
        } else {
            candidate
                .availability
                .reason
                .clone()
                .or_else(|| Some(crate::l10n::not_available_right_now(locale)))
        };
        let target = state
            .filter(|_| candidate.kind == CandidateKind::Action && !candidate.is_menu)
            .and_then(|state| candidate_context(candidate, state));
        let subtitle_is_path = subtitle.is_some()
            && subtitle == candidate.execution_target_label
            && target.is_some_and(|target| {
                candidate.execution_context_id.as_deref() == Some(target.id.as_str())
                    && matches!(target.type_id.as_str(), FILE | DIRECTORY)
                    && matches!(
                        target.source,
                        ContextSource::FinderSelection | ContextSource::ApplicationContext
                    )
            });
        let source_label = candidate
            .availability
            .is_executable()
            .then(|| source_label(candidate, state, target, locale))
            .flatten();
        let icon_identity = candidate
            .bundle_id
            .clone()
            .or_else(|| candidate.owning_app.clone())
            .filter(|identity| !identity.trim().is_empty());
        Self {
            id: SharedString::from(candidate.id.clone()),
            title: SharedString::from(localized.unwrap_or(&candidate.title).clone()),
            subtitle: subtitle.map(SharedString::from),
            subtitle_is_path,
            shortcut: candidate.shortcut.clone().map(SharedString::from),
            icon: candidate.icon.key.clone(),
            kind: candidate.kind,
            enabled: candidate.availability.state == AvailabilityState::Enabled,
            is_menu: candidate.is_menu,
            menu_path: candidate.menu_path.clone(),
            command_id: candidate.command_id.clone(),
            file_kind: candidate.file_kind,
            source_label: source_label.map(SharedString::from),
            icon_identity,
            execution_context_id: candidate.execution_context_id.clone(),
            primary_action: candidate.primary_action,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LauncherWorkspace {
    query: String,
    selected_scope: Option<String>,
    pub(super) selection_id: Option<String>,
    object_actions_active: bool,
    menu_path: Option<Vec<String>>,
    object_action_parent: Option<String>,
}

fn looks_like_bundle_id(value: &str) -> bool {
    fn is_component(part: &str) -> bool {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    }

    let mut components = value.split('.');
    let Some(first) = components.next() else {
        return false;
    };
    first
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && is_component(first)
        && components.next().is_some_and(is_component)
        && components.next().is_some_and(is_component)
        && components.all(is_component)
}

fn source_label(
    candidate: &CandidatePresentation,
    state: Option<&LauncherState>,
    target: Option<&ContextPresentation>,
    locale: Locale,
) -> Option<String> {
    if candidate.kind == CandidateKind::File {
        return Some(crate::l10n::files(locale));
    }
    if candidate.kind != CandidateKind::Action {
        return None;
    }
    if candidate.is_menu {
        return state?
            .selected_scope
            .is_none()
            .then(|| candidate.section_label.clone())
            .flatten();
    }
    let target = target?;
    match (target.source, target.type_id.as_str()) {
        (ContextSource::FinderSelection, DIRECTORY) => {
            Some(crate::l10n::selected_directory(locale))
        }
        (ContextSource::ApplicationContext, DIRECTORY) => {
            Some(crate::l10n::current_directory(locale))
        }
        (ContextSource::BrowserCurrentPage, _) => Some(crate::l10n::current_page(locale)),
        (ContextSource::Clipboard, _) => Some(crate::l10n::clipboard(locale)),
        (ContextSource::SelectedText, _) => Some(crate::l10n::selected_text(locale)),
        (ContextSource::FinderSelection, _) => Some(crate::l10n::selected_files(locale)),
        (ContextSource::UserInput, _) => Some(crate::l10n::input(locale)),
        _ => None,
    }
}

fn candidate_context<'a>(
    candidate: &CandidatePresentation,
    state: &'a LauncherState,
) -> Option<&'a ContextPresentation> {
    let contexts = &state.context_summary;
    candidate
        .execution_context_id
        .as_ref()
        .and_then(|id| contexts.iter().find(|context| context.id == *id))
        .or_else(|| {
            contexts
                .iter()
                .find(|context| candidate.context_keys.contains(&context.key))
        })
}

/// Frontend-only presentation state. Matching, ranking and eligibility remain
/// in Rust Core; this model only applies Scope and selection to an authoritative
/// snapshot.
#[derive(Clone, Debug)]
pub struct LauncherModel {
    pub query: String,
    pub selected_scope: Option<String>,
    pub scopes: Vec<LauncherScope>,
    pub rows: LauncherRows,
    pub selected: usize,
    pub loading: bool,
    pub diagnostics: Vec<String>,
    pub revision: u32,
    pub object_actions_active: bool,
    object_action_query: String,
    menu_path: Option<Vec<String>>,
    locale: Locale,
    object_action_parent: Option<String>,
    source: Option<Arc<LauncherState>>,
    shortcut_choices: Option<Vec<CandidatePresentation>>,
    preview_rows: Vec<LauncherRow>,
    rows_awaiting_snapshot: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LauncherApply {
    pub input_changed: bool,
    pub rows_changed: bool,
    pub scopes_changed: bool,
}

impl LauncherModel {
    pub fn preview(locale: Locale) -> Self {
        let mut model = Self {
            preview_rows: preview_rows(locale),
            ..Self::empty(locale)
        };
        model.rebuild_rows();
        model
    }

    pub(crate) fn empty(locale: Locale) -> Self {
        Self {
            query: String::new(),
            selected_scope: None,
            scopes: Vec::new(),
            rows: Vec::new().into(),
            selected: 0,
            loading: false,
            diagnostics: Vec::new(),
            revision: 0,
            object_actions_active: false,
            object_action_query: String::new(),
            menu_path: None,
            locale,
            object_action_parent: None,
            source: None,
            shortcut_choices: None,
            preview_rows: Vec::new(),
            rows_awaiting_snapshot: false,
        }
    }

    pub fn has_session_snapshot(&self, session_id: anywhere_protocol::SessionId) -> bool {
        self.source
            .as_ref()
            .is_some_and(|state| state.session_id == session_id)
    }

    pub fn has_real_usage(&self) -> bool {
        self.source.as_ref().is_some_and(|state| state.has_usage)
    }

    pub fn loaded_file_page_count(&self) -> usize {
        self.rows.loaded_file_page_count()
    }

    pub fn loaded_file_candidate_count(&self) -> usize {
        self.rows.loaded_file_candidate_count()
    }

    pub fn show_shortcut_choices(
        &mut self,
        state: Arc<LauncherState>,
        choices: Vec<CandidatePresentation>,
    ) {
        self.object_actions_active = false;
        self.object_action_parent = None;
        self.object_action_query.clear();
        self.menu_path = None;
        self.loading = false;
        self.revision = state.revision;
        self.source = Some(state);
        self.shortcut_choices = Some(choices);
        self.selected = 0;
        self.rebuild_rows();
    }

    pub fn clear_shortcut_choices(&mut self) -> bool {
        if self.shortcut_choices.take().is_some() {
            self.rebuild_rows();
            true
        } else {
            false
        }
    }

    pub fn context_captures(&self) -> &[ContextCapturePresentation] {
        self.source
            .as_ref()
            .map(|state| state.context_captures.as_slice())
            .unwrap_or_default()
    }

    pub fn loading(locale: Locale) -> Self {
        Self {
            loading: true,
            ..Self::empty(locale)
        }
    }

    pub(crate) fn query_differs_from_snapshot(&self) -> bool {
        self.source
            .as_ref()
            .is_some_and(|state| self.query != state.input)
    }

    pub fn selection_id(&self) -> Option<&str> {
        self.rows.id(self.selected)
    }

    pub fn selected_row(&self) -> Option<std::borrow::Cow<'_, LauncherRow>> {
        self.rows.get(self.selected)
    }

    pub fn can_show_object_actions(&self, row: &LauncherRow, file_search: bool) -> bool {
        let Some(execution_context_id) = row.execution_context_id.as_deref() else {
            return false;
        };
        row.primary_action
            && (file_search
                || self.source.as_ref().is_some_and(|state| {
                    state.result_actions.iter().any(|candidate| {
                        candidate.execution_context_id.as_deref() == Some(execution_context_id)
                    })
                }))
    }

    pub fn file_search_progress(&self) -> Option<&FileSearchProgress> {
        self.source
            .as_ref()
            .and_then(|state| state.file_search.as_deref())
    }

    pub fn context_summary(&self) -> &[anywhere_protocol::ContextPresentation] {
        self.source
            .as_ref()
            .map(|state| state.context_summary.as_slice())
            .unwrap_or_default()
    }

    pub fn context_complete(&self) -> bool {
        self.source
            .as_ref()
            .is_some_and(|state| state.context_complete)
    }

    pub fn set_query(&mut self, query: String) {
        if self.query != query {
            self.shortcut_choices = None;
        }
        self.query = query;
        if self.source.is_none() {
            self.refresh_preview();
        }
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
        self.rebuild_rows();
    }

    pub fn select_scope(&mut self, scope: Option<String>) {
        self.shortcut_choices = None;
        self.selected_scope = scope;
        self.menu_path = None;
        self.selected = 0;
        self.rebuild_rows();
    }

    pub fn cycle_scope(&mut self) {
        self.cycle_scope_with_direction(1);
    }

    pub fn cycle_scope_previous(&mut self) {
        self.cycle_scope_with_direction(-1);
    }

    fn cycle_scope_with_direction(&mut self, direction: isize) {
        if self.scopes.is_empty() {
            return;
        }
        let next = match self
            .selected_scope
            .as_ref()
            .and_then(|id| self.scopes.iter().position(|scope| &scope.id == id))
        {
            None if direction < 0 => self.scopes.len() - 1,
            None => 0,
            Some(index) => {
                (index as isize + direction).rem_euclid(self.scopes.len() as isize) as usize
            }
        };
        self.select_scope(Some(self.scopes[next].id.clone()));
    }

    pub fn select_previous(&mut self) {
        if !self.rows.is_empty() {
            self.selected = if self.selected == 0 {
                self.rows.len() - 1
            } else {
                self.selected - 1
            };
        }
        self.skip_disabled(-1);
    }

    pub fn select_first(&mut self) {
        if !self.rows.is_empty() {
            self.selected = 0;
        }
        self.skip_disabled(1);
    }

    pub fn select_next(&mut self) {
        if !self.rows.is_empty() {
            self.selected = (self.selected + 1) % self.rows.len();
        }
        self.skip_disabled(1);
    }

    pub fn select_row(&mut self, index: usize) {
        if index < self.rows.len() {
            self.selected = index;
        }
    }

    pub(super) fn select_enabled_row_by_id(&mut self, id: &str) -> bool {
        let Some(index) = self
            .rows
            .position(id)
            .filter(|&index| self.rows.enabled(index))
        else {
            return false;
        };
        self.selected = index;
        true
    }

    pub fn open_selected_menu(&mut self) -> bool {
        let Some(path) = self
            .selected_row()
            .filter(|row| row.enabled && row.is_menu)
            .map(|row| row.menu_path.clone())
        else {
            return false;
        };
        let has_children = self.source.as_ref().is_none_or(|source| {
            source.candidates.iter().any(|candidate| {
                candidate.is_menu
                    && candidate.menu_path.len() > path.len()
                    && candidate
                        .menu_path
                        .iter()
                        .zip(&path)
                        .all(|(left, right)| left == right)
            })
        });
        if !has_children {
            return false;
        }
        self.menu_path = Some(path);
        self.selected = 0;
        self.rebuild_rows();
        true
    }

    pub fn back_menu(&mut self) -> bool {
        let Some(path) = self.menu_path.clone() else {
            return false;
        };
        let returning_title = path.last().cloned();
        self.menu_path = if path.is_empty() {
            None
        } else {
            Some(path[..path.len() - 1].to_vec())
        };
        self.selected = 0;
        self.rebuild_rows();
        if let Some(title) = returning_title {
            let expected_id = format!("menu:{}", title.to_ascii_lowercase());
            if let Some(index) = self
                .rows
                .projected()
                .iter()
                .position(|row| row.is_menu && (row.id == expected_id || row.title == title))
            {
                self.selected = index;
            }
        }
        true
    }

    pub fn menu_path(&self) -> Option<&[String]> {
        self.menu_path.as_deref()
    }

    pub fn show_object_actions(&mut self) {
        if self.object_actions_active {
            return;
        }
        self.object_action_parent = self.selection_id().map(str::to_owned);
        self.object_action_query.clear();
        self.object_actions_active = true;
        self.selected = 0;
        self.rebuild_rows();
    }

    pub fn hide_object_actions(&mut self) {
        if !self.object_actions_active {
            return;
        }
        let parent = self.object_action_parent.take();
        self.object_actions_active = false;
        self.object_action_query.clear();
        self.rebuild_rows();
        if let Some(index) = parent.as_deref().and_then(|id| self.rows.position(id)) {
            self.selected = index;
        }
    }

    pub fn set_object_action_query(&mut self, query: String) {
        if self.object_actions_active && self.object_action_query != query {
            self.object_action_query = query;
            self.selected = 0;
            self.rebuild_rows();
        }
    }

    pub fn object_action_query(&self) -> &str {
        &self.object_action_query
    }

    pub fn object_action_parent(&self) -> Option<&str> {
        self.object_action_parent.as_deref()
    }

    pub fn workspace(&self) -> LauncherWorkspace {
        LauncherWorkspace {
            query: self.query.clone(),
            selected_scope: self.selected_scope.clone(),
            selection_id: self.selection_id().map(str::to_owned),
            object_actions_active: self.object_actions_active,
            menu_path: self.menu_path.clone(),
            object_action_parent: self.object_action_parent.clone(),
        }
    }

    pub fn restore_workspace(&mut self, workspace: LauncherWorkspace) {
        self.query = workspace.query;
        self.selected_scope = workspace.selected_scope;
        self.object_actions_active = workspace.object_actions_active;
        self.menu_path = workspace.menu_path;
        self.object_action_parent = workspace.object_action_parent;
        self.rebuild_rows();
        if let Some(index) = workspace
            .selection_id
            .as_deref()
            .and_then(|id| self.rows.position(id))
        {
            self.selected = index;
        }
        self.skip_disabled(1);
    }

    pub(super) fn clear_rows_until_snapshot(&mut self) {
        self.rows.clear();
        self.selected = 0;
        self.rows_awaiting_snapshot = true;
    }

    pub fn apply(&mut self, state: LauncherState) {
        self.apply_shared(Arc::new(state));
    }

    pub fn apply_shared(&mut self, state: Arc<LauncherState>) -> LauncherApply {
        if self.source.as_ref().is_some_and(|current| {
            current.session_id != state.session_id || current.revision != state.revision
        }) {
            self.shortcut_choices = None;
        }
        let input_changed = self.query != state.input;
        let scopes_changed = self.scopes.len() != state.scopes.len()
            || self
                .scopes
                .iter()
                .zip(&state.scopes)
                .any(|(current, next)| {
                    current.id != next.id
                        || current.label != next.label
                        || current.is_current_app != next.is_current_app
                });
        let rows_changed = self.rows_awaiting_snapshot
            || self.source.as_ref().is_none_or(|current| {
                input_changed
                    || current.input.trim().is_empty() != state.input.trim().is_empty()
                    || (scopes_changed
                        && state.input.trim().is_empty()
                        && state.selected_scope.is_some())
                    || self.selected_scope != state.selected_scope
                    || !CandidateList::ptr_eq(&current.candidates, &state.candidates)
                    || current.file_search.is_some() != state.file_search.is_some()
                    || (!Arc::ptr_eq(&current.context_candidates, &state.context_candidates)
                        && current.context_candidates != state.context_candidates)
                    || (self.object_actions_active
                        && !Arc::ptr_eq(&current.result_actions, &state.result_actions)
                        && current.result_actions != state.result_actions)
                    || current.context_summary != state.context_summary
            });
        let can_extend_files = rows_changed
            && !self.rows_awaiting_snapshot
            && !self.object_actions_active
            && self.shortcut_choices.is_none()
            && self.menu_path.is_none()
            && !input_changed
            && !scopes_changed
            && self.selected_scope == state.selected_scope
            && !(state.input.trim().is_empty() && state.selected_scope.is_some())
            && self.source.as_ref().is_some_and(|current| {
                current.session_id == state.session_id
                    && current.revision == state.revision
                    && current.candidate_list_version == state.candidate_list_version
                    && current.file_search.is_some()
                    && state.file_search.is_some()
                    && current.input.trim().is_empty() == state.input.trim().is_empty()
                    && !CandidateList::ptr_eq(&current.candidates, &state.candidates)
                    && CandidateList::extends(&state.candidates, &current.candidates)
                    && Arc::ptr_eq(&current.context_candidates, &state.context_candidates)
                    && current.context_summary == state.context_summary
            });
        let previous_id = rows_changed
            .then(|| self.selection_id().map(str::to_owned))
            .flatten();
        self.loading = false;
        self.revision = state.revision;
        if input_changed {
            self.query.clone_from(&state.input);
        }
        self.selected_scope = state.selected_scope.clone();
        if scopes_changed {
            self.scopes = state
                .scopes
                .iter()
                .map(|scope| LauncherScope {
                    id: scope.id.clone(),
                    label: scope.label.clone(),
                    is_current_app: scope.is_current_app,
                })
                .collect();
        }
        self.diagnostics = state.diagnostics.clone();
        let extended = can_extend_files && self.rows.extend_files(&state.candidates, self.locale);
        self.source = Some(state);
        if rows_changed && !extended {
            self.rebuild_rows();
        }
        if !extended {
            if let Some(id) = previous_id.as_deref() {
                if self.selection_id() != Some(id) {
                    if let Some(index) = self.rows.position(id) {
                        self.selected = index;
                        self.skip_disabled(1);
                    }
                }
            }
        }
        LauncherApply {
            input_changed,
            rows_changed,
            scopes_changed,
        }
    }

    fn refresh_preview(&mut self) {
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        let rows = if let Some(source) = &self.source {
            if self.object_actions_active {
                let query = self.object_action_query.trim().to_lowercase();
                source
                    .result_actions
                    .iter()
                    .filter(|candidate| {
                        candidate.availability.is_visible()
                            && (query.is_empty() || candidate.title.to_lowercase().contains(&query))
                    })
                    .map(|candidate| {
                        LauncherRow::from_protocol(candidate, Some(source), self.locale)
                    })
                    .collect()
            } else if let Some(choices) = &self.shortcut_choices {
                project_rows(choices.iter(), source, self.locale, usize::MAX)
            } else if self.query.trim().is_empty() && self.menu_path.is_some() {
                menu_rows(
                    source,
                    self.selected_scope.as_deref(),
                    self.menu_path.as_deref().unwrap_or_default(),
                    self.locale,
                )
                .into()
            } else {
                snapshot_rows(source, self.selected_scope.as_deref(), self.locale)
            }
        } else {
            let query = self.query.trim().to_lowercase();
            self.preview_rows
                .iter()
                .filter(|row| {
                    query.is_empty()
                        || row.title.to_lowercase().contains(&query)
                        || row
                            .subtitle
                            .as_deref()
                            .is_some_and(|value| value.to_lowercase().contains(&query))
                })
                .take(if query.is_empty() {
                    MAX_HOME_ROWS
                } else {
                    MAX_QUERY_ROWS
                })
                .cloned()
                .collect()
        };
        self.rows_awaiting_snapshot = false;
        self.rows = rows;
        if self.selected >= self.rows.len() {
            self.selected = 0;
        }
        self.skip_disabled(1);
    }

    fn skip_disabled(&mut self, direction: i8) {
        for _ in 0..self.rows.len() {
            if self.rows.enabled(self.selected) {
                break;
            }
            self.selected = if direction < 0 {
                (self.selected + self.rows.len() - 1) % self.rows.len()
            } else {
                (self.selected + 1) % self.rows.len()
            };
        }
    }
}

fn snapshot_rows(
    state: &LauncherState,
    selected_scope: Option<&str>,
    locale: Locale,
) -> LauncherRows {
    let empty_query = state.input.trim().is_empty();
    let limit = if state.file_search.is_some() {
        usize::MAX
    } else if empty_query {
        MAX_HOME_ROWS
    } else {
        MAX_QUERY_ROWS
    };
    if let (true, Some(scope_id)) = (empty_query, selected_scope) {
        return project_rows(
            state.scoped_candidates(&Scope::Group(scope_id.to_owned())),
            state,
            locale,
            limit,
        );
    }
    if state.file_search.is_some() {
        if let Some(rows) = LauncherRows::files(&state.candidates, locale) {
            return rows;
        }
    }
    project_rows(
        state
            .candidates
            .iter()
            .filter(|candidate| candidate.availability.is_visible()),
        state,
        locale,
        limit,
    )
}

fn project_rows<'a>(
    candidates: impl IntoIterator<Item = &'a CandidatePresentation>,
    state: &LauncherState,
    locale: Locale,
    limit: usize,
) -> LauncherRows {
    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .take(limit)
        .filter(|candidate| seen.insert(candidate.id.as_str()))
        .map(|candidate| LauncherRow::from_protocol(candidate, Some(state), locale))
        .collect()
}

fn basic_row(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    icon: &str,
    shortcut: Option<SharedString>,
    enabled: bool,
    menu_path: Option<Vec<String>>,
) -> LauncherRow {
    LauncherRow {
        id: id.into(),
        title: title.into(),
        subtitle,
        subtitle_is_path: false,
        shortcut,
        icon: icon.to_owned(),
        kind: CandidateKind::Action,
        enabled,
        is_menu: menu_path.is_some(),
        menu_path: menu_path.unwrap_or_default(),
        command_id: None,
        file_kind: None,
        source_label: None,
        icon_identity: None,
        execution_context_id: None,
        primary_action: false,
    }
}

fn preview_rows(locale: Locale) -> Vec<LauncherRow> {
    struct Entry(
        &'static str,
        [&'static str; 2],
        [&'static str; 2],
        &'static str,
        Option<&'static str>,
        bool,
    );
    const ENTRIES: [Entry; 5] = [
        Entry(
            "open-finder",
            ["Open in Finder", "在 Finder 中打开"],
            ["Selected folder", "所选文件夹"],
            "folder",
            Some("⌘↩"),
            true,
        ),
        Entry(
            "git-status",
            ["Git Status", "Git 状态"],
            ["Anywhere repository", "Anywhere 仓库"],
            "git",
            None,
            true,
        ),
        Entry(
            "file-search",
            ["File Search", "文件搜索"],
            ["Search files and folders", "搜索文件和文件夹"],
            "search",
            None,
            true,
        ),
        Entry(
            "current-menu",
            ["Browse Menus…", "浏览菜单…"],
            ["Current App", "当前应用"],
            "menu",
            None,
            true,
        ),
        Entry(
            "clipboard",
            ["Clipboard History", "剪贴板历史"],
            ["Unavailable until recorded", "开始记录后可用"],
            "clipboard",
            None,
            false,
        ),
    ];
    let lang = usize::from(locale == Locale::Zh);
    ENTRIES
        .into_iter()
        .map(|entry| {
            basic_row(
                entry.0,
                entry.1[lang],
                Some(SharedString::from(entry.2[lang])),
                entry.3,
                entry.4.map(SharedString::from),
                entry.5,
                None,
            )
        })
        .collect()
}

fn menu_rows(
    state: &LauncherState,
    selected_scope: Option<&str>,
    path: &[String],
    locale: Locale,
) -> Vec<LauncherRow> {
    let candidates: Vec<&CandidatePresentation> = match selected_scope {
        Some(id) => state.scoped_candidates(&Scope::Group(id.to_owned())),
        None => state
            .candidates
            .iter()
            .filter(|candidate| candidate.availability.is_visible())
            .collect(),
    };
    let mut folders = std::collections::BTreeMap::<String, Vec<String>>::new();
    let mut actions = Vec::new();
    for candidate in candidates {
        if !candidate.is_menu
            || candidate.menu_path.len() < path.len()
            || !candidate
                .menu_path
                .iter()
                .zip(path)
                .all(|(left, right)| left == right)
        {
            continue;
        }
        if candidate.menu_path.len() > path.len() {
            let next = candidate.menu_path[path.len()].clone();
            let mut next_path = path.to_vec();
            next_path.push(next.clone());
            folders.entry(next).or_insert(next_path);
        } else {
            actions.push(candidate);
        }
    }
    folders
        .into_iter()
        .map(|(title, menu_path)| {
            basic_row(
                format!("menu:{}", title.to_ascii_lowercase()),
                title,
                None,
                "menu",
                None,
                true,
                Some(menu_path),
            )
        })
        .chain(
            actions
                .into_iter()
                .map(|candidate| LauncherRow::from_protocol(candidate, Some(state), locale)),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anywhere_protocol::{
        Availability, CandidatePresentation, ContextPresentation, ContextSource, GroupId,
        IconDescriptor, LauncherState, ScopeEntry,
    };

    fn candidate(id: &str, title: &str, enabled: bool) -> CandidatePresentation {
        CandidatePresentation {
            id: id.into(),
            kind: CandidateKind::Action,
            is_menu: false,
            file_kind: None,
            title: title.into(),
            localized_titles: Default::default(),
            subtitle: None,
            shortcut: None,
            icon: IconDescriptor {
                key: "action".into(),
            },
            score: 1.0,
            group_id: "tools".into(),
            availability: if enabled {
                Availability::enabled()
            } else {
                Availability::disabled("offline")
            },
            command_id: Some(id.into()),
            bundle_id: None,
            owning_app: None,
            menu_path: Vec::new(),
            context_keys: Vec::new(),
            execution_context_id: None,
            execution_target_label: None,
            primary_action: false,
            section_label: None,
        }
    }

    #[test]
    fn tool_lists_and_nested_actions_retain_every_row() {
        let candidates = Arc::new(
            (0..23)
                .map(|index| candidate(&format!("row:{index}"), "Action", true))
                .collect::<Vec<_>>(),
        );
        let mut state = LauncherState {
            input: "query".into(),
            candidates: candidates.clone().into(),
            ..Default::default()
        };
        assert_eq!(
            snapshot_rows(&state, None, Locale::En).len(),
            MAX_QUERY_ROWS
        );
        state.file_search = Some(Default::default());
        assert_eq!(snapshot_rows(&state, None, Locale::En).len(), 23);
        state.result_actions = candidates.clone();
        let mut model = LauncherModel::preview(Locale::En);
        model.apply(state);
        model.show_object_actions();
        assert_eq!(model.rows.len(), 23);
        let menu_candidates: Vec<_> = candidates
            .iter()
            .cloned()
            .map(|mut candidate| {
                candidate.is_menu = true;
                candidate
            })
            .collect();
        let menus = LauncherState {
            candidates: menu_candidates.into(),
            ..Default::default()
        };
        assert_eq!(menu_rows(&menus, None, &[], Locale::En).len(), 23);
    }

    #[test]
    fn authority_rows_are_scoped_and_preserve_selection_by_stable_id() {
        let one = candidate("action:1", "One", true);
        let mut two = candidate("action:2", "Two", true);
        two.group_id = "files".into();
        let mut model = LauncherModel::preview(Locale::En);
        model.apply(LauncherState {
            candidates: vec![one.clone(), two.clone()].into(),
            context_candidates: vec![one, two].into(),
            scopes: vec![ScopeEntry {
                id: "files".into(),
                label: "Files".into(),
                is_current_app: false,
            }],
            ..Default::default()
        });
        model.select_row(1);
        assert_eq!(model.selection_id(), Some("action:2"));
        model.select_scope(Some("files".into()));
        assert_eq!(model.rows.len(), 1);
        assert_eq!(model.selection_id(), Some("action:2"));
    }

    #[test]
    fn a_scoped_query_uses_the_filtered_candidates_instead_of_full_scope_offers() {
        let offers = (0..4)
            .map(|index| candidate(&format!("offer:{index}"), "Full scope offer", true))
            .collect::<Vec<_>>();
        let matches = ["open-finder", "open-terminal"]
            .into_iter()
            .map(|id| candidate(id, "Filtered query result", true))
            .collect::<Vec<_>>();
        let state = LauncherState {
            input: "open".into(),
            candidates: matches.into(),
            context_candidates: offers.into(),
            scopes: vec![ScopeEntry {
                id: "current-app".into(),
                label: "Current App".into(),
                is_current_app: true,
            }],
            selected_scope: Some("current-app".into()),
            ..Default::default()
        };
        let mut model = LauncherModel::preview(Locale::En);
        model.apply(state.clone());
        assert_eq!(model.rows.len(), 2);
        assert_eq!(model.selection_id(), Some("open-finder"));

        model.apply(LauncherState {
            input: String::new(),
            ..state
        });
        assert_eq!(model.rows.len(), 4);
        assert_eq!(model.selection_id(), Some("offer:0"));
    }

    #[test]
    fn metadata_only_updates_reuse_the_existing_rows() {
        let candidates = CandidateList::from(vec![candidate("action:1", "One", true)]);
        let mut model = LauncherModel::preview(Locale::En);
        let initial = model.apply_shared(Arc::new(LauncherState {
            candidates: candidates.clone(),
            input: "one".into(),
            ..Default::default()
        }));
        assert!(initial.rows_changed);
        let row_id = model.rows.get(0).unwrap().id.clone();
        let update = model.apply_shared(Arc::new(LauncherState {
            candidates,
            input: "one".into(),
            snapshot_seq: 1,
            diagnostics: vec!["late metadata".into()],
            ..Default::default()
        }));
        assert!(!update.rows_changed);
        assert!(!update.input_changed);
        assert_eq!(model.rows.get(0).unwrap().id, row_id);
        assert_eq!(model.diagnostics, vec!["late metadata"]);
    }

    #[test]
    fn cleared_scope_rows_reappear_when_the_authoritative_candidates_are_shared() {
        let state = Arc::new(LauncherState {
            input: "one".into(),
            candidates: vec![candidate("action:1", "One", true)].into(),
            ..Default::default()
        });
        let mut model = LauncherModel::empty(Locale::En);
        model.apply_shared(state.clone());
        model.clear_rows_until_snapshot();
        assert!(model.rows.is_empty());
        assert!(model.apply_shared(state.clone()).rows_changed);
        assert_eq!(model.selection_id(), Some("action:1"));
        assert!(!model.apply_shared(state).rows_changed);
    }

    #[test]
    fn preview_search_is_case_insensitive_and_never_leaves_disabled_selected() {
        let mut model = LauncherModel::preview(Locale::En);
        model.set_query("clipboard".into());
        assert_eq!(model.rows.len(), 1);
        assert_eq!(model.selected, 0);
        assert!(model.selected_row().is_some_and(|row| !row.enabled));
    }

    #[test]
    fn file_results_project_on_demand_and_restore_only_selectable_targets() {
        let mut a = candidate("a", "English", true);
        a.kind = CandidateKind::File;
        a.localized_titles.insert("zh".into(), "中文".into());
        let mut hidden = a.clone();
        hidden.availability = Availability::hidden();
        let mut b = candidate("b", "Second", false);
        b.kind = CandidateKind::File;
        let mut c = candidate("c", "Third", true);
        c.kind = CandidateKind::File;
        let state = LauncherState {
            candidates: vec![hidden, a.clone(), a.clone(), b.clone(), c.clone()].into(),
            input: "query".into(),
            file_search: Some(Default::default()),
            ..Default::default()
        };
        let mut model = LauncherModel::empty(Locale::En);
        model.apply(state.clone());
        assert!(model.rows.projected().is_empty());
        assert_eq!(model.rows.len(), 3);
        model.set_locale(Locale::Zh);
        assert_eq!(model.selected_row().unwrap().title, "中文");
        model.select_next();
        assert_eq!(model.selection_id(), Some("c"));
        c.availability = Availability::disabled("moved");
        model.apply(LauncherState {
            candidates: vec![b, c, a].into(),
            ..state
        });
        assert_eq!(model.selection_id(), Some("a"));
        assert_eq!(model.selected, 2);
        assert!(model.rows.get(3).is_none());
    }

    #[test]
    fn reused_candidates_respect_query_mode_and_changed_scope_membership() {
        let offers: Arc<Vec<_>> = Arc::new(
            (0..10)
                .map(|i| candidate(&i.to_string(), "Action", true))
                .collect(),
        );
        let mut state = LauncherState {
            candidates: offers.clone().into(),
            context_candidates: offers,
            selected_scope: Some("current".into()),
            scopes: vec![ScopeEntry {
                id: "current".into(),
                label: "Editor".into(),
                is_current_app: true,
            }],
            ..Default::default()
        };
        let mut model = LauncherModel::empty(Locale::En);
        model.apply(state.clone());
        assert_eq!(model.rows.len(), MAX_HOME_ROWS);
        model.set_query("query".into());
        state.input = "query".into();
        model.apply(state.clone());
        assert_eq!(model.rows.len(), MAX_QUERY_ROWS);
        state.input.clear();
        model.apply(state.clone());
        state.scopes[0].is_current_app = false;
        model.apply(state);
        assert!(model.rows.is_empty());
    }

    #[test]
    fn previous_selection_skips_a_trailing_disabled_row_backward() {
        let mut model = LauncherModel::preview(Locale::En);
        model.select_previous();
        assert_eq!(model.selection_id(), Some("current-menu"));
    }

    #[test]
    fn scope_cycle_wraps_across_visible_scopes_without_an_unfiltered_stop() {
        let mut model = LauncherModel::preview(Locale::En);
        model.scopes = vec![
            LauncherScope {
                id: GroupId::from("current"),
                label: "Current App".into(),
                is_current_app: true,
            },
            LauncherScope {
                id: GroupId::from("tools"),
                label: "Tools".into(),
                is_current_app: false,
            },
            LauncherScope {
                id: GroupId::from("files"),
                label: "Files".into(),
                is_current_app: false,
            },
        ];
        model.cycle_scope();
        assert_eq!(model.selected_scope.as_deref(), Some("current"));
        model.cycle_scope();
        assert_eq!(model.selected_scope.as_deref(), Some("tools"));
        model.cycle_scope();
        assert_eq!(model.selected_scope.as_deref(), Some("files"));
        model.cycle_scope();
        assert_eq!(model.selected_scope.as_deref(), Some("current"));
        model.cycle_scope_previous();
        assert_eq!(model.selected_scope.as_deref(), Some("files"));
    }

    #[test]
    fn scope_cycle_without_a_selection_starts_at_the_visible_edge() {
        let mut model = LauncherModel::preview(Locale::En);
        model.scopes = vec![
            LauncherScope {
                id: GroupId::from("first"),
                label: "First".into(),
                is_current_app: false,
            },
            LauncherScope {
                id: GroupId::from("last"),
                label: "Last".into(),
                is_current_app: false,
            },
        ];
        model.cycle_scope();
        assert_eq!(model.selected_scope.as_deref(), Some("first"));
        model.select_scope(None);
        model.cycle_scope_previous();
        assert_eq!(model.selected_scope.as_deref(), Some("last"));
    }

    #[test]
    fn source_labels_follow_the_candidate_row_contract() {
        let mut contextual = candidate("context-action", "Summarize", true);
        contextual.execution_context_id = Some("selected-text".into());
        contextual.context_keys = vec!["selected-text".into()];
        let state = LauncherState {
            candidates: vec![contextual].into(),
            context_summary: vec![ContextPresentation {
                id: "selected-text".into(),
                type_id: "core.text".into(),
                label: "Selected text".into(),
                detail: "A paragraph".into(),
                source: ContextSource::SelectedText,
                key: "selected-text".into(),
                root_key: "selected-text".into(),
                icon_key: "text".into(),
                capabilities: Vec::new(),
                candidate_ids: vec!["context-action".into()],
                primary_candidate_id: Some("context-action".into()),
            }],
            ..Default::default()
        };
        let mut model = LauncherModel::preview(Locale::En);
        model.apply(state);
        assert_eq!(
            model.rows.get(0).unwrap().source_label.as_deref(),
            Some("Selected text")
        );

        let mut menu = candidate("menu-action", "Layout", true);
        menu.is_menu = true;
        menu.section_label = Some("Editor".into());
        let mut model = LauncherModel::preview(Locale::En);
        model.apply(LauncherState {
            candidates: vec![menu].into(),
            ..Default::default()
        });
        assert_eq!(
            model.rows.get(0).unwrap().source_label.as_deref(),
            Some("Editor")
        );

        let mut file = candidate("file", "report.pdf", true);
        file.kind = CandidateKind::File;
        file.file_kind = Some(FileObjectKind::File);
        let mut model = LauncherModel::preview(Locale::En);
        model.apply(LauncherState {
            candidates: vec![file].into(),
            ..Default::default()
        });
        assert_eq!(
            model.rows.get(0).unwrap().source_label.as_deref(),
            Some("Files")
        );
    }

    #[test]
    fn copy_path_rows_use_the_bound_folder_instead_of_the_first_matching_root() {
        let folder = |id: &str, path: &str, source| ContextPresentation {
            id: id.into(),
            type_id: DIRECTORY.into(),
            label: "Directory".into(),
            detail: path.into(),
            source,
            key: id.into(),
            root_key: id.into(),
            icon_key: "folder".into(),
            capabilities: Vec::new(),
            candidate_ids: Vec::new(),
            primary_candidate_id: None,
        };
        let current = folder(
            "current",
            "/fixture/Reports",
            ContextSource::ApplicationContext,
        );
        let selected = folder(
            "selected",
            "/fixture/Reports/Reports",
            ContextSource::FinderSelection,
        );
        let offer = |target: &ContextPresentation| {
            let mut offer = candidate(&target.id, "Copy Path", true);
            offer.context_keys = vec![current.key.clone(), selected.key.clone()];
            offer.execution_context_id = Some(target.id.clone());
            offer.execution_target_label = Some(target.detail.clone());
            offer.subtitle = Some(target.detail.clone());
            offer
        };
        let state = LauncherState {
            candidates: vec![offer(&selected), offer(&current)].into(),
            context_summary: vec![current, selected],
            ..Default::default()
        };
        let mut model = LauncherModel::empty(Locale::Zh);
        model.apply(state);

        let selected = model.rows.get(0).unwrap();
        assert_eq!(selected.source_label.as_deref(), Some("所选目录"));
        assert_eq!(
            selected.subtitle.as_deref(),
            Some("/fixture/Reports/Reports")
        );
        assert!(selected.subtitle_is_path);
        let current = model.rows.get(1).unwrap();
        assert_eq!(current.source_label.as_deref(), Some("当前目录"));
        assert_eq!(current.subtitle.as_deref(), Some("/fixture/Reports"));
        assert!(current.subtitle_is_path);
    }

    #[test]
    fn object_actions_require_the_original_primary_target_and_matching_actions() {
        let mut application = candidate("app", "Application", true);
        application.kind = CandidateKind::Application;
        application.command_id = None;
        let mut model = LauncherModel::preview(Locale::En);
        model.apply(LauncherState {
            candidates: vec![application].into(),
            ..Default::default()
        });
        assert!(!model.can_show_object_actions(&model.rows.get(0).unwrap(), false));

        let mut target = candidate("action", "Website", true);
        target.primary_action = true;
        target.execution_context_id = Some("context:url".into());
        let mut object_action = candidate("open-url", "Open URL", true);
        object_action.execution_context_id = Some("context:url".into());
        model.apply(LauncherState {
            candidates: vec![target].into(),
            result_actions: vec![object_action].into(),
            ..Default::default()
        });
        assert!(model.can_show_object_actions(&model.rows.get(0).unwrap(), false));

        let mut file = candidate("file", "Report", true);
        file.kind = CandidateKind::File;
        file.primary_action = true;
        file.execution_context_id = Some("context:file".into());
        model.apply(LauncherState {
            candidates: vec![file].into(),
            ..Default::default()
        });
        assert!(model.can_show_object_actions(&model.rows.get(0).unwrap(), true));
    }

    #[test]
    fn late_home_search_file_hits_never_steal_selected_row() {
        let mut web_fallback = candidate("action:web:notes", "Search Web for \"notes\"", true);
        web_fallback.score = 450.0;
        let mut app_match = candidate("app:notes", "Notes", true);
        app_match.kind = CandidateKind::Application;
        app_match.command_id = None;
        app_match.score = 4150.0;

        let mut model = LauncherModel::empty(Locale::En);
        model.set_query("notes".into());
        model.apply(LauncherState {
            session_id: 1,
            revision: 1,
            snapshot_seq: 1,
            input: "notes".into(),
            candidates: vec![app_match.clone(), web_fallback.clone()].into(),
            ..Default::default()
        });
        model.select_next();
        assert_eq!(model.selection_id(), Some("action:web:notes"));

        // Late fast-index Home Search file hit outscores the web fallback (860 vs 450)
        // while staying below the matched app (4150). Selection must remain pinned on the user's choice.
        let mut late_file = candidate("file:notes.md", "notes.md", true);
        late_file.kind = CandidateKind::File;
        late_file.command_id = Some("core.file.open".into());
        late_file.score = 860.0;
        model.apply(LauncherState {
            session_id: 1,
            revision: 1,
            snapshot_seq: 2,
            input: "notes".into(),
            candidates: vec![app_match, late_file, web_fallback].into(),
            ..Default::default()
        });
        assert_eq!(model.rows.len(), 3);
        assert_eq!(model.selection_id(), Some("action:web:notes"));
        assert_eq!(model.selected, 2);
    }

    #[test]
    fn incremental_file_page_extension_preserves_selection_and_indexes_new_page() {
        let mut first = candidate("file:0", "alpha.txt", true);
        first.kind = CandidateKind::File;
        let mut second = candidate("file:1", "beta.txt", true);
        second.kind = CandidateKind::File;
        let mut third = candidate("file:2", "gamma.txt", true);
        third.kind = CandidateKind::File;
        let mut hidden = candidate("file:hidden", "hidden.txt", false);
        hidden.kind = CandidateKind::File;
        hidden.availability = Availability::hidden();

        let mut list = CandidateList::from(vec![first, second]);
        let mut model = LauncherModel::empty(Locale::En);
        model.apply_shared(Arc::new(LauncherState {
            session_id: 1,
            revision: 1,
            snapshot_seq: 1,
            candidate_list_version: 1,
            input: "a".into(),
            file_search: Some(Default::default()),
            candidates: list.clone(),
            ..Default::default()
        }));
        model.select_next();
        assert_eq!(model.selection_id(), Some("file:1"));
        assert_eq!(model.rows.len(), 2);

        list.append_page(vec![hidden, third]);
        let applied = model.apply_shared(Arc::new(LauncherState {
            session_id: 1,
            revision: 1,
            snapshot_seq: 2,
            candidate_list_version: 1,
            input: "a".into(),
            file_search: Some(Default::default()),
            candidates: list,
            ..Default::default()
        }));
        assert!(applied.rows_changed);
        assert_eq!(model.rows.len(), 3);
        assert_eq!(model.selection_id(), Some("file:1"));
        assert_eq!(model.rows.id(2), Some("file:2"));
        assert_eq!(model.rows.get(2).unwrap().title, "gamma.txt");
    }
}
