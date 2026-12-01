use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn open_web_list(
        &mut self,
        invocation_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_web_list(cx);
        self.web_list.begin_open(invocation_id);
        set_input_value(&self.web_list_input, "", window, cx);
        self.open_screen(Screen::WebList, window, cx);
        self.request_web_list_query(cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn close_web_list(&mut self, _cx: &mut Context<Self>) {
        let previous = self.web_list.invocation_id.clone();
        self.web_list.close();
        if let (Some(live), Some(invocation_id)) = (self.live.clone(), previous) {
            let _ = live.close_web_list(invocation_id);
        }
    }

    pub(in crate::launcher::view) fn schedule_web_list_query(&mut self, cx: &mut Context<Self>) {
        let revision = self.web_list.next_query_revision();
        let Some(invocation_id) = self.web_list.invocation_id.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::WebList
                    || this.web_list.invocation_id.as_deref() != Some(invocation_id.as_str())
                    || this.web_list.revision != revision
                {
                    return;
                }
                this.query_web_list_revision(invocation_id, revision, cx);
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn request_web_list_query(&mut self, cx: &mut Context<Self>) {
        let revision = self.web_list.next_query_revision();
        let Some(invocation_id) = self.web_list.invocation_id.clone() else {
            return;
        };
        self.query_web_list_revision(invocation_id, revision, cx);
    }

    fn query_web_list_revision(
        &mut self,
        invocation_id: String,
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let query = self.web_list.query.clone();
        let receiver = live.query_web_list(invocation_id.clone(), query, revision);
        self.poll_web_list(receiver, invocation_id, revision, cx);
    }

    fn poll_web_list(
        &mut self,
        mut receiver: Receiver<LiveEvent>,
        invocation_id: String,
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let event = receiver
                .recv()
                .await
                .unwrap_or_else(|| LiveEvent::Error("web list channel closed".to_owned()));
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::WebList
                    || this.web_list.invocation_id.as_deref() != Some(invocation_id.as_str())
                    || this.web_list.revision != revision
                {
                    return;
                }
                match event {
                    LiveEvent::WebListSnapshot(snapshot) => {
                        if this.web_list.apply_snapshot(snapshot) {
                            this.reveal_result_row(this.web_list.selected);
                            this.clear_notice();
                        }
                    }
                    LiveEvent::WebListError {
                        invocation_id,
                        revision,
                        message,
                    } => {
                        this.web_list.fail(&invocation_id, revision, message);
                    }
                    LiveEvent::Error(error) => {
                        this.web_list.fail(&invocation_id, revision, error);
                    }
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn run_web_list_primary_action(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let (Some(item), Some(action)) = (
            self.web_list.selected_item().cloned(),
            self.web_list.primary_action().cloned(),
        ) else {
            return;
        };
        self.execute_web_list_item_action(item.id, action.id, cx);
    }

    pub(in crate::launcher::view) fn execute_web_list_item_action(
        &mut self,
        item_id: String,
        action_id: String,
        cx: &mut Context<Self>,
    ) {
        let (Some(live), Some(invocation_id)) =
            (self.live.clone(), self.web_list.invocation_id.clone())
        else {
            return;
        };
        let revision = self.web_list.revision;
        if self.screen != Screen::WebList
            || !self.web_list.can_execute(revision)
            || !self.web_list.selected_item().is_some_and(|item| {
                item.id == item_id && item.actions.iter().any(|action| action.id == action_id)
            })
        {
            return;
        }
        self.web_list.close_actions();
        let mut receiver =
            live.execute_web_list_action(invocation_id.clone(), revision, item_id, action_id);
        cx.spawn(async move |this, cx| {
            let event = receiver
                .recv()
                .await
                .unwrap_or_else(|| LiveEvent::Error("web list action channel closed".to_owned()));
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::WebList
                    || !this.presence.presented
                    || this.web_list.invocation_id.as_deref() != Some(invocation_id.as_str())
                    || this.web_list.revision != revision
                {
                    return;
                }
                match event {
                    LiveEvent::WebListActionResult { outcome, .. } => {
                        if outcome.close_window {
                            this.finish_native_list(Screen::WebList, cx);
                        } else {
                            if let Some(message) = outcome.message {
                                this.show_hud_toast(
                                    message,
                                    IconName::Check,
                                    components::NoticeKind::Success,
                                    cx,
                                );
                            }
                            this.request_web_list_query(cx);
                        }
                    }
                    LiveEvent::Error(error) => {
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::launcher::view) fn toggle_web_list_actions(&mut self, cx: &mut Context<Self>) {
        if self.web_list.actions_open {
            self.web_list.close_actions();
        } else {
            self.web_list.open_actions();
        }
        self.scrolls
            .web_list_actions
            .set_offset(gpui_kit::Point::default());
        cx.notify();
    }

    pub(in crate::launcher::view) fn handle_web_list_overlay_keys(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if self.screen != Screen::WebList || !self.web_list.actions_open || input.modifiers.modified
        {
            return KeyFlow::Continue;
        }
        match input.key {
            "down" => {
                self.web_list.select_action_next();
                self.scrolls
                    .web_list_actions
                    .scroll_to_item(self.web_list.action_selected);
            }
            "up" => {
                self.web_list.select_action_previous();
                self.scrolls
                    .web_list_actions
                    .scroll_to_item(self.web_list.action_selected);
            }
            "enter" | "return" => {
                if let (Some(item), Some(action)) = (
                    self.web_list.selected_item().cloned(),
                    self.web_list.selected_action().cloned(),
                ) {
                    self.execute_web_list_item_action(item.id, action.id, cx);
                    return KeyFlow::Handled;
                }
            }
            "escape" => self.web_list.close_actions(),
            _ => return KeyFlow::Handled,
        }
        cx.notify();
        KeyFlow::Handled
    }

    pub(in crate::launcher::view) fn handle_web_list_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match input.key {
            "down" => {
                self.web_list.select_next();
                self.reveal_result_row(self.web_list.selected);
                cx.notify();
            }
            "up" => {
                self.web_list.select_previous();
                self.reveal_result_row(self.web_list.selected);
                cx.notify();
            }
            "enter" | "return" => self.run_web_list_primary_action(cx),
            "escape" => {
                if !self.web_list.query.is_empty() {
                    set_input_value(&self.web_list_input, "", window, cx);
                    self.web_list.set_query(String::new());
                    self.schedule_web_list_query(cx);
                    cx.notify();
                } else {
                    self.go_back(window, cx);
                }
            }
            _ => {}
        }
    }
}
