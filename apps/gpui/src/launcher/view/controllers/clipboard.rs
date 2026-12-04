use super::*;
use crate::host::{ClipboardSnapshot, HostRequest};

impl LauncherView {
    pub fn clipboard_shelf(
        window: &mut Window,
        cx: &mut Context<Self>,
        live: Arc<LiveLauncher>,
        locale: Locale,
    ) -> Self {
        let locale = live
            .preferences()
            .map(|preferences| locale_for_language(preferences.ui_language))
            .unwrap_or(locale);
        let mut view = Self::build(
            window,
            cx,
            LauncherModel::preview(locale),
            locale,
            Some(live),
            None,
            ViewKind::ClipboardShelf,
        );
        view.screen = Screen::ClipboardShelf;
        view.clipboard.focus_input(window, cx);
        view
    }

    pub fn initialize_clipboard_shelf(&mut self, cx: &mut Context<Self>) {
        tracing::debug!("clipboard_shelf_initial_snapshot_requested");
        self.request_clipboard_search(cx);
        cx.notify();
    }

    pub(super) fn schedule_clipboard_search(&mut self, cx: &mut Context<Self>) {
        self.clipboard.model.query_generation =
            self.clipboard.model.query_generation.wrapping_add(1);
        self.clipboard.model.loading = true;
        let query_generation = self.clipboard.model.query_generation;
        let generation = self.live_state.generation;
        let screen = self.screen;
        self.clipboard.controls.search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let _ = this.update(cx, |this, cx| {
                if query_generation == this.clipboard.model.query_generation
                    && generation == this.live_state.generation
                    && screen == this.screen
                {
                    this.request_clipboard_search(cx);
                }
            });
        }));
    }

    pub(super) fn sync_clipboard_inspector(&mut self, cx: &mut Context<Self>) {
        let target = self
            .clipboard
            .model
            .selected_item()
            .filter(|item| matches!(item.kind.as_str(), "text" | "rich_text"))
            .filter(|_| self.presence.presented && !self.clipboard.model.loading)
            .map(|item| item.id);
        let (Some(item_id), Some(live)) = (target, self.live.as_ref()) else {
            if !self.clipboard.model.loading || !self.presence.presented {
                self.clipboard.controls.inspector = None;
            }
            return;
        };
        let revision = self.clipboard_inspector_revision();
        if self
            .clipboard
            .controls
            .inspector
            .as_ref()
            .is_some_and(|state| state.item_id == item_id && state.revision == revision)
        {
            return;
        }
        let receiver = live.clipboard_inspector(item_id);
        self.clipboard
            .controls
            .inspector_scroll
            .set_offset(gpui_kit::Point::default());
        self.clipboard.controls.inspector = Some(state::ClipboardInspector {
            item_id,
            revision,
            text: None,
            pages: Vec::new(),
            selected_page: 0,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(text)) = receiver.await {
                let _ = this.update(cx, |this, cx| {
                    if this.screen == Screen::Clipboard
                        && this.presence.presented
                        && this.clipboard.model.selected_id() == Some(item_id)
                        && this.clipboard_inspector_revision() == revision
                    {
                        if let Some(state) = this.clipboard.controls.inspector.as_mut() {
                            state.set_text(text);
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    fn clipboard_inspector_revision(&self) -> (u64, u64, u64) {
        (
            self.live_state.generation,
            self.clipboard.model.query_generation,
            self.clipboard.model.operation_generation,
        )
    }

    pub(super) fn request_clipboard_search(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.live.as_ref() {
            let receiver = live.clipboard_snapshot(self.clipboard.model.query.clone());
            self.begin_clipboard_read(receiver, cx);
        }
    }

    pub(super) fn request_clipboard_settings_status(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.live.as_ref() {
            let receiver = live.clipboard_settings_snapshot();
            self.begin_clipboard_read(receiver, cx);
            cx.notify();
        }
    }

    pub(super) fn begin_clipboard_read(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        cx: &mut Context<Self>,
    ) {
        self.clipboard.model.query_generation =
            self.clipboard.model.query_generation.wrapping_add(1);
        self.clipboard.model.loading();
        self.poll_clipboard_search(receiver, self.clipboard.model.query_generation, cx);
    }

    pub(super) fn poll_clipboard_search(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        request_id: u64,
        cx: &mut Context<Self>,
    ) {
        let screen = self.screen;
        let generation = self.live_state.generation;
        cx.spawn(async move |this, cx| {
            let Ok(event) = receiver.await else {
                let _ = this.update(cx, |this, cx| {
                    if request_id != this.clipboard.model.query_generation
                        || screen != this.screen
                        || generation != this.live_state.generation
                    {
                        return;
                    }
                    this.clipboard.model.loading = false;
                    let message = if this.screen == Screen::Settings {
                        l10n::clipboard_settings_failed(this.locale)
                    } else {
                        l10n::history_operation_failed(this.locale)
                    };
                    this.set_notice(message, components::NoticeKind::Error);
                    cx.notify();
                });
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if request_id != this.clipboard.model.query_generation
                    || screen != this.screen
                    || generation != this.live_state.generation
                {
                    return;
                }
                match event {
                    Ok(snapshot) => this.clipboard.model.apply(snapshot),
                    Err(error) => {
                        this.clipboard.model.loading = false;
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn poll_clipboard_operation(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        operation_id: u64,
        copied_item: Option<i64>,
        return_to_application: bool,
        failure: ClipboardOperationFailure,
        cx: &mut Context<Self>,
    ) {
        let screen = self.screen;
        let generation = self.live_state.generation;
        let query_generation = self.clipboard.model.query_generation;
        cx.spawn(async move |this, cx| {
            let event = receiver.await.ok();
            let _ = this.update(cx, |this, cx| {
                if operation_id != this.clipboard.model.operation_generation
                    || screen != this.screen
                    || generation != this.live_state.generation
                {
                    return;
                }
                let same_query = query_generation == this.clipboard.model.query_generation;
                match event {
                    Some(Ok(snapshot)) if same_query => {
                        this.clipboard.model.apply(snapshot);
                        // Any earlier in-flight search was read before this operation.
                        this.clipboard.model.query_generation =
                            this.clipboard.model.query_generation.wrapping_add(1);
                        if copied_item.is_none()
                            || copied_item == this.clipboard.model.selected_id()
                        {
                            this.clipboard.model.copied_item = copied_item;
                            this.clear_notice();
                            let feedback = if copied_item.is_some() {
                                Some(l10n::copied(this.locale))
                            } else if matches!(failure, ClipboardOperationFailure::Delete) {
                                Some(l10n::clipboard_entry_deleted(this.locale))
                            } else {
                                None
                            };
                            if let Some(feedback) = feedback {
                                this.show_hud_toast(
                                    feedback,
                                    IconName::Check,
                                    components::NoticeKind::Success,
                                    cx,
                                );
                            }
                            if return_to_application {
                                this.return_after_clipboard_copy();
                            }
                        }
                    }
                    Some(Ok(_)) => {
                        // The command has already run. Read the current query
                        // again so an earlier read cannot resurrect a deleted row.
                        if screen == Screen::Settings {
                            this.request_clipboard_settings_status(cx);
                        } else {
                            this.request_clipboard_search(cx);
                        }
                    }
                    Some(Err(error)) if same_query => {
                        this.clipboard.model.loading = false;
                        let message = this.clipboard_operation_failure(failure);
                        this.set_notice(
                            format!("{message} {error}"),
                            components::NoticeKind::Error,
                        );
                    }
                    None if same_query => {
                        this.clipboard.model.loading = false;
                        let message = this.clipboard_operation_failure(failure);
                        this.set_notice(message, components::NoticeKind::Error);
                    }
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clipboard_operation_failure(&self, failure: ClipboardOperationFailure) -> String {
        match failure {
            ClipboardOperationFailure::Copy => l10n::copy_failed(self.locale),
            ClipboardOperationFailure::Delete => l10n::history_operation_failed(self.locale),
            ClipboardOperationFailure::Settings => l10n::clipboard_settings_failed(self.locale),
        }
    }

    fn return_after_clipboard_copy(&mut self) {
        if !crate::platform::clipboard_shelf_is_key_window() {
            return;
        }
        match crate::platform::return_to_previous_application() {
            crate::platform::ApplicationReturnResult::Returned => {}
            crate::platform::ApplicationReturnResult::Unavailable => self.set_notice(
                l10n::shelf_return_unavailable(self.locale),
                components::NoticeKind::Warning,
            ),
            crate::platform::ApplicationReturnResult::Failed => self.set_notice(
                l10n::shelf_return_failed(self.locale),
                components::NoticeKind::Warning,
            ),
        }
    }

    pub(super) fn copy_selected_clipboard(&mut self, cx: &mut Context<Self>) {
        self.copy_selected_clipboard_with_destination(false, cx);
    }

    pub(super) fn copy_selected_clipboard_and_return(&mut self, cx: &mut Context<Self>) {
        self.copy_selected_clipboard_with_destination(true, cx);
    }

    pub(super) fn copy_selected_clipboard_with_destination(
        &mut self,
        return_to_application: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let Some(item_id) = self.clipboard.model.selected_item().map(|item| item.id) else {
            return;
        };
        self.clipboard.model.operation_generation =
            self.clipboard.model.operation_generation.wrapping_add(1);
        let operation_id = self.clipboard.model.operation_generation;
        let receiver = live.copy_clipboard(item_id, self.clipboard.model.query.clone());
        self.poll_clipboard_operation(
            receiver,
            operation_id,
            Some(item_id),
            return_to_application,
            ClipboardOperationFailure::Copy,
            cx,
        );
        self.clipboard.model.loading();
        cx.notify();
    }

    pub(super) fn preview_selected_clipboard(&mut self, cx: &mut Context<Self>) {
        if let (Some(live), Some(item)) = (self.live.clone(), self.clipboard.model.selected_item())
        {
            let receiver = live.preview_clipboard(item.id);
            self.poll_preview(receiver, cx);
        }
    }

    pub(super) fn confirm_clipboard_delete(&mut self, cx: &mut Context<Self>) {
        // Selection may change when a new snapshot arrives. Authorization is
        // tied to the item displayed by the confirmation, never the new row.
        if let Some(item_id) = self.clipboard.model.delete_pending {
            if self.select_clipboard_item(item_id) {
                self.delete_selected_clipboard(cx);
            }
        }
    }

    pub(super) fn delete_selected_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let Some(item_id) = self.clipboard.model.selected_item().map(|item| item.id) else {
            return;
        };
        self.clipboard.model.operation_generation =
            self.clipboard.model.operation_generation.wrapping_add(1);
        let operation_id = self.clipboard.model.operation_generation;
        let receiver = live.delete_clipboard(item_id, self.clipboard.model.query.clone());
        self.poll_clipboard_operation(
            receiver,
            operation_id,
            None,
            false,
            ClipboardOperationFailure::Delete,
            cx,
        );
        self.clipboard.model.loading();
        cx.notify();
    }

    pub(super) fn select_clipboard_item(&mut self, item_id: i64) -> bool {
        let Some(index) = self.clipboard.model.visible_position(item_id) else {
            return false;
        };
        self.clipboard.model.selected = index;
        self.clipboard.model.browsing = true;
        true
    }

    pub(super) fn open_clipboard_actions(&mut self, item_id: i64, cx: &mut Context<Self>) {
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

    pub(super) fn open_empty_clipboard_actions(&mut self, cx: &mut Context<Self>) {
        if self.preview.open {
            self.close_preview(cx);
        }
        self.clipboard.model.actions_open = true;
        self.clipboard.model.action_target = None;
        self.clipboard.model.action_selected = Self::clipboard_refresh_action(self.screen);
        self.clipboard.model.delete_pending = None;
        self.clipboard.controls.detail_overlay_open = false;
        self.notice = None;
        cx.notify();
    }

    pub(super) fn clipboard_refresh_action(screen: Screen) -> usize {
        if screen == Screen::ClipboardShelf {
            4
        } else {
            3
        }
    }

    pub(super) fn close_clipboard_actions(&mut self, cx: &mut Context<Self>) {
        self.clipboard.model.actions_open = false;
        self.clipboard.model.action_target = None;
        self.clipboard.model.action_selected = 0;
        cx.notify();
    }

    pub(super) fn move_clipboard_action(
        &mut self,
        direction: i8,
        actions: usize,
        cx: &mut Context<Self>,
    ) {
        if actions == 0 {
            return;
        }
        let target_exists = self.clipboard.model.action_target.is_some_and(|id| {
            self.clipboard
                .model
                .items()
                .iter()
                .any(|item| item.id == id)
        });
        let refresh_action = Self::clipboard_refresh_action(self.screen);
        for step in 1..=actions {
            let candidate = if direction < 0 {
                (self.clipboard.model.action_selected + actions - step) % actions
            } else {
                (self.clipboard.model.action_selected + step) % actions
            };
            if target_exists || candidate == refresh_action {
                self.clipboard.model.action_selected = candidate;
                break;
            }
        }
        cx.notify();
    }

    pub(super) fn request_delete_clipboard_item(&mut self, item_id: i64, cx: &mut Context<Self>) {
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

    pub(super) fn execute_clipboard_action(&mut self, action: usize, cx: &mut Context<Self>) {
        if action == Self::clipboard_refresh_action(self.screen) {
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
        match action {
            0 => self.copy_selected_clipboard(cx),
            1 if self.screen == Screen::ClipboardShelf => {
                self.copy_selected_clipboard_and_return(cx)
            }
            1 => self.preview_selected_clipboard(cx),
            2 if self.screen == Screen::ClipboardShelf => self.preview_selected_clipboard(cx),
            2 => self.request_delete_clipboard_item(item_id, cx),
            3 if self.screen == Screen::ClipboardShelf => {
                self.request_delete_clipboard_item(item_id, cx)
            }
            3 => self.request_clipboard_search(cx),
            4 if self.screen == Screen::ClipboardShelf => self.request_clipboard_search(cx),
            4 if self.screen == Screen::Clipboard && self.clipboard.controls.narrow_layout => {
                self.clipboard.controls.detail_overlay_open = true;
                self.sync_clipboard_inspector(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn run_clipboard_command(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        cx: &mut Context<Self>,
    ) {
        self.clipboard.model.operation_generation =
            self.clipboard.model.operation_generation.wrapping_add(1);
        let operation_id = self.clipboard.model.operation_generation;
        self.poll_clipboard_operation(
            receiver,
            operation_id,
            None,
            false,
            ClipboardOperationFailure::Settings,
            cx,
        );
        self.clipboard.model.loading();
        cx.notify();
    }

    pub(super) fn reset_clipboard_browsing(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn clipboard_selection_active(&self) -> bool {
        matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf)
            && self.clipboard.model.selected_item().is_some()
    }

    pub(super) fn select_clipboard(&mut self, direction: i8, cx: &mut Context<Self>) {
        if direction < 0 {
            self.clipboard.model.select_previous();
        } else {
            self.clipboard.model.select_next();
        }
        self.refresh_clipboard_selection(cx);
    }

    pub(super) fn refresh_clipboard_selection(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn select_clipboard_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clipboard.model.browsing = true;
        self.clipboard.model.selected = index;
        self.clipboard.controls.detail_overlay_open = false;
        self.refresh_clipboard_selection(cx);
        cx.defer_in(window, move |this, window, cx| {
            if matches!(this.screen, Screen::Clipboard | Screen::ClipboardShelf)
                && this.clipboard.model.selected == index
            {
                this.clipboard.focus_input(window, cx);
                cx.notify();
            }
        });
        cx.notify();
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
                "left" if !modified => {
                    self.clipboard.model.delete_confirm_selected = false;
                    if let Some(focus) = &self.clipboard.controls.delete_cancel_focus {
                        focus.focus(window, cx);
                    }
                    cx.notify();
                }
                "right" if !modified => {
                    self.clipboard.model.delete_confirm_selected = true;
                    if let Some(focus) = &self.clipboard.controls.delete_confirm_focus {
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
                self.clipboard.controls.detail_overlay_open = false;
                cx.notify();
                return KeyFlow::Handled;
            }
            return KeyFlow::Continue;
        }
        if self.clipboard.model.actions_open {
            if input.modifiers.primary_only() && input.key.eq_ignore_ascii_case("k") {
                self.close_clipboard_actions(cx);
                return KeyFlow::Handled;
            }
            let action_count = if self.screen == Screen::ClipboardShelf
                || (self.screen == Screen::Clipboard && self.clipboard.controls.narrow_layout)
            {
                5
            } else {
                4
            };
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
        if let Ok(index) = key.parse::<usize>() {
            if (1..=9).contains(&index) && index <= self.clipboard.model.items().len() {
                self.clipboard.model.browsing = true;
                self.clipboard.model.selected = index - 1;
                self.refresh_clipboard_selection(cx);
                self.copy_selected_clipboard(cx);
                return KeyFlow::Handled;
            }
        }
        if key == "up" {
            if !self.clipboard.model.items().is_empty() {
                self.clipboard.model.browsing = true;
                self.clipboard.model.selected = 0;
                self.refresh_clipboard_selection(cx);
            }
            return KeyFlow::Handled;
        }
        if key == "down" {
            if !self.clipboard.model.items().is_empty() {
                self.clipboard.model.browsing = true;
                self.clipboard.model.selected = self.clipboard.model.items().len() - 1;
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
                let count = self.clipboard.model.items().len();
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
