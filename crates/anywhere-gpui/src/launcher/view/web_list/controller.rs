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
        self.web_list.pending.schedule(
            Duration::from_millis(80),
            cx,
            move |this, pending_rev, cx| {
                if !this.web_list.pending.take_if_current(pending_rev)
                    || this.screen != Screen::WebList
                    || !this.presence.presented
                    || this.web_list.model.invocation_id.as_deref() != Some(invocation_id.as_str())
                    || this.web_list.model.revision != revision
                {
                    return;
                }
                this.query_web_list_revision(invocation_id, revision, cx);
            },
        );
    }

    pub(in crate::launcher::view) fn request_web_list_query(&mut self, cx: &mut Context<Self>) {
        self.web_list.pending.cancel();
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
        self.web_list.pending.record_dispatched();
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
        let guard_id = invocation_id.clone();
        self.poll_tool_request(
            receiver,
            move |this| {
                this.screen == Screen::WebList
                    && this.presence.presented
                    && this.web_list.model.invocation_id.as_deref() == Some(guard_id.as_str())
                    && this.web_list.model.revision == revision
            },
            move |this, result, _| match result {
                Ok(snapshot) => {
                    if this.web_list.model.apply_snapshot(snapshot) {
                        this.web_list.pending.record_accepted();
                        this.reveal_result_row(this.web_list.model.selected);
                        this.clear_notice();
                    }
                }
                Err(error) => {
                    let message = error.unwrap_or_else(|| "web list channel closed".to_owned());
                    this.web_list.model.fail(&invocation_id, revision, message);
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn run_web_list_primary_action(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let (Some(item), Some(action)) = (
            self.web_list.model.selected_item(),
            self.web_list.model.primary_action(),
        ) else {
            return;
        };
        self.execute_web_list_item_action(item.id.clone(), action.id.clone(), cx);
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
        self.poll_tool_request(
            receiver,
            move |this| {
                this.screen == Screen::WebList
                    && this.presence.presented
                    && this.web_list.model.invocation_id.as_deref() == Some(invocation_id.as_str())
                    && this.web_list.model.revision == revision
            },
            |this, result, cx| match result {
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
                    let message =
                        error.unwrap_or_else(|| "web list action channel closed".to_owned());
                    this.set_notice(message, components::NoticeKind::Error);
                }
            },
            cx,
        );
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
        let scroll = self.web_list.actions_scroll.clone();
        self.handle_action_menu_key(
            input.key,
            &scroll,
            |this, down| this.web_list.model.step_action(down),
            |this, cx| {
                if let (Some(item), Some(action)) = (
                    this.web_list.model.selected_item(),
                    this.web_list.model.selected_action(),
                ) {
                    this.execute_web_list_item_action(item.id.clone(), action.id.clone(), cx);
                }
                false
            },
            |this| this.web_list.model.close_actions(),
            cx,
        )
    }

    pub(in crate::launcher::view) fn handle_web_list_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match input.key {
            "down" | "up" => {
                self.select_and_reveal(
                    |this| this.web_list.model.step_row(input.key == "down"),
                    cx,
                );
            }
            "enter" | "return" => self.run_web_list_primary_action(cx),
            "escape" => self.clear_query_or_go_back(
                !self.web_list.model.query.is_empty(),
                |this, window, cx| {
                    this.web_list.clear_input(window, cx);
                    this.web_list.model.set_query(String::new());
                    this.schedule_web_list_query(cx);
                },
                window,
                cx,
            ),
            _ => {}
        }
    }
}
