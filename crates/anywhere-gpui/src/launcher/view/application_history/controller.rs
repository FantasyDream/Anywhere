use super::*;
use crate::host::{AppHistorySnapshot, AppHistorySource, HostRequest};

impl LauncherView {
    pub(in crate::launcher::view) fn poll_history_sources(
        &mut self,
        receiver: HostRequest<Vec<AppHistorySource>>,
        cx: &mut Context<Self>,
    ) {
        self.poll_screen_host(
            receiver,
            |this| matches!(this.screen, Screen::Settings | Screen::ApplicationHistory),
            |this, sources, cx| {
                this.app_history.model.apply_sources(None, sources);
                if this.screen == Screen::Settings {
                    this.clear_notice();
                } else if this.screen == Screen::ApplicationHistory {
                    this.request_app_history_search(cx);
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn poll_app_history_session(
        &mut self,
        receiver: HostRequest<(u64, Vec<AppHistorySource>)>,
        request: u64,
        cx: &mut Context<Self>,
    ) {
        let live = self.live.clone();
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            let session_id = result.as_ref().ok().map(|(id, _)| *id);
            let accepted = this
                .update(cx, |this, cx| {
                    tracing::debug!(
                        request,
                        current_request = this.app_history.model.session_generation,
                        screen = ?this.screen,
                        "application_history_session_event"
                    );
                    if request != this.app_history.model.session_generation
                        || this.screen != Screen::ApplicationHistory
                    {
                        return false;
                    }
                    match result {
                        Ok((session_id, sources)) => {
                            tracing::debug!(
                                request,
                                session_id = ?session_id,
                                source_count = sources.len(),
                                selected_source = ?this.app_history.model.selected_source,
                                "application_history_sources_loaded"
                            );
                            this.app_history
                                .model
                                .apply_sources(Some(session_id), sources);
                            this.request_app_history_search(cx);
                        }
                        Err(error) => {
                            tracing::warn!(%error, "app_history_session_failed");
                            this.app_history.model.fail();
                            this.set_notice(
                                l10n::app_history_operation_failed(this.locale),
                                components::NoticeKind::Error,
                            );
                        }
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !accepted {
                if let (Some(live), Some(session_id)) = (live, session_id) {
                    live.cancel_app_history_session(session_id);
                }
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn request_app_history_search(&mut self, cx: &mut Context<Self>) {
        self.request_app_history_search_with_refresh(false, cx);
    }

    pub(in crate::launcher::view) fn request_app_history_refresh(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.request_app_history_search_with_refresh(true, cx);
    }

    fn request_app_history_search_with_refresh(
        &mut self,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        self.app_history.pending.cancel();
        self.app_history.model.query_generation =
            self.app_history.model.query_generation.wrapping_add(1);
        let request_id = self.app_history.model.query_generation;
        if self.app_history.model.selected_source.is_none() {
            self.app_history.model.fail();
            self.app_history.model.notice = Some(if self.app_history.model.sources.is_empty() {
                anywhere_core::features::application_history::model::Notice::Unconfigured
            } else {
                anywhere_core::features::application_history::model::Notice::Disabled
            });
            return;
        }
        let (Some(live), Some(session_id), Some(source_id)) = (
            self.live.clone(),
            self.app_history.model.session_id,
            self.app_history.model.selected_source.clone(),
        ) else {
            tracing::debug!(
                has_live = self.live.is_some(),
                session_id = ?self.app_history.model.session_id,
                selected_source = ?self.app_history.model.selected_source,
                "application_history_search_skipped"
            );
            return;
        };
        self.app_history.model.close_object_actions();
        self.app_history.model.page_actions_open = false;
        self.app_history.model.fallback_actions_open = false;
        self.app_history.model.failed_sources = false;
        self.app_history.model.notice = None;
        self.app_history.model.loading = true;
        let query = self.app_history.model.query.clone();
        tracing::debug!(
            request_id,
            session_id,
            source_id = %source_id,
            query = %query,
            force_refresh,
            "application_history_search_started"
        );
        self.app_history.pending.record_dispatched();
        let receiver = live.search_app_history(
            session_id,
            request_id,
            query.clone(),
            source_id.clone(),
            force_refresh,
        );
        self.poll_app_history_search(receiver, request_id, source_id, query, cx);
    }

    pub(in crate::launcher::view) fn schedule_app_history_search(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.app_history.model.query_generation =
            self.app_history.model.query_generation.wrapping_add(1);
        let generation = self.app_history.model.query_generation;
        self.app_history.model.close_object_actions();
        self.app_history.model.loading = true;
        self.app_history.pending.schedule(
            Duration::from_millis(120),
            cx,
            move |this, pending_rev, cx| {
                if !this.app_history.pending.take_if_current(pending_rev)
                    || generation != this.app_history.model.query_generation
                    || this.screen != Screen::ApplicationHistory
                {
                    return;
                }
                this.request_app_history_search(cx);
                cx.notify();
            },
        );
    }

    pub(in crate::launcher::view) fn poll_app_history_search(
        &mut self,
        receiver: HostRequest<AppHistorySnapshot>,
        request_id: u64,
        source_id: String,
        query: String,
        cx: &mut Context<Self>,
    ) {
        self.poll_tool_request(
            receiver,
            move |this| {
                tracing::debug!(
                    request_id,
                    current_request = this.app_history.model.query_generation,
                    screen = ?this.screen,
                    selected_source = ?this.app_history.model.selected_source,
                    current_query = %this.app_history.model.query,
                    "application_history_search_event"
                );
                request_id == this.app_history.model.query_generation
                    && this.screen == Screen::ApplicationHistory
                    && this.app_history.model.selected_source.as_deref() == Some(source_id.as_str())
                    && this.app_history.model.query == query
            },
            |this, event, _| {
                this.app_history.pending.record_accepted();
                match event {
                    Ok(snapshot) => {
                        this.app_history.model.apply(snapshot);
                        this.reveal_result_row(this.app_history.model.selected);
                        if let Some(message) = this.app_history.model.notice_text(this.locale) {
                            this.set_notice(message, components::NoticeKind::Warning);
                        } else {
                            this.clear_notice();
                        }
                    }
                    Err(error) => {
                        let error = error.unwrap_or_else(|| "host request closed".to_owned());
                        tracing::warn!(%error, "app_history_search_failed");
                        this.app_history.model.fail();
                        this.set_notice(
                            l10n::app_history_operation_failed(this.locale),
                            components::NoticeKind::Error,
                        );
                    }
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn release_app_history_session(&mut self) {
        self.app_history.close(self.live.as_deref());
    }

    pub(in crate::launcher::view) fn start_app_history_session(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.clone() else {
            tracing::warn!("application_history_session_missing_live");
            return;
        };
        self.app_history.model.session_generation =
            self.app_history.model.session_generation.wrapping_add(1);
        let request = self.app_history.model.session_generation;
        tracing::debug!(request, "application_history_session_started");
        let receiver = live.open_app_history_session();
        self.poll_app_history_session(receiver, request, cx);
    }

    pub(in crate::launcher::view) fn select_rendered_history_item(
        &mut self,
        index: usize,
        id: &str,
    ) -> bool {
        self.screen == Screen::ApplicationHistory
            && self.app_history.model.select_rendered_item(index, id)
    }

    pub(in crate::launcher::view) fn use_selected_history_item(&mut self, cx: &mut Context<Self>) {
        if let (Some(live), Some(item)) =
            (self.live.clone(), self.app_history.model.item_for_action())
        {
            if !item.can_open {
                let unsupported_vault = item.kind == "directory";
                self.copy_selected_history_item(cx);
                if unsupported_vault {
                    self.set_notice(
                        "Opening an Obsidian vault in a specific installation is not supported on Windows.",
                        components::NoticeKind::Warning,
                    );
                }
                return;
            }
            let session_generation = self.app_history.model.session_generation;
            let receiver = live.use_app_history_item(item.id.clone(), false);
            self.poll_screen_host(
                receiver,
                move |this| {
                    this.screen == Screen::ApplicationHistory
                        && this.app_history.model.session_generation == session_generation
                },
                |_, (), _| {},
                cx,
            );
            self.set_notice(l10n::open(self.locale), components::NoticeKind::Info);
            cx.notify();
        }
    }

    pub(in crate::launcher::view) fn copy_selected_history_item(&mut self, cx: &mut Context<Self>) {
        if let (Some(live), Some(item)) =
            (self.live.clone(), self.app_history.model.item_for_action())
        {
            let session_generation = self.app_history.model.session_generation;
            let item_id = item.id.clone();
            let receiver = live.use_app_history_item(item_id.clone(), true);
            self.poll_screen_host(
                receiver,
                move |this| {
                    this.screen == Screen::ApplicationHistory
                        && this.app_history.model.session_generation == session_generation
                },
                move |this, (), _| {
                    if this
                        .app_history
                        .model
                        .selected_item()
                        .is_some_and(|item| item.id == item_id)
                    {
                        this.set_notice(l10n::copied(this.locale), components::NoticeKind::Success);
                    }
                },
                cx,
            );
            self.notice = None;
            self.show_hud_toast(
                l10n::copied(self.locale),
                IconName::Check,
                components::NoticeKind::Success,
                cx,
            );
            cx.notify();
        }
    }

    pub(in crate::launcher::view) fn request_app_history_object_actions(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let (Some(live), Some(session_id), Some(item)) = (
            self.live.clone(),
            self.live_state.session_id,
            self.app_history.model.item_for_action().cloned(),
        ) else {
            return;
        };
        if !item.can_open {
            return;
        }
        self.notice = None;
        let revision = self.model.revision;
        let request = self
            .app_history
            .model
            .begin_object_actions_request(item.id.clone(), revision);
        self.app_history
            .actions_scroll
            .set_offset(gpui_kit::Point::default());
        let item_id = item.id;
        let receiver = live.app_history_object_actions(session_id, revision, item_id.clone());
        self.poll_host_result(
            receiver,
            move |this, result, _| {
                if this.screen != Screen::ApplicationHistory {
                    return;
                }
                match result {
                    Ok(actions) => {
                        if this
                            .app_history
                            .model
                            .apply_object_actions(request, &item_id, revision, actions)
                        {
                            this.app_history
                                .actions_scroll
                                .scroll_to_item(this.app_history.model.object_action_selected);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "app_history_object_actions_failed");
                        if this.app_history.model.fail_object_actions(request) {
                            this.set_notice(
                                l10n::app_history_operation_failed(this.locale),
                                components::NoticeKind::Error,
                            );
                        }
                    }
                }
            },
            cx,
        );
        cx.notify();
    }

    fn set_app_history_menu_flags(
        &mut self,
        page_actions: bool,
        fallback_actions: bool,
        cx: &mut Context<Self>,
    ) {
        self.app_history.model.close_object_actions();
        self.app_history.model.page_actions_open = page_actions;
        self.app_history.model.fallback_actions_open = fallback_actions;
        self.app_history.model.fallback_action_selected = 0;
        self.notice = None;
        cx.notify();
    }

    pub(in crate::launcher::view) fn toggle_app_history_page_actions(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.set_app_history_menu_flags(!self.app_history.model.page_actions_open, false, cx);
    }

    pub(in crate::launcher::view) fn open_fallback_app_history_actions(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.set_app_history_menu_flags(false, true, cx);
    }

    pub(in crate::launcher::view) fn toggle_fallback_app_history_actions(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.set_app_history_menu_flags(false, !self.app_history.model.fallback_actions_open, cx);
    }

    pub(in crate::launcher::view) fn execute_fallback_app_history_action(
        &mut self,
        action: usize,
        cx: &mut Context<Self>,
    ) {
        self.app_history.model.fallback_actions_open = false;
        self.app_history.model.fallback_action_selected = 0;
        match action {
            0 => self.copy_selected_history_item(cx),
            1 => self.request_app_history_refresh(cx),
            _ => {}
        }
    }

    pub(in crate::launcher::view) fn refresh_app_history_from_page_menu(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.app_history.model.page_actions_open = false;
        self.request_app_history_refresh(cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn execute_rendered_history_action(
        &mut self,
        generation: u64,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::ApplicationHistory
            || self.app_history.model.loading
            || self.app_history.model.action_menu_generation() != generation
        {
            return;
        }
        if self.app_history.model.fallback_actions_open {
            self.execute_fallback_app_history_action(index, cx);
        } else if self.app_history.model.object_actions_active {
            self.app_history.model.object_action_selected = index;
            self.execute_selected_app_history_action(cx);
        }
    }

    pub(in crate::launcher::view) fn execute_selected_app_history_action(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.app_history.model.object_action_selected
            >= self.app_history.model.object_actions.len()
        {
            if self.app_history.model.object_actions_fallback_copy()
                && self.app_history.model.object_action_selected
                    == self.app_history.model.object_actions.len()
            {
                self.copy_selected_history_item(cx);
                return;
            }
            self.request_app_history_refresh(cx);
            return;
        }
        let Some(action) = self.app_history.model.selected_object_action().cloned() else {
            return;
        };
        if !action.enabled {
            return;
        }
        let Some(live) = self.live.clone() else {
            return;
        };
        let revision = self.model.revision;
        self.app_history.model.close_object_actions();
        let receiver = live.execute(revision, action.id);
        self.poll_action_result(receiver, cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn handle_app_history_overlay_keys(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if self.screen != Screen::ApplicationHistory || input.modifiers.modified {
            return KeyFlow::Continue;
        }
        if self.app_history.model.fallback_actions_open {
            match input.key {
                "down" | "up" => {
                    self.app_history.model.fallback_action_selected =
                        1 - self.app_history.model.fallback_action_selected;
                }
                "enter" | "return" => {
                    self.execute_fallback_app_history_action(
                        self.app_history.model.fallback_action_selected,
                        cx,
                    );
                }
                "escape" => self.app_history.model.fallback_actions_open = false,
                _ => return KeyFlow::Handled,
            }
            cx.notify();
            return KeyFlow::Handled;
        }
        if self.app_history.model.page_actions_open {
            match input.key {
                "enter" | "return" => self.refresh_app_history_from_page_menu(cx),
                "escape" => self.app_history.model.page_actions_open = false,
                "down" | "up" => {}
                _ => return KeyFlow::Handled,
            }
            cx.notify();
            return KeyFlow::Handled;
        }
        if self.app_history.model.object_actions_active {
            let scroll = self.app_history.actions_scroll.clone();
            return self.handle_action_menu_key(
                input.key,
                &scroll,
                |this, down| {
                    if down {
                        this.app_history.model.select_object_action_next();
                    } else {
                        this.app_history.model.select_object_action_previous();
                    }
                    this.app_history.model.object_action_selected
                },
                |this, cx| {
                    this.execute_selected_app_history_action(cx);
                    true
                },
                |this| this.app_history.model.close_object_actions(),
                cx,
            );
        }
        KeyFlow::Continue
    }

    pub(in crate::launcher::view) fn handle_app_history_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match input.key {
            "pageup" | "pagedown" => {
                let height = self.app_history.scroll_base().bounds().size.height;
                let count = self.app_history.model.items.len();
                let step = (f32::from(height) / 64.).floor().clamp(1., 100.) as usize;
                let target = if input.key == "pageup" {
                    self.app_history.model.selected.saturating_sub(step)
                } else {
                    self.app_history
                        .model
                        .selected
                        .saturating_add(step)
                        .min(count.saturating_sub(1))
                };
                self.app_history.model.close_object_actions();
                self.select_and_reveal(
                    |this| {
                        this.app_history.model.selected = target;
                        target
                    },
                    cx,
                );
            }
            "down" | "up" => {
                let down = input.key == "down";
                self.select_and_reveal(
                    |this| {
                        if down {
                            this.app_history.model.select_next();
                        } else {
                            this.app_history.model.select_previous();
                        }
                        this.app_history.model.selected
                    },
                    cx,
                );
            }
            "enter" | "return" => self.use_selected_history_item(cx),
            "escape" => self.clear_query_or_go_back(
                !self.app_history.model.query.is_empty(),
                |this, window, cx| {
                    this.app_history.clear_input(window, cx);
                    this.app_history.model.set_query(String::new());
                    this.schedule_app_history_search(cx);
                },
                window,
                cx,
            ),
            _ => {}
        }
    }
}
