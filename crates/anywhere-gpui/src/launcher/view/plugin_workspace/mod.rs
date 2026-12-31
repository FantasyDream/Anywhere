//! Generic native plugin workspace UI and editor adapters.
pub(super) mod adapter;
mod blocks;
mod controller;
mod editor;
mod model;
mod render;
#[cfg(test)]
mod tests;

use super::*;
use crate::launcher::view::page_state::PendingQuery;
use editor::PluginWorkspaceControls;
use model::PluginWorkspaceModel;

pub(super) use model::{
    effective_shortcut, PluginWorkspaceComputeKind, PluginWorkspacePane, PluginWorkspaceShortcut,
};

pub(in crate::launcher::view) struct PendingWorkspace {
    live: Arc<LiveLauncher>,
    invocation_id: Option<String>,
    generation: u64,
    session_id: Option<anywhere_protocol::SessionId>,
    window_handle: gpui_kit::AnyWindowHandle,
}

impl PendingWorkspace {
    pub(in crate::launcher::view) fn new(
        live: Arc<LiveLauncher>,
        invocation_id: String,
        generation: u64,
        session_id: Option<anywhere_protocol::SessionId>,
        window_handle: gpui_kit::AnyWindowHandle,
    ) -> Self {
        Self {
            live,
            invocation_id: (!invocation_id.is_empty()).then_some(invocation_id),
            generation,
            session_id,
            window_handle,
        }
    }

    pub(in crate::launcher::view) fn adopt_for(&mut self, view: &LauncherView) -> Option<String> {
        if view.live_state.generation != self.generation
            || view.window_handle != self.window_handle
            || !view.presence.presented
            || self
                .session_id
                .is_some_and(|session_id| view.live_state.session_id != Some(session_id))
        {
            return None;
        }
        self.invocation_id.take()
    }
}

impl Drop for PendingWorkspace {
    fn drop(&mut self) {
        if let Some(invocation_id) = self.invocation_id.take() {
            self.live.native_workspace_dispose_now(&invocation_id);
        }
    }
}

#[derive(Default)]
pub(super) struct PluginWorkspacePage {
    pub(super) model: PluginWorkspaceModel,
    pub(super) pending: PendingQuery,
    pub(super) controls: Option<PluginWorkspaceControls>,
    pub(super) sync_guard: Rc<Cell<bool>>,
    pub(super) open_generation: u64,
    pub(super) resume_pending: bool,
    pub(super) resume_retry_pending: bool,
    pub(super) resume_in_flight: bool,
    pub(super) opening_invocation: Option<String>,
    pub(super) context_sync_in_flight: bool,
    pub(super) context_sync_pending: bool,
    pub(super) actions_scroll: ScrollHandle,
    pub(super) actions_return_focus: Option<FocusHandle>,
}

impl PluginWorkspacePage {
    pub(super) fn reset_resume_state(&mut self) {
        self.resume_pending = false;
        self.resume_retry_pending = false;
        self.resume_in_flight = false;
        self.reset_context_sync();
        self.actions_return_focus = None;
    }

    pub(super) fn begin_open(&mut self, opening_invocation: Option<String>) {
        self.open_generation = self.open_generation.wrapping_add(1);
        self.reset_resume_state();
        self.opening_invocation = opening_invocation;
    }

    pub(super) fn start_context_sync(&mut self) -> bool {
        if self.context_sync_in_flight {
            self.context_sync_pending = true;
            return false;
        }
        self.context_sync_in_flight = true;
        self.context_sync_pending = false;
        true
    }

    pub(super) fn finish_context_sync(&mut self) {
        self.context_sync_in_flight = false;
    }

    pub(super) fn reset_context_sync(&mut self) {
        self.context_sync_in_flight = false;
        self.context_sync_pending = false;
    }
}
