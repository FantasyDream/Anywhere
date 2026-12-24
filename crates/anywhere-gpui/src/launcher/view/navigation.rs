use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum LauncherStreamRecovery {
    KeepActive,
    Resume,
    Restart,
}

impl LauncherView {
    pub(super) fn is_settings_surface(&self) -> bool {
        matches!(self.screen, Screen::Settings | Screen::WebPackages)
    }

    pub fn activate_from_hotkey(
        &mut self,
        input_mode: InputMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.activate_from_entry(input_mode, true, window, cx)
    }

    pub(crate) fn live_session_id(&self) -> Option<anywhere_protocol::SessionId> {
        self.live_state.session_id
    }

    pub(crate) fn wait_for_frontmost(
        &self,
        session_id: anywhere_protocol::SessionId,
    ) -> Option<crate::host::HostRequest<()>> {
        self.live
            .as_ref()
            .map(|live| live.wait_for_frontmost(session_id))
    }

    pub fn activate_from_menu(
        &mut self,
        input_mode: InputMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.activate_from_entry(input_mode, false, window, cx)
    }

    pub fn activate_action_shortcut(
        &mut self,
        binding: ActionShortcutBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if binding.global
            && binding.routes.is_empty()
            && binding.action_id == anywhere_core::features::clipboard::SHELF_ACTION_ID
            && self.live.is_some()
            && self.clipboard_shelf_feature_enabled()
        {
            self.cancel_activation_prefill();
            cx.emit(LauncherEvent::OpenClipboardShelf);
            return false;
        }
        if self.is_settings_surface() || self.shortcuts.recording.is_some() {
            return false;
        }
        self.cancel_activation_prefill();
        self.live_state.generation = self.live_state.generation.wrapping_add(1);
        let input_mode = self
            .live
            .as_ref()
            .map_or(InputMode::CapturedEnvironment, |live| {
                live.shortcut_input_mode(&binding)
            });
        self.reset_for_activation(input_mode, window, cx);
        self.presence.presented = true;
        self.pending_shortcut_execution = Some(binding);
        self.shortcuts.cancel_resolving();
        self.begin_new_activation(input_mode, cx);
        true
    }

    fn clipboard_shelf_feature_enabled(&self) -> bool {
        if self.settings_editor.initialized || !self.settings_editor.model.features.is_empty() {
            self.settings_editor
                .model
                .features
                .iter()
                .find(|feature| feature.key == "clipboard")
                .is_none_or(|feature| feature.enabled)
        } else if let Some(live) = &self.live {
            live.is_feature_enabled("clipboard")
        } else {
            true
        }
    }

    pub(in crate::launcher::view) fn ensure_settings_controls_only(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.kind != ViewKind::Main || self.settings_editor.initialized {
            return;
        }
        let draft = self.settings_editor.draft.clone();
        self.settings_editor
            .ensure_controls(&draft, self.locale, window, cx);
        self.shortcuts
            .ensure_controls(&draft, self.locale, window, cx);
    }

    pub(in crate::launcher::view) fn ensure_settings_initialized(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.kind != ViewKind::Main || self.settings_editor.initialized {
            return;
        }
        let selected = self.settings_editor.model.selected;
        let login_item_error = self.settings_editor.model.login_item_error.clone();
        let mut settings = self
            .live
            .as_ref()
            .and_then(|live| live.settings_snapshot().ok())
            .map(SettingsModel::from_snapshot)
            .unwrap_or_default();
        settings.selected = selected;
        settings.login_item_error = login_item_error;
        settings.error = self
            .live
            .as_ref()
            .and_then(|live| live.search_access_error());
        self.settings_editor.ensure_initialized(
            settings,
            &self.preferences,
            self.locale,
            window,
            cx,
        );
        self.shortcuts
            .ensure_controls(&self.preferences, self.locale, window, cx);
    }

    pub(in crate::launcher::view) fn unload_settings_if_idle(&mut self) {
        if self.kind == ViewKind::Main
            && !self.is_settings_surface()
            && self.settings_editor.initialized
            && self.settings_editor.can_unload()
            && self.shortcuts.context_draft.is_none()
            && self.clipboard.controls.confirmation.is_none()
        {
            self.settings_editor.unload_controls();
            self.shortcuts.unload_controls();
        }
    }

    fn unavailable_runtime_notice(&self) -> Option<(String, components::NoticeKind)> {
        match self.runtime_state {
            RuntimeState::Starting => Some((
                l10n::starting_anywhere(self.locale),
                components::NoticeKind::Info,
            )),
            RuntimeState::Failed => Some((
                self.notice
                    .clone()
                    .unwrap_or_else(|| l10n::launcher_startup_failed(self.locale)),
                components::NoticeKind::Error,
            )),
            RuntimeState::Preview | RuntimeState::Ready => None,
        }
    }

    pub(super) fn activate_from_entry(
        &mut self,
        input_mode: InputMode,
        toggle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some((message, kind)) = self.unavailable_runtime_notice() {
            self.presence.presented = true;
            self.set_notice(message, kind);
            self.resize_window_for_screen(window, cx);
            self.focus_launcher_input(window, cx);
            cx.notify();
            return true;
        }
        if self.is_settings_surface() {
            let exited =
                self.request_settings_exit(SettingsExitIntent::Wake(input_mode), window, cx);
            if !exited {
                crate::platform::activate_window_after_update(crate::PRODUCT_NAME);
            }
            return exited;
        }
        if self.presence.presented
            && self.screen == Screen::TextPad
            && self.text_pad.has_non_whitespace_draft(cx)
        {
            let exited = self.request_text_pad_exit(
                TextPadLeaveIntent::WakeLauncher(input_mode),
                window,
                cx,
            );
            if !exited {
                crate::platform::activate_window_after_update(crate::PRODUCT_NAME);
            }
            return exited;
        }
        if self.presence.presented
            && toggle
            && self.input_mode == input_mode
            && self.screen == Screen::Launcher
        {
            self.prepare_hide(cx);
            crate::platform::hide_main_window();
            return false;
        }

        let was_presented = self.presence.presented;
        self.presence.presented = true;
        if was_presented && self.screen == Screen::Launcher && self.input_mode == input_mode {
            self.focus_launcher_input(window, cx);
            return true;
        }

        if was_presented && self.screen == Screen::Launcher {
            let previous_mode = self.input_mode;
            self.input_mode = input_mode;
            self.root_navigation_mode = input_mode;
            self.model.hide_object_actions();
            self.model.select_scope(None);
            self.begin_navigation_scope_selection(input_mode);
            self.notice = None;
            self.sync_mode_editor(previous_mode, input_mode, window, cx);
            self.focus_launcher_input(window, cx);
            self.request_live_update(cx);
            cx.notify();
            return true;
        }

        if input_mode != InputMode::Environment && self.can_resume_workspace() {
            self.begin_resume(cx);
            if self.screen == Screen::Tasks {
                self.start_tasks_refresh(cx);
            } else if matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf) {
                self.request_clipboard_search(cx);
            } else if self.screen == Screen::ApplicationHistory {
                if self.app_history.model.session_id.is_some() {
                    self.request_app_history_search(cx);
                } else {
                    self.start_app_history_session(cx);
                }
            } else if self.screen == Screen::WebList {
                self.request_web_list_query(cx);
            } else if self.screen == Screen::BrowserWorkbench {
                self.request_browser_query(cx);
            }
            self.focus_active_editor(window, cx);
            return true;
        }

        self.reset_for_activation(input_mode, window, cx);
        self.begin_activation_prefill(input_mode == InputMode::Environment, cx);
        self.begin_new_activation(input_mode, cx);
        true
    }

    pub(super) fn sync_mode_editor(
        &self,
        previous_mode: InputMode,
        input_mode: InputMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if previous_mode == InputMode::Content && input_mode != InputMode::Content {
            set_input_value(
                self.search_input(),
                self.content_input().read(cx).value().to_string(),
                window,
                cx,
            );
        } else if previous_mode != InputMode::Content && input_mode == InputMode::Content {
            set_textarea_value(
                self.content_input(),
                self.search_input().read(cx).value().to_string(),
                window,
                cx,
            );
        }
    }

    fn reset_for_activation(
        &mut self,
        input_mode: InputMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.presence.hidden_at.is_some() {
            self.release_workspace(cx);
            self.clear_workspace_editors(window, cx);
        } else {
            self.release_app_history_session();
            self.close_web_surface(cx);
            self.close_web_list(cx);
            self.close_browser_workbench(cx);
            self.parent_workspace = None;
        }
        self.cancel_pending_shortcut_execution();
        self.cancel_activation_prefill();
        let previous_mode = self.input_mode;
        self.screen = Screen::Launcher;
        self.input_mode = input_mode;
        self.root_navigation_open = false;
        self.root_navigation_mode = input_mode;
        self.model.hide_object_actions();
        self.model.select_scope(None);
        self.begin_scope_selection_for_mode(input_mode);
        self.reveal_selected_scope();
        self.notice = None;
        self.resize_window_for_screen(window, cx);
        self.sync_mode_editor(previous_mode, input_mode, window, cx);
        self.focus_launcher_input(window, cx);
    }

    fn begin_new_activation(&mut self, input_mode: InputMode, cx: &mut Context<Self>) {
        if let Some(live) = self.live.clone() {
            match live.reserve_activation() {
                Ok(session_id) => {
                    self.live_state.session_id = Some(session_id);
                    self.live_state.snapshot_gate = Some(SnapshotGate::new(session_id));
                    self.live_state.request_revision = 0;
                    self.presence.clear_retention();
                    self.begin_stream(live.activate_session(session_id, input_mode), cx);
                }
                Err(error) => {
                    self.set_notice(
                        l10n::could_not_activate_anywhere(self.locale, &format!("{error:#}")),
                        components::NoticeKind::Error,
                    );
                }
            }
        }
        cx.notify();
    }

    fn begin_resume(&mut self, cx: &mut Context<Self>) {
        self.cancel_activation_prefill();
        self.presence.clear_retention();
        let Some(live) = self.live.clone() else {
            return;
        };
        if let Some(session_id) = self.live_state.session_id {
            self.live_state.snapshot_gate = Some(SnapshotGate::new(session_id));
            self.live_state.request_revision = self.model.revision;
            self.begin_stream(live.resume_current(), cx);
        }
        cx.notify();
    }

    pub(super) fn cancel_pending_shortcut_execution(&mut self) {
        self.pending_shortcut_execution = None;
        self.shortcuts.cancel_resolving();
        self.model.clear_shortcut_choices();
    }

    pub(super) fn try_start_pending_action_shortcut(&mut self, cx: &mut Context<Self>) {
        if self.is_settings_surface() || self.screen != Screen::Launcher || !self.presence.presented
        {
            self.pending_shortcut_execution = None;
            return;
        }
        if self.shortcuts.resolving.is_some() {
            return;
        }
        let Some(binding) = self.pending_shortcut_execution.take() else {
            return;
        };
        let has_snapshot = self
            .live_state
            .session_id
            .is_some_and(|session_id| self.model.has_session_snapshot(session_id));
        if !has_snapshot {
            self.pending_shortcut_execution = Some(binding);
            return;
        }
        self.start_action_shortcut_resolution(binding, cx);
    }

    pub(super) fn start_action_shortcut_resolution(
        &mut self,
        binding: ActionShortcutBinding,
        cx: &mut Context<Self>,
    ) {
        if self.is_settings_surface() || self.shortcuts.resolving.is_some() {
            return;
        }
        let (Some(live), Some(session_id)) = (self.live.clone(), self.live_state.session_id) else {
            return;
        };
        let action_id = binding.action_id.clone();
        self.shortcuts.resolve_generation = self.shortcuts.resolve_generation.wrapping_add(1);
        let resolve_generation = self.shortcuts.resolve_generation;
        self.shortcuts.resolving = Some(action_id.clone());
        self.shortcuts.resolving_screen = Some(self.screen);
        let request = live.wait_action_shortcut(session_id, self.model.revision, binding);
        self.poll_host_result(
            request,
            move |this, result, cx| {
                this.apply_shortcut_resolution(resolve_generation, action_id, result, cx);
            },
            cx,
        );
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.open_settings_with_exit_mode(false, window, cx)
    }

    pub fn open_settings_from_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.open_settings_with_exit_mode(true, window, cx)
    }

    pub(super) fn open_settings_with_exit_mode(
        &mut self,
        dismiss_on_done: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.kind != ViewKind::Main {
            return false;
        }
        if let Some((message, kind)) = self.unavailable_runtime_notice() {
            self.set_notice(message, kind);
            cx.notify();
            return false;
        }
        if self.is_settings_surface() {
            self.presence.presented = true;
            self.schedule_settings_focus(window, cx);
            return true;
        }
        self.cancel_pending_shortcut_execution();
        self.cancel_activation_prefill();
        self.close_preview(cx);
        if self.screen == Screen::TextPad && self.text_pad.has_non_whitespace_draft(cx) {
            return self.request_text_pad_exit(
                TextPadLeaveIntent::OpenSettings(dismiss_on_done),
                window,
                cx,
            );
        }
        self.retire_active_tool_screen(Screen::Settings, cx);
        self.close_web_surface(cx);
        self.ensure_settings_initialized(window, cx);
        self.screen = Screen::Settings;
        self.settings_editor.dismiss_on_done = dismiss_on_done;
        self.root_navigation_open = false;
        self.reset_shortcut_editing_state();
        self.presence.presented = true;
        self.notice = None;
        self.resize_window_for_screen(window, cx);
        crate::platform::configure_settings_window_after_update(PRODUCT_NAME);
        self.request_shortcut_catalog(cx);
        if self.settings_editor.model.selected == SettingsCategory::ApplicationHistory {
            self.request_app_history_settings_sources(cx);
        } else if self.settings_editor.model.selected == SettingsCategory::Clipboard {
            self.request_clipboard_settings_status(cx);
        }
        self.schedule_settings_focus(window, cx);
        cx.notify();
        true
    }

    fn schedule_settings_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.defer_in(window, |this, window, cx| {
            this.focus_settings_navigation(window, cx);
        });
    }

    pub(super) fn settings_launcher_recovery(&self) -> LauncherStreamRecovery {
        if self.live_state.cancel.is_some() {
            return LauncherStreamRecovery::KeepActive;
        }
        if self.can_resume_workspace() {
            return LauncherStreamRecovery::Resume;
        }
        LauncherStreamRecovery::Restart
    }

    pub(super) fn recover_launcher_session_after_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.settings_launcher_recovery() {
            LauncherStreamRecovery::KeepActive => {}
            LauncherStreamRecovery::Resume => {
                self.begin_resume(cx);
            }
            LauncherStreamRecovery::Restart => {
                let mode = self.input_mode;
                self.reset_for_activation(mode, window, cx);
                self.begin_new_activation(mode, cx);
            }
        }
    }

    pub(crate) fn focus_settings_navigation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.screen {
            Screen::Settings if self.settings_modal_active() => {
                self.focus_active_settings_modal(window, cx);
            }
            Screen::Settings => {
                if let Some(controls) = &self.settings_editor.controls {
                    controls.focus_handle.focus(window, cx);
                }
            }
            Screen::WebPackages => {
                if !self.surface_focus_handle.contains_focused(window, cx) {
                    self.surface_focus_handle.focus(window, cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    fn request_shortcut_catalog(&mut self, cx: &mut Context<Self>) {
        if self.shortcuts.catalog_loading {
            return;
        }
        let Some(live) = self.live.clone() else {
            return;
        };
        self.poll_shortcut_catalog_request(live.shortcut_catalog(), cx);
    }

    pub(in crate::launcher::view) fn poll_shortcut_catalog_request(
        &mut self,
        request: crate::host::HostRequest<Vec<crate::host::ShortcutCatalogAction>>,
        cx: &mut Context<Self>,
    ) {
        let session_gen = self.live_state.generation;
        let settings_gen = self.settings_editor.lifecycle_generation;
        let catalog_gen = self.shortcuts.catalog_generation;
        self.shortcuts.catalog_loading = true;
        self.poll_tool_request(
            request,
            move |this| {
                this.live_state.generation == session_gen
                    && this.is_settings_surface()
                    && this.settings_editor.initialized
                    && this.settings_editor.lifecycle_generation == settings_gen
                    && this.shortcuts.catalog_generation == catalog_gen
            },
            |this, result, _| {
                this.shortcuts.catalog_loading = false;
                match result {
                    Ok(actions) => {
                        this.shortcuts.catalog = actions;
                    }
                    Err(Some(error)) => {
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                    Err(None) => {}
                }
            },
            cx,
        );
    }

    pub(super) fn request_app_history_settings_sources(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let receiver = live.app_history_sources();
        self.poll_history_sources(receiver, cx);
    }

    pub(crate) fn request_main_window_close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_settings_surface() {
            self.request_dismiss_settings(window, cx);
            false
        } else if self.screen == Screen::TextPad && self.text_pad.has_non_whitespace_draft(cx) {
            let _ = self.request_text_pad_exit(TextPadLeaveIntent::DismissMainWindow, window, cx);
            false
        } else {
            self.prepare_hide(cx);
            true
        }
    }

    pub(crate) fn request_tool_window_close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.screen == Screen::TextPad && self.text_pad.has_non_whitespace_draft(cx) {
            let _ = self.request_text_pad_exit(TextPadLeaveIntent::CloseToolWindow, window, cx);
            false
        } else {
            self.prepare_hide(cx);
            true
        }
    }

    pub(crate) fn request_application_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_settings_surface() {
            self.request_settings_exit(SettingsExitIntent::Quit, window, cx);
        } else if self.screen == Screen::TextPad && self.text_pad.has_non_whitespace_draft(cx) {
            let _ = self.request_text_pad_exit(TextPadLeaveIntent::Quit, window, cx);
        } else {
            cx.emit(LauncherEvent::QuitRequested);
        }
    }

    pub fn handle_settings_escape_from_platform(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_settings_surface() {
            return false;
        }
        if self.handle_settings_modal_escape(window, cx) {
            return true;
        }
        self.handle_key(
            "escape",
            KeyModifiers {
                command: false,
                control: false,
                shift: false,
                alt: false,
                modified: false,
            },
            window,
            cx,
        );
        true
    }

    pub fn handle_web_view_escape_from_platform(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.screen != Screen::WebTool {
            return false;
        }
        self.handle_key(
            "escape",
            KeyModifiers {
                command: false,
                control: false,
                shift: false,
                alt: false,
                modified: false,
            },
            window,
            cx,
        );
        true
    }

    pub fn dismiss_on_focus_loss(&self) -> bool {
        self.presence.presented
            && !self.preview.open
            && !self.preview.busy
            && !self.is_settings_surface()
            && !(self.screen == Screen::TextPad && self.text_pad.model.has_unsaved_draft)
            && self.kind == ViewKind::Main
    }

    pub fn prepare_hide(&mut self, cx: &mut Context<Self>) {
        let already_retained = !self.presence.presented && self.presence.retention_task.is_some();
        self.presence.presented = false;
        self.drop_web_host_interaction(cx);
        self.retire_package_review();
        self.cancel_activation_prefill();
        if self.kind == ViewKind::ClipboardShelf {
            crate::platform::remember_clipboard_shelf_position();
        }
        self.clipboard.controls.inspector = None;
        self.cancel_pending_shortcut_execution();
        self.shortcuts.catalog_loading = false;
        self.cancel_stream();
        self.live_state.generation = self.live_state.generation.wrapping_add(1);
        self.cancel_tasks_refresh();
        self.file_search.cancel_page();
        self.tasks.model.refresh_generation = self.tasks.model.refresh_generation.wrapping_add(1);
        self.browser.model.revision = self.browser.model.revision.wrapping_add(1);
        self.browser.model.loading = false;
        self.web_list.model.revision = self.web_list.model.revision.wrapping_add(1);
        self.web_list.model.loading = false;
        self.clipboard.model.operation_generation =
            self.clipboard.model.operation_generation.wrapping_add(1);
        self.clipboard.model.query_generation =
            self.clipboard.model.query_generation.wrapping_add(1);
        self.app_history.model.session_generation =
            self.app_history.model.session_generation.wrapping_add(1);
        self.app_history.model.query_generation =
            self.app_history.model.query_generation.wrapping_add(1);
        if self.screen == Screen::ApplicationHistory {
            if let (Some(live), Some(session_id)) =
                (self.live.clone(), self.app_history.model.session_id)
            {
                live.cancel_app_history_session(session_id);
            }
        }
        if self.kind == ViewKind::ToolWindow {
            self.close_preview(cx);
            self.close_web_surface(cx);
            self.close_plugin_workspace(cx);
            self.text_pad.model.clear();
            if let (Some(live), Some(id)) = (&self.live, self.live_state.session_id.take()) {
                let _ = live.discard_session_now(id);
            }
            return;
        }
        self.presence.retained_workspace = already_retained
            || self.should_retain_workspace()
            || self.live.as_ref().is_some_and(|live| {
                live.web_runtime()
                    .application()
                    .has_background_web_handoff()
            });
        if !self.presence.retained_workspace {
            self.presence.clear_retention();
        } else if !already_retained {
            self.presence.hidden_at = Some(Instant::now());
            if let Some(live) = &self.live {
                if let Err(error) = live.suspend_current_now() {
                    tracing::warn!(%error, "launcher_suspend_failed");
                }
            }
        }
        self.browser.pending.cancel();
        self.app_history.pending.cancel();
        self.clipboard.pending.cancel();
        self.web_list.pending.cancel();
        self.preview.selection_task = None;
        self.root_navigation_open = false;
        self.model.hide_object_actions();
        self.app_history.model.close_object_actions();
        self.app_history.model.page_actions_open = false;
        self.app_history.model.fallback_actions_open = false;
        self.web_surface.actions_open = false;
        self.web_surface.action_selected = 0;
        self.tasks.model.tool_options_open = false;
        self.tasks.model.tool_option_selected = 0;
        self.tasks.model.task_actions_open = false;
        self.tasks.model.task_action_selected = 0;
        self.close_preview(cx);
        if !self.presence.retained_workspace && !self.kind.is_auxiliary() {
            self.release_workspace(cx);
            return;
        }
        if self.screen == Screen::PluginWorkspace && self.presence.retained_workspace {
            self.interrupt_plugin_workspace_for_hide();
        }
        if !self.presence.retained_workspace || self.screen != Screen::WebTool {
            self.close_web_surface(cx);
        } else {
            self.web_surface.needs_resume = true;
            #[cfg(feature = "legacy-webview")]
            if self.web_surface.view.is_some() {
                let _ = self.evaluate_web_script(&visibility_script(false), cx);
            }
            self.web_surface.ready = false;
            self.web_surface.state_handle = None;
            self.web_surface.state_version = 0;
        }
        if let Some(hidden_at) = self.presence.hidden_at.filter(|_| !already_retained) {
            self.presence.retention_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(
                        anywhere_protocol::policy::LAUNCHER_RETENTION_MS,
                    ))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.presence.hidden_at != Some(hidden_at)
                        || !this.presence.retained_workspace
                    {
                        return;
                    }
                    this.release_workspace(cx);
                    tracing::debug!("launcher_workspace_retention_expired");
                });
            }));
        }
    }

    fn can_resume_workspace(&self) -> bool {
        self.presence.retained_workspace
            && self.live_state.session_id.is_some()
            && self.presence.hidden_at.is_some_and(|hidden_at| {
                hidden_at.elapsed()
                    < Duration::from_millis(anywhere_protocol::policy::LAUNCHER_RETENTION_MS)
            })
    }

    pub(super) fn release_workspace(&mut self, cx: &mut Context<Self>) {
        self.presence.clear_retention();
        self.close_plugin_workspace(cx);
        self.close_web_surface(cx);
        self.close_web_list(cx);
        self.close_browser_workbench(cx);
        self.release_app_history_session();
        if let (Some(live), Some(session_id)) = (&self.live, self.live_state.session_id.take()) {
            if let Err(error) = live.discard_session_now(session_id) {
                tracing::warn!(%error, "launcher_discard_failed");
            }
        }
        self.live_state.snapshot_gate = None;
        self.live_state.request_revision = 0;
        self.parent_workspace = None;
        self.app_history.model.release_workspace();
        self.clipboard.release_workspace();
        self.file_search = FileSearchPageModel {
            page_generation: self.file_search.page_generation,
            ..Default::default()
        };
        self.tasks.model.release_workspace();
        self.tasks.model.pending_selection = None;
        self.text_pad.model.clear();
        if matches!(
            self.runtime_state,
            RuntimeState::Ready | RuntimeState::Preview
        ) {
            self.model = LauncherModel::empty(self.locale);
        }
        let evicted_icons = self.icons.trim_for_idle();
        self.drop_render_images(evicted_icons, cx);

        let generation = self.live_state.generation;
        self.defer_on_window(cx, move |this, window, cx| {
            if this.live_state.generation == generation
                && (!this.presence.presented || this.is_settings_surface())
            {
                this.clear_workspace_editors(window, cx);
            }
        });
        cx.notify();
    }

    fn clear_workspace_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.input {
            set_input_value(input, "", window, cx);
        }
        if let Some(content) = &self.content_input {
            set_textarea_value(content, "", window, cx);
        }
        self.clipboard.clear_input(window, cx);
        self.app_history.clear_input(window, cx);
        self.tasks.clear_input(window, cx);
        self.browser.clear_input(window, cx);
        self.web_list.clear_input(window, cx);
        self.text_pad.clear_deferred_editors(window, cx);
    }

    fn should_retain_workspace(&self) -> bool {
        if self.kind.is_auxiliary() || self.screen == Screen::TextPad {
            return false;
        }
        self.screen != Screen::Launcher
            || self.input_mode == InputMode::Content
            || !self.model.query.trim().is_empty()
            || self.model.object_actions_active
            || self.model.menu_path().is_some()
            || self
                .model
                .selected_scope
                .as_deref()
                .is_some_and(|selected| {
                    self.model
                        .scopes
                        .iter()
                        .any(|scope| scope.id == selected && !scope.is_current_app)
                })
    }
}
