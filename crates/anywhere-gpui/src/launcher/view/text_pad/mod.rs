use super::*;

pub const MAX_TEXT_PAD_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TextPadDraft {
    pub id: u64,
    pub dirty: bool,
    pub has_non_whitespace: bool,
    pub truncated: bool,
    pub chars: usize,
    pub lines: usize,
    pub bytes: usize,
}

impl TextPadDraft {
    fn new(id: u64) -> Self {
        Self {
            id,
            ..Default::default()
        }
    }

    fn update_stats(&mut self, text: &str) {
        self.bytes = text.len();
        self.chars = text.chars().count();
        self.lines = if text.is_empty() {
            0
        } else {
            text.split('\n').count()
        };
        self.dirty = !text.is_empty();
        self.has_non_whitespace = !text.trim().is_empty();
    }

    fn clear(&mut self) {
        self.dirty = false;
        self.has_non_whitespace = false;
        self.truncated = false;
        self.chars = 0;
        self.lines = 0;
        self.bytes = 0;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct TextPadLeavePending {
    pub(super) target_id: u64,
    pub(super) pending_count: usize,
    pub(super) intent: TextPadLeaveIntent,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextPadModel {
    pub drafts: Vec<TextPadDraft>,
    pub active: usize,
    pub next_id: u64,
    pub generation: u64,
    pub dirty: bool,
    pub has_unsaved_draft: bool,
    pub confirm_discard: bool,
    pub confirm_close_tab: Option<u64>,
    pub(super) pending_leave: Option<TextPadLeavePending>,
    pub truncated: bool,
    pub chars: usize,
    pub lines: usize,
    pub bytes: usize,
}

impl Default for TextPadModel {
    fn default() -> Self {
        Self {
            drafts: vec![TextPadDraft::new(1)],
            active: 0,
            next_id: 2,
            generation: 0,
            dirty: false,
            has_unsaved_draft: false,
            confirm_discard: false,
            confirm_close_tab: None,
            pending_leave: None,
            truncated: false,
            chars: 0,
            lines: 0,
            bytes: 0,
        }
    }
}

impl TextPadModel {
    fn sync_summary(&mut self) {
        if self.drafts.is_empty() {
            let id = self.next_id.max(1);
            self.next_id = id + 1;
            self.drafts.push(TextPadDraft::new(id));
            self.active = 0;
        }
        if self.active >= self.drafts.len() {
            self.active = self.drafts.len() - 1;
        }
        self.dirty = self.drafts.iter().any(|draft| draft.dirty);
        self.has_unsaved_draft = self.drafts.iter().any(|draft| draft.has_non_whitespace);
        let active = &self.drafts[self.active];
        self.truncated = active.truncated;
        self.chars = active.chars;
        self.lines = active.lines;
        self.bytes = active.bytes;
    }

    pub fn active_draft_id(&self) -> u64 {
        self.drafts.get(self.active).map_or(1, |draft| draft.id)
    }

    pub fn set_draft_stats(&mut self, id: u64, truncated: bool, text: &str) {
        if let Some(draft) = self.drafts.iter_mut().find(|draft| draft.id == id) {
            draft.truncated = truncated;
            draft.update_stats(text);
        }
        self.sync_summary();
    }

    pub fn clear_active(&mut self) {
        if let Some(draft) = self.drafts.get_mut(self.active) {
            draft.clear();
        }
        self.confirm_discard = false;
        self.confirm_close_tab = None;
        self.pending_leave = None;
        self.sync_summary();
    }

    pub fn clear_draft_by_id(&mut self, id: u64) {
        if let Some(draft) = self.drafts.iter_mut().find(|draft| draft.id == id) {
            draft.clear();
        }
        self.sync_summary();
    }

    pub fn add_draft(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.generation = self.generation.wrapping_add(1);
        self.drafts.push(TextPadDraft::new(id));
        self.active = self.drafts.len() - 1;
        self.confirm_discard = false;
        self.confirm_close_tab = None;
        self.pending_leave = None;
        self.sync_summary();
        id
    }

    pub fn select_draft(&mut self, id: u64) -> bool {
        let Some(index) = self.drafts.iter().position(|draft| draft.id == id) else {
            return false;
        };
        self.active = index;
        self.sync_summary();
        true
    }

    pub fn remove_draft(&mut self, id: u64) -> bool {
        if self.drafts.len() <= 1 {
            return false;
        }
        let Some(index) = self.drafts.iter().position(|draft| draft.id == id) else {
            return false;
        };
        self.generation = self.generation.wrapping_add(1);
        self.drafts.remove(index);
        if self.active >= self.drafts.len() {
            self.active = self.drafts.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
        self.confirm_close_tab = None;
        self.sync_summary();
        true
    }

    pub fn clear(&mut self) {
        let next_gen = self.generation.wrapping_add(1);
        *self = Self {
            generation: next_gen,
            ..Self::default()
        };
    }
}

pub(super) struct TextPadModalFocus {
    pub(super) cancel: FocusHandle,
    pub(super) copy: FocusHandle,
    pub(super) discard: FocusHandle,
}

impl TextPadModalFocus {
    fn new(cx: &mut Context<LauncherView>) -> Self {
        Self {
            cancel: cx.focus_handle(),
            copy: cx.focus_handle(),
            discard: cx.focus_handle(),
        }
    }
}

struct TextPadTabEditor {
    id: u64,
    editor: Entity<TextareaState>,
    _subscription: Subscription,
    suppress_change: std::rc::Rc<std::cell::Cell<bool>>,
    last_valid_bytes: std::rc::Rc<std::cell::Cell<usize>>,
}

pub(super) struct TextPadPage {
    pub(super) model: TextPadModel,
    enabled: bool,
    locale: Locale,
    editors: Vec<TextPadTabEditor>,
    pub(super) tabs_focus: Option<FocusHandle>,
    pub(super) tab_scroll: ScrollHandle,
    pub(super) modal_focus: Option<TextPadModalFocus>,
    modal_return_focus: Option<FocusHandle>,
    pub(super) over_limit_notice_pending: std::rc::Rc<std::cell::Cell<bool>>,
}

impl Default for TextPadPage {
    fn default() -> Self {
        Self {
            model: TextPadModel::default(),
            enabled: false,
            locale: Locale::En,
            editors: Vec::new(),
            tabs_focus: None,
            tab_scroll: ScrollHandle::new(),
            modal_focus: None,
            modal_return_focus: None,
            over_limit_notice_pending: std::rc::Rc::new(std::cell::Cell::new(false)),
        }
    }
}

pub(super) fn would_exceed_text_pad_limit(
    old_bytes: usize,
    selected_bytes: usize,
    inserted_bytes: usize,
) -> bool {
    let Some(next) = old_bytes
        .checked_sub(selected_bytes)
        .and_then(|base| base.checked_add(inserted_bytes))
    else {
        return true;
    };
    next > MAX_TEXT_PAD_BYTES
}

pub(super) fn editor_would_exceed_limit(state: &TextareaState, inserted_bytes: usize) -> bool {
    let value = state.value();
    let old_bytes = value.len();
    let sel = state.selected_range();
    let start = sel.start.min(sel.end).min(old_bytes);
    let end = sel.end.max(sel.start).min(old_bytes);
    let selected_bytes = value.as_ref().get(start..end).map_or(0, str::len);
    would_exceed_text_pad_limit(old_bytes, selected_bytes, inserted_bytes)
}

impl TextPadPage {
    fn build_tab_editor(
        id: u64,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> TextPadTabEditor {
        let editor = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(l10n::text_pad_placeholder(locale))
        });
        let suppress_change = std::rc::Rc::new(std::cell::Cell::new(false));
        let suppress_flag = suppress_change.clone();
        let last_valid_bytes = std::rc::Rc::new(std::cell::Cell::new(0));
        let valid_bytes_flag = last_valid_bytes.clone();
        let subscription = cx.subscribe(
            &editor,
            move |this: &mut LauncherView, editor, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) || suppress_flag.get() {
                    return;
                }
                if this.screen != Screen::TextPad || !this.text_pad.editor_matches(id, &editor) {
                    return;
                }
                let value = editor.read(cx).value().clone();
                if value.len() > MAX_TEXT_PAD_BYTES {
                    let generation = this.text_pad.model.generation;
                    let editor_for_undo = editor.clone();
                    let handle = this.window_handle;
                    let previous_bytes = valid_bytes_flag.get();
                    if let Some(draft) = this.text_pad.model.drafts.iter_mut().find(|d| d.id == id)
                    {
                        draft.truncated = true;
                        draft.bytes = previous_bytes;
                    }
                    this.text_pad.model.sync_summary();
                    this.notify_text_pad_limit_exceeded(cx);
                    let weak = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            let still_valid = weak.upgrade().is_some_and(|view| {
                                let guard = view.read(cx);
                                guard.screen == Screen::TextPad
                                    && guard.text_pad.model.generation == generation
                                    && guard.text_pad.editor_matches(id, &editor_for_undo)
                            });
                            if !still_valid {
                                return;
                            }
                            editor_for_undo.update(cx, |state, cx| state.focus(window, cx));
                            window.dispatch_action(Box::new(gpui_kit::component::input::Undo), cx);
                        });
                    });
                } else {
                    valid_bytes_flag.set(value.len());
                    this.text_pad
                        .model
                        .set_draft_stats(id, false, value.as_ref());
                }
                cx.notify();
            },
        );
        TextPadTabEditor {
            id,
            editor,
            _subscription: subscription,
            suppress_change,
            last_valid_bytes,
        }
    }

    pub(super) fn new(
        kind: ViewKind,
        locale: Locale,
        _window: &mut Window,
        _cx: &mut Context<LauncherView>,
    ) -> Self {
        Self {
            model: TextPadModel::default(),
            enabled: matches!(kind, ViewKind::Main | ViewKind::ToolWindow),
            locale,
            editors: Vec::new(),
            tabs_focus: None,
            tab_scroll: ScrollHandle::new(),
            modal_focus: None,
            modal_return_focus: None,
            over_limit_notice_pending: std::rc::Rc::new(std::cell::Cell::new(false)),
        }
    }

    #[cfg(test)]
    pub(super) fn allocated_editor_count(&self) -> usize {
        self.editors.len()
    }

    pub(super) fn ensure_tabs_focus(&mut self, cx: &mut Context<LauncherView>) -> FocusHandle {
        self.tabs_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone()
    }

    pub(super) fn has_tabs_focus(&self, window: &Window) -> bool {
        self.tabs_focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window))
    }

    pub(super) fn focus_tabs(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        let handle = self.ensure_tabs_focus(cx);
        handle.focus(window, cx);
    }

    pub(super) fn ensure_modal_focus(
        &mut self,
        cx: &mut Context<LauncherView>,
    ) -> &TextPadModalFocus {
        self.modal_focus
            .get_or_insert_with(|| TextPadModalFocus::new(cx))
    }

    fn editor_matches(&self, id: u64, target: &Entity<TextareaState>) -> bool {
        self.editors
            .iter()
            .any(|entry| entry.id == id && entry.editor.entity_id() == target.entity_id())
    }

    fn ensure_editor_for_id(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Option<&Entity<TextareaState>> {
        if !self.enabled {
            return None;
        }
        self.editors
            .retain(|entry| self.model.drafts.iter().any(|draft| draft.id == entry.id));
        if !self.editors.iter().any(|entry| entry.id == id)
            && self.model.drafts.iter().any(|draft| draft.id == id)
        {
            self.editors
                .push(Self::build_tab_editor(id, self.locale, window, cx));
        }
        self.editors
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| &entry.editor)
    }

    pub(super) fn ensure_active_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Option<&Entity<TextareaState>> {
        let id = self.model.active_draft_id();
        self.ensure_editor_for_id(id, window, cx)
    }

    pub(super) fn active_draft_id(&self) -> u64 {
        self.model.active_draft_id()
    }

    pub(super) fn has_pending_modal(&self) -> bool {
        self.model.confirm_discard || self.model.confirm_close_tab.is_some()
    }

    pub(super) fn refresh_placeholders(
        &mut self,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        self.locale = locale;
        let placeholder = l10n::text_pad_placeholder(locale);
        for entry in &self.editors {
            entry.editor.update(cx, |state, cx| {
                state.set_placeholder(placeholder.clone(), window, cx);
            });
        }
    }

    pub(super) fn editor(&self) -> Option<&Entity<TextareaState>> {
        let active_id = self.model.active_draft_id();
        self.editors
            .iter()
            .find(|entry| entry.id == active_id)
            .map(|entry| &entry.editor)
    }

    pub(super) fn has_focus(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.editor()
            .is_some_and(|editor| editor.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(super) fn focus_editor(&self, window: &mut Window, cx: &mut Context<LauncherView>) {
        if let Some(editor) = self.editor() {
            editor.update(cx, |state, cx| state.focus(window, cx));
        }
    }

    pub(super) fn draft_text(&self, id: u64, cx: &gpui_kit::App) -> String {
        self.editors
            .iter()
            .find(|entry| entry.id == id)
            .map_or_else(String::new, |entry| {
                entry.editor.read(cx).value().to_string()
            })
    }

    pub(super) fn text(&self, cx: &gpui_kit::App) -> String {
        self.draft_text(self.model.active_draft_id(), cx)
    }

    pub(super) fn dirty_non_whitespace_ids(&self, cx: &gpui_kit::App) -> Vec<u64> {
        self.model
            .drafts
            .iter()
            .filter(|draft| draft.dirty && !self.draft_text(draft.id, cx).trim().is_empty())
            .map(|draft| draft.id)
            .collect()
    }

    pub(super) fn has_non_whitespace_draft(&self, cx: &gpui_kit::App) -> bool {
        !self.dirty_non_whitespace_ids(cx).is_empty()
    }

    pub(super) fn set_text(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> bool {
        if text.len() > MAX_TEXT_PAD_BYTES {
            return false;
        }
        let active_id = self.model.active_draft_id();
        self.ensure_editor_for_id(active_id, window, cx);
        self.model.confirm_discard = false;
        self.model.confirm_close_tab = None;
        self.model.pending_leave = None;
        self.model.set_draft_stats(active_id, false, text);
        if let Some(entry) = self.editors.iter().find(|entry| entry.id == active_id) {
            entry.last_valid_bytes.set(text.len());
            entry.suppress_change.set(true);
            set_textarea_value(&entry.editor, text.to_owned(), window, cx);
            entry.suppress_change.set(false);
        }
        true
    }

    pub(super) fn replace_active_undoable(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> bool {
        if text.len() > MAX_TEXT_PAD_BYTES {
            return false;
        }
        let active_id = self.model.active_draft_id();
        self.ensure_editor_for_id(active_id, window, cx);
        let owned = SharedString::from(text.to_owned());
        if let Some(entry) = self.editors.iter().find(|entry| entry.id == active_id) {
            entry.last_valid_bytes.set(text.len());
            entry
                .editor
                .update(cx, |state, cx| state.replace_all(owned, window, cx));
        }
        self.model.set_draft_stats(active_id, false, text);
        true
    }

    pub(super) fn clear_draft(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        let active_id = self.model.active_draft_id();
        self.model.clear_active();
        if let Some(entry) = self.editors.iter().find(|entry| entry.id == active_id) {
            entry.last_valid_bytes.set(0);
            entry
                .editor
                .update(cx, |state, cx| state.replace_all("", window, cx));
        }
    }

    pub(super) fn reset_all_drafts(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        self.model.clear();
        self.modal_return_focus = None;
        self.clear_deferred_editors(window, cx);
    }

    pub(super) fn clear_deferred_editors(
        &mut self,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        for entry in &self.editors {
            entry.suppress_change.set(true);
            set_textarea_value(&entry.editor, String::new(), window, cx);
            entry.suppress_change.set(false);
        }
        self.editors.clear();
    }

    pub(super) fn new_draft(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) -> u64 {
        let id = self.model.add_draft();
        self.ensure_editor_for_id(id, window, cx);
        self.tab_scroll.scroll_to_item(self.model.active);
        id
    }

    pub(super) fn select_draft(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if self.model.select_draft(id) {
            self.ensure_editor_for_id(id, window, cx);
            self.tab_scroll.scroll_to_item(self.model.active);
        }
    }

    pub(super) fn cycle_draft(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        let len = self.model.drafts.len();
        if len < 2 {
            return;
        }
        let next = (self.model.active as isize + delta).rem_euclid(len as isize) as usize;
        let id = self.model.drafts[next].id;
        self.select_draft(id, window, cx);
    }

    pub(super) fn close_draft_tab(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if self.model.drafts.len() <= 1 {
            return;
        }
        if self.draft_text(id, cx).trim().is_empty() {
            if self.model.remove_draft(id) {
                self.editors.retain(|entry| entry.id != id);
                self.ensure_active_editor(window, cx);
                self.tab_scroll.scroll_to_item(self.model.active);
            }
            self.focus_editor(window, cx);
        } else {
            self.modal_return_focus = window.focused(cx);
            self.model.pending_leave = None;
            self.model.confirm_discard = false;
            self.model.confirm_close_tab = Some(id);
            let cancel = self.ensure_modal_focus(cx).cancel.clone();
            cancel.focus(window, cx);
        }
    }

    pub(super) fn remove_or_clear_draft(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if self.model.drafts.len() > 1 {
            if self.model.remove_draft(id) {
                self.editors.retain(|entry| entry.id != id);
                self.ensure_active_editor(window, cx);
                self.tab_scroll.scroll_to_item(self.model.active);
            }
        } else {
            self.model.clear_draft_by_id(id);
            if let Some(entry) = self.editors.iter().find(|entry| entry.id == id) {
                entry.last_valid_bytes.set(0);
                entry.suppress_change.set(true);
                set_textarea_value(&entry.editor, String::new(), window, cx);
                entry.suppress_change.set(false);
            }
        }
    }

    pub(super) fn confirm_close_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if let Some(id) = self.model.confirm_close_tab.take() {
            self.remove_or_clear_draft(id, window, cx);
            self.restore_modal_return_focus(window, cx);
        }
    }

    pub(super) fn cancel_close_tab(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        self.model.confirm_close_tab = None;
        self.restore_modal_return_focus(window, cx);
    }

    fn restore_modal_return_focus(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        if let Some(handle) = self.modal_return_focus.take() {
            handle.focus(window, cx);
        } else {
            self.focus_editor(window, cx);
        }
    }
}

impl LauncherView {
    pub(super) fn notify_text_pad_limit_exceeded(&mut self, cx: &mut Context<Self>) {
        self.text_pad.over_limit_notice_pending.set(false);
        self.show_hud_toast(
            l10n::text_pad_limit_exceeded(self.locale),
            IconName::TriangleAlert,
            components::NoticeKind::Warning,
            cx,
        );
    }

    pub(super) fn open_text_pad(
        &mut self,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_pad.model.confirm_discard = false;
        self.text_pad.model.confirm_close_tab = None;
        self.text_pad.model.pending_leave = None;
        self.text_pad.ensure_active_editor(window, cx);
        if !initial.is_empty() && !self.text_pad.set_text(initial, window, cx) {
            self.notify_text_pad_limit_exceeded(cx);
        }
        self.open_screen(Screen::TextPad, window, cx);
    }

    pub(super) fn create_text_pad_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_pad.new_draft(window, cx);
        self.text_pad.focus_editor(window, cx);
        cx.notify();
    }

    pub(super) fn select_text_pad_draft(
        &mut self,
        id: u64,
        focus_editor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_pad.select_draft(id, window, cx);
        if focus_editor {
            self.text_pad.focus_editor(window, cx);
        }
        cx.notify();
    }

    pub(super) fn request_close_text_pad_tab(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_pad.close_draft_tab(id, window, cx);
        cx.notify();
    }

    pub(super) fn confirm_close_text_pad_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_pad.confirm_close_tab(window, cx);
        cx.notify();
    }

    pub(super) fn cancel_close_text_pad_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_pad.cancel_close_tab(window, cx);
        cx.notify();
    }

    pub(super) fn copy_and_close_text_pad_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.text_pad.model.confirm_close_tab else {
            return;
        };
        let text = self.text_pad.draft_text(id, cx);
        if text.trim().is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_hud_toast(
            l10n::copied(self.locale),
            IconName::Check,
            components::NoticeKind::Success,
            cx,
        );
        self.text_pad.confirm_close_tab(window, cx);
        cx.notify();
    }

    pub(super) fn copy_text_pad(&mut self, cx: &mut Context<Self>) {
        if self.text_pad.model.bytes == 0 {
            return;
        }
        let text = self.text_pad.text(cx);
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_hud_toast(
            l10n::copied(self.locale),
            IconName::Check,
            components::NoticeKind::Success,
            cx,
        );
    }

    pub(super) fn insert_text_pad_sample(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sample = match self.locale {
            Locale::Zh => {
                "# 临时草稿\n\n- 仅保留在当前会话内存\n- 关闭或确认放弃后立即清空\n- 支持中文输入法、撤销与复制\n"
            }
            Locale::En => {
                "# Session Notes\n\n- Held only in memory for this session\n- Cleared immediately on close or discard\n- Full IME, undo/redo, and clipboard copy\n"
            }
        };
        if !self.text_pad.replace_active_undoable(sample, window, cx) {
            self.notify_text_pad_limit_exceeded(cx);
        }
        self.text_pad.focus_editor(window, cx);
        cx.notify();
    }

    pub(super) fn request_text_pad_exit(
        &mut self,
        intent: TextPadLeaveIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let dirty_ids = self.text_pad.dirty_non_whitespace_ids(cx);
        if dirty_ids.is_empty() {
            self.text_pad.reset_all_drafts(window, cx);
            return self.execute_text_pad_exit(intent, window, cx);
        }
        let target_id = dirty_ids[0];
        let pending_count = dirty_ids.len();
        self.text_pad.select_draft(target_id, window, cx);
        self.text_pad.modal_return_focus = window.focused(cx);
        self.text_pad.model.confirm_close_tab = None;
        self.text_pad.model.confirm_discard = true;
        self.text_pad.model.pending_leave = Some(TextPadLeavePending {
            target_id,
            pending_count,
            intent,
        });
        let cancel = self.text_pad.ensure_modal_focus(cx).cancel.clone();
        cancel.focus(window, cx);
        cx.notify();
        false
    }

    pub(super) fn request_leave_text_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.request_text_pad_exit(TextPadLeaveIntent::GoBack, window, cx);
    }

    fn execute_text_pad_exit(
        &mut self,
        intent: TextPadLeaveIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match intent {
            TextPadLeaveIntent::GoBack => {
                self.go_back(window, cx);
                true
            }
            TextPadLeaveIntent::DismissMainWindow => {
                self.prepare_hide(cx);
                if self.kind == ViewKind::ToolWindow {
                    window.remove_window();
                } else {
                    crate::platform::hide_main_window();
                }
                true
            }
            TextPadLeaveIntent::CloseToolWindow => {
                self.prepare_hide(cx);
                window.remove_window();
                true
            }
            TextPadLeaveIntent::OpenSettings(dismiss_on_done) => {
                self.open_settings_with_exit_mode(dismiss_on_done, window, cx)
            }
            TextPadLeaveIntent::WakeLauncher(input_mode) => {
                self.screen = Screen::Launcher;
                self.restore_parent_workspace(window, cx);
                self.activate_from_entry(input_mode, false, window, cx)
            }
            TextPadLeaveIntent::Quit => {
                cx.emit(LauncherEvent::QuitRequested);
                false
            }
        }
    }

    fn advance_or_finish_text_pad_leave(
        &mut self,
        handled_id: u64,
        intent: TextPadLeaveIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_pad.remove_or_clear_draft(handled_id, window, cx);
        let remaining = self.text_pad.dirty_non_whitespace_ids(cx);
        if let Some(&next_id) = remaining.first() {
            self.text_pad.select_draft(next_id, window, cx);
            self.text_pad.model.confirm_discard = true;
            self.text_pad.model.pending_leave = Some(TextPadLeavePending {
                target_id: next_id,
                pending_count: remaining.len(),
                intent,
            });
            let cancel = self.text_pad.ensure_modal_focus(cx).cancel.clone();
            cancel.focus(window, cx);
            cx.notify();
        } else {
            self.text_pad.reset_all_drafts(window, cx);
            let _ = self.execute_text_pad_exit(intent, window, cx);
        }
    }

    pub(super) fn copy_and_advance_text_pad_discard(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self
            .text_pad
            .model
            .pending_leave
            .unwrap_or(TextPadLeavePending {
                target_id: self.text_pad.active_draft_id(),
                pending_count: 1,
                intent: TextPadLeaveIntent::GoBack,
            });
        let text = self.text_pad.draft_text(pending.target_id, cx);
        if text.trim().is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_hud_toast(
            l10n::copied(self.locale),
            IconName::Check,
            components::NoticeKind::Success,
            cx,
        );
        self.advance_or_finish_text_pad_leave(pending.target_id, pending.intent, window, cx);
    }

    pub(super) fn confirm_discard_text_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending = self
            .text_pad
            .model
            .pending_leave
            .unwrap_or(TextPadLeavePending {
                target_id: self.text_pad.active_draft_id(),
                pending_count: 1,
                intent: TextPadLeaveIntent::GoBack,
            });
        self.advance_or_finish_text_pad_leave(pending.target_id, pending.intent, window, cx);
    }

    pub(super) fn cancel_discard_text_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_pad.model.confirm_discard = false;
        self.text_pad.model.pending_leave = None;
        self.text_pad.restore_modal_return_focus(window, cx);
        cx.notify();
    }

    pub(super) fn handle_text_pad_modal_key(
        &mut self,
        input: &input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> input::KeyFlow {
        if !self.text_pad.has_pending_modal() {
            return input::KeyFlow::Continue;
        }
        let focus = self.text_pad.ensure_modal_focus(cx);
        let handles = [
            focus.cancel.clone(),
            focus.copy.clone(),
            focus.discard.clone(),
        ];
        if input.move_dialog_focus(&handles, window, cx) {
            return input::KeyFlow::Handled;
        }
        let modified = input.modifiers.modified;
        if input.key == "escape" && !modified {
            if self.text_pad.model.confirm_close_tab.is_some() {
                self.cancel_close_text_pad_tab(window, cx);
            } else {
                self.cancel_discard_text_pad(window, cx);
            }
            return input::KeyFlow::Handled;
        }
        if input.activates_dialog_button() {
            let copy_focused = handles[1].is_focused(window);
            let discard_focused = handles[2].is_focused(window);
            if self.text_pad.model.confirm_close_tab.is_some() {
                if copy_focused {
                    self.copy_and_close_text_pad_tab(window, cx);
                } else if discard_focused {
                    self.confirm_close_text_pad_tab(window, cx);
                } else {
                    self.cancel_close_text_pad_tab(window, cx);
                }
            } else if copy_focused {
                self.copy_and_advance_text_pad_discard(window, cx);
            } else if discard_focused {
                self.confirm_discard_text_pad(window, cx);
            } else {
                self.cancel_discard_text_pad(window, cx);
            }
            return input::KeyFlow::Handled;
        }
        input::KeyFlow::Handled
    }

    pub(super) fn handle_text_pad_key(
        &mut self,
        input: &input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.handle_text_pad_modal_key(input, window, cx) == input::KeyFlow::Handled {
            return;
        }
        if self.text_pad.has_tabs_focus(window) && !input.modifiers.modified {
            match input.key {
                "left" => {
                    self.text_pad.cycle_draft(-1, window, cx);
                    cx.notify();
                    return;
                }
                "right" => {
                    self.text_pad.cycle_draft(1, window, cx);
                    cx.notify();
                    return;
                }
                "down" | "enter" | "return" => {
                    self.text_pad.focus_editor(window, cx);
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }
        let modified = input.modifiers.modified;
        if input.key == "escape" && !modified {
            self.request_leave_text_pad(window, cx);
        }
    }
}

mod render;
