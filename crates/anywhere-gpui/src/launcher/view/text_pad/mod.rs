use super::*;

pub const MAX_TEXT_PAD_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TextPadDraft {
    pub id: u64,
    pub dirty: bool,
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
    }

    fn clear(&mut self) {
        self.dirty = false;
        self.truncated = false;
        self.chars = 0;
        self.lines = 0;
        self.bytes = 0;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextPadModel {
    pub drafts: Vec<TextPadDraft>,
    pub active: usize,
    pub next_id: u64,
    pub dirty: bool,
    pub confirm_discard: bool,
    pub confirm_close_tab: Option<u64>,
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
            dirty: false,
            confirm_discard: false,
            confirm_close_tab: None,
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
        self.sync_summary();
    }

    pub fn add_draft(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.drafts.push(TextPadDraft::new(id));
        self.active = self.drafts.len() - 1;
        self.confirm_discard = false;
        self.confirm_close_tab = None;
        self.sync_summary();
        id
    }

    pub fn select_draft(&mut self, id: u64) -> bool {
        let Some(index) = self.drafts.iter().position(|draft| draft.id == id) else {
            return false;
        };
        self.active = index;
        self.confirm_discard = false;
        self.confirm_close_tab = None;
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
        self.drafts.remove(index);
        if self.active >= self.drafts.len() {
            self.active = self.drafts.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
        self.confirm_discard = false;
        self.confirm_close_tab = None;
        self.sync_summary();
        true
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

struct TextPadTabEditor {
    id: u64,
    editor: Entity<TextareaState>,
    _subscription: Subscription,
}

pub(super) struct TextPadPage {
    pub(super) model: TextPadModel,
    enabled: bool,
    locale: Locale,
    editors: Vec<TextPadTabEditor>,
}

impl Default for TextPadPage {
    fn default() -> Self {
        Self {
            model: TextPadModel::default(),
            enabled: false,
            locale: Locale::En,
            editors: Vec::new(),
        }
    }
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
        let subscription = cx.subscribe(
            &editor,
            move |this: &mut LauncherView, editor, event: &InputEvent, cx| {
                if this.screen != Screen::TextPad || !matches!(event, InputEvent::Change) {
                    return;
                }
                let raw = editor.read(cx).value().to_string();
                if raw.len() > MAX_TEXT_PAD_BYTES {
                    let (capped, _) = truncate_utf8_bytes(&raw, MAX_TEXT_PAD_BYTES);
                    let capped = capped.to_owned();
                    let editor = editor.clone();
                    let handle = this.window_handle;
                    this.text_pad.model.set_draft_stats(id, true, &capped);
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            set_textarea_value(&editor, capped, window, cx);
                        });
                    });
                } else {
                    this.text_pad.model.set_draft_stats(id, false, &raw);
                }
                cx.notify();
            },
        );
        TextPadTabEditor {
            id,
            editor,
            _subscription: subscription,
        }
    }

    pub(super) fn new(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        if !matches!(kind, ViewKind::Main | ViewKind::ToolWindow) {
            return Self {
                locale,
                ..Self::default()
            };
        }
        let first = Self::build_tab_editor(1, locale, window, cx);
        Self {
            model: TextPadModel::default(),
            enabled: true,
            locale,
            editors: vec![first],
        }
    }

    fn reconcile_editors(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        if !self.enabled {
            return;
        }
        let matches = self.editors.len() == self.model.drafts.len()
            && self
                .editors
                .iter()
                .zip(self.model.drafts.iter())
                .all(|(editor, draft)| editor.id == draft.id);
        if matches {
            return;
        }
        let mut existing = std::mem::take(&mut self.editors);
        let mut rebuilt = Vec::with_capacity(self.model.drafts.len());
        for draft in &self.model.drafts {
            if let Some(pos) = existing.iter().position(|entry| entry.id == draft.id) {
                let entry = existing.swap_remove(pos);
                if !draft.dirty {
                    set_textarea_value(&entry.editor, String::new(), window, cx);
                }
                rebuilt.push(entry);
            } else {
                rebuilt.push(Self::build_tab_editor(draft.id, self.locale, window, cx));
            }
        }
        self.editors = rebuilt;
    }

    pub(super) fn active_draft_id(&self) -> u64 {
        self.model.active_draft_id()
    }

    pub(super) fn has_pending_modal(&self) -> bool {
        self.model.confirm_discard || self.model.confirm_close_tab.is_some()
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

    pub(super) fn has_non_whitespace_draft(&self, cx: &gpui_kit::App) -> bool {
        self.model
            .drafts
            .iter()
            .any(|draft| draft.dirty && !self.draft_text(draft.id, cx).trim().is_empty())
    }

    pub(super) fn set_text(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        self.reconcile_editors(window, cx);
        let (capped, truncated) = truncate_utf8_bytes(text, MAX_TEXT_PAD_BYTES);
        let active_id = self.model.active_draft_id();
        self.model.confirm_discard = false;
        self.model.confirm_close_tab = None;
        self.model.set_draft_stats(active_id, truncated, capped);
        if let Some(editor) = self.editor().cloned() {
            set_textarea_value(&editor, capped.to_owned(), window, cx);
        }
    }

    pub(super) fn clear_draft(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        self.reconcile_editors(window, cx);
        self.model.clear_active();
        if let Some(editor) = self.editor().cloned() {
            set_textarea_value(&editor, String::new(), window, cx);
        }
    }

    pub(super) fn reset_all_drafts(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        self.model.clear();
        self.clear_deferred_editors(window, cx);
    }

    pub(super) fn clear_deferred_editors(
        &mut self,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if !self.enabled {
            self.editors.clear();
            return;
        }
        if let Some(pos) = self.editors.iter().position(|entry| entry.id == 1) {
            let entry = self.editors.swap_remove(pos);
            set_textarea_value(&entry.editor, String::new(), window, cx);
            self.editors = vec![entry];
        } else {
            self.editors = vec![Self::build_tab_editor(1, self.locale, window, cx)];
        }
    }

    pub(super) fn new_draft(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) -> u64 {
        self.reconcile_editors(window, cx);
        let id = self.model.add_draft();
        if self.enabled {
            self.editors
                .push(Self::build_tab_editor(id, self.locale, window, cx));
        }
        id
    }

    pub(super) fn select_draft(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        self.reconcile_editors(window, cx);
        if self.model.select_draft(id) {
            self.focus_editor(window, cx);
        }
    }

    pub(super) fn close_draft_tab(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        self.reconcile_editors(window, cx);
        if self.model.drafts.len() <= 1 {
            return;
        }
        if self.draft_text(id, cx).trim().is_empty() {
            if self.model.remove_draft(id) {
                self.editors.retain(|entry| entry.id != id);
            }
            self.focus_editor(window, cx);
        } else {
            self.model.confirm_discard = false;
            self.model.confirm_close_tab = Some(id);
        }
    }

    pub(super) fn confirm_close_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        self.reconcile_editors(window, cx);
        if let Some(id) = self.model.confirm_close_tab.take() {
            if self.model.remove_draft(id) {
                self.editors.retain(|entry| entry.id != id);
            }
            self.focus_editor(window, cx);
        }
    }

    pub(super) fn cancel_close_tab(&mut self, window: &mut Window, cx: &mut Context<LauncherView>) {
        self.model.confirm_close_tab = None;
        self.focus_editor(window, cx);
    }
}

pub fn truncate_utf8_bytes(text: &str, max_bytes: usize) -> (&str, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

impl LauncherView {
    pub(super) fn open_text_pad(
        &mut self,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_pad.reconcile_editors(window, cx);
        self.text_pad.model.confirm_discard = false;
        self.text_pad.model.confirm_close_tab = None;
        if !initial.is_empty() {
            self.text_pad.set_text(initial, window, cx);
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text_pad.select_draft(id, window, cx);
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
        if let Some(id) = self.text_pad.model.confirm_close_tab {
            let text = self.text_pad.draft_text(id, cx);
            if !text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.show_hud_toast(
                    l10n::copied(self.locale),
                    IconName::Check,
                    components::NoticeKind::Success,
                    cx,
                );
            }
        }
        self.text_pad.confirm_close_tab(window, cx);
        cx.notify();
    }

    pub(super) fn copy_text_pad(&mut self, cx: &mut Context<Self>) {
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
        self.text_pad.set_text(sample, window, cx);
        self.text_pad.focus_editor(window, cx);
        cx.notify();
    }

    pub(super) fn request_leave_text_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text_pad.has_non_whitespace_draft(cx) {
            self.text_pad.model.confirm_close_tab = None;
            self.text_pad.model.confirm_discard = true;
            cx.notify();
        } else {
            self.text_pad.reset_all_drafts(window, cx);
            self.go_back(window, cx);
        }
    }

    pub(super) fn confirm_discard_text_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_pad.reset_all_drafts(window, cx);
        self.go_back(window, cx);
    }

    pub(super) fn cancel_discard_text_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_pad.model.confirm_discard = false;
        self.text_pad.focus_editor(window, cx);
        cx.notify();
    }

    pub(super) fn handle_text_pad_key(
        &mut self,
        input: &input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modified = input.modifiers.modified;
        if self.text_pad.model.confirm_close_tab.is_some() {
            match input.key {
                "escape" if !modified => self.cancel_close_text_pad_tab(window, cx),
                "enter" | "return" if !modified && !input.repeated => {
                    self.confirm_close_text_pad_tab(window, cx);
                }
                _ => {}
            }
            return;
        }
        if self.text_pad.model.confirm_discard {
            match input.key {
                "escape" if !modified => self.cancel_discard_text_pad(window, cx),
                "enter" | "return" if !modified && !input.repeated => {
                    self.confirm_discard_text_pad(window, cx);
                }
                _ => {}
            }
            return;
        }
        if input.key == "escape" && !modified {
            self.request_leave_text_pad(window, cx);
        }
    }
}

mod render;
