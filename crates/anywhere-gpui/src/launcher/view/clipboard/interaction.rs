//! Clipboard selection, menus, and keyboard input for both tool surfaces.
use super::*;

fn clipboard_shelf_quick_index(key: &str, visible_len: usize) -> Option<usize> {
    let index = key.parse::<usize>().ok()?;
    ((1..=9).contains(&index) && index <= visible_len).then(|| index - 1)
}

fn clipboard_shelf_edge_index(key: &str, visible_len: usize) -> Option<usize> {
    if visible_len == 0 {
        return None;
    }
    match key {
        "up" => Some(0),
        "down" => Some(visible_len - 1),
        _ => None,
    }
}

impl LauncherView {
    pub(in crate::launcher::view) fn confirm_clipboard_delete(&mut self, cx: &mut Context<Self>) {
        // Selection may change when a new snapshot arrives. Authorization is
        // tied to the item displayed by the confirmation, never the new row.
        if let Some(item_id) = self.clipboard.model.delete_pending {
            if self.select_clipboard_item(item_id) {
                self.delete_selected_clipboard(cx);
            }
        }
    }

    pub(in crate::launcher::view) fn select_clipboard_item(&mut self, item_id: i64) -> bool {
        let Some(index) = self.clipboard.model.visible_position(item_id) else {
            return false;
        };
        self.clipboard.model.selected = index;
        self.clipboard.model.browsing = true;
        true
    }

    pub(in crate::launcher::view) fn open_clipboard_actions(
        &mut self,
        item_id: i64,
        cx: &mut Context<Self>,
    ) {
        if !self.select_clipboard_item(item_id) {
            return;
        }
        if self.preview.open {
            self.close_preview(cx);
        }
        self.clipboard.model.actions_open = true;
        self.clipboard.model.action_target = Some(item_id);
        self.clipboard.model.action_selected = 0;
        self.clipboard.model.delete_pending = None;
        self.clipboard.controls.detail_overlay_open = false;
        self.notice = None;
        cx.notify();
    }

    pub(in crate::launcher::view) fn open_empty_clipboard_actions(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.preview.open {
            self.close_preview(cx);
        }
        self.clipboard.model.actions_open = true;
        self.clipboard.model.action_target = None;
        self.clipboard.model.action_selected = 0;
        self.clipboard.model.delete_pending = None;
        self.clipboard.controls.detail_overlay_open = false;
        self.notice = None;
        cx.notify();
    }

    pub(in crate::launcher::view) fn current_clipboard_actions(&self) -> Vec<ClipboardActionKind> {
        let target = self.clipboard.model.action_target.and_then(|id| {
            self.clipboard
                .model
                .items()
                .iter()
                .find(|item| item.id == id)
        });
        clipboard_actions_for(self.screen, target, !self.clipboard.controls.narrow_layout)
    }

    #[cfg(test)]
    pub(in crate::launcher::view) fn clipboard_refresh_action(screen: Screen) -> usize {
        clipboard_actions_for(screen, None, true)
            .iter()
            .position(|kind| *kind == ClipboardActionKind::Refresh)
            .unwrap_or(0)
    }

    pub(in crate::launcher::view) fn close_clipboard_actions(&mut self, cx: &mut Context<Self>) {
        self.clipboard.model.actions_open = false;
        self.clipboard.model.action_target = None;
        self.clipboard.model.action_selected = 0;
        cx.notify();
    }

    pub(in crate::launcher::view) fn move_clipboard_action(
        &mut self,
        direction: i8,
        actions: usize,
        cx: &mut Context<Self>,
    ) {
        if actions == 0 {
            return;
        }
        let step = if direction < 0 {
            (self.clipboard.model.action_selected + actions - 1) % actions
        } else {
            (self.clipboard.model.action_selected + 1) % actions
        };
        self.clipboard.model.action_selected = step;
        cx.notify();
    }

    pub(in crate::launcher::view) fn request_delete_clipboard_item(
        &mut self,
        item_id: i64,
        cx: &mut Context<Self>,
    ) {
        if !self.select_clipboard_item(item_id) {
            return;
        }
        self.clipboard.model.actions_open = false;
        self.clipboard.model.action_target = None;
        self.clipboard.model.delete_pending = Some(item_id);
        self.clipboard.controls.detail_overlay_open = false;
        self.clipboard.model.delete_confirm_selected = false;
        self.notice = None;
        cx.notify();
    }

    pub(in crate::launcher::view) fn execute_clipboard_action(
        &mut self,
        action_index: usize,
        cx: &mut Context<Self>,
    ) {
        let actions = self.current_clipboard_actions();
        let Some(kind) = actions.get(action_index).copied() else {
            return;
        };
        self.execute_clipboard_action_kind(kind, cx);
    }

    pub(in crate::launcher::view) fn execute_clipboard_action_kind(
        &mut self,
        kind: ClipboardActionKind,
        cx: &mut Context<Self>,
    ) {
        if kind == ClipboardActionKind::Refresh {
            self.clipboard.model.actions_open = false;
            self.clipboard.model.action_target = None;
            self.clipboard.model.action_selected = 0;
            self.request_clipboard_search(cx);
            cx.notify();
            return;
        }
        let Some(item_id) = self.clipboard.model.action_target else {
            return;
        };
        if !self.select_clipboard_item(item_id) {
            self.close_clipboard_actions(cx);
            return;
        }
        self.clipboard.model.actions_open = false;
        self.clipboard.model.action_target = None;
        self.clipboard.model.action_selected = 0;
        match kind {
            ClipboardActionKind::Copy => self.copy_selected_clipboard(cx),
            ClipboardActionKind::CopyAndReturn => self.copy_selected_clipboard_and_return(cx),
            ClipboardActionKind::Preview => self.preview_selected_clipboard(cx),
            ClipboardActionKind::OpenInJsonWorkspace => {
                self.open_clipboard_item_in_json_workspace(item_id, cx);
            }
            ClipboardActionKind::Delete => self.request_delete_clipboard_item(item_id, cx),
            ClipboardActionKind::Refresh => self.request_clipboard_search(cx),
            ClipboardActionKind::Details => {
                if self.screen == Screen::Clipboard && self.clipboard.controls.narrow_layout {
                    self.clipboard.controls.detail_overlay_open = true;
                    self.sync_clipboard_inspector(cx);
                    cx.notify();
                }
            }
        }
    }

    pub(in crate::launcher::view) fn reset_clipboard_browsing(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf) {
            return;
        }
        self.clipboard.model.reset_selection();
        self.clipboard.model.actions_open = false;
        self.clipboard.model.action_target = None;
        self.clipboard.model.action_selected = 0;
        self.clipboard.model.delete_pending = None;
        self.clipboard.model.delete_confirm_selected = false;
        self.clipboard.controls.delete_return_focus = None;
        self.clipboard.controls.detail_overlay_open = false;
        self.clipboard.model.copied_item = None;
        self.close_preview(cx);
    }

    pub(in crate::launcher::view) fn ensure_clipboard_shelf_selection(&mut self) {
        if self.screen == Screen::ClipboardShelf
            && !self.clipboard.model.browsing
            && self.clipboard.model.visible_len() > 0
        {
            self.clipboard.model.selected = 0;
            self.clipboard.model.browsing = true;
        }
    }

    pub(in crate::launcher::view) fn clipboard_selection_active(&self) -> bool {
        matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf)
            && self.clipboard.model.selected_item().is_some()
    }

    pub(in crate::launcher::view) fn close_clipboard_detail_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clipboard.controls.detail_overlay_open = false;
        if self.screen == Screen::Clipboard {
            self.clipboard.focus_input(window, cx);
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn select_clipboard(
        &mut self,
        direction: i8,
        cx: &mut Context<Self>,
    ) {
        if direction < 0 {
            self.clipboard.model.select_previous();
        } else {
            self.clipboard.model.select_next();
        }
        self.refresh_clipboard_selection(cx);
    }

    pub(in crate::launcher::view) fn refresh_clipboard_selection(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.reveal_result_row(self.clipboard.model.selected);
        self.clipboard.controls.detail_overlay_open = false;
        self.clipboard.model.copied_item = None;
        self.notice = None;
        if self.preview.open {
            self.preview_selected_clipboard(cx);
        }
        cx.notify();
        self.refresh_current_window(cx);
    }

    pub(in crate::launcher::view) fn is_current_clipboard_row(
        &self,
        screen: Screen,
        index: usize,
        item_id: i64,
    ) -> bool {
        self.screen == screen
            && self
                .clipboard
                .model
                .visible_item(index)
                .is_some_and(|item| item.id == item_id)
    }

    pub(in crate::launcher::view) fn select_rendered_clipboard_item(
        &mut self,
        screen: Screen,
        index: usize,
        item_id: i64,
    ) -> bool {
        if !self.is_current_clipboard_row(screen, index, item_id) {
            return false;
        }
        self.clipboard.model.browsing = true;
        self.clipboard.model.selected = index;
        true
    }

    pub(in crate::launcher::view) fn select_clipboard_row(
        &mut self,
        screen: Screen,
        index: usize,
        item_id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.select_rendered_clipboard_item(screen, index, item_id) {
            return;
        }
        self.refresh_clipboard_selection(cx);
        cx.defer_in(window, move |this, window, cx| {
            if this.screen == screen && this.clipboard.model.selected_id() == Some(item_id) {
                this.clipboard.focus_input(window, cx);
                cx.notify();
            }
        });
    }

    pub(in crate::launcher::view) fn dismiss_clipboard_delete(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clipboard.model.delete_pending = None;
        self.clipboard.model.delete_confirm_selected = false;
        if let Some(focus) = self.clipboard.controls.delete_return_focus.take() {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn handle_clipboard_overlay_keys(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if !matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf) {
            return KeyFlow::Continue;
        }
        let modified = input.modifiers.modified;
        if self.clipboard.model.delete_pending.is_some() {
            match input.key {
                "left" | "right" if !modified => {
                    let confirm = input.key == "right";
                    self.clipboard.model.delete_confirm_selected = confirm;
                    let target = if confirm {
                        &self.clipboard.controls.delete_confirm_focus
                    } else {
                        &self.clipboard.controls.delete_cancel_focus
                    };
                    if let Some(focus) = target {
                        focus.focus(window, cx);
                    }
                    cx.notify();
                }
                key if is_scope_tab_shortcut(key, input.modifiers) => {
                    self.clipboard.model.delete_confirm_selected =
                        !self.clipboard.model.delete_confirm_selected;
                    let target = if self.clipboard.model.delete_confirm_selected {
                        &self.clipboard.controls.delete_confirm_focus
                    } else {
                        &self.clipboard.controls.delete_cancel_focus
                    };
                    if let Some(focus) = target {
                        focus.focus(window, cx);
                    }
                    cx.notify();
                }
                "enter" | "return" | "space" | " " if !modified && !input.repeated => {
                    let confirm_focused = self
                        .clipboard
                        .controls
                        .delete_confirm_focus
                        .as_ref()
                        .is_some_and(|handle| handle.is_focused(window));
                    let cancel_focused = self
                        .clipboard
                        .controls
                        .delete_cancel_focus
                        .as_ref()
                        .is_some_and(|handle| handle.is_focused(window));
                    let confirmed = if confirm_focused {
                        true
                    } else if cancel_focused {
                        false
                    } else {
                        self.clipboard.model.delete_confirm_selected
                    };
                    if confirmed {
                        self.confirm_clipboard_delete(cx);
                    }
                    self.dismiss_clipboard_delete(window, cx);
                }
                "escape" if !modified && !input.repeated => {
                    self.dismiss_clipboard_delete(window, cx);
                }
                _ => {}
            }
            return KeyFlow::Handled;
        }
        if self.clipboard.controls.detail_overlay_open {
            if !modified && input.key == "escape" {
                self.close_clipboard_detail_overlay(window, cx);
                return KeyFlow::Handled;
            }
            return KeyFlow::Continue;
        }
        if self.clipboard.model.actions_open {
            if input.modifiers.primary_only() && input.key.eq_ignore_ascii_case("k") {
                self.close_clipboard_actions(cx);
                return KeyFlow::Handled;
            }
            let action_count = self.current_clipboard_actions().len();
            if !modified {
                match input.key {
                    "down" => {
                        self.move_clipboard_action(1, action_count, cx);
                        return KeyFlow::Handled;
                    }
                    "up" => {
                        self.move_clipboard_action(-1, action_count, cx);
                        return KeyFlow::Handled;
                    }
                    "enter" | "return" => {
                        self.execute_clipboard_action(self.clipboard.model.action_selected, cx);
                        return KeyFlow::Handled;
                    }
                    "escape" => {
                        self.close_clipboard_actions(cx);
                        return KeyFlow::Handled;
                    }
                    _ => {}
                }
            }
            self.close_clipboard_actions(cx);
        }
        KeyFlow::Continue
    }

    pub(in crate::launcher::view) fn handle_shelf_command_key(
        &mut self,
        key: &str,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        let visible_len = self.clipboard.model.visible_len();
        if let Some(index) = clipboard_shelf_quick_index(key, visible_len) {
            self.clipboard.model.browsing = true;
            self.clipboard.model.selected = index;
            self.refresh_clipboard_selection(cx);
            self.copy_selected_clipboard(cx);
            return KeyFlow::Handled;
        }
        if key == "up" || key == "down" {
            if let Some(index) = clipboard_shelf_edge_index(key, visible_len) {
                self.clipboard.model.browsing = true;
                self.clipboard.model.selected = index;
                self.refresh_clipboard_selection(cx);
            }
            return KeyFlow::Handled;
        }
        KeyFlow::Continue
    }

    pub(in crate::launcher::view) fn handle_clipboard_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match input.key {
            "down" => self.select_clipboard(1, cx),
            "up" => self.select_clipboard(-1, cx),
            "enter" | "return" if self.screen == Screen::ClipboardShelf => {
                self.copy_selected_clipboard_and_return(cx);
            }
            "enter" | "return" => self.copy_selected_clipboard(cx),
            "space" if self.active_editor_focused(window, cx) => {
                self.preview_selected_clipboard(cx);
            }
            "escape" => {
                if !self.clipboard.model.query.is_empty() {
                    self.clipboard.clear_input(window, cx);
                    self.clipboard.model.query.clear();
                    self.reset_clipboard_browsing(cx);
                    self.request_clipboard_search(cx);
                    cx.notify();
                } else {
                    self.go_back(window, cx);
                }
            }
            "pageup" | "pagedown" => {
                let (height, row_height) = if self.screen == Screen::Clipboard {
                    (
                        self.clipboard.scroll_base().bounds().size.height,
                        components::RowDensity::Comfortable.height_at(self.reading_scale()),
                    )
                } else {
                    (
                        ScrollHandles::base(&self.clipboard.controls.shelf_scroll)
                            .bounds()
                            .size
                            .height,
                        components::RowDensity::Compact.height_at(self.reading_scale()),
                    )
                };
                let count = self.clipboard.model.visible_len();
                let step = (f32::from(height) / row_height).floor().clamp(1., 100.) as usize;
                let target = if input.key == "pageup" {
                    self.clipboard.model.selected.saturating_sub(step)
                } else {
                    self.clipboard
                        .model
                        .selected
                        .saturating_add(step)
                        .min(count.saturating_sub(1))
                };
                if count > 0 {
                    self.clipboard.model.browsing = true;
                    self.clipboard.model.selected = target;
                    self.clipboard.model.copied_item = None;
                    self.notice = None;
                    if self.preview.open {
                        self.preview_selected_clipboard(cx);
                    }
                }
                self.reveal_result_row(target);
                cx.notify();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{clipboard_shelf_edge_index, clipboard_shelf_quick_index};

    #[test]
    fn shelf_quick_indices_stay_within_visible_items() {
        assert_eq!(clipboard_shelf_quick_index("1", 2), Some(0));
        assert_eq!(clipboard_shelf_quick_index("2", 2), Some(1));
        assert_eq!(clipboard_shelf_quick_index("3", 2), None);
        assert_eq!(clipboard_shelf_quick_index("0", 2), None);
        assert_eq!(clipboard_shelf_quick_index("10", 20), None);
    }

    #[test]
    fn shelf_edge_navigation_uses_visible_list() {
        assert_eq!(clipboard_shelf_edge_index("up", 3), Some(0));
        assert_eq!(clipboard_shelf_edge_index("down", 3), Some(2));
        assert_eq!(clipboard_shelf_edge_index("up", 0), None);
        assert_eq!(clipboard_shelf_edge_index("down", 0), None);
        assert_eq!(clipboard_shelf_edge_index("enter", 3), None);
    }
}
