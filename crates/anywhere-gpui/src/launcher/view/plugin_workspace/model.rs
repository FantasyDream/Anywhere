use super::adapter;
use crate::host::{
    PluginWorkspace, PluginWorkspaceAction, PluginWorkspaceActionKind, PluginWorkspaceDiagnostic,
    PluginWorkspaceMode, PluginWorkspaceVersion,
};
use anywhere_protocol::native_bridge::{NativeHighlightSpan, NativeSelection};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum PluginWorkspacePane {
    #[default]
    Input,
    Formula,
    Output,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PluginWorkspaceComputeKind {
    Automatic,
    Manual,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PluginWorkspaceShortcut {
    NextMode,
    PreviousMode,
    FocusFormula,
    CyclePane { backward: bool },
    Run,
    CopyResult,
    ToggleActions,
    Escape,
    MenuNext,
    MenuPrevious,
    MenuNextFocus,
    MenuPreviousFocus,
    MenuActivate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PluginWorkspaceEdit {
    pub(super) text: String,
    pub(super) selection: NativeSelection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PluginWorkspaceCapturedPaste {
    pub(super) payload: String,
    pub(super) byte_range: Range<usize>,
    pub(super) whole_document: bool,
}

impl PluginWorkspaceCapturedPaste {
    pub(super) fn matches_result(&self, text: &str, original: &str) -> bool {
        self.byte_range.end <= original.len()
            && self.byte_range.start <= self.byte_range.end
            && original.is_char_boundary(self.byte_range.start)
            && original.is_char_boundary(self.byte_range.end)
            && format!(
                "{}{}{}",
                &original[..self.byte_range.start],
                self.payload,
                &original[self.byte_range.end..]
            ) == text
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PluginWorkspaceSourceOperation {
    Edit(PluginWorkspaceEdit),
    Paste(PluginWorkspaceCapturedPaste),
    Clear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PluginWorkspaceConfigOperation {
    Formula(String),
    Mode(String),
    Indentation(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PluginWorkspaceSourceToken {
    pub(super) epoch: u64,
    pub(super) paste: bool,
    pub(super) whole_document: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PluginWorkspaceRequestToken {
    pub(super) session_id: u32,
    pub(super) invocation_id: String,
    pub(super) generation: u64,
    pub(super) content_version: u64,
    pub(super) revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PluginWorkspaceResumeDecision {
    Ignore,
    Defer,
    Reconcile,
    Install,
}

#[derive(Default)]
pub(crate) struct PluginWorkspaceModel {
    pub(crate) workspace: Option<PluginWorkspace>,
    pub(crate) actions_open: bool,
    pub(crate) action_selected: usize,
    pub(crate) pane: PluginWorkspacePane,
    pub(crate) revision: u64,
    pub(crate) source_epoch: u64,
    pub(super) state_seq: u64,
    pub(super) source_in_flight: Option<PluginWorkspaceSourceToken>,
    pub(super) queued_source: Option<PluginWorkspaceSourceOperation>,
    pub(super) config_in_flight: bool,
    pub(super) draft_sync_failed: bool,
    pub(super) queued_config: std::collections::VecDeque<PluginWorkspaceConfigOperation>,
    pub(super) compute_in_flight: Option<PluginWorkspaceRequestToken>,
    pub(super) auto_compute_due: bool,
    pub(super) manual_compute_pending: bool,
    pub(super) unfinished_compute_revision: Option<u64>,
    pub(super) captured_paste: Option<(PluginWorkspaceCapturedPaste, String)>,
    pub(super) busy_action: Option<String>,
    pub(super) composing: bool,
    pub(super) composing_reported: Option<bool>,
    pub(super) resume_compute_after_composition: bool,
    pub(super) error: Option<String>,
    pub(super) feedback: Option<String>,
    pub(super) feedback_generation: u64,
    #[cfg(test)]
    pub(super) compute_started: u64,
}

impl PluginWorkspaceModel {
    pub(crate) fn workspace(&self) -> Option<&PluginWorkspace> {
        self.workspace.as_ref()
    }

    pub(super) fn invocation_id(&self) -> Option<&str> {
        self.workspace
            .as_ref()
            .map(|workspace| workspace.invocation_id.as_str())
    }

    fn reset_pending_work(&mut self) {
        self.source_in_flight = None;
        self.queued_source = None;
        self.config_in_flight = false;
        self.queued_config.clear();
        self.compute_in_flight = None;
        self.auto_compute_due = false;
        self.manual_compute_pending = false;
        self.captured_paste = None;
        self.busy_action = None;
        self.composing = false;
        self.composing_reported = None;
        self.resume_compute_after_composition = false;
    }

    fn reset_session_state(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.source_epoch = self.source_epoch.wrapping_add(1);
        self.note_state_change();
        self.actions_open = false;
        self.action_selected = 0;
        self.draft_sync_failed = false;
        self.unfinished_compute_revision = None;
        self.error = None;
        self.feedback = None;
        self.reset_pending_work();
    }

    pub(super) fn begin(&mut self, workspace: PluginWorkspace) {
        self.pane = if workspace.input.is_empty() {
            PluginWorkspacePane::Input
        } else {
            PluginWorkspacePane::Formula
        };
        self.reset_session_state();
        self.workspace = Some(workspace);
    }

    pub(super) fn clear(&mut self) {
        self.workspace = None;
        self.reset_session_state();
    }

    pub(super) fn interrupt(&mut self) {
        self.reset_pending_work();
        self.actions_open = false;
        if let Some(workspace) = self.workspace.as_mut() {
            workspace.busy_action_id = None;
        }
    }

    pub(super) fn request_token(&self) -> Option<PluginWorkspaceRequestToken> {
        let workspace = self.workspace.as_ref()?;
        Some(PluginWorkspaceRequestToken {
            session_id: workspace.session_id,
            invocation_id: workspace.invocation_id.clone(),
            generation: workspace.generation,
            content_version: workspace.content_version,
            revision: self.revision,
        })
    }

    pub(super) fn request_token_is_current(&self, token: &PluginWorkspaceRequestToken) -> bool {
        self.request_token().as_ref() == Some(token)
    }

    pub(super) fn state_seq(&self) -> u64 {
        self.state_seq
    }

    fn note_state_change(&mut self) {
        self.state_seq = self.state_seq.wrapping_add(1);
    }

    pub(super) fn accepts_snapshot(&self, snapshot: &PluginWorkspace) -> bool {
        let Some(current) = self.workspace.as_ref() else {
            return true;
        };
        let version_ok = snapshot.generation > current.generation
            || (snapshot.generation == current.generation
                && snapshot.content_version >= current.content_version);
        current.invocation_id == snapshot.invocation_id
            && current.session_id == snapshot.session_id
            && version_ok
    }

    pub(super) fn apply_snapshot(&mut self, snapshot: PluginWorkspace) -> bool {
        if self.draft_sync_failed || !self.accepts_snapshot(&snapshot) {
            return false;
        }
        let content_changed = self.workspace.as_ref().is_none_or(|current| {
            current.input != snapshot.input
                || current.formula != snapshot.formula
                || current.mode != snapshot.mode
                || current.spans != snapshot.spans
                || current.output != snapshot.output
                || current.output_spans != snapshot.output_spans
        });
        let selected_action = self
            .actions_open
            .then(|| self.selected_action_index())
            .flatten();
        self.workspace = Some(snapshot);
        if self.actions_open {
            self.action_selected = selected_action
                .unwrap_or(0)
                .min(self.actions().len().saturating_sub(1));
        }
        self.busy_action = None;
        self.note_state_change();
        content_changed
    }

    pub(super) fn snapshot_matches_local(&self, snapshot: &PluginWorkspace) -> bool {
        self.snapshot_matches_configuration(snapshot)
            && self
                .workspace
                .as_ref()
                .is_some_and(|current| current.input == snapshot.input)
    }

    pub(super) fn snapshot_matches_configuration(&self, snapshot: &PluginWorkspace) -> bool {
        self.workspace.as_ref().is_some_and(|workspace| {
            workspace.mode == snapshot.mode
                && workspace.formula == snapshot.formula
                && workspace.formulas == snapshot.formulas
                && workspace.indentation == snapshot.indentation
        })
    }

    pub(super) fn apply_version(&mut self, snapshot: &PluginWorkspace) -> bool {
        self.apply_workspace_version(
            &snapshot.invocation_id,
            snapshot.session_id,
            snapshot.generation,
            snapshot.content_version,
        )
    }

    pub(super) fn apply_version_info(&mut self, version: &PluginWorkspaceVersion) -> bool {
        self.apply_workspace_version(
            &version.invocation_id,
            version.session_id,
            version.generation,
            version.content_version,
        )
    }

    fn apply_workspace_version(
        &mut self,
        invocation_id: &str,
        session_id: u32,
        generation: u64,
        content_version: u64,
    ) -> bool {
        let Some(workspace) = self.workspace.as_mut() else {
            return false;
        };
        if workspace.invocation_id != invocation_id
            || workspace.session_id != session_id
            || generation < workspace.generation
        {
            return false;
        }
        let changed =
            workspace.generation != generation || workspace.content_version != content_version;
        workspace.generation = generation;
        workspace.content_version = workspace.content_version.max(content_version);
        if changed {
            self.note_state_change();
        }
        true
    }

    pub(super) fn resume_snapshot_decision(
        &self,
        snapshot: &PluginWorkspace,
        request_state_seq: u64,
        request_revision: u64,
    ) -> PluginWorkspaceResumeDecision {
        let Some(current) = self.workspace.as_ref() else {
            return PluginWorkspaceResumeDecision::Ignore;
        };
        if current.invocation_id != snapshot.invocation_id
            || current.session_id != snapshot.session_id
            || snapshot.generation < current.generation
        {
            return PluginWorkspaceResumeDecision::Ignore;
        }
        let stale_content = snapshot.generation == current.generation
            && snapshot.content_version < current.content_version;
        let local_changed =
            self.state_seq != request_state_seq || self.revision != request_revision;
        let busy = !self.is_idle()
            || self.composing
            || (!self.draft_sync_failed && (self.auto_compute_due || self.manual_compute_pending));
        if stale_content || local_changed || busy {
            return PluginWorkspaceResumeDecision::Defer;
        }
        if self.snapshot_matches_local(snapshot) {
            PluginWorkspaceResumeDecision::Install
        } else {
            PluginWorkspaceResumeDecision::Reconcile
        }
    }

    // A rejected write leaves Core on a different draft. Drop incremental
    // operations and rebuild them from the editor state on the next retry.
    pub(super) fn fail_draft_sync(&mut self, error: String) {
        self.draft_sync_failed = true;
        self.queued_source = None;
        self.queued_config.clear();
        self.auto_compute_due = false;
        self.manual_compute_pending = false;
        self.clear_result_for_edit();
        self.show_error(error);
    }

    pub(super) fn draft_write_pending(&self) -> bool {
        self.source_in_flight.is_some()
            || self.queued_source.is_some()
            || self.config_in_flight
            || !self.queued_config.is_empty()
    }

    pub(super) fn is_idle(&self) -> bool {
        let Some(workspace) = self.workspace.as_ref() else {
            return true;
        };
        !self.draft_write_pending()
            && self.compute_in_flight.is_none()
            && self.busy_action.is_none()
            && workspace.busy_action_id.is_none()
    }

    pub(super) fn current_mode(&self) -> Option<&PluginWorkspaceMode> {
        let workspace = self.workspace.as_ref()?;
        workspace
            .page
            .modes
            .iter()
            .find(|mode| mode.id == workspace.mode)
    }

    pub(super) fn actions(&self) -> &[PluginWorkspaceAction] {
        self.workspace
            .as_ref()
            .map_or(&[], |workspace| workspace.page.actions.as_slice())
    }

    pub(super) fn selected_action_index(&self) -> Option<usize> {
        let len = self.actions().len();
        (len > 0).then(|| self.action_selected.min(len - 1))
    }

    pub(super) fn selected_action(&self) -> Option<&PluginWorkspaceAction> {
        let index = self.selected_action_index()?;
        self.actions().get(index)
    }

    pub(super) fn copy_result_action(&self) -> Option<&PluginWorkspaceAction> {
        let workspace = self.workspace.as_ref()?;
        if !workspace.can_copy_result || workspace.output.as_ref().is_none_or(String::is_empty) {
            return None;
        }
        workspace
            .page
            .actions
            .iter()
            .find(|action| action.kind == PluginWorkspaceActionKind::CopyResult)
    }

    pub(super) fn action_enabled(&self, action: &PluginWorkspaceAction) -> bool {
        !self.composing
            && !self.draft_sync_failed
            && self.is_idle()
            && (action.kind != PluginWorkspaceActionKind::CopyResult
                || self.copy_result_action().is_some())
    }

    pub(super) fn open_actions(&mut self) -> bool {
        if self.actions().is_empty() {
            return false;
        }
        self.actions_open = true;
        self.action_selected = self.action_selected.min(self.actions().len() - 1);
        if !self.action_enabled(&self.actions()[self.action_selected]) {
            self.move_action_selection(true);
        }
        true
    }

    pub(super) fn close_actions(&mut self) -> bool {
        let was_open = self.actions_open;
        self.actions_open = false;
        was_open
    }

    pub(super) fn move_action_selection(&mut self, forward: bool) {
        let len = self.actions().len();
        let mut next = self.action_selected;
        for _ in 0..len {
            next = super::super::page_state::step_wrapped(next, len, forward);
            if self.action_enabled(&self.actions()[next]) {
                self.action_selected = next;
                break;
            }
        }
    }

    pub(super) fn clear_result_for_edit(&mut self) {
        self.busy_action = None;
        let Some(workspace) = self.workspace.as_mut() else {
            return;
        };
        workspace.output = None;
        workspace.spans.clear();
        workspace.output_spans.clear();
        workspace.count = None;
        workspace.diagnostics.clear();
        workspace.busy_action_id = None;
        workspace.can_copy_result = false;
        self.error = None;
    }

    pub(super) fn note_local_edit(&mut self, text: String, selection: NativeSelection) {
        self.revision = self.revision.wrapping_add(1);
        self.source_epoch = self.source_epoch.wrapping_add(1);
        self.unfinished_compute_revision = None;
        self.note_state_change();
        if let Some(workspace) = self.workspace.as_mut() {
            workspace.input = text;
            workspace.selection = selection;
            workspace.cleared = workspace.input.is_empty();
        }
        self.invalidate_for_local_change();
    }

    fn invalidate_for_local_change(&mut self) {
        self.clear_result_for_edit();
        self.auto_compute_due = false;
        self.feedback = None;
        self.actions_open = false;
    }

    pub(super) fn queue_source(&mut self, operation: PluginWorkspaceSourceOperation) {
        if matches!(operation, PluginWorkspaceSourceOperation::Clear) {
            self.manual_compute_pending = false;
        }
        if matches!(operation, PluginWorkspaceSourceOperation::Paste(_)) {
            self.captured_paste = None;
        }
        self.queued_source = Some(operation);
    }

    pub(super) fn take_queued_source(
        &mut self,
    ) -> Option<(PluginWorkspaceSourceOperation, PluginWorkspaceSourceToken)> {
        let operation = self.queued_source.take()?;
        if self.source_in_flight.is_some() {
            self.queued_source = Some(operation);
            return None;
        }
        let token = match &operation {
            PluginWorkspaceSourceOperation::Edit(_) | PluginWorkspaceSourceOperation::Clear => {
                if let Some(workspace) = self.workspace.as_mut() {
                    workspace.busy_action_id = None;
                }
                self.busy_action = None;
                PluginWorkspaceSourceToken {
                    epoch: self.source_epoch,
                    paste: false,
                    whole_document: false,
                }
            }
            PluginWorkspaceSourceOperation::Paste(paste) => PluginWorkspaceSourceToken {
                epoch: self.source_epoch,
                paste: true,
                whole_document: paste.whole_document,
            },
        };
        self.source_in_flight = Some(token);
        Some((operation, token))
    }

    pub(super) fn finish_source(&mut self, token: PluginWorkspaceSourceToken) -> bool {
        if self.source_in_flight != Some(token) {
            return false;
        }
        self.source_in_flight = None;
        true
    }

    pub(super) fn source_token_is_current(&self, token: PluginWorkspaceSourceToken) -> bool {
        token.epoch == self.source_epoch
            && self.source_in_flight == Some(token)
            && self.queued_source.is_none()
    }

    fn begin_config_change(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.unfinished_compute_revision = None;
        self.note_state_change();
    }

    fn finish_config_change(&mut self, operation: PluginWorkspaceConfigOperation) -> u64 {
        self.invalidate_for_local_change();
        self.enqueue_config(operation);
        self.revision
    }

    pub(super) fn note_formula_change(&mut self, formula: String) -> u64 {
        self.begin_config_change();
        if let Some(workspace) = self.workspace.as_mut() {
            workspace.formula = formula.clone();
            workspace
                .formulas
                .insert(workspace.mode.clone(), formula.clone());
        }
        self.finish_config_change(PluginWorkspaceConfigOperation::Formula(formula))
    }

    fn enqueue_config(&mut self, operation: PluginWorkspaceConfigOperation) {
        if let Some(last) = self.queued_config.back_mut() {
            match (last, &operation) {
                (
                    PluginWorkspaceConfigOperation::Formula(pending),
                    PluginWorkspaceConfigOperation::Formula(next),
                ) => {
                    *pending = next.clone();
                    return;
                }
                (
                    PluginWorkspaceConfigOperation::Mode(pending),
                    PluginWorkspaceConfigOperation::Mode(next),
                ) => {
                    *pending = next.clone();
                    return;
                }
                (
                    PluginWorkspaceConfigOperation::Indentation(pending),
                    PluginWorkspaceConfigOperation::Indentation(next),
                ) => {
                    *pending = *next;
                    return;
                }
                _ => {}
            }
        }
        self.queued_config.push_back(operation);
    }

    pub(super) fn take_queued_config(&mut self) -> Option<PluginWorkspaceConfigOperation> {
        if self.config_in_flight {
            return None;
        }
        let operation = self.queued_config.pop_front()?;
        self.config_in_flight = true;
        Some(operation)
    }

    pub(super) fn finish_config(&mut self) {
        self.config_in_flight = false;
    }

    pub(super) fn next_mode(&self, forward: bool) -> Option<String> {
        let workspace = self.workspace.as_ref()?;
        let len = workspace.page.modes.len();
        if len == 0 {
            return None;
        }
        let current = workspace
            .page
            .modes
            .iter()
            .position(|mode| mode.id == workspace.mode)
            .unwrap_or(0);
        let next = super::super::page_state::step_wrapped(current, len, forward);
        Some(workspace.page.modes[next].id.clone())
    }

    pub(super) fn note_mode_change(&mut self, mode: String) -> u64 {
        self.begin_config_change();
        if let Some(workspace) = self.workspace.as_mut() {
            if workspace.page.modes.iter().any(|item| item.id == mode) {
                workspace.mode = mode.clone();
                workspace.formula = workspace.formulas.get(&mode).cloned().unwrap_or_default();
            }
        }
        self.finish_config_change(PluginWorkspaceConfigOperation::Mode(mode))
    }

    pub(super) fn note_indentation_change(&mut self, indentation: u8) -> u64 {
        self.begin_config_change();
        if let Some(workspace) = self.workspace.as_mut() {
            workspace.indentation = indentation;
        }
        self.finish_config_change(PluginWorkspaceConfigOperation::Indentation(indentation))
    }

    pub(super) fn queued_config_is_empty(&self) -> bool {
        self.queued_config.is_empty()
    }

    pub(super) fn queue_config(&mut self, operation: PluginWorkspaceConfigOperation) {
        self.enqueue_config(operation);
    }

    pub(super) fn compute_allowed(&self) -> bool {
        !self.draft_sync_failed
            && !self.composing
            && self.busy_action.is_none()
            && self
                .workspace
                .as_ref()
                .is_none_or(|workspace| workspace.busy_action_id.is_none())
    }

    pub(super) fn request_automatic_compute(&mut self) -> bool {
        if !self.compute_allowed() || self.manual_compute_pending {
            return false;
        }
        if self.compute_in_flight.is_some() {
            return false;
        }
        self.compute_in_flight = self.request_token();
        true
    }

    pub(super) fn request_manual_compute(&mut self, force_after_idle: bool) -> bool {
        if !self.compute_allowed() {
            return false;
        }
        if self.compute_in_flight.is_some() {
            self.manual_compute_pending = force_after_idle;
            return false;
        }
        self.manual_compute_pending = false;
        self.compute_in_flight = self.request_token();
        true
    }

    pub(super) fn finish_compute(&mut self, token: PluginWorkspaceRequestToken) -> bool {
        if self.compute_in_flight.as_ref() != Some(&token) {
            return false;
        }
        self.compute_in_flight = None;
        true
    }

    pub(super) fn accept_compute_reply(&mut self, token: &PluginWorkspaceRequestToken) -> bool {
        if self.compute_in_flight.as_ref() != Some(token) || !self.request_token_is_current(token) {
            return false;
        }
        self.compute_in_flight = None;
        self.clear_unfinished_compute(token);
        true
    }

    pub(super) fn note_compute_pending(&mut self) {
        self.unfinished_compute_revision = Some(self.revision);
    }

    pub(super) fn has_unfinished_compute(&self) -> bool {
        self.unfinished_compute_revision == Some(self.revision)
    }

    pub(super) fn clear_unfinished_compute(&mut self, token: &PluginWorkspaceRequestToken) {
        if self.unfinished_compute_revision == Some(token.revision) {
            self.unfinished_compute_revision = None;
        }
    }

    pub(super) fn compute_reply_is_current(&self, token: &PluginWorkspaceRequestToken) -> bool {
        self.compute_in_flight.as_ref() == Some(token) && self.request_token_is_current(token)
    }

    pub(super) fn fail_compute(
        &mut self,
        token: PluginWorkspaceRequestToken,
        message: String,
    ) -> bool {
        let current = self.compute_reply_is_current(&token);
        if self.compute_in_flight.as_ref() == Some(&token) {
            self.compute_in_flight = None;
        }
        if current {
            self.clear_unfinished_compute(&token);
            self.show_error(message);
        }
        current
    }

    pub(super) fn record_capture(
        &mut self,
        textarea_text: String,
        byte_range: Range<usize>,
        payload: String,
    ) {
        let whole_document = textarea_text.is_empty()
            || (byte_range.start == 0 && byte_range.end == textarea_text.len());
        self.captured_paste = Some((
            PluginWorkspaceCapturedPaste {
                payload,
                byte_range,
                whole_document,
            },
            textarea_text,
        ));
    }

    pub(super) fn take_matching_paste(
        &mut self,
        text: &str,
    ) -> Option<PluginWorkspaceCapturedPaste> {
        let (paste, original) = self.captured_paste.take()?;
        paste.matches_result(text, &original).then_some(paste)
    }

    pub(super) fn discard_captured_paste(&mut self) {
        self.captured_paste = None;
    }

    pub(super) fn begin_action(&mut self, action_id: &str) -> bool {
        if self.busy_action.is_some()
            || self.composing
            || self.draft_sync_failed
            || !self.is_idle()
            || self
                .workspace
                .as_ref()
                .is_none_or(|workspace| workspace.busy_action_id.is_some())
        {
            return false;
        }
        self.busy_action = Some(action_id.to_owned());
        if let Some(workspace) = self.workspace.as_mut() {
            workspace.busy_action_id = Some(action_id.to_owned());
        }
        self.actions_open = false;
        self.feedback = None;
        true
    }

    pub(super) fn finish_action(&mut self, action_id: &str) {
        if self.busy_action.as_deref() == Some(action_id) {
            self.busy_action = None;
        }
        if let Some(workspace) = self.workspace.as_mut() {
            if workspace.busy_action_id.as_deref() == Some(action_id) {
                workspace.busy_action_id = None;
            }
        }
    }

    pub(super) fn action_reply_is_current(
        &self,
        action_id: &str,
        token: &PluginWorkspaceRequestToken,
    ) -> bool {
        self.request_token_is_current(token)
            && self.busy_action.as_deref() == Some(action_id)
            && self
                .workspace
                .as_ref()
                .is_none_or(|workspace| workspace.busy_action_id.as_deref() == Some(action_id))
    }

    pub(super) fn complete_action_if_current(
        &mut self,
        action_id: &str,
        token: &PluginWorkspaceRequestToken,
    ) -> bool {
        if !self.action_reply_is_current(action_id, token) {
            return false;
        }
        self.finish_action(action_id);
        true
    }

    pub(super) fn fail_action_if_current(
        &mut self,
        action_id: &str,
        token: &PluginWorkspaceRequestToken,
        message: String,
    ) -> bool {
        if !self.complete_action_if_current(action_id, token) {
            return false;
        }
        self.show_error(message);
        true
    }

    pub(super) fn show_feedback(&mut self, message: String) {
        self.feedback_generation = self.feedback_generation.wrapping_add(1);
        self.feedback = Some(message);
        self.error = None;
    }

    pub(super) fn show_error(&mut self, message: String) {
        self.feedback = None;
        self.error = Some(message);
    }

    pub(super) fn localized_workspace_title(&self, locale: crate::l10n::Locale) -> String {
        let Some(workspace) = self.workspace.as_ref() else {
            return String::new();
        };
        localized(&workspace.localized_titles, &workspace.title, locale)
    }

    pub(super) fn first_diagnostic(&self) -> Option<&PluginWorkspaceDiagnostic> {
        self.workspace
            .as_ref()
            .and_then(|workspace| workspace.diagnostics.first())
    }

    pub(super) fn selected_mode_prefix(&self) -> Option<&str> {
        let mode = self.current_mode()?;
        (!mode.prefix.is_empty()).then_some(mode.prefix.as_str())
    }

    pub(super) fn native_selection(&self) -> NativeSelection {
        self.workspace
            .as_ref()
            .map(|workspace| workspace.selection)
            .unwrap_or_default()
    }

    pub(super) fn native_spans(&self) -> &[NativeHighlightSpan] {
        self.workspace
            .as_ref()
            .map(|workspace| workspace.spans.as_slice())
            .unwrap_or(&[])
    }

    pub(super) fn native_output_spans(&self) -> &[NativeHighlightSpan] {
        self.workspace
            .as_ref()
            .map(|workspace| workspace.output_spans.as_slice())
            .unwrap_or(&[])
    }

    pub(super) fn decorations(&self) -> Vec<adapter::Decoration> {
        let Some(workspace) = self.workspace.as_ref() else {
            return Vec::new();
        };
        if self.composing {
            return Vec::new();
        }
        adapter::decorations(&workspace.input, self.native_spans())
    }

    pub(super) fn output_decorations(&self) -> Vec<adapter::Decoration> {
        let Some(workspace) = self.workspace.as_ref() else {
            return Vec::new();
        };
        if self.composing {
            return Vec::new();
        }
        let Some(output) = workspace.output.as_deref() else {
            return Vec::new();
        };
        adapter::decorations(output, self.native_output_spans())
    }
}

pub(crate) fn localized(
    titles: &std::collections::BTreeMap<String, String>,
    fallback: &str,
    locale: crate::l10n::Locale,
) -> String {
    let key = match locale {
        crate::l10n::Locale::En => "en",
        crate::l10n::Locale::Zh => "zh",
    };
    titles
        .get(key)
        .or_else(|| titles.get("en"))
        .cloned()
        .unwrap_or_else(|| fallback.to_owned())
}

pub(super) fn resume_config_operations(
    remote: &PluginWorkspace,
    local: &PluginWorkspace,
) -> Vec<PluginWorkspaceConfigOperation> {
    let mut operations = Vec::new();
    // A failed write may belong to a mode the user has since left.
    let mut mode = &remote.mode;
    for (id, formula) in &local.formulas {
        if id == &local.mode || remote.formulas.get(id) == Some(formula) {
            continue;
        }
        if mode != id {
            operations.push(PluginWorkspaceConfigOperation::Mode(id.clone()));
            mode = id;
        }
        operations.push(PluginWorkspaceConfigOperation::Formula(formula.clone()));
    }
    if mode != &local.mode {
        operations.push(PluginWorkspaceConfigOperation::Mode(local.mode.clone()));
    }
    if remote.formulas.get(&local.mode) != Some(&local.formula)
        || (remote.mode == local.mode && remote.formula != local.formula)
    {
        operations.push(PluginWorkspaceConfigOperation::Formula(
            local.formula.clone(),
        ));
    }
    if remote.indentation != local.indentation {
        operations.push(PluginWorkspaceConfigOperation::Indentation(
            local.indentation,
        ));
    }
    operations
}

pub(crate) fn effective_shortcut(
    key: &str,
    modifiers: crate::launcher::view::KeyModifiers,
    pane: PluginWorkspacePane,
    menu_open: bool,
    composing: bool,
) -> Option<PluginWorkspaceShortcut> {
    if composing {
        return None;
    }
    if menu_open {
        return match key {
            "down" => Some(PluginWorkspaceShortcut::MenuNext),
            "up" => Some(PluginWorkspaceShortcut::MenuPrevious),
            "tab"
                if !modifiers.command
                    && !modifiers.control
                    && !modifiers.alt
                    && (!modifiers.modified || modifiers.shift) =>
            {
                Some(if modifiers.shift {
                    PluginWorkspaceShortcut::MenuPreviousFocus
                } else {
                    PluginWorkspaceShortcut::MenuNextFocus
                })
            }
            "enter" | "return" | "space" if !modifiers.modified => {
                Some(PluginWorkspaceShortcut::MenuActivate)
            }
            "escape" if !modifiers.modified => Some(PluginWorkspaceShortcut::Escape),
            _ => None,
        };
    }
    let ctrl_tab = modifiers.control
        && !modifiers.command
        && !modifiers.alt
        && key.eq_ignore_ascii_case("tab");
    if ctrl_tab {
        return Some(if modifiers.shift {
            PluginWorkspaceShortcut::PreviousMode
        } else {
            PluginWorkspaceShortcut::NextMode
        });
    }
    if modifiers.primary_only() && key.eq_ignore_ascii_case("l") {
        return Some(PluginWorkspaceShortcut::FocusFormula);
    }
    if !modifiers.command && !modifiers.control && !modifiers.alt && key.eq_ignore_ascii_case("f6")
    {
        return Some(PluginWorkspaceShortcut::CyclePane {
            backward: modifiers.shift,
        });
    }
    if modifiers.primary_only() && key.eq_ignore_ascii_case("k") {
        return Some(PluginWorkspaceShortcut::ToggleActions);
    }
    if modifiers.primary() && modifiers.shift && !modifiers.alt && key.eq_ignore_ascii_case("c") {
        return Some(PluginWorkspaceShortcut::CopyResult);
    }
    if modifiers.primary()
        && !modifiers.alt
        && !modifiers.shift
        && key.eq_ignore_ascii_case("enter")
    {
        return Some(PluginWorkspaceShortcut::Run);
    }
    if !modifiers.modified
        && pane == PluginWorkspacePane::Formula
        && matches!(key, "enter" | "return")
    {
        return Some(PluginWorkspaceShortcut::Run);
    }
    if !modifiers.modified && key.eq_ignore_ascii_case("escape") {
        return Some(PluginWorkspaceShortcut::Escape);
    }
    None
}

pub(crate) fn selection_from_text(
    text: &str,
    range: Range<usize>,
    reversed: bool,
) -> NativeSelection {
    adapter::selection_to_native(text, range, reversed).unwrap_or_default()
}

pub(crate) fn selected_range_for_snapshot(
    text: &str,
    selection: &NativeSelection,
) -> Option<(Range<usize>, bool)> {
    adapter::selection_to_bytes(text, selection)
}
