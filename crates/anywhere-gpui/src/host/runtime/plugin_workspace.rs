use super::*;
use crate::host::{
    dto::{PluginWorkspace, PluginWorkspaceVersion},
    runtime_support::plugin_workspace,
};
use anywhere_core::application::{
    native_plugins::{ComputeTrigger, PasteOutcome},
    Application,
};
use anywhere_protocol::native_bridge::NativeSelection;

#[derive(Clone, Debug)]
pub(crate) enum PluginWorkspacePasteDelivery {
    Applied(Box<PluginWorkspace>),
    Original {
        consumed: bool,
        version: PluginWorkspaceVersion,
    },
    Discarded,
}

#[derive(Clone, Debug)]
pub(crate) struct PluginWorkspaceActionDelivery {
    pub(crate) clipboard_written: bool,
    pub(crate) message: Option<String>,
    pub(crate) version: PluginWorkspaceVersion,
}

impl LiveLauncher {
    // Native tool windows share the parent runtime but own a separate launcher session.
    pub(crate) fn window_application(&self) -> Arc<Application> {
        self.native_application
            .clone()
            .unwrap_or_else(|| self.application.application().clone())
    }

    pub(crate) fn native_workspace_snapshot(
        &self,
        invocation_id: String,
    ) -> HostRequest<PluginWorkspace> {
        let application = self.window_application();
        self.blocking_request(move || {
            application
                .native_workspace_snapshot(&invocation_id)
                .map(plugin_workspace)
        })
    }

    pub(crate) fn native_workspace_sync_context(
        &self,
        invocation_id: String,
    ) -> HostRequest<Option<PluginWorkspace>> {
        let application = self.window_application();
        self.blocking_request(move || {
            application
                .native_workspace_sync_context(&invocation_id)
                .map(|snapshot| snapshot.map(plugin_workspace))
        })
    }

    fn native_workspace_mutation(
        &self,
        invocation_id: String,
        mutate: impl FnOnce(&Application, &str) -> Result<()> + Send + 'static,
    ) -> HostRequest<PluginWorkspaceVersion> {
        let application = self.window_application();
        self.blocking_request(move || {
            mutate(&application, &invocation_id)?;
            application.native_workspace_version(&invocation_id)
        })
    }

    pub(crate) fn native_workspace_edit(
        &self,
        invocation_id: String,
        text: String,
        selection: NativeSelection,
    ) -> HostRequest<PluginWorkspaceVersion> {
        self.native_workspace_mutation(invocation_id, move |application, id| {
            application.native_workspace_edit(id, text, selection)?;
            Ok(())
        })
    }

    pub(crate) fn native_workspace_clear(
        &self,
        invocation_id: String,
    ) -> HostRequest<PluginWorkspaceVersion> {
        self.native_workspace_mutation(invocation_id, |application, id| {
            application.native_workspace_clear(id)?;
            Ok(())
        })
    }

    pub(crate) fn native_workspace_set_mode(
        &self,
        invocation_id: String,
        mode: String,
    ) -> HostRequest<PluginWorkspaceVersion> {
        self.native_workspace_mutation(invocation_id, move |application, id| {
            application.native_workspace_set_mode(id, &mode)
        })
    }

    pub(crate) fn native_workspace_set_formula(
        &self,
        invocation_id: String,
        formula: String,
    ) -> HostRequest<PluginWorkspaceVersion> {
        self.native_workspace_mutation(invocation_id, move |application, id| {
            application.native_workspace_set_formula(id, &formula)
        })
    }

    pub(crate) fn native_workspace_set_indentation(
        &self,
        invocation_id: String,
        indentation: u8,
    ) -> HostRequest<PluginWorkspaceVersion> {
        self.native_workspace_mutation(invocation_id, move |application, id| {
            application.native_workspace_set_indentation(id, indentation)
        })
    }

    pub(crate) fn native_workspace_set_composing(
        &self,
        invocation_id: String,
        composing: bool,
    ) -> HostRequest<()> {
        let application = self.window_application();
        self.blocking_request(move || {
            application.native_workspace_set_composing(&invocation_id, composing)
        })
    }

    pub(crate) fn native_workspace_compute(
        &self,
        invocation_id: String,
        trigger: ComputeTrigger,
    ) -> HostRequest<Option<PluginWorkspace>> {
        let application = self.window_application();
        let submitted = std::time::Instant::now();
        self.blocking_request(move || {
            let queue_us = submitted.elapsed().as_micros() as u64;
            let compute_started = std::time::Instant::now();
            let outcome = application.native_workspace_compute(&invocation_id, trigger)?;
            let compute_us = compute_started.elapsed().as_micros() as u64;
            let snapshot_started = std::time::Instant::now();
            let result = match outcome {
                anywhere_core::application::native_plugins::ComputeOutcome::Applied { .. } => {
                    application
                        .native_workspace_snapshot(&invocation_id)
                        .map(|snapshot| Some(plugin_workspace(snapshot)))
                }
                anywhere_core::application::native_plugins::ComputeOutcome::Stale => Ok(None),
            };
            tracing::debug!(
                invocation_id,
                queue_us,
                compute_us,
                snapshot_us = snapshot_started.elapsed().as_micros() as u64,
                applied = matches!(result, Ok(Some(_))),
                "host native workspace compute stages"
            );
            result
        })
    }

    pub(crate) fn native_workspace_paste(
        &self,
        invocation_id: String,
        text: String,
        selection: NativeSelection,
        whole_document: bool,
    ) -> HostRequest<PluginWorkspacePasteDelivery> {
        let application = self.window_application();
        self.blocking_request(move || {
            let outcome = application.native_workspace_paste(
                &invocation_id,
                text,
                selection,
                whole_document,
            )?;
            match outcome {
                PasteOutcome::Applied { .. } => application
                    .native_workspace_snapshot(&invocation_id)
                    .map(|snapshot| {
                        PluginWorkspacePasteDelivery::Applied(Box::new(plugin_workspace(snapshot)))
                    }),
                PasteOutcome::Original { consumed } => application
                    .native_workspace_version(&invocation_id)
                    .map(|version| PluginWorkspacePasteDelivery::Original { consumed, version }),
                PasteOutcome::Discarded => Ok(PluginWorkspacePasteDelivery::Discarded),
            }
        })
    }

    pub(crate) fn native_workspace_action(
        &self,
        invocation_id: String,
        action_id: String,
    ) -> HostRequest<PluginWorkspaceActionDelivery> {
        let application = self.window_application();
        self.blocking_request(move || {
            let execution = application.native_workspace_action(&invocation_id, &action_id)?;
            let version = application.native_workspace_version(&invocation_id)?;
            Ok(PluginWorkspaceActionDelivery {
                clipboard_written: execution.clipboard_written,
                message: execution.message,
                version,
            })
        })
    }

    pub(crate) fn native_workspace_dispose_now(&self, invocation_id: &str) {
        if invocation_id.is_empty() {
            return;
        }
        #[cfg(test)]
        if let Ok(mut disposed) = self.launcher_diagnostics.disposed_plugin_workspaces.lock() {
            disposed.push(invocation_id.to_owned());
        }
        let application = self.window_application();
        if let Some(dispose) = application.native_workspace_take_dispose(invocation_id) {
            drop(self.runtime().spawn_blocking(dispose));
        }
    }

    pub(crate) fn native_workspace_tool_window(
        self: &Arc<Self>,
        invocation_id: String,
    ) -> HostRequest<(Arc<Self>, PluginWorkspace)> {
        let application = self.window_application();
        let parent = self.clone();
        self.blocking_request(move || {
            let (child_application, snapshot) =
                application.native_workspace_tool_window(&invocation_id)?;
            let session_id = snapshot.session_id;
            let workspace = plugin_workspace(snapshot);
            let child = parent.fork_child(
                parent.application.clone(),
                Some(child_application),
                session_id,
            );
            Ok((child, workspace))
        })
    }
}
