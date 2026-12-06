use super::*;
use crate::host::HostRequest;
use anywhere_protocol::web_plugin::WebListSnapshot;

impl LauncherView {
    pub(in crate::launcher::view) fn open_web_list(
        &mut self,
        invocation_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_web_list(cx);
        self.web_list.model.begin_open(invocation_id);
        self.web_list.clear_input(window, cx);
        self.open_screen(Screen::WebList, window, cx);
        self.request_web_list_query(cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn close_web_list(&mut self, _cx: &mut Context<Self>) {
        self.web_list.close(self.live.as_deref());
    }

    pub(in crate::launcher::view) fn schedule_web_list_query(&mut self, cx: &mut Context<Self>) {
        let revision = self.web_list.model.next_query_revision();
        let Some(invocation_id) = self.web_list.model.invocation_id.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::WebList
                    || !this.presence.presented
                    || this.web_list.model.invocation_id.as_deref() != Some(invocation_id.as_str())
                    || this.web_list.model.revision != revision
                {
                    return;
                }
                this.query_web_list_revision(invocation_id, revision, cx);
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn request_web_list_query(&mut self, cx: &mut Context<Self>) {
        let revision = self.web_list.model.next_query_revision();
        let Some(invocation_id) = self.web_list.model.invocation_id.clone() else {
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
        let query = self.web_list.model.query.clone();
        let receiver = live.query_web_list(invocation_id.clone(), query, revision);
        self.poll_web_list(receiver, invocation_id, revision, cx);
    }

    pub(in crate::launcher::view) fn poll_web_list(
        &mut self,
        receiver: HostRequest<WebListSnapshot>,
        invocation_id: String,
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("web list channel closed".to_owned()));
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::WebList
                    || !this.presence.presented
                    || this.web_list.model.invocation_id.as_deref() != Some(invocation_id.as_str())
                    || this.web_list.model.revision != revision
                {
                    return;
                }
                match result {
                    Ok(snapshot) => {
                        if this.web_list.model.apply_snapshot(snapshot) {
                            this.reveal_result_row(this.web_list.model.selected);
                            this.clear_notice();
                        }
                    }
                    Err(error) => {
                        this.web_list.model.fail(&invocation_id, revision, error);
                    }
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
            self.web_list.model.selected_item().cloned(),
            self.web_list.model.primary_action().cloned(),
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
            (self.live.clone(), self.web_list.model.invocation_id.clone())
        else {
            return;
        };
        let revision = self.web_list.model.revision;
        if self.screen != Screen::WebList
            || !self.web_list.model.can_execute(revision)
            || !self.web_list.model.selected_item().is_some_and(|item| {
                item.id == item_id && item.actions.iter().any(|action| action.id == action_id)
            })
        {
            return;
        }
        self.web_list.model.close_actions();
        let receiver =
            live.execute_web_list_action(invocation_id.clone(), revision, item_id, action_id);
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("web list action channel closed".to_owned()));
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::WebList
                    || !this.presence.presented
                    || this.web_list.model.invocation_id.as_deref() != Some(invocation_id.as_str())
                    || this.web_list.model.revision != revision
                {
                    return;
                }
                match result {
                    Ok(outcome) => {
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
                    Err(error) => {
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::launcher::view) fn toggle_web_list_actions(&mut self, cx: &mut Context<Self>) {
        if self.web_list.model.actions_open {
            self.web_list.model.close_actions();
        } else {
            self.web_list.model.open_actions();
        }
        self.web_list
            .actions_scroll
            .set_offset(gpui_kit::Point::default());
        cx.notify();
    }

    pub(in crate::launcher::view) fn handle_web_list_overlay_keys(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if self.screen != Screen::WebList
            || !self.web_list.model.actions_open
            || input.modifiers.modified
        {
            return KeyFlow::Continue;
        }
        match input.key {
            "down" => {
                self.web_list.model.select_action_next();
                self.web_list
                    .actions_scroll
                    .scroll_to_item(self.web_list.model.action_selected);
            }
            "up" => {
                self.web_list.model.select_action_previous();
                self.web_list
                    .actions_scroll
                    .scroll_to_item(self.web_list.model.action_selected);
            }
            "enter" | "return" => {
                if let (Some(item), Some(action)) = (
                    self.web_list.model.selected_item().cloned(),
                    self.web_list.model.selected_action().cloned(),
                ) {
                    self.execute_web_list_item_action(item.id, action.id, cx);
                    return KeyFlow::Handled;
                }
            }
            "escape" => self.web_list.model.close_actions(),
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
                self.web_list.model.select_next();
                self.reveal_result_row(self.web_list.model.selected);
                cx.notify();
            }
            "up" => {
                self.web_list.model.select_previous();
                self.reveal_result_row(self.web_list.model.selected);
                cx.notify();
            }
            "enter" | "return" => self.run_web_list_primary_action(cx),
            "escape" => {
                if !self.web_list.model.query.is_empty() {
                    self.web_list.clear_input(window, cx);
                    self.web_list.model.set_query(String::new());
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
