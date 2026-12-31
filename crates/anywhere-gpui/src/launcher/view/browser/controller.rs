use super::*;
use crate::host::{BrowserActionResult, HostRequest};
use crate::host::{
    BrowserKind, BrowserWorkbenchAvailability, BrowserWorkbenchMode, BrowserWorkbenchQueryRequest,
    BrowserWorkbenchRouteInput, BrowserWorkbenchViewSnapshot,
};

impl LauncherView {
    pub(in crate::launcher::view) fn open_browser_workbench(
        &mut self,
        input: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_browser_workbench(cx);
        let route = serde_json::from_str::<BrowserWorkbenchRouteInput>(input).ok();
        let browser = route
            .as_ref()
            .map(|r| r.browser)
            .unwrap_or(BrowserKind::Chrome);
        let mode = route
            .as_ref()
            .map(|r| r.mode)
            .unwrap_or(BrowserWorkbenchMode::Tabs);
        self.browser.model.begin_open(browser, mode);
        self.browser.clear_input(window, cx);
        self.browser
            .set_placeholder(self.browser_search_placeholder(), window, cx);
        self.open_screen(Screen::BrowserWorkbench, window, cx);
        if let Some(live) = &self.live {
            match live.open_browser_session() {
                Ok(session) => {
                    self.browser.model.session_id = Some(session);
                    self.request_browser_query(cx);
                }
                Err(error) => {
                    self.browser
                        .model
                        .fail(self.browser.model.revision, format!("{error:#}"));
                }
            }
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn close_browser_workbench(&mut self, _cx: &mut Context<Self>) {
        self.browser.close(self.live.as_deref());
    }

    pub(in crate::launcher::view) fn select_browser_kind(
        &mut self,
        browser: BrowserKind,
        cx: &mut Context<Self>,
    ) {
        if self.browser.model.set_browser(browser) {
            self.request_browser_query(cx);
            cx.notify();
        }
    }

    pub(in crate::launcher::view) fn cycle_browser_mode(
        &mut self,
        backwards: bool,
        cx: &mut Context<Self>,
    ) {
        let modes = self.browser.model.available_modes();
        if modes.is_empty() {
            return;
        }
        let current = modes
            .iter()
            .position(|m| *m == self.browser.model.mode)
            .unwrap_or(0) as isize;
        let step = if backwards { -1 } else { 1 };
        let next = (current + step).rem_euclid(modes.len() as isize) as usize;
        self.select_browser_mode(modes[next], cx);
    }

    pub(in crate::launcher::view) fn select_browser_mode(
        &mut self,
        mode: BrowserWorkbenchMode,
        cx: &mut Context<Self>,
    ) {
        if self.browser.model.set_mode(mode) {
            let placeholder = self.browser_search_placeholder();
            let window_handle = self.window_handle;
            if let Some(editor) = self.browser.editor().cloned() {
                let _ = cx.update_window(window_handle, |_, window, cx| {
                    editor.update(cx, |input, cx| {
                        input.set_placeholder(placeholder, window, cx);
                    });
                });
            }
            self.request_browser_query(cx);
            cx.notify();
        }
    }

    pub(in crate::launcher::view) fn select_browser_profile(
        &mut self,
        profile_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.browser.model.set_profile_id(profile_id) {
            self.request_browser_query(cx);
            cx.notify();
        }
    }

    pub(in crate::launcher::view) fn schedule_browser_query(&mut self, cx: &mut Context<Self>) {
        let revision = self.browser.model.next_query_revision();
        self.browser.pending.schedule(
            Duration::from_millis(90),
            cx,
            move |this, pending_rev, cx| {
                if !this.browser.pending.take_if_current(pending_rev)
                    || this.screen != Screen::BrowserWorkbench
                    || !this.presence.presented
                    || this.browser.model.revision != revision
                {
                    return;
                }
                this.query_browser_revision(revision, cx);
            },
        );
    }

    pub(in crate::launcher::view) fn request_browser_query(&mut self, cx: &mut Context<Self>) {
        self.browser.pending.cancel();
        let revision = self.browser.model.next_query_revision();
        self.query_browser_revision(revision, cx);
    }

    fn query_browser_revision(&mut self, revision: u64, cx: &mut Context<Self>) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let Some(session) = self.browser.model.session_id else {
            return;
        };
        self.browser.pending.record_dispatched();
        let request = BrowserWorkbenchQueryRequest {
            session,
            revision,
            browser: self.browser.model.browser,
            mode: self.browser.model.mode,
            profile_id: (self.browser.model.mode != BrowserWorkbenchMode::Tabs)
                .then(|| self.browser.model.profile_id.clone())
                .flatten(),
            query: self.browser.model.query.clone(),
        };
        let receiver = live.query_browser_workbench(request);
        self.poll_browser_query(receiver, revision, cx);
    }

    pub(in crate::launcher::view) fn poll_browser_query(
        &mut self,
        receiver: HostRequest<BrowserWorkbenchViewSnapshot>,
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        self.poll_tool_request(
            receiver,
            move |this| {
                this.screen == Screen::BrowserWorkbench
                    && this.presence.presented
                    && this.browser.model.revision == revision
            },
            move |this, result, _| {
                this.browser.pending.record_accepted();
                match result {
                    Ok(snapshot) => {
                        if this.browser.model.apply_snapshot(snapshot) {
                            this.reveal_result_row(this.browser.model.selected);
                            this.clear_notice();
                        }
                    }
                    Err(error) => {
                        let message =
                            error.unwrap_or_else(|| "browser workbench query closed".into());
                        this.browser.model.fail(revision, message);
                    }
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn run_browser_primary_action(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.browser.model.primary_action() else {
            return;
        };
        self.execute_browser_row_action(action, cx);
    }

    pub(in crate::launcher::view) fn execute_browser_row_action(
        &mut self,
        action: BrowserRowAction,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::BrowserWorkbench
            || !self.browser.model.actions_for_selected().contains(&action)
        {
            return;
        }
        let Some(item) = self.browser.model.selected_item().cloned() else {
            return;
        };
        self.browser.model.close_actions();
        if action == BrowserRowAction::CloseTab {
            self.browser.model.close_confirmation = Some(super::model::BrowserClosePrompt {
                item,
                buttons: [cx.focus_handle(), cx.focus_handle()],
            });
            self.defer_on_window(cx, |this, window, cx| {
                if let Some(prompt) = &this.browser.model.close_confirmation {
                    prompt.buttons[0].focus(window, cx);
                }
            });
            cx.notify();
            return;
        }
        let Some(live) = self.live.clone() else {
            return;
        };
        let receiver = match action {
            BrowserRowAction::ActivateTab => {
                let Some(target) = item.tab_target else {
                    return;
                };
                live.activate_browser_tab(target)
            }
            BrowserRowAction::CloseTab => return,
            BrowserRowAction::OpenInProfile => {
                live.open_browser_entry(item.browser, item.profile_id, item.url, false)
            }
            BrowserRowAction::OpenInDefault => {
                live.open_browser_entry(item.browser, None, item.url, true)
            }
            BrowserRowAction::CopyUrl => live.copy_browser_url(item.url),
        };
        self.poll_browser_action(receiver, cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn confirm_close_browser_tab(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.browser.model.close_confirmation.take() else {
            return;
        };
        self.restore_browser_search_focus(cx);
        let item = prompt.item;
        let (Some(live), Some(target)) = (self.live.clone(), item.tab_target) else {
            cx.notify();
            return;
        };
        let receiver = live.close_browser_tab(item.id, target);
        self.poll_browser_action(receiver, cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn cancel_close_browser_tab(&mut self, cx: &mut Context<Self>) {
        if self.browser.model.close_confirmation.take().is_some() {
            self.restore_browser_search_focus(cx);
            cx.notify();
        }
    }

    fn restore_browser_search_focus(&self, cx: &mut Context<Self>) {
        self.defer_on_window(cx, |this, window, cx| {
            if this.screen == Screen::BrowserWorkbench && !this.page_actions_visible() {
                this.focus_page_editor(window, cx);
            }
        });
    }

    fn poll_browser_action(
        &mut self,
        receiver: HostRequest<BrowserActionResult>,
        cx: &mut Context<Self>,
    ) {
        let session = self.browser.model.session_id;
        self.poll_tool_request(
            receiver,
            move |this| {
                this.screen == Screen::BrowserWorkbench
                    && this.presence.presented
                    && this.browser.model.session_id == session
            },
            |this, result, cx| match result {
                Ok(BrowserActionResult::Copied) => {
                    this.show_hud_toast(
                        l10n::browser_url_copied(this.locale),
                        IconName::Copy,
                        components::NoticeKind::Success,
                        cx,
                    );
                }
                Ok(BrowserActionResult::Opened) => {
                    this.finish_native_list(Screen::BrowserWorkbench, cx)
                }
                Ok(BrowserActionResult::Closed(id)) => {
                    this.browser.model.remove_closed_tab(&id);
                    this.show_hud_toast(
                        l10n::browser_tab_closed(this.locale),
                        IconName::Check,
                        components::NoticeKind::Success,
                        cx,
                    );
                    this.request_browser_query(cx);
                }
                Err(error) => {
                    let message = error.unwrap_or_else(|| "browser workbench action closed".into());
                    this.set_notice(message, components::NoticeKind::Error);
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn toggle_browser_actions(&mut self, cx: &mut Context<Self>) {
        if self.browser.model.actions_open {
            self.browser.model.close_actions();
        } else {
            self.browser.model.open_actions();
        }
        self.browser
            .actions_scroll
            .set_offset(gpui_kit::Point::default());
        cx.notify();
    }

    pub(in crate::launcher::view) fn handle_browser_overlay_keys(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if self.screen != Screen::BrowserWorkbench || input.modifiers.modified {
            return KeyFlow::Continue;
        }
        if self.browser.model.close_confirmation.is_some() {
            if input.key == "escape" {
                self.cancel_close_browser_tab(cx);
                return KeyFlow::Handled;
            }
            return KeyFlow::Continue;
        }
        if !self.browser.model.actions_open {
            return KeyFlow::Continue;
        }
        let scroll = self.browser.actions_scroll.clone();
        self.handle_action_menu_key(
            input.key,
            &scroll,
            |this, down| this.browser.model.step_action(down),
            |this, cx| {
                if let Some(action) = this.browser.model.selected_action() {
                    this.execute_browser_row_action(action, cx);
                }
                false
            },
            |this| this.browser.model.close_actions(),
            cx,
        )
    }

    pub(in crate::launcher::view) fn handle_browser_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.browser.model.close_confirmation.is_some() {
            return;
        }
        match input.key {
            "down" | "up" if !input.modifiers.modified => {
                self.select_and_reveal(|this| this.browser.model.step_row(input.key == "down"), cx);
            }
            "tab" if !input.modifiers.modified => {
                self.cycle_browser_mode(false, cx);
            }
            "enter" | "return" if !input.modifiers.modified => {
                self.run_browser_primary_action(cx);
            }
            "escape" => self.clear_query_or_go_back(
                !self.browser.model.query.is_empty(),
                |this, window, cx| {
                    this.browser.clear_input(window, cx);
                    this.browser.model.set_query(String::new());
                    this.schedule_browser_query(cx);
                },
                window,
                cx,
            ),
            _ => {}
        }
    }

    pub(in crate::launcher::view) fn browser_search_placeholder(&self) -> String {
        match self.browser.model.mode {
            BrowserWorkbenchMode::Tabs => l10n::browser_search_tabs_placeholder(self.locale),
            BrowserWorkbenchMode::Bookmarks => {
                l10n::browser_search_bookmarks_placeholder(self.locale)
            }
            BrowserWorkbenchMode::History => l10n::browser_search_history_placeholder(self.locale),
        }
    }

    pub(in crate::launcher::view) fn browser_availability_message(
        &self,
    ) -> Option<(IconName, String, Option<String>)> {
        let name = self.browser.model.browser.display_name();
        match &self.browser.model.availability {
            BrowserWorkbenchAvailability::Ready => None,
            BrowserWorkbenchAvailability::NotRunning => Some((
                IconName::Globe,
                l10n::browser_not_running(self.locale, name),
                Some(l10n::browser_not_running_hint(self.locale, name)),
            )),
            BrowserWorkbenchAvailability::PermissionDenied => Some((
                IconName::Settings,
                l10n::browser_permission_denied(self.locale),
                Some(l10n::browser_permission_denied_hint(self.locale, name)),
            )),
            BrowserWorkbenchAvailability::UnsupportedPlatform => Some((
                IconName::Info,
                l10n::browser_tabs_unsupported(self.locale),
                Some(l10n::browser_tabs_unsupported_hint(self.locale, name)),
            )),
            BrowserWorkbenchAvailability::NoProfiles => Some((
                IconName::Folder,
                l10n::browser_no_profiles(self.locale, name),
                Some(l10n::browser_no_profiles_hint(self.locale)),
            )),
            BrowserWorkbenchAvailability::Disabled => Some((
                IconName::CircleX,
                l10n::browser_disabled_notice(self.locale, name),
                None,
            )),
            BrowserWorkbenchAvailability::Unavailable { reason } => Some((
                IconName::TriangleAlert,
                reason.clone(),
                Some(l10n::return_to_launcher_and_try_again(self.locale)),
            )),
            BrowserWorkbenchAvailability::Stale => None,
        }
    }
}
