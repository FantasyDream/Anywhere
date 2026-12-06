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
        use BrowserWorkbenchMode::{Bookmarks, History, Tabs};
        let mode = match (self.browser.model.mode, backwards) {
            (Tabs, false) | (History, true) => Bookmarks,
            (Bookmarks, false) | (Tabs, true) => History,
            (History, false) | (Bookmarks, true) => Tabs,
        };
        self.select_browser_mode(mode, cx);
    }

    pub(in crate::launcher::view) fn select_browser_mode(
        &mut self,
        mode: BrowserWorkbenchMode,
        cx: &mut Context<Self>,
    ) {
        if self.browser.model.set_mode(mode) {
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
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(90))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::BrowserWorkbench
                    || !this.presence.presented
                    || this.browser.model.revision != revision
                {
                    return;
                }
                this.query_browser_revision(revision, cx);
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn request_browser_query(&mut self, cx: &mut Context<Self>) {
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
        let request = BrowserWorkbenchQueryRequest {
            session,
            revision,
            browser: self.browser.model.browser,
            mode: self.browser.model.mode,
            profile_id: self.browser.model.profile_id.clone(),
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
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("browser workbench query closed".into()));
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::BrowserWorkbench
                    || !this.presence.presented
                    || this.browser.model.revision != revision
                {
                    return;
                }
                match result {
                    Ok(snapshot) => {
                        if this.browser.model.apply_snapshot(snapshot) {
                            this.reveal_result_row(this.browser.model.selected);
                            this.clear_notice();
                        }
                    }
                    Err(error) => {
                        this.browser.model.fail(revision, error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
            self.browser.model.close_confirmation = Some(item);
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
        let Some(item) = self.browser.model.close_confirmation.take() else {
            return;
        };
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
            cx.notify();
        }
    }

    fn poll_browser_action(
        &mut self,
        receiver: HostRequest<BrowserActionResult>,
        cx: &mut Context<Self>,
    ) {
        let session = self.browser.model.session_id;
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("browser workbench action closed".into()));
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::BrowserWorkbench
                    || !this.presence.presented
                    || this.browser.model.session_id != session
                {
                    return;
                }
                match result {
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
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
            match input.key {
                "enter" | "return" => self.confirm_close_browser_tab(cx),
                "escape" => self.cancel_close_browser_tab(cx),
                _ => {}
            }
            return KeyFlow::Handled;
        }
        if !self.browser.model.actions_open {
            return KeyFlow::Continue;
        }
        match input.key {
            "down" => {
                self.browser.model.select_action_next();
                self.browser
                    .actions_scroll
                    .scroll_to_item(self.browser.model.action_selected);
            }
            "up" => {
                self.browser.model.select_action_previous();
                self.browser
                    .actions_scroll
                    .scroll_to_item(self.browser.model.action_selected);
            }
            "enter" | "return" => {
                if let Some(action) = self.browser.model.selected_action() {
                    self.execute_browser_row_action(action, cx);
                    return KeyFlow::Handled;
                }
            }
            "escape" => self.browser.model.close_actions(),
            _ => return KeyFlow::Handled,
        }
        cx.notify();
        KeyFlow::Handled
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
            "down" if !input.modifiers.modified => {
                self.browser.model.select_next();
                self.reveal_result_row(self.browser.model.selected);
                cx.notify();
            }
            "up" if !input.modifiers.modified => {
                self.browser.model.select_previous();
                self.reveal_result_row(self.browser.model.selected);
                cx.notify();
            }
            "tab" if !input.modifiers.modified => {
                self.cycle_browser_mode(false, cx);
            }
            "enter" | "return" if !input.modifiers.modified => {
                self.run_browser_primary_action(cx);
            }
            "escape" => {
                if !self.browser.model.query.is_empty() {
                    self.browser.clear_input(window, cx);
                    self.browser.model.set_query(String::new());
                    self.schedule_browser_query(cx);
                    cx.notify();
                } else {
                    self.go_back(window, cx);
                }
            }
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
