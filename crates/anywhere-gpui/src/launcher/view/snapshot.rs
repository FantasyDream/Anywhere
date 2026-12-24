//! Launcher snapshot updates and editor synchronization.
use super::*;

impl LauncherView {
    #[cfg(test)]
    pub(super) fn apply_state(
        &mut self,
        state: anywhere_protocol::LauncherState,
        cx: &mut Context<Self>,
    ) {
        self.apply_shared_state(Arc::new(state), cx);
    }

    pub(super) fn apply_shared_state(
        &mut self,
        state: Arc<anywhere_protocol::LauncherState>,
        cx: &mut Context<Self>,
    ) -> crate::launcher::LauncherApply {
        let previous_index = self.model.selected;
        let mut applied = self.model.apply_shared(state);
        let restored_selection = self
            .live_state
            .selection_to_restore
            .take()
            .is_some_and(|id| self.model.select_enabled_row_by_id(&id));
        if self.apply_pending_current_app_scope(cx) {
            applied.rows_changed = true;
        }
        if applied.input_changed {
            self.sync_launcher_editor(self.model.query.clone(), cx);
        }
        if applied.rows_changed || applied.scopes_changed {
            self.reveal_selected_scope();
        }
        if self.screen == Screen::Launcher
            && (restored_selection || self.model.selected != previous_index)
            && self.model.selection_id().is_some()
        {
            self.reveal_result_row(self.model.selected);
        }
        self.notice = None;
        self.try_start_pending_action_shortcut(cx);
        self.maybe_request_activation_prefill(cx);
        self.resume_web_surface_if_needed(cx);
        if self.screen == Screen::PluginWorkspace && self.presence.presented {
            if self.plugin_workspace.resume_pending {
                self.request_plugin_workspace_resume_snapshot(cx);
            } else {
                self.sync_plugin_workspace_context(cx);
            }
        }
        applied
    }

    pub(super) fn apply_pending_current_app_scope(&mut self, cx: &mut Context<Self>) -> bool {
        let pending_navigation =
            self.scope_selection_intent == ScopeSelectionIntent::PendingCurrentAppNavigation;
        if !matches!(
            self.scope_selection_intent,
            ScopeSelectionIntent::PendingCurrentApp
                | ScopeSelectionIntent::PendingCurrentAppNavigation
        ) || self.screen != Screen::Launcher
            || self.input_mode != InputMode::Environment
            || (!pending_navigation && !self.model.query.trim().is_empty())
            || self.model.object_actions_active
            || self.model.menu_path().is_some()
        {
            return false;
        }
        let Some(current_app) = self.model.scopes.iter().find(|scope| scope.is_current_app) else {
            tracing::debug!(
                scope_count = self.model.scopes.len(),
                query = %self.model.query,
                "launcher_current_app_scope_pending"
            );
            if pending_navigation && self.model.context_complete() {
                self.scope_selection_intent = ScopeSelectionIntent::UserControlled;
                self.model.loading = false;
                self.model.clear_rows_until_snapshot();
            }
            return false;
        };
        self.scope_selection_intent = ScopeSelectionIntent::UserControlled;
        if self.model.selected_scope.as_deref() == Some(current_app.id.as_str()) {
            return false;
        }
        tracing::debug!(
            scope_id = %current_app.id,
            scope_count = self.model.scopes.len(),
            "launcher_current_app_scope_selected"
        );
        self.model.select_scope(Some(current_app.id.clone()));
        self.model.loading = true;
        self.model.clear_rows_until_snapshot();
        self.request_live_update(cx);
        true
    }

    pub fn restore_from_tool(&mut self, cx: &mut Context<Self>) {
        let handle = self.window_handle;
        let view = cx.entity();
        cx.spawn(async move |_, cx| {
            // ShowMainWindow moves the native panel synchronously. Leave the
            // current entity update first so AppKit cannot re-enter a borrowed
            // GPUI App/Context while Tasks or another tool emits RestoreLauncher.
            cx.background_executor()
                .timer(Duration::from_millis(0))
                .await;
            let _ = handle.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.activate_from_entry(InputMode::Search, false, window, cx)
                })
            });
            crate::platform::show_main_window();
            let _ = handle.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.refocus_active_editor(window, cx);
                });
            });
        })
        .detach();
    }

    pub(super) fn begin_scope_selection_for_mode(&mut self, input_mode: InputMode) {
        self.scope_selection_intent = if input_mode == InputMode::Environment {
            ScopeSelectionIntent::PendingCurrentApp
        } else {
            ScopeSelectionIntent::UserControlled
        };
    }

    pub(super) fn begin_navigation_scope_selection(&mut self, input_mode: InputMode) {
        if input_mode != InputMode::Environment {
            self.scope_selection_intent = ScopeSelectionIntent::UserControlled;
            return;
        }
        self.scope_selection_intent = ScopeSelectionIntent::PendingCurrentAppNavigation;
        let Some(current_app) = self
            .model
            .scopes
            .iter()
            .find(|scope| scope.is_current_app)
            .cloned()
        else {
            self.model.loading = true;
            self.model.clear_rows_until_snapshot();
            return;
        };
        self.scope_selection_intent = ScopeSelectionIntent::UserControlled;
        self.model.select_scope(Some(current_app.id));
    }

    pub(super) fn mark_scope_user_controlled(&mut self) {
        self.cancel_pending_shortcut_execution();
        self.scope_selection_intent = ScopeSelectionIntent::UserControlled;
        self.cancel_activation_prefill();
    }

    pub(super) fn mark_query_user_controlled(&mut self) {
        self.cancel_activation_prefill();
        if self.scope_selection_intent == ScopeSelectionIntent::PendingCurrentApp {
            self.scope_selection_intent = ScopeSelectionIntent::UserControlled;
        }
    }

    pub(super) fn sync_launcher_editor(&mut self, value: String, cx: &mut Context<Self>) {
        let window_handle = self.window_handle;
        if self.input_mode == InputMode::Content {
            if self.content_input().read(cx).value() == value {
                return;
            }
            self._editor_sync_guard.set(true);
            let content_input = self.content_input().clone();
            let _ = cx.update_window(window_handle, |_, window, cx| {
                content_input.update(cx, |input, cx| input.set_value(value, window, cx));
            });
        } else {
            let Some(input) = self.input.clone() else {
                return;
            };
            if input.read(cx).value() == value {
                return;
            }
            self._editor_sync_guard.set(true);
            let _ = cx.update_window(window_handle, |_, window, cx| {
                input.update(cx, |input, cx| input.set_value(value, window, cx));
            });
        }
        let editor_sync_guard = self._editor_sync_guard.clone();
        cx.defer(move |_| editor_sync_guard.set(false));
    }

    pub(super) fn desired_search_placeholder(&self) -> String {
        if self.screen == Screen::FileSearch {
            return l10n::search_files_folders(self.locale);
        }
        if self.input_mode == InputMode::Content {
            return l10n::edit_captured_content(self.locale);
        }
        match self
            .model
            .selected_scope
            .as_deref()
            .and_then(|selected| self.model.scopes.iter().find(|scope| scope.id == selected))
        {
            Some(scope) => l10n::search_app_actions(self.locale, &scope.label),
            None => l10n::search_apps_actions(self.locale),
        }
    }

    pub(super) fn sync_search_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = self.desired_search_placeholder();
        if placeholder == self.input_placeholder {
            return;
        }
        self.input_placeholder = placeholder.clone();
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| {
                input.set_placeholder(placeholder.clone(), window, cx);
            });
        }
        if let Some(content) = &self.content_input {
            content.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx);
            });
        }
    }
}
