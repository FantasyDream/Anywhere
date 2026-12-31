use super::{
    excluded_app_ids, l10n, lines, locale_for_language, readable_search_roots, set_input_value,
    set_textarea_value, shortcut_action_title, ActionShortcutBinding, ActionShortcutRoute,
    ContextShortcutDraft, HostPreferences, LauncherEvent, LauncherView, SettingsExitIntent,
    ShortcutCatalogAction,
};
use gpui_kit::{assets::IconName, Context, FocusHandle, Focusable as _, Window};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::host::HotKeyController;
use crate::launcher::components;

fn append_unique_entries(target: &mut Vec<String>, extra: Vec<String>) {
    for entry in extra {
        if !target.contains(&entry) {
            target.push(entry);
        }
    }
}

impl LauncherView {
    pub(in crate::launcher::view) fn settings_has_pending_quick_add(
        &self,
        cx: &Context<Self>,
    ) -> bool {
        self.settings_editor
            .controls
            .as_deref()
            .is_some_and(|controls| {
                controls
                    .quick_add_inputs
                    .iter()
                    .any(|input| !input.read(cx).value().trim().is_empty())
            })
    }

    pub(in crate::launcher::view) fn sync_settings_editor_inputs(
        &self,
        preferences: &HostPreferences,
        clear_quick_add: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(controls) = &self.settings_editor.controls {
            if clear_quick_add {
                for input in &controls.quick_add_inputs {
                    set_input_value(input, "", window, cx);
                }
            }
            set_textarea_value(
                &controls.excluded_apps_input,
                preferences.excluded_apps.join("\n"),
                window,
                cx,
            );
            set_textarea_value(
                &controls.file_roots_input,
                readable_search_roots(&preferences.file_search_roots).join("\n"),
                window,
                cx,
            );
            set_textarea_value(
                &controls.file_exclusions_input,
                preferences.file_search_excluded_names.join("\n"),
                window,
                cx,
            );
        }
        if let Some(controls) = &self.shortcuts.controls {
            set_input_value(
                &controls.current_input,
                preferences.current_app_shortcut.clone(),
                window,
                cx,
            );
            set_input_value(
                &controls.universal_input,
                preferences.universal_shortcut.clone(),
                window,
                cx,
            );
        }
    }

    pub(in crate::launcher::view) fn preferences_from_editors(
        &self,
        cx: &Context<Self>,
    ) -> HostPreferences {
        let (Some(settings_controls), Some(shortcut_controls)) = (
            self.settings_editor.controls.as_deref(),
            self.shortcuts.controls.as_deref(),
        ) else {
            return self.settings_editor.draft.clone();
        };
        let mut preferences = self.settings_editor.draft.clone();
        preferences.excluded_apps = excluded_app_ids(
            settings_controls
                .excluded_apps_input
                .read(cx)
                .value()
                .as_ref(),
        );
        preferences.file_search_roots =
            lines(settings_controls.file_roots_input.read(cx).value().as_ref());
        preferences.file_search_excluded_names = lines(
            settings_controls
                .file_exclusions_input
                .read(cx)
                .value()
                .as_ref(),
        );
        append_unique_entries(
            &mut preferences.file_search_roots,
            lines(
                settings_controls.quick_add_inputs[0]
                    .read(cx)
                    .value()
                    .as_ref(),
            ),
        );
        append_unique_entries(
            &mut preferences.file_search_excluded_names,
            lines(
                settings_controls.quick_add_inputs[1]
                    .read(cx)
                    .value()
                    .as_ref(),
            ),
        );
        append_unique_entries(
            &mut preferences.excluded_apps,
            excluded_app_ids(
                settings_controls.quick_add_inputs[2]
                    .read(cx)
                    .value()
                    .as_ref(),
            ),
        );
        preferences.current_app_shortcut = shortcut_controls
            .current_input
            .read(cx)
            .value()
            .trim()
            .to_owned();
        preferences.universal_shortcut = shortcut_controls
            .universal_input
            .read(cx)
            .value()
            .trim()
            .to_owned();
        preferences
    }

    pub(in crate::launcher::view) fn reset_shortcut_editing_state(&mut self) {
        self.shortcuts.recording = None;
        self.settings_editor.action_picker_open = false;
        self.shortcuts.pending_action = None;
        self.shortcuts.pending_value = None;
        self.shortcuts.pending_global = false;
        self.shortcuts.context_draft = None;
    }

    pub(in crate::launcher::view) fn open_context_shortcut_draft(
        &mut self,
        existing: Option<&ActionShortcutBinding>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset_shortcut_editing_state();
        let draft = if let Some(existing) = existing {
            ContextShortcutDraft {
                action_id: existing.action_id.clone(),
                title: existing.title.clone(),
                shortcut: Some(existing.shortcut.clone()),
                global: existing.global,
                routes: existing.routes.clone(),
            }
        } else {
            let sequence = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            ContextShortcutDraft {
                action_id: format!("intent:{sequence:x}"),
                title: String::new(),
                shortcut: None,
                global: true,
                routes: Vec::new(),
            }
        };
        set_input_value(
            &self.shortcuts.controls().context_name_input,
            draft.title.clone(),
            window,
            cx,
        );
        self.shortcuts
            .controls()
            .context_name_input
            .update(cx, |input, cx| input.focus(window, cx));
        self.shortcuts.context_draft = Some(draft);
        self.notice = None;
        cx.notify();
    }

    pub(in crate::launcher::view) fn add_context_shortcut_action(
        &mut self,
        action: &ShortcutCatalogAction,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self.shortcuts.context_draft.as_mut() else {
            return;
        };
        let mut context_types = action
            .context_types
            .iter()
            .filter(|context_type| context_type.as_str() != "core.launcher")
            .cloned()
            .collect::<Vec<_>>();
        if context_types.is_empty() {
            context_types.push(String::new());
        }
        let title = shortcut_action_title(action, self.locale);
        for context_type in context_types {
            let context_type = (!context_type.is_empty()).then_some(context_type);
            if draft.routes.iter().any(|route| {
                route.action_id == action.action_id
                    && route.app_bundle_id.is_none()
                    && route.context_type == context_type
            }) {
                continue;
            }
            if draft.routes.len() >= anywhere_protocol::policy::MAX_SHORTCUT_ROUTES as usize {
                break;
            }
            draft.routes.push(ActionShortcutRoute {
                action_id: action.action_id.clone(),
                title: title.clone(),
                app_bundle_id: None,
                app_name: None,
                context_type,
            });
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn commit_context_shortcut_draft(
        &mut self,
        cx: &Context<Self>,
    ) -> Result<(), String> {
        let Some(draft) = self.shortcuts.context_draft.as_ref() else {
            return Ok(());
        };
        let title = self
            .shortcuts
            .controls()
            .context_name_input
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let shortcut = draft
            .shortcut
            .clone()
            .ok_or_else(|| l10n::shortcut_recording_failed_try_again(self.locale))?;
        if title.is_empty() {
            return Err(l10n::shortcut_recording_failed_try_again(self.locale));
        }
        if draft.routes.is_empty() {
            return Err(l10n::no_rules_yet_add_an_action_and(self.locale));
        }
        let binding = ActionShortcutBinding {
            action_id: draft.action_id.clone(),
            title,
            shortcut,
            global: draft.global,
            routes: draft.routes.clone(),
        };
        let mut next = self.settings_editor.draft.clone();
        next.action_shortcuts
            .retain(|candidate| candidate.action_id != binding.action_id);
        next.action_shortcuts.push(binding);
        next.validate().map_err(|error| format!("{error:#}"))?;
        self.settings_editor.draft = next;
        self.reset_shortcut_editing_state();
        Ok(())
    }

    pub(in crate::launcher::view) fn settings_dirty(&self, cx: &Context<Self>) -> bool {
        self.settings_editor.initialized
            && (self.shortcuts.context_draft.is_some()
                || self.settings_has_pending_quick_add(cx)
                || self.preferences_from_editors(cx) != self.preferences)
    }

    pub(in crate::launcher::view) fn save_instant_preferences(
        &mut self,
        change: impl FnOnce(&mut HostPreferences) + Copy,
        cx: &mut Context<Self>,
    ) {
        if self.settings_editor.model.saving {
            return;
        }
        let mut preferences = self.preferences.clone();
        change(&mut preferences);
        if preferences == self.preferences {
            return;
        }
        if let Err(error) = preferences.validate() {
            self.set_notice(
                format!("{} {error:#}", l10n::settings_save_failed(self.locale)),
                components::NoticeKind::Error,
            );
            cx.notify();
            return;
        }
        change(&mut self.settings_editor.draft);
        self.begin_settings_operation();
        self.settings_editor.saving_instant_preferences = true;
        self.save_preferences(preferences, cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn settings_category_dirty(
        &self,
        category: crate::settings::SettingsCategory,
        draft: &HostPreferences,
        cx: &Context<Self>,
    ) -> bool {
        use crate::settings::SettingsCategory;
        let saved = &self.preferences;
        match category {
            SettingsCategory::Search => {
                self.settings_has_pending_quick_add(cx)
                    || draft.excluded_apps != saved.excluded_apps
                    || draft.application_search_paths != saved.application_search_paths
                    || draft.file_search_roots != saved.file_search_roots
                    || draft.file_search_excluded_names != saved.file_search_excluded_names
                    || draft.file_search_enabled != saved.file_search_enabled
                    || draft.home_search_files != saved.home_search_files
            }
            SettingsCategory::Shortcuts => {
                draft.current_app_shortcut != saved.current_app_shortcut
                    || draft.universal_shortcut != saved.universal_shortcut
                    || draft.action_shortcuts != saved.action_shortcuts
                    || self.shortcuts.context_draft.is_some()
            }
            _ => false,
        }
    }

    pub(in crate::launcher::view) fn save_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_editor.model.saving {
            self.settings_editor.draft_save_queued |= self.settings_dirty(cx);
            cx.notify();
            return;
        }
        if let Err(error) = self.commit_context_shortcut_draft(cx) {
            let message = format!("{} {error}", l10n::settings_save_failed(self.locale));
            self.settings_editor.model.error = Some(message.clone());
            self.set_notice(message, components::NoticeKind::Error);
            cx.notify();
            return;
        }
        let preferences = self.preferences_from_editors(cx);
        if let Err(error) = preferences.validate() {
            let message = format!("{} {error:#}", l10n::settings_save_failed(self.locale));
            self.settings_editor.model.error = Some(message.clone());
            self.set_notice(message, components::NoticeKind::Error);
            cx.notify();
            return;
        }
        self.settings_editor.draft = preferences.clone();
        let operation_id = self.begin_settings_operation();
        self.save_preferences(preferences, cx);
        tracing::debug!(operation_id, "settings_save_started");
        cx.notify();
    }

    pub(in crate::launcher::view) fn begin_settings_operation(&mut self) -> u64 {
        self.settings_editor.model.saving = true;
        self.settings_editor.model.error = None;
        self.settings_editor.save_generation = self.settings_editor.save_generation.wrapping_add(1);
        self.settings_editor.save_generation
    }

    pub(in crate::launcher::view) fn set_clipboard_recording(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings_editor.model.saving {
            return;
        }
        self.settings_editor.model.clipboard_recording = enabled;
        if let Some(live) = self.live.clone() {
            let operation_id = self.begin_settings_operation();
            self.poll_settings_snapshot(live.set_clipboard_recording(enabled), operation_id, cx);
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn change_feature_setting(
        &mut self,
        key: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings_editor.model.saving {
            return;
        }
        self.settings_editor.model.set_feature_enabled(key, enabled);
        if let Some(live) = self.live.clone() {
            let operation_id = self.begin_settings_operation();
            self.poll_settings_snapshot(
                live.change_feature(key.to_owned(), enabled),
                operation_id,
                cx,
            );
        }
        cx.notify();
    }

    fn schedule_quick_add_sync(&self, committed: HostPreferences, cx: &mut Context<Self>) {
        self.defer_on_window(cx, move |this, window, cx| {
            if this.preferences == committed {
                this.sync_settings_editor_inputs(&committed, true, window, cx);
            }
        });
    }

    fn save_preferences(&mut self, preferences: HostPreferences, cx: &mut Context<Self>) {
        if let Some(live) = self.live.clone() {
            let receiver = live.set_preferences(preferences);
            self.poll_settings_save(
                receiver,
                self.settings_editor.save_generation,
                |this, (preferences, host_error), cx| {
                    this.apply_preferences_result(preferences, host_error, cx);
                },
                cx,
            );
        } else {
            if self.settings_editor.saving_instant_preferences {
                self.apply_preferences_result(preferences, None, cx);
                return;
            }
            self.preferences = preferences.clone();
            if self.settings_has_pending_quick_add(cx) {
                self.schedule_quick_add_sync(preferences, cx);
            }
            self.settings_editor.model.saving = false;
            self.settings_editor.model.error = None;
            self.clear_notice();
            if self.settings_editor.exit_intent.is_some() {
                self.finish_settings_exit_after_save(cx);
            } else if !self.settings_editor.close_pending {
                self.show_hud_toast(
                    l10n::settings_saved(self.locale),
                    IconName::Check,
                    components::NoticeKind::Success,
                    cx,
                );
            }
        }
    }

    pub(in crate::launcher::view) fn retry_login_item(&mut self, cx: &mut Context<Self>) {
        if self.settings_editor.model.saving || self.settings_dirty(cx) {
            return;
        }
        if let Some(live) = self.live.clone() {
            let operation_id = self.begin_settings_operation();
            self.poll_login_item(live.retry_login_item(), operation_id, cx);
            cx.notify();
        }
    }

    pub(in crate::launcher::view) fn poll_settings_snapshot(
        &mut self,
        request: crate::host::HostRequest<
            crate::settings::SettingsSnapshot,
            crate::host::SettingsFailure,
        >,
        operation_id: u64,
        cx: &mut Context<Self>,
    ) {
        self.poll_settings_save(
            request,
            operation_id,
            |this, snapshot, cx| {
                this.settings_editor.model.apply_snapshot(snapshot);
                this.notice = None;
                if this.settings_editor.close_pending && !this.settings_dirty(cx) {
                    this.finish_settings_exit_after_save(cx);
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn poll_login_item(
        &mut self,
        request: crate::host::HostRequest<Option<String>>,
        operation_id: u64,
        cx: &mut Context<Self>,
    ) {
        self.poll_settings_save(
            request,
            operation_id,
            |this, error, cx| {
                if let Some(error) = error.as_ref() {
                    this.set_notice(error.clone(), components::NoticeKind::Error);
                } else {
                    this.clear_notice();
                    if this.settings_editor.close_pending && !this.settings_dirty(cx) {
                        this.finish_settings_exit_after_save(cx);
                    }
                }
                this.settings_editor.model.login_item_error = error;
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn poll_settings_save<
        Reply: 'static,
        Failure: Into<crate::host::SettingsFailure> + 'static,
    >(
        &mut self,
        request: crate::host::HostRequest<Reply, Failure>,
        operation_id: u64,
        apply: impl FnOnce(&mut Self, Reply, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                if operation_id != this.settings_editor.save_generation {
                    return;
                }
                this.settings_editor.model.saving = false;
                match result {
                    Ok(Ok(reply)) => {
                        apply(this, reply, cx);
                        tracing::debug!(operation_id, "settings_save_finished");
                    }
                    Ok(Err(error)) => {
                        let failure = error.into();
                        if let Some(snapshot) = failure.snapshot {
                            this.settings_editor.model.apply_snapshot(snapshot);
                        }
                        if this.settings_editor.saving_instant_preferences {
                            sync_instant_preference_fields(
                                &mut this.settings_editor.draft,
                                &this.preferences,
                            );
                        }
                        this.settings_editor.model.error = Some(failure.message.clone());
                        this.set_notice(failure.message, components::NoticeKind::Error);
                        tracing::warn!(operation_id, "settings_save_failed");
                    }
                    Err(_) => {
                        if this.settings_editor.saving_instant_preferences {
                            sync_instant_preference_fields(
                                &mut this.settings_editor.draft,
                                &this.preferences,
                            );
                        }
                        let error = l10n::settings_save_failed(this.locale);
                        this.settings_editor.model.error = Some(error.clone());
                        this.set_notice(error, components::NoticeKind::Error);
                        tracing::warn!(operation_id, "settings_save_channel_closed");
                    }
                }
                this.settings_editor.saving_instant_preferences = false;
                this.resume_queued_draft_save(cx);
                this.unload_settings_if_idle();
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn resume_queued_draft_save(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.settings_editor.draft_save_queued)
            && self.is_settings_surface()
            && self.settings_editor.model.error.is_none()
            && !self.settings_editor.model.saving
            && self.settings_dirty(cx)
        {
            self.save_settings(cx);
        }
    }

    pub(in crate::launcher::view) fn request_close_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let intent = if self.settings_editor.dismiss_on_done {
            SettingsExitIntent::Dismiss
        } else {
            SettingsExitIntent::Close
        };
        let _ = self.request_settings_exit(intent, window, cx);
    }

    pub(in crate::launcher::view) fn request_dismiss_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.request_settings_exit(SettingsExitIntent::Dismiss, window, cx);
    }

    pub(in crate::launcher::view) fn request_settings_exit(
        &mut self,
        intent: SettingsExitIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.settings_editor.model.saving {
            self.settings_editor.close_pending = true;
            self.settings_editor.exit_intent = Some(intent);
            self.set_notice(l10n::saving(self.locale), components::NoticeKind::Info);
            self.present_settings_close_prompt(window, cx);
            cx.notify();
            return false;
        }
        if self.settings_dirty(cx) {
            self.settings_editor.close_pending = true;
            self.settings_editor.exit_intent = Some(intent);
            self.set_notice(
                l10n::save_before_close(self.locale),
                components::NoticeKind::Warning,
            );
            self.present_settings_close_prompt(window, cx);
            cx.notify();
            return false;
        }
        self.settings_editor.close_pending = false;
        self.settings_editor.exit_intent = None;
        self.execute_settings_exit(intent, window, cx)
    }

    fn present_settings_close_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clipboard.controls.confirmation = None;
        self.shortcuts.recording = None;
        self.settings_editor.action_picker_open = false;
        if self.settings_editor.modal_return_focus.is_none() {
            self.settings_editor.modal_return_focus = window.focused(cx);
        }
        if let Some(controls) = &self.settings_editor.controls {
            let focus = controls.keep_editing_focus.clone();
            cx.defer_in(window, move |this, window, cx| {
                if this.settings_editor.close_pending
                    && this.clipboard.controls.confirmation.is_none()
                {
                    focus.focus(window, cx);
                }
            });
        }
    }

    pub(in crate::launcher::view) fn cancel_settings_close_prompt(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_editor.close_pending = false;
        self.settings_editor.exit_intent = None;
        self.settings_editor.model.error = None;
        self.notice = None;
        self.restore_settings_modal_focus(window, cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn restore_settings_modal_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = self
            .settings_editor
            .modal_return_focus
            .take()
            .unwrap_or_else(|| {
                self.settings_editor.controls.as_deref().map_or_else(
                    || self.surface_focus_handle.clone(),
                    |c| c.focus_handle.clone(),
                )
            });
        // The scrim is still present in the current frame. Restore only after
        // the modal has been removed from the render tree so the target is
        // focusable and cannot be masked by the tab trap.
        cx.defer_in(window, move |this, window, cx| {
            if this.settings_editor.close_pending || this.clipboard.controls.confirmation.is_some()
            {
                return;
            }
            focus.focus(window, cx);
        });
    }

    pub(in crate::launcher::view) fn cycle_settings_modal_focus(
        &self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_editor.action_picker_open
            && !self.settings_editor.close_pending
            && self.clipboard.controls.confirmation.is_none()
        {
            let original = window.focused(cx);
            self.settings_editor
                .controls()
                .action_picker_focus
                .focus(window, cx);
            let mut handles = Vec::new();
            for _ in 0..128 {
                window.focus_next(cx);
                let Some(focused) = window.focused(cx) else {
                    break;
                };
                if !self
                    .settings_editor
                    .controls()
                    .action_picker_focus
                    .contains_focused(window, cx)
                    || handles.contains(&focused)
                {
                    break;
                }
                handles.push(focused);
            }
            if handles.is_empty() {
                self.shortcuts
                    .controls()
                    .action_input
                    .focus_handle(cx)
                    .focus(window, cx);
            } else {
                let current = original
                    .as_ref()
                    .and_then(|original| handles.iter().position(|handle| handle == original));
                let next = match current {
                    Some(index) => {
                        super::super::page_state::step_wrapped(index, handles.len(), !backwards)
                    }
                    None if backwards => handles.len() - 1,
                    None => 0,
                };
                handles[next].focus(window, cx);
            }
            return;
        }
        let handles = self.settings_confirmation_focus_targets(cx);
        if handles.is_empty() {
            return;
        }
        let current = window.focused(cx);
        let index = current
            .as_ref()
            .and_then(|current| handles.iter().position(|handle| handle == current))
            .unwrap_or(if backwards { 0 } else { handles.len() - 1 });
        let next = super::super::page_state::step_wrapped(index, handles.len(), !backwards);
        handles[next].focus(window, cx);
    }

    pub(in crate::launcher::view) fn focus_active_settings_modal(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handles = self.settings_confirmation_focus_targets(cx);
        if let Some(default) = handles.first() {
            if !handles.iter().any(|handle| handle.is_focused(window)) {
                default.focus(window, cx);
            }
        } else if !self
            .settings_editor
            .controls()
            .action_picker_focus
            .contains_focused(window, cx)
        {
            if self.shortcuts.pending_action.is_none() {
                self.shortcuts
                    .controls()
                    .action_input
                    .focus_handle(cx)
                    .focus(window, cx);
            } else {
                self.settings_editor
                    .controls()
                    .action_picker_focus
                    .focus(window, cx);
            }
        }
    }

    fn settings_confirmation_focus_targets(&self, cx: &Context<Self>) -> Vec<FocusHandle> {
        if self.settings_editor.close_pending {
            let mut handles = vec![self.settings_editor.controls().keep_editing_focus.clone()];
            if !self.settings_editor.model.saving {
                handles.push(self.settings_editor.controls().discard_focus.clone());
                if self.settings_dirty(cx) {
                    handles.push(self.settings_editor.controls().save_focus.clone());
                }
            }
            handles
        } else if self.clipboard.controls.confirmation.is_some() {
            let mut handles = vec![self.settings_editor.controls().confirm_cancel_focus.clone()];
            if !self.clipboard.model.loading {
                handles.push(self.settings_editor.controls().confirm_accept_focus.clone());
            }
            handles
        } else {
            Vec::new()
        }
    }

    pub(in crate::launcher::view) fn save_settings_and_close(&mut self, cx: &mut Context<Self>) {
        if !self.settings_dirty(cx) {
            self.finish_settings_exit_after_save(cx);
            return;
        }
        self.settings_editor.close_pending = true;
        self.save_settings(cx);
    }

    pub(in crate::launcher::view) fn finish_settings_exit_after_save(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.settings_editor.close_pending = true;
        let window_handle = self.window_handle;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(0))
                .await;
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if !this.is_settings_surface()
                        || !this.settings_editor.close_pending
                        || this.settings_editor.model.saving
                        || this.settings_dirty(cx)
                    {
                        return;
                    }
                    let intent = this
                        .settings_editor
                        .exit_intent
                        .take()
                        .unwrap_or(SettingsExitIntent::Close);
                    this.settings_editor.close_pending = false;
                    let _ = this.execute_settings_exit(intent, window, cx);
                });
            });
        })
        .detach();
    }

    fn execute_settings_exit(
        &mut self,
        intent: SettingsExitIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.retire_package_review();
        self.reset_shortcut_editing_state();
        self.clipboard.controls.confirmation = None;
        self.settings_editor.modal_return_focus = None;
        match intent {
            SettingsExitIntent::Close => {
                self.toggle_screen(window, cx);
                true
            }
            SettingsExitIntent::Dismiss => {
                self.close_settings_to_background(window, cx);
                true
            }
            SettingsExitIntent::Wake(mode) => {
                self.toggle_screen(window, cx);
                self.activate_from_entry(mode, false, window, cx)
            }
            SettingsExitIntent::Quit => {
                cx.emit(LauncherEvent::QuitRequested);
                false
            }
        }
    }

    pub(in crate::launcher::view) fn revert_settings_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_editor.draft_save_queued = false;
        self.settings_editor.bulk_editor = None;
        self.settings_editor.history_path_editing = None;
        self.settings_editor.draft = self.preferences.clone();
        self.sync_settings_editor_inputs(&self.settings_editor.draft, true, window, cx);
        self.settings_editor.close_pending = false;
        self.settings_editor.modal_return_focus = None;
        self.clipboard.controls.confirmation = None;
        self.settings_editor.model.error = None;
        self.notice = None;
        self.reset_shortcut_editing_state();
        let saved_locale = locale_for_language(self.preferences.ui_language);
        if self.locale != saved_locale {
            self.locale = saved_locale;
            self.model.set_locale(saved_locale);
            cx.emit(LauncherEvent::PreferencesApplied {
                locale: saved_locale,
                preferences: self.registered_preferences(),
            });
        }
        self.sync_search_placeholder(window, cx);
        if let Some(controls) = &self.settings_editor.controls {
            controls.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn discard_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.retire_package_review();
        let intent = self
            .settings_editor
            .exit_intent
            .take()
            .unwrap_or(SettingsExitIntent::Close);
        self.revert_settings_draft(window, cx);
        if matches!(intent, SettingsExitIntent::Quit) {
            self.toggle_screen(window, cx);
        }
        let _ = self.execute_settings_exit(intent, window, cx);
    }

    pub(in crate::launcher::view) fn apply_preferences_result(
        &mut self,
        preferences: HostPreferences,
        host_error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let next_locale = locale_for_language(preferences.ui_language);
        if self.locale != next_locale {
            self.locale = next_locale;
            self.model.set_locale(self.locale);
            self.defer_on_window(cx, |this, window, cx| {
                this.refresh_editor_placeholders(window, cx);
            });
        }
        // Keep a failed startup controller for retries. Manager creation itself
        // can also fail, so recover it here when the live runtime is available.
        self.hotkey_error = if let Some(hotkeys) = self.hotkeys.as_mut() {
            hotkeys
                .register(&preferences)
                .map_err(|error| format!("{error:#}"))
                .err()
        } else if self.live.is_some() {
            match HotKeyController::new(&preferences) {
                Ok(controller) => {
                    let error = controller.registration_error().map(str::to_owned);
                    self.hotkeys = Some(controller);
                    error
                }
                Err(error) => Some(format!("{error:#}")),
            }
        } else {
            self.hotkey_error.clone()
        };
        let instant = std::mem::take(&mut self.settings_editor.saving_instant_preferences);
        if instant {
            sync_instant_preference_fields(&mut self.settings_editor.draft, &preferences);
        }
        let current_draft = self.preferences_from_editors(cx);
        let draft_matches_saved = current_draft == preferences;
        let login_item_changed = self.preferences.launch_at_login != preferences.launch_at_login;
        let committed = preferences.clone();
        self.preferences = preferences.clone();
        if draft_matches_saved {
            self.settings_editor.draft = preferences;
            if !instant && self.settings_has_pending_quick_add(cx) {
                self.schedule_quick_add_sync(committed, cx);
            }
        }
        self.settings_editor.model.saving = false;

        let effective = self.registered_preferences();
        let combined_error = host_error.clone().or_else(|| self.hotkey_error_message());
        if login_item_changed || host_error.is_some() {
            self.settings_editor.model.login_item_error = host_error;
        }
        if !draft_matches_saved && !instant {
            self.set_notice(
                l10n::new_edits_were_made_while_saving_save(self.locale),
                components::NoticeKind::Warning,
            );
        } else if let Some(error) = combined_error {
            self.set_notice(error, components::NoticeKind::Error);
        } else {
            self.settings_editor.model.error = None;
            self.clear_notice();
            if !self.settings_editor.close_pending {
                self.show_hud_toast(
                    l10n::settings_saved(self.locale),
                    IconName::Check,
                    components::NoticeKind::Success,
                    cx,
                );
            }
        }
        cx.emit(LauncherEvent::PreferencesApplied {
            locale: self.locale,
            preferences: effective,
        });
        if self.settings_editor.close_pending && draft_matches_saved && self.notice.is_none() {
            self.finish_settings_exit_after_save(cx);
        }
    }
}

fn sync_instant_preference_fields(target: &mut HostPreferences, source: &HostPreferences) {
    target.ui_theme = source.ui_theme;
    target.ui_text_scale = source.ui_text_scale;
    target.ui_language = source.ui_language;
    target.launch_at_login = source.launch_at_login;
    target.capture_finder_selection = source.capture_finder_selection;
    target.capture_selected_text = source.capture_selected_text;
    target.capture_browser_current_page = source.capture_browser_current_page;
    target.capture_clipboard = source.capture_clipboard;
    target.file_search_enabled = source.file_search_enabled;
    target.home_search_files = source.home_search_files;
    target.file_search_engine = source.file_search_engine;
    target.file_search_include_hidden = source.file_search_include_hidden;
    target.file_search_content_enabled = source.file_search_content_enabled;
}

impl LauncherView {
    pub(in crate::launcher::view) fn handle_settings_escape(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.handle_settings_modal_escape(window, cx) {
            return;
        }
        if self.settings_editor.action_picker_open {
            self.close_action_shortcut_picker(cx);
            self.settings_editor
                .controls()
                .focus_handle
                .focus(window, cx);
        } else {
            self.request_close_settings(window, cx);
        }
    }

    pub(in crate::launcher::view) fn settings_modal_active(&self) -> bool {
        self.is_settings_surface()
            && (self.settings_editor.close_pending
                || self.clipboard.controls.confirmation.is_some()
                || self.settings_editor.action_picker_open)
    }

    pub(in crate::launcher::view) fn handle_settings_modal_escape(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.settings_modal_active() {
            return false;
        }
        self.shortcuts.recording = None;
        if self.clipboard.controls.confirmation.is_some() {
            self.cancel_clipboard_confirmation(window, cx);
        } else if self.settings_editor.action_picker_open {
            self.close_action_shortcut_picker(cx);
            self.settings_editor
                .controls()
                .focus_handle
                .focus(window, cx);
        } else {
            self.cancel_settings_close_prompt(window, cx);
        }
        true
    }
}
