//! Launcher query dispatch, action results, and tool routing.
use super::*;

impl LauncherView {
    pub(super) fn request_live_update(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.clone() else {
            self.resize_current_window(cx);
            return;
        };
        if self.model.object_actions_active {
            return;
        }
        self.file_search.cancel_page();
        self.live_state.request_revision = self
            .live_state
            .request_revision
            .max(self.model.revision)
            .saturating_add(1);
        let revision = self.live_state.request_revision;
        if let Some(gate) = &mut self.live_state.snapshot_gate {
            gate.begin_request(revision);
        }
        let receiver = if self.screen == Screen::FileSearch {
            live.update_file_input(self.model.query.clone(), revision, self.file_search.filter)
        } else {
            live.update_input(
                self.model.query.clone(),
                revision,
                self.model.selected_scope.clone(),
                self.input_mode,
            )
        };
        self.begin_stream(receiver, cx);
        self.live_state.awaiting_query_layout = self.screen == Screen::Launcher
            && self.live_state.snapshot_gate.is_some()
            && self.model.query_differs_from_snapshot();
    }

    pub(super) fn activate_selection(&mut self, cx: &mut Context<Self>) {
        if self.model.object_actions_active
            && self.object_panel.as_ref().is_some_and(|panel| !panel.ready)
        {
            return;
        }
        self.cancel_activation_prefill();
        if self.screen == Screen::FileSearch && !self.file_search.browsing {
            return;
        }
        if self.model.open_selected_menu() {
            self.notice = None;
            self.resize_current_window(cx);
            cx.notify();
            return;
        }
        if let (Some(live), Some(row)) = (
            self.live.clone(),
            self.model.selected_row().map(std::borrow::Cow::into_owned),
        ) {
            if row.enabled {
                self.set_notice(
                    l10n::running_action(self.locale, &row.title),
                    components::NoticeKind::Info,
                );
                let receiver = live.execute(self.model.revision, row.id.to_string());
                self.poll_action_result(receiver, cx);
                self.resize_current_window(cx);
                cx.notify();
                return;
            }
        }
        let message = match self.model.selected_row() {
            Some(row) if row.enabled => l10n::execution_bridge_pending(self.locale, &row.title),
            Some(row) => l10n::action_unavailable_title(self.locale, &row.title),
            None => l10n::no_action_selected(self.locale),
        };
        self.set_notice(message, components::NoticeKind::Warning);
        self.resize_current_window(cx);
        cx.notify();
    }

    pub(super) fn handle_action_result(&mut self, result: &anywhere_protocol::ActionResult) {
        if self.model.object_actions_active {
            self.model.hide_object_actions();
        }
        self.set_notice(
            action_result_message(result, self.locale),
            action_result_notice_kind(result),
        );
    }

    pub(super) fn finish_action_result(
        &mut self,
        result: &anywhere_protocol::ActionResult,
        destination_requested: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.handle_action_result(result);
        let task_result = result.succeeded() && result.execution_session_id.is_some();
        let open_tasks = task_result && result.warning.is_none() && !destination_requested;
        if open_tasks {
            if let Some(task_id) = result.execution_session_id.clone() {
                cx.emit(LauncherEvent::OpenTasks(task_id));
            }
        }
        let dismiss = if open_tasks {
            true
        } else if task_result && result.warning.is_some() {
            false
        } else {
            result.close_window
        };
        let dismiss = dismiss && self.kind != ViewKind::ToolWindow;
        if dismiss {
            self.prepare_hide(cx);
        } else {
            self.resize_current_window(cx);
        }
        cx.notify();
        dismiss
    }

    pub(super) fn open_action_destination(
        &mut self,
        destination: anywhere_protocol::HostView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match destination {
            anywhere_protocol::HostView::WebPackageReview { path } => {
                self.open_package_review(path.into(), window, cx);
            }
            anywhere_protocol::HostView::FileSearch => {
                self.capture_parent_workspace(cx);
                self.model.set_query(String::new());
                if let Some(input) = &self.input {
                    set_input_value(input, "", window, cx);
                }
                self.open_screen(Screen::FileSearch, window, cx);
            }
            anywhere_protocol::HostView::WebPlugin { invocation_id } => {
                self.close_web_surface(cx);
                self.web_surface.invocation_id = Some(invocation_id.clone());
                self.open_screen(Screen::WebTool, window, cx);
                if let Some(live) = self.live.clone() {
                    let receiver = live.open_web_document(invocation_id, None);
                    self.poll_web_document(receiver, cx);
                }
            }
            anywhere_protocol::HostView::WebList { invocation_id } => {
                self.open_web_list(invocation_id, window, cx);
            }
            anywhere_protocol::HostView::NativeTool { id, input } => match id.as_str() {
                "clipboard.history" => self.open_screen(Screen::Clipboard, window, cx),
                "clipboard.shelf" => cx.emit(LauncherEvent::OpenClipboardShelf),
                "application.history" => {
                    if let Ok(route) = serde_json::from_str::<
                        anywhere_core::features::application_history::model::PageInput,
                    >(&input)
                    {
                        tracing::debug!(
                            source_id = %route.source_id,
                            "application_history_destination_opened"
                        );
                        self.app_history.model.selected_source = Some(route.source_id);
                        self.app_history.model.reset_selection();
                    } else {
                        tracing::warn!("application_history_destination_invalid");
                    }
                    self.open_screen(Screen::ApplicationHistory, window, cx);
                }
                "browser.workbench" => {
                    self.open_browser_workbench(&input, window, cx);
                }
                "plugin.workspace" => {
                    self.open_plugin_workspace(input, window, cx);
                }
                "text.pad" => {
                    self.open_text_pad(&input, window, cx);
                }
                _ => {
                    self.web_surface.unsupported_tool = Some((id, input));
                    self.open_screen(Screen::UnsupportedTool, window, cx);
                    cx.notify();
                }
            },
        }
    }
}

impl LauncherView {
    pub(super) fn selected_row_for_action(&self) -> Option<std::borrow::Cow<'_, LauncherRow>> {
        if self.screen == Screen::FileSearch
            && !self.file_search.browsing
            && !self.model.object_actions_active
        {
            return None;
        }
        self.model.selected_row()
    }
}

impl LauncherView {
    pub(super) fn browse_selected_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.model.open_selected_menu() {
            return false;
        }
        self.notice = None;
        self.resize_current_window(cx);
        cx.notify();
        true
    }
}
