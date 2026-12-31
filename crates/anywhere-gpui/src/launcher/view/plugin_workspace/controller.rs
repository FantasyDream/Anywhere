use super::*;
use crate::host::{
    HostRequest, PluginWorkspace, PluginWorkspaceActionKind, PluginWorkspacePasteDelivery,
};
use anywhere_protocol::native_bridge::NativeSelection;

impl LauncherView {
    fn plugin_workspace_live_invocation(&self) -> Option<(Arc<LiveLauncher>, String)> {
        Some((
            self.live.clone()?,
            self.plugin_workspace.model.invocation_id()?.to_owned(),
        ))
    }

    pub(crate) fn open_plugin_workspace(
        &mut self,
        invocation_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::PluginWorkspace {
            self.close_plugin_workspace(cx);
            self.screen = Screen::Launcher;
        }
        self.open_screen(Screen::PluginWorkspace, window, cx);
        self.ensure_plugin_workspace_controls(window, cx);
        self.plugin_workspace
            .begin_open(Some(invocation_id.clone()));
        self.plugin_workspace.model.clear();
        self.plugin_workspace.pending.cancel();
        self.request_plugin_workspace_snapshot(invocation_id, true, cx);
        cx.notify();
    }

    pub(crate) fn initialize_plugin_workspace_tool_window(
        &mut self,
        snapshot: PluginWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screen = Screen::PluginWorkspace;
        self.ensure_plugin_workspace_controls(window, cx);
        self.plugin_workspace.begin_open(None);
        self.plugin_workspace.model.begin(snapshot);
        self.apply_plugin_workspace_snapshot_to_editors(window, cx);
        self.focus_plugin_workspace_default_pane(window, cx);
        cx.notify();
    }

    pub(crate) fn request_plugin_workspace_snapshot(
        &mut self,
        invocation_id: String,
        focus_default: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            if self.plugin_workspace.model.workspace().is_none() {
                self.plugin_workspace.opening_invocation = None;
            }
            self.plugin_workspace
                .model
                .show_error("Native workspace runtime unavailable".into());
            return;
        };
        let expected_invocation = invocation_id.clone();
        let request = live.native_workspace_snapshot(invocation_id);
        self.poll_plugin_workspace_request(
            request,
            move |this, result, cx| match result {
                Ok(snapshot) if snapshot.invocation_id == expected_invocation => {
                    this.install_plugin_workspace_snapshot(snapshot, focus_default, cx);
                }
                Ok(_) => {}
                Err(error) => {
                    if this.plugin_workspace.model.workspace().is_none()
                        && this.plugin_workspace.opening_invocation.as_deref()
                            == Some(expected_invocation.as_str())
                    {
                        this.plugin_workspace.opening_invocation = None;
                    }
                    this.plugin_workspace.model.show_error(error);
                    cx.notify();
                }
            },
            cx,
        );
    }

    fn install_plugin_workspace_snapshot(
        &mut self,
        snapshot: PluginWorkspace,
        focus_default: bool,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            if let Some(live) = self.live.as_deref() {
                live.native_workspace_dispose_now(&snapshot.invocation_id);
            }
            return;
        }
        if self.plugin_workspace.model.workspace().is_none() {
            if self
                .plugin_workspace
                .opening_invocation
                .as_deref()
                .is_some_and(|expected| expected != snapshot.invocation_id)
            {
                if let Some(live) = self.live.as_deref() {
                    live.native_workspace_dispose_now(&snapshot.invocation_id);
                }
                return;
            }
            self.plugin_workspace.model.begin(snapshot);
            self.plugin_workspace.opening_invocation = None;
            self.plugin_workspace.resume_pending = false;
            self.plugin_workspace.resume_retry_pending = false;
        } else if !self.plugin_workspace.model.apply_snapshot(snapshot) {
            return;
        }
        self.sync_plugin_workspace_editors_and_focus(focus_default, cx);
    }

    fn sync_plugin_workspace_editors_and_focus(
        &mut self,
        focus_default: bool,
        cx: &mut Context<Self>,
    ) {
        self.defer_on_window(cx, move |this, window, cx| {
            if this.screen != Screen::PluginWorkspace {
                return;
            }
            this.apply_plugin_workspace_snapshot_to_editors(window, cx);
            if focus_default {
                this.focus_plugin_workspace_default_pane(window, cx);
            }
        });
        cx.notify();
    }

    pub(crate) fn close_plugin_workspace(&mut self, cx: &mut Context<Self>) {
        self.plugin_workspace.pending.cancel();
        self.plugin_workspace.open_generation =
            self.plugin_workspace.open_generation.wrapping_add(1);
        let invocation_id = self
            .plugin_workspace
            .model
            .invocation_id()
            .map(str::to_owned)
            .or_else(|| self.plugin_workspace.opening_invocation.clone());
        if let (Some(live), Some(invocation_id)) = (self.live.as_deref(), invocation_id.as_deref())
        {
            live.native_workspace_dispose_now(invocation_id);
        }
        self.plugin_workspace.controls = None;
        self.plugin_workspace.model.clear();
        self.plugin_workspace.reset_resume_state();
        self.plugin_workspace.opening_invocation = None;
        cx.notify();
    }

    pub(crate) fn interrupt_plugin_workspace_for_hide(&mut self) {
        self.plugin_workspace.pending.cancel();
        self.plugin_workspace.model.interrupt();
        self.plugin_workspace.open_generation =
            self.plugin_workspace.open_generation.wrapping_add(1);
        self.plugin_workspace.reset_resume_state();
        self.plugin_workspace.resume_pending = true;
    }

    pub(crate) fn sync_plugin_workspace_context(&mut self, cx: &mut Context<Self>) {
        if self.kind != ViewKind::Main
            || self.screen != Screen::PluginWorkspace
            || !self.presence.presented
        {
            return;
        }
        if self.plugin_workspace.model.draft_sync_failed
            || self.plugin_workspace.model.draft_write_pending()
            || !self.plugin_workspace.model.is_idle()
            || self.plugin_workspace.model.composing
            || self.plugin_workspace.resume_pending
            || self.plugin_workspace.resume_retry_pending
            || self.plugin_workspace.resume_in_flight
            || self.plugin_workspace.context_sync_in_flight
        {
            self.plugin_workspace.context_sync_pending = true;
            return;
        }
        let Some(local) = self.plugin_workspace.model.workspace().cloned() else {
            self.plugin_workspace.context_sync_pending = true;
            return;
        };
        let Some(live) = self.live.clone() else {
            return;
        };
        if !self.plugin_workspace.start_context_sync() {
            return;
        }
        let expected_invocation = local.invocation_id.clone();
        let expected_session = local.session_id;
        let request_state_seq = self.plugin_workspace.model.state_seq();
        let request_input = local.input.clone();
        let request = live.native_workspace_sync_context(expected_invocation.clone());
        self.poll_plugin_workspace_request(
            request,
            move |this, result, cx| {
                this.plugin_workspace.finish_context_sync();
                match result {
                    Ok(Some(snapshot))
                        if snapshot.invocation_id == expected_invocation
                            && snapshot.session_id == expected_session
                            && !this.plugin_workspace.model.draft_sync_failed
                            && !this.plugin_workspace.model.draft_write_pending()
                            && this.plugin_workspace.model.accepts_snapshot(&snapshot) =>
                    {
                        if !this.plugin_workspace.model.is_idle()
                            || this.plugin_workspace.model.composing
                        {
                            this.plugin_workspace.context_sync_pending = true;
                            return;
                        }
                        let current_state_seq = this.plugin_workspace.model.state_seq();
                        let current_input = this
                            .plugin_workspace
                            .model
                            .workspace()
                            .map(|workspace| workspace.input.clone());
                        let local_config = this.plugin_workspace.model.workspace().cloned();
                        let input_unchanged =
                            current_input.as_deref() == Some(request_input.as_str());
                        if current_state_seq != request_state_seq && !input_unchanged {
                            cx.notify();
                            return;
                        }
                        let config_operations = if current_state_seq != request_state_seq {
                            local_config
                                .as_ref()
                                .map(|local| model::resume_config_operations(&snapshot, local))
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        let had_config_operations = !config_operations.is_empty();
                        let mut snapshot = snapshot;
                        if current_state_seq != request_state_seq {
                            if let Some(local) = local_config {
                                snapshot.mode = local.mode;
                                snapshot.formula = local.formula;
                                snapshot.formulas = local.formulas;
                                snapshot.indentation = local.indentation;
                            }
                        }
                        let snapshot_input = snapshot.input.clone();
                        if this.plugin_workspace.model.apply_snapshot(snapshot) {
                            let input_changed =
                                current_input.as_deref() != Some(snapshot_input.as_str());
                            this.sync_plugin_workspace_editors_and_focus(false, cx);
                            for operation in config_operations {
                                this.plugin_workspace.model.queue_config(operation);
                            }
                            if !this.plugin_workspace.model.queued_config_is_empty() {
                                this.pump_plugin_workspace_config(cx);
                            }
                            if input_changed || had_config_operations {
                                this.schedule_plugin_workspace_automatic_compute(cx);
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        this.plugin_workspace.model.show_error(error);
                        cx.notify();
                    }
                }
            },
            cx,
        );
    }

    pub(crate) fn request_plugin_workspace_resume_snapshot(&mut self, cx: &mut Context<Self>) {
        if !self.plugin_workspace.resume_pending
            || self.screen != Screen::PluginWorkspace
            || !self.presence.presented
        {
            return;
        }
        self.plugin_workspace.resume_pending = false;
        self.plugin_workspace.resume_retry_pending = false;
        self.request_plugin_workspace_resume_snapshot_now(cx);
    }

    fn request_plugin_workspace_resume_snapshot_now(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        let Some(local) = self.plugin_workspace.model.workspace().cloned() else {
            let Some(invocation_id) = self.plugin_workspace.opening_invocation.clone() else {
                return;
            };
            self.request_plugin_workspace_snapshot(invocation_id, true, cx);
            return;
        };
        let Some(live) = self.live.clone() else {
            return;
        };
        let invocation_id = local.invocation_id.clone();
        let expected_invocation = invocation_id.clone();
        let expected_session = local.session_id;
        let request_state_seq = self.plugin_workspace.model.state_seq();
        let request_revision = self.plugin_workspace.model.revision;
        let request = live.native_workspace_snapshot(invocation_id);
        self.plugin_workspace.resume_in_flight = true;
        self.poll_plugin_workspace_request(
            request,
            move |this, result, cx| {
                this.plugin_workspace.resume_in_flight = false;
                match result {
                    Ok(snapshot)
                        if snapshot.invocation_id == expected_invocation
                            && snapshot.session_id == expected_session =>
                    {
                        let decision = this.plugin_workspace.model.resume_snapshot_decision(
                            &snapshot,
                            request_state_seq,
                            request_revision,
                        );
                        match decision {
                            model::PluginWorkspaceResumeDecision::Ignore => {}
                            model::PluginWorkspaceResumeDecision::Defer => {
                                this.plugin_workspace.model.apply_version(&snapshot);
                                this.plugin_workspace.resume_retry_pending = true;
                            }
                            model::PluginWorkspaceResumeDecision::Install => {
                                let recovering = this.plugin_workspace.model.draft_sync_failed;
                                this.plugin_workspace.model.draft_sync_failed = false;
                                if recovering {
                                    this.plugin_workspace.model.error = None;
                                }
                                let resume_compute =
                                    this.plugin_workspace.model.has_unfinished_compute();
                                this.install_plugin_workspace_snapshot(snapshot, !recovering, cx);
                                if this.plugin_workspace.model.manual_compute_pending {
                                    this.maybe_run_plugin_workspace_compute(cx);
                                } else if resume_compute {
                                    this.schedule_plugin_workspace_automatic_compute(cx);
                                }
                            }
                            model::PluginWorkspaceResumeDecision::Reconcile => {
                                let Some(local) = this.plugin_workspace.model.workspace().cloned()
                                else {
                                    return;
                                };
                                let recovering = this.plugin_workspace.model.draft_sync_failed;
                                let resume_compute = !recovering
                                    || this.plugin_workspace.model.has_unfinished_compute();
                                this.plugin_workspace.model.draft_sync_failed = false;
                                this.plugin_workspace.model.error = None;
                                this.plugin_workspace.model.auto_compute_due = false;
                                let local_selection =
                                    this.plugin_workspace.model.native_selection();
                                let draft_differs = local.input != snapshot.input;
                                let config_operations =
                                    model::resume_config_operations(&snapshot, &local);
                                this.plugin_workspace.model.apply_version(&snapshot);
                                if draft_differs {
                                    this.plugin_workspace
                                        .model
                                        .note_local_edit(local.input.clone(), local_selection);
                                    this.plugin_workspace.actions_return_focus = None;
                                    this.plugin_workspace.model.queue_source(
                                        model::PluginWorkspaceSourceOperation::Edit(
                                            model::PluginWorkspaceEdit {
                                                text: local.input,
                                                selection: local_selection,
                                            },
                                        ),
                                    );
                                }
                                for operation in config_operations {
                                    this.plugin_workspace.model.queue_config(operation);
                                }
                                if draft_differs {
                                    this.pump_plugin_workspace_source(cx);
                                }
                                if !this.plugin_workspace.model.queued_config_is_empty() {
                                    this.pump_plugin_workspace_config(cx);
                                }
                                if resume_compute
                                    && !this.plugin_workspace.model.manual_compute_pending
                                {
                                    this.schedule_plugin_workspace_automatic_compute(cx);
                                }
                                this.sync_plugin_workspace_editors_and_focus(false, cx);
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        this.plugin_workspace.model.show_error(error);
                        cx.notify();
                    }
                }
            },
            cx,
        );
    }

    fn maybe_request_plugin_workspace_resume_retry(&mut self, cx: &mut Context<Self>) {
        if !self.plugin_workspace.resume_retry_pending
            || self.plugin_workspace.resume_pending
            || self.plugin_workspace.resume_in_flight
            || self.screen != Screen::PluginWorkspace
            || !self.presence.presented
            || self.plugin_workspace.model.workspace().is_none()
            || !self.plugin_workspace.model.is_idle()
            || self.plugin_workspace.model.composing
            || (!self.plugin_workspace.model.draft_sync_failed
                && (self.plugin_workspace.model.auto_compute_due
                    || self.plugin_workspace.model.manual_compute_pending))
        {
            return;
        }
        self.plugin_workspace.resume_retry_pending = false;
        self.request_plugin_workspace_resume_snapshot_now(cx);
    }

    fn maybe_pump_plugin_workspace_context_sync(&mut self, cx: &mut Context<Self>) {
        if !self.plugin_workspace.context_sync_pending
            || self.plugin_workspace.context_sync_in_flight
        {
            return;
        }
        self.sync_plugin_workspace_context(cx);
    }

    pub(crate) fn poll_plugin_workspace_request<Reply: 'static>(
        &mut self,
        request: HostRequest<Reply>,
        apply: impl FnOnce(&mut Self, Result<Reply, String>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let open_generation = self.plugin_workspace.open_generation;
        cx.spawn(async move |this, cx| {
            let result = match request.await {
                Ok(Ok(reply)) => Ok(reply),
                Ok(Err(error)) => Err(error),
                Err(_) => Err("host request closed".to_owned()),
            };
            let _ = this.update(cx, |this, cx| {
                if this.screen != Screen::PluginWorkspace
                    || !this.presence.presented
                    || this.plugin_workspace.open_generation != open_generation
                {
                    return;
                }
                apply(this, result, cx);
                this.maybe_request_plugin_workspace_resume_retry(cx);
                this.maybe_pump_plugin_workspace_context_sync(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn run_plugin_workspace_compute_for(
        model: &mut model::PluginWorkspaceModel,
        kind: PluginWorkspaceComputeKind,
    ) -> Option<model::PluginWorkspaceRequestToken> {
        let started = match kind {
            PluginWorkspaceComputeKind::Automatic => model.request_automatic_compute(),
            PluginWorkspaceComputeKind::Manual => model.request_manual_compute(false),
        };
        let token = started.then(|| model.request_token()).flatten();
        #[cfg(test)]
        if token.is_some() {
            model.compute_started = model.compute_started.wrapping_add(1);
        }
        token
    }

    pub(crate) fn plugin_workspace_source_changed(
        &mut self,
        text: String,
        byte_range: std::ops::Range<usize>,
        reversed: bool,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        let selection = model::selection_from_text(&text, byte_range, reversed);
        let operation = if let Some(paste) = self.plugin_workspace.model.take_matching_paste(&text)
        {
            model::PluginWorkspaceSourceOperation::Paste(paste)
        } else {
            self.plugin_workspace.model.discard_captured_paste();
            model::PluginWorkspaceSourceOperation::Edit(model::PluginWorkspaceEdit {
                text: text.clone(),
                selection,
            })
        };
        self.plugin_workspace.model.note_local_edit(text, selection);
        self.plugin_workspace.actions_return_focus = None;
        self.plugin_workspace.model.queue_source(operation);
        self.clear_plugin_workspace_visible_result(cx);
        self.pump_plugin_workspace_source(cx);
        self.schedule_plugin_workspace_automatic_compute(cx);
        self.schedule_plugin_workspace_composition_sync(cx);
        cx.notify();
    }

    pub(crate) fn plugin_workspace_formula_changed(
        &mut self,
        formula: String,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        self.plugin_workspace.model.note_formula_change(formula);
        self.finish_plugin_workspace_config_change(false, true, cx);
    }

    fn finish_plugin_workspace_config_change(
        &mut self,
        sync_formula: bool,
        sync_composition: bool,
        cx: &mut Context<Self>,
    ) {
        self.plugin_workspace.actions_return_focus = None;
        self.clear_plugin_workspace_visible_result(cx);
        if sync_formula {
            self.sync_plugin_workspace_formula_from_model(cx);
        }
        self.pump_plugin_workspace_config(cx);
        self.schedule_plugin_workspace_automatic_compute(cx);
        if sync_composition {
            self.schedule_plugin_workspace_composition_sync(cx);
        }
        cx.notify();
    }

    fn activate_plugin_workspace_mode(&mut self, mode: String, cx: &mut Context<Self>) {
        self.plugin_workspace.model.note_mode_change(mode);
        self.finish_plugin_workspace_config_change(true, false, cx);
    }

    pub(crate) fn plugin_workspace_switch_mode(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        let Some(mode) = self.plugin_workspace.model.next_mode(forward) else {
            return;
        };
        self.activate_plugin_workspace_mode(mode, cx);
    }

    pub(crate) fn plugin_workspace_select_mode(&mut self, mode: String, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        if self
            .plugin_workspace
            .model
            .workspace()
            .is_none_or(|workspace| workspace.mode == mode)
        {
            return;
        }
        self.activate_plugin_workspace_mode(mode, cx);
    }

    pub(crate) fn plugin_workspace_toggle_indentation(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        let Some(current) = self
            .plugin_workspace
            .model
            .workspace()
            .map(|ws| ws.indentation)
        else {
            return;
        };
        let next = if current == 2 { 4 } else { 2 };
        self.plugin_workspace.model.note_indentation_change(next);
        self.finish_plugin_workspace_config_change(false, false, cx);
    }

    fn sync_plugin_workspace_formula_from_model(&mut self, cx: &mut Context<Self>) {
        let Some(formula) = self
            .plugin_workspace
            .model
            .workspace()
            .map(|workspace| workspace.formula.clone())
        else {
            return;
        };
        let Some(editor) = self
            .plugin_workspace
            .controls
            .as_ref()
            .map(|controls| controls.formula.clone())
        else {
            return;
        };
        let guard = self.plugin_workspace.sync_guard.clone();
        guard.set(true);
        let window_handle = self.window_handle;
        let _ = cx.update_window(window_handle, |_, window, cx| {
            editor.update(cx, |state, cx| {
                if state.value().as_ref() != formula.as_str() {
                    state.set_value(formula, window, cx);
                }
            });
        });
        let guard_reset = guard.clone();
        cx.defer(move |_| guard_reset.set(false));
    }

    fn clear_plugin_workspace_visible_result(&mut self, cx: &mut Context<Self>) {
        self.defer_on_window(cx, |this, window, cx| {
            if this.screen != Screen::PluginWorkspace {
                return;
            }
            let has_fresh_result =
                this.plugin_workspace
                    .model
                    .workspace()
                    .is_some_and(|workspace| {
                        workspace.output.is_some()
                            || !workspace.spans.is_empty()
                            || !workspace.output_spans.is_empty()
                            || !workspace.diagnostics.is_empty()
                            || workspace.count.is_some()
                    });
            if has_fresh_result {
                return;
            }
            this.ensure_plugin_workspace_controls(window, cx);
            this.clear_cached_editor_decorations();
            if let Some(controls) = this.plugin_workspace.controls.as_ref() {
                let source = controls.source.clone();
                let output = controls.output.clone();
                source.update(cx, |state, cx| {
                    state.set_decorations(Vec::new(), cx);
                });
                output.update(cx, |state, cx| {
                    state.set_decorations(Vec::new(), cx);
                    if !state.value().is_empty() {
                        let scroll = state.scroll_offset();
                        state.replace_all("", window, cx);
                        state.set_scroll_offset(scroll, cx);
                    }
                });
            }
            cx.notify();
        });
    }

    fn fail_plugin_workspace_sync(&mut self, revision: u64, error: String) {
        self.plugin_workspace.pending.cancel();
        let newer_draft = self.plugin_workspace.model.revision != revision;
        let retry_manual = newer_draft && self.plugin_workspace.model.manual_compute_pending;
        self.plugin_workspace.model.fail_draft_sync(error);
        if newer_draft {
            self.plugin_workspace.model.manual_compute_pending = retry_manual;
            self.plugin_workspace.resume_retry_pending = true;
        }
    }

    fn apply_plugin_workspace_version_result(
        &mut self,
        revision: u64,
        result: Result<crate::host::PluginWorkspaceVersion, String>,
    ) {
        match result {
            Ok(version) => {
                if !self.plugin_workspace.model.apply_version_info(&version) {
                    self.fail_plugin_workspace_sync(revision, l10n::action_failed(self.locale));
                }
            }
            Err(error) => self.fail_plugin_workspace_sync(revision, error),
        }
    }

    fn retry_plugin_workspace_draft(&mut self, cx: &mut Context<Self>) {
        if !self.plugin_workspace.resume_in_flight {
            self.plugin_workspace.resume_retry_pending = true;
            self.maybe_request_plugin_workspace_resume_retry(cx);
        }
    }

    fn pump_plugin_workspace_source(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        if self.plugin_workspace.model.draft_sync_failed {
            if self.plugin_workspace.model.queued_source.take().is_some() {
                self.retry_plugin_workspace_draft(cx);
            }
            return;
        }
        let revision = self.plugin_workspace.model.revision;
        let Some((operation, token)) = self.plugin_workspace.model.take_queued_source() else {
            self.maybe_run_plugin_workspace_compute(cx);
            return;
        };
        let Some((live, invocation_id)) = self.plugin_workspace_live_invocation() else {
            self.plugin_workspace.model.finish_source(token);
            return;
        };
        let request = match operation {
            model::PluginWorkspaceSourceOperation::Edit(edit) => {
                live.native_workspace_edit(invocation_id, edit.text, edit.selection)
            }
            model::PluginWorkspaceSourceOperation::Clear => {
                live.native_workspace_clear(invocation_id)
            }
            model::PluginWorkspaceSourceOperation::Paste(paste) => {
                let text = match &self.plugin_workspace.model.workspace() {
                    Some(workspace) => workspace.input.clone(),
                    None => return,
                };
                let selection = self.plugin_workspace.model.native_selection();
                let request = live.native_workspace_paste(
                    invocation_id,
                    text,
                    selection,
                    paste.whole_document,
                );
                self.poll_plugin_workspace_request(
                    request,
                    move |this, result, cx| {
                        let current = this.plugin_workspace.model.source_token_is_current(token);
                        let still_current = this.plugin_workspace.model.finish_source(token);
                        if !still_current {
                            return;
                        }
                        match result {
                            Ok(PluginWorkspacePasteDelivery::Applied(snapshot)) => {
                                let version_ok =
                                    this.plugin_workspace.model.apply_version(&snapshot);
                                if version_ok
                                    && current
                                    && this.plugin_workspace.model.is_idle()
                                    && this
                                        .plugin_workspace
                                        .model
                                        .snapshot_matches_configuration(&snapshot)
                                    && this.plugin_workspace.model.accepts_snapshot(&snapshot)
                                {
                                    this.install_plugin_workspace_snapshot(*snapshot, false, cx);
                                }
                                if current && !version_ok {
                                    this.fail_plugin_workspace_sync(
                                        revision,
                                        l10n::action_failed(this.locale),
                                    );
                                } else if current {
                                    this.schedule_plugin_workspace_automatic_compute(cx);
                                }
                            }
                            Ok(PluginWorkspacePasteDelivery::Original { consumed, version }) => {
                                // The system paste already updated the editor.
                                // Only advance versions here so an ordinary or
                                // partially consumed paste keeps its caret and
                                // text instead of being replaced by Core state.
                                let _ = consumed;
                                let version_ok =
                                    this.plugin_workspace.model.apply_version_info(&version);
                                if current && version_ok {
                                    this.schedule_plugin_workspace_automatic_compute(cx);
                                } else if current {
                                    this.fail_plugin_workspace_sync(
                                        revision,
                                        l10n::action_failed(this.locale),
                                    );
                                }
                            }
                            Ok(PluginWorkspacePasteDelivery::Discarded) if current => {
                                this.fail_plugin_workspace_sync(
                                    revision,
                                    l10n::action_failed(this.locale),
                                );
                            }
                            Ok(PluginWorkspacePasteDelivery::Discarded) => {}
                            Err(error) => this.fail_plugin_workspace_sync(revision, error),
                        }
                        this.pump_plugin_workspace_source(cx);
                        this.maybe_run_plugin_workspace_compute(cx);
                        cx.notify();
                    },
                    cx,
                );
                return;
            }
        };
        self.poll_plugin_workspace_request(
            request,
            move |this, result, cx| {
                if !this.plugin_workspace.model.finish_source(token) {
                    return;
                }
                this.apply_plugin_workspace_version_result(revision, result);
                this.pump_plugin_workspace_source(cx);
                this.maybe_run_plugin_workspace_compute(cx);
                cx.notify();
            },
            cx,
        );
    }
    fn pump_plugin_workspace_config(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        if self.plugin_workspace.model.draft_sync_failed {
            if !self.plugin_workspace.model.queued_config_is_empty() {
                self.plugin_workspace.model.queued_config.clear();
                self.retry_plugin_workspace_draft(cx);
            }
            return;
        }
        let revision = self.plugin_workspace.model.revision;
        let Some(operation) = self.plugin_workspace.model.take_queued_config() else {
            self.maybe_run_plugin_workspace_compute(cx);
            return;
        };
        let Some((live, invocation_id)) = self.plugin_workspace_live_invocation() else {
            self.plugin_workspace.model.finish_config();
            return;
        };
        let request = match operation {
            model::PluginWorkspaceConfigOperation::Formula(formula) => {
                live.native_workspace_set_formula(invocation_id, formula)
            }
            model::PluginWorkspaceConfigOperation::Mode(mode) => {
                live.native_workspace_set_mode(invocation_id, mode)
            }
            model::PluginWorkspaceConfigOperation::Indentation(indentation) => {
                live.native_workspace_set_indentation(invocation_id, indentation)
            }
        };
        self.poll_plugin_workspace_request(
            request,
            move |this, result, cx| {
                this.plugin_workspace.model.finish_config();
                this.apply_plugin_workspace_version_result(revision, result);
                this.pump_plugin_workspace_config(cx);
                this.maybe_run_plugin_workspace_compute(cx);
                cx.notify();
            },
            cx,
        );
    }

    pub(crate) fn plugin_workspace_run_now(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        self.plugin_workspace.pending.cancel();
        self.plugin_workspace.model.auto_compute_due = false;
        if self.plugin_workspace.model.composing {
            return;
        }
        self.plugin_workspace.model.manual_compute_pending = true;
        if self.plugin_workspace.model.draft_sync_failed {
            self.retry_plugin_workspace_draft(cx);
            return;
        }
        self.pump_plugin_workspace_source(cx);
        self.pump_plugin_workspace_config(cx);
        self.maybe_run_plugin_workspace_compute(cx);
        cx.notify();
    }

    pub(crate) fn plugin_workspace_clear(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        self.plugin_workspace.pending.cancel();
        let selection = NativeSelection {
            start: 0,
            end: 0,
            direction: anywhere_protocol::native_bridge::NativeSelectionDirection::None,
        };
        self.plugin_workspace
            .model
            .note_local_edit(String::new(), selection);
        self.plugin_workspace.actions_return_focus = None;
        self.plugin_workspace
            .model
            .queue_source(model::PluginWorkspaceSourceOperation::Clear);
        self.clear_plugin_workspace_visible_result(cx);
        self.defer_on_window(cx, |this, window, cx| {
            if this.screen != Screen::PluginWorkspace {
                return;
            }
            this.ensure_plugin_workspace_controls(window, cx);
            if let Some(source) = this
                .plugin_workspace
                .controls
                .as_ref()
                .map(|controls| controls.source.clone())
            {
                let guard = this.plugin_workspace.sync_guard.clone();
                guard.set(true);
                source.update(cx, |state, cx| {
                    if !state.value().is_empty() {
                        state.replace_all("", window, cx);
                    }
                });
                let guard_reset = guard.clone();
                cx.defer(move |_| guard_reset.set(false));
            }
            this.plugin_workspace.model.pane = PluginWorkspacePane::Input;
            this.focus_plugin_workspace_source(window, cx);
            cx.notify();
        });
        self.pump_plugin_workspace_source(cx);
        cx.notify();
    }

    pub(crate) fn plugin_workspace_reload(&mut self, cx: &mut Context<Self>) {
        self.plugin_workspace_run_now(cx);
    }

    pub(crate) fn schedule_plugin_workspace_automatic_compute(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        let delay = self
            .plugin_workspace
            .model
            .workspace()
            .map_or(300, |workspace| workspace.page.debounce_ms);
        let revision = self.plugin_workspace.model.revision;
        self.plugin_workspace.model.note_compute_pending();
        if self.plugin_workspace.model.draft_sync_failed {
            return;
        }
        self.plugin_workspace.pending.schedule(
            Duration::from_millis(u64::from(delay)),
            cx,
            move |this, pending_revision, cx| {
                if !this
                    .plugin_workspace
                    .pending
                    .take_if_current(pending_revision)
                    || this.screen != Screen::PluginWorkspace
                    || !this.presence.presented
                    || this.plugin_workspace.model.revision != revision
                {
                    return;
                }
                this.plugin_workspace.model.auto_compute_due = true;
                this.maybe_run_plugin_workspace_compute(cx);
                cx.notify();
            },
        );
    }

    pub(super) fn maybe_run_plugin_workspace_compute(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        let model = &self.plugin_workspace.model;
        if model.composing
            || model.compute_in_flight.is_some()
            || model.draft_write_pending()
            || model.busy_action.is_some()
            || model
                .workspace()
                .is_some_and(|workspace| workspace.busy_action_id.is_some())
        {
            return;
        }
        let kind = if model.manual_compute_pending {
            PluginWorkspaceComputeKind::Manual
        } else if model.auto_compute_due {
            PluginWorkspaceComputeKind::Automatic
        } else {
            return;
        };
        if !model.compute_allowed() {
            return;
        }
        let Some(token) =
            Self::run_plugin_workspace_compute_for(&mut self.plugin_workspace.model, kind)
        else {
            return;
        };
        self.plugin_workspace.model.note_compute_pending();
        self.plugin_workspace.model.auto_compute_due = false;
        if kind == PluginWorkspaceComputeKind::Manual {
            self.plugin_workspace.model.manual_compute_pending = false;
        }
        self.plugin_workspace.model.clear_result_for_edit();
        self.clear_plugin_workspace_visible_result(cx);
        let Some((live, invocation_id)) = self.plugin_workspace_live_invocation() else {
            self.plugin_workspace.model.finish_compute(token);
            return;
        };
        let trigger = match kind {
            PluginWorkspaceComputeKind::Automatic => {
                anywhere_core::application::native_plugins::ComputeTrigger::Automatic
            }
            PluginWorkspaceComputeKind::Manual => {
                anywhere_core::application::native_plugins::ComputeTrigger::Manual
            }
        };
        let compute_requested = std::time::Instant::now();
        let request = live.native_workspace_compute(invocation_id, trigger);
        self.poll_plugin_workspace_request(
            request,
            move |this, result, cx| {
                tracing::debug!(
                    reply_us = compute_requested.elapsed().as_micros() as u64,
                    ok = matches!(result, Ok(Some(_))),
                    "plugin workspace compute reply received"
                );
                match result {
                    Ok(Some(snapshot)) => {
                        if this.plugin_workspace.model.accept_compute_reply(&token) {
                            this.install_plugin_workspace_snapshot(snapshot, false, cx);
                        } else {
                            this.plugin_workspace.model.finish_compute(token);
                        }
                    }
                    Ok(None) => {
                        if this.plugin_workspace.model.compute_reply_is_current(&token) {
                            this.plugin_workspace.model.clear_unfinished_compute(&token);
                        }
                        this.plugin_workspace.model.finish_compute(token);
                    }
                    Err(error) => {
                        this.plugin_workspace.model.fail_compute(token, error);
                    }
                }
                this.maybe_run_plugin_workspace_compute(cx);
                cx.notify();
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn record_plugin_workspace_paste(
        &mut self,
        item: &gpui_kit::ClipboardItem,
        source: &Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::PluginWorkspace {
            return;
        }
        let Some(payload) = item.text() else {
            self.plugin_workspace.model.discard_captured_paste();
            return;
        };
        let original = source.read(cx).value().to_string();
        let byte_range = source.read(cx).selected_range();
        self.plugin_workspace
            .model
            .record_capture(original, byte_range, payload);
    }

    pub(crate) fn toggle_plugin_workspace_actions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::PluginWorkspace {
            return;
        }
        if self.plugin_workspace.model.actions_open {
            self.close_plugin_workspace_actions_and_restore_focus(window, cx);
            cx.notify();
            return;
        }
        let return_focus = window.focused(cx);
        if !self.plugin_workspace.model.open_actions() {
            self.plugin_workspace.actions_return_focus = None;
            return;
        }
        self.plugin_workspace
            .actions_scroll
            .scroll_to_item(self.plugin_workspace.model.action_selected);
        self.plugin_workspace.actions_return_focus = return_focus;
        cx.notify();
    }

    fn close_plugin_workspace_actions_and_restore_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.plugin_workspace.model.close_actions() {
            return false;
        }
        if let Some(focus) = self.plugin_workspace.actions_return_focus.take() {
            focus.focus(window, cx);
        }
        true
    }

    pub(crate) fn activate_selected_plugin_workspace_action(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self
            .plugin_workspace
            .model
            .selected_action()
            .filter(|action| self.plugin_workspace.model.action_enabled(action))
            .cloned()
        else {
            return;
        };
        self.plugin_workspace.actions_return_focus = None;
        self.plugin_workspace.model.close_actions();
        self.execute_plugin_workspace_action(action.id, cx);
    }

    pub(crate) fn execute_plugin_workspace_action(
        &mut self,
        action_id: String,
        cx: &mut Context<Self>,
    ) {
        self.plugin_workspace.actions_return_focus = None;
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        let Some(action) = self
            .plugin_workspace
            .model
            .actions()
            .iter()
            .find(|action| action.id == action_id)
        else {
            return;
        };
        if action.kind == PluginWorkspaceActionKind::CopyResult
            && self.plugin_workspace.model.copy_result_action().is_none()
        {
            return;
        }
        if !self.plugin_workspace.model.is_idle() {
            return;
        }
        if !self.plugin_workspace.model.begin_action(&action_id) {
            return;
        }
        let Some(token) = self.plugin_workspace.model.request_token() else {
            self.plugin_workspace.model.finish_action(&action_id);
            return;
        };
        let Some(live) = self.live.clone() else {
            self.plugin_workspace.model.finish_action(&action_id);
            self.plugin_workspace
                .model
                .show_error("Native workspace runtime unavailable".into());
            return;
        };
        let Some(invocation_id) = self
            .plugin_workspace
            .model
            .invocation_id()
            .map(str::to_owned)
        else {
            self.plugin_workspace.model.finish_action(&action_id);
            return;
        };
        let action_id_for_response = action_id.clone();
        let locale = self.locale;
        let request = live.native_workspace_action(invocation_id, action_id);
        self.poll_plugin_workspace_request(
            request,
            move |this, result, cx| {
                match result {
                    Ok(delivery) => {
                        let current = this
                            .plugin_workspace
                            .model
                            .complete_action_if_current(&action_id_for_response, &token)
                            && delivery.version.invocation_id == token.invocation_id
                            && delivery.version.session_id == token.session_id
                            && delivery.version.generation >= token.generation;
                        if current {
                            this.plugin_workspace
                                .model
                                .apply_version_info(&delivery.version);
                            let message = delivery.message.unwrap_or_else(|| l10n::copied(locale));
                            this.plugin_workspace.model.show_feedback(message);
                            if delivery.clipboard_written {
                                this.show_hud_toast(
                                    l10n::copied(locale),
                                    IconName::Check,
                                    components::NoticeKind::Success,
                                    cx,
                                );
                            }
                        }
                    }
                    Err(error) => {
                        this.plugin_workspace.model.fail_action_if_current(
                            &action_id_for_response,
                            &token,
                            error,
                        );
                    }
                }
                this.maybe_run_plugin_workspace_compute(cx);
                cx.notify();
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn copy_plugin_workspace_result(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.plugin_workspace.model.copy_result_action().cloned() else {
            return;
        };
        self.execute_plugin_workspace_action(action.id, cx);
    }

    pub(crate) fn open_plugin_workspace_tool_window(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.kind == ViewKind::ToolWindow
            || self.screen != Screen::PluginWorkspace
            || self.plugin_workspace.model.draft_sync_failed
            || self.plugin_workspace.model.draft_write_pending()
            || self.tool_windows.opening.is_some()
        {
            return;
        }
        let Some(workspace) = self.plugin_workspace.model.workspace() else {
            return;
        };
        let Some(live) = self.live.clone() else {
            return;
        };
        let key = workspace.invocation_id.clone();
        let workspace_generation = workspace.generation;
        if self.activate_existing_tool_window(&key, cx) {
            return;
        }
        let origin = tool_window::ToolWindowOpenOrigin::PluginWorkspace {
            invocation_id: key.clone(),
            generation: self.live_state.generation,
            session_id: self.live_state.session_id,
            workspace_generation,
        };
        let locale = self.locale;
        self.tool_windows.opening = Some(key.clone());
        let request = live.native_workspace_tool_window(key);
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .unwrap_or_else(|_| Err("host request closed".to_owned()));
            let _ = this.update(cx, |view, cx| match result {
                Ok((child_live, snapshot)) => {
                    view.open_plugin_workspace_window(origin, child_live, snapshot, locale, cx);
                }
                Err(error) => {
                    view.finish_open_tool_window_err(&origin, error, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn open_plugin_workspace_window(
        &mut self,
        origin: tool_window::ToolWindowOpenOrigin,
        child_live: Arc<LiveLauncher>,
        snapshot: PluginWorkspace,
        locale: Locale,
        cx: &mut Context<Self>,
    ) {
        let title = model::localized(&snapshot.localized_titles, &snapshot.title, locale);
        self.spawn_tool_window(
            title,
            origin,
            child_live,
            locale,
            move |view, _, window, cx| {
                view.initialize_plugin_workspace_tool_window(snapshot, window, cx)
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn handle_plugin_workspace_shortcut(
        &mut self,
        key: &str,
        modifiers: KeyModifiers,
        repeated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.screen != Screen::PluginWorkspace {
            return false;
        }
        let composing = self.plugin_workspace_is_composing(window, cx);
        if composing != self.plugin_workspace.model.composing {
            self.set_plugin_workspace_composing(composing, cx);
        }
        let pane = self.plugin_workspace_focused_pane(window, cx);
        let menu_open = self.plugin_workspace.model.actions_open;
        let Some(shortcut) = effective_shortcut(key, modifiers, pane, menu_open, composing) else {
            return false;
        };
        if repeated
            && !matches!(
                shortcut,
                PluginWorkspaceShortcut::MenuNext | PluginWorkspaceShortcut::MenuPrevious
            )
        {
            return true;
        }
        match shortcut {
            PluginWorkspaceShortcut::MenuNext | PluginWorkspaceShortcut::MenuNextFocus => {
                self.plugin_workspace.model.move_action_selection(true);
                self.plugin_workspace
                    .actions_scroll
                    .scroll_to_item(self.plugin_workspace.model.action_selected);
                cx.notify();
            }
            PluginWorkspaceShortcut::MenuPrevious | PluginWorkspaceShortcut::MenuPreviousFocus => {
                self.plugin_workspace.model.move_action_selection(false);
                self.plugin_workspace
                    .actions_scroll
                    .scroll_to_item(self.plugin_workspace.model.action_selected);
                cx.notify();
            }
            PluginWorkspaceShortcut::MenuActivate => {
                self.activate_selected_plugin_workspace_action(cx);
            }
            PluginWorkspaceShortcut::NextMode => {
                self.plugin_workspace_switch_mode(true, cx);
            }
            PluginWorkspaceShortcut::PreviousMode => {
                self.plugin_workspace_switch_mode(false, cx);
            }
            PluginWorkspaceShortcut::FocusFormula => {
                self.focus_plugin_workspace_formula(window, cx);
                self.plugin_workspace.model.pane = PluginWorkspacePane::Formula;
                cx.notify();
            }
            PluginWorkspaceShortcut::CyclePane { backward } => {
                let next =
                    match (pane, backward) {
                        (PluginWorkspacePane::Input, false)
                        | (PluginWorkspacePane::Formula, true) => PluginWorkspacePane::Output,
                        (PluginWorkspacePane::Output, false)
                        | (PluginWorkspacePane::Input, true) => PluginWorkspacePane::Formula,
                        (PluginWorkspacePane::Formula, false)
                        | (PluginWorkspacePane::Output, true) => PluginWorkspacePane::Input,
                    };
                self.plugin_workspace.model.pane = next;
                if let Some(controls) = self.plugin_workspace_controls() {
                    match next {
                        PluginWorkspacePane::Input => {
                            let target = controls.source.clone();
                            target.update(cx, |editor, cx| editor.focus(window, cx));
                        }
                        PluginWorkspacePane::Output => {
                            let target = controls.output.clone();
                            target.update(cx, |editor, cx| editor.focus(window, cx));
                        }
                        PluginWorkspacePane::Formula => {
                            let target = controls.formula.clone();
                            target.update(cx, |editor, cx| editor.focus(window, cx));
                        }
                    }
                }
                self.record_focus_transition();
                cx.notify();
            }
            PluginWorkspaceShortcut::Run => {
                self.plugin_workspace_run_now(cx);
            }
            PluginWorkspaceShortcut::CopyResult => {
                self.copy_plugin_workspace_result(cx);
            }
            PluginWorkspaceShortcut::ToggleActions => {
                self.toggle_plugin_workspace_actions(window, cx);
            }
            PluginWorkspaceShortcut::Escape => {
                if self.close_plugin_workspace_actions_and_restore_focus(window, cx) {
                    cx.notify();
                } else {
                    self.go_back(window, cx);
                }
            }
        }
        true
    }
}
