use super::{
    invocation::caret_selection,
    runtime_host::{
        parse_response, release_context_handle, release_handle, release_transient_handles,
        retire_handle, run_runtime, DisabledHost, RuntimeRequest, ServiceRuntimeHost,
        StorageAccess,
    },
    NativeExecution, NativePluginBroker, NativePluginService, NativeWorkspaceSnapshot,
    NativeWorkspaceVersion, PreparedWorkspaceOpen, WorkspaceContextFilter,
    WorkspaceContextProjection, WorkspaceContextSnapshot, WorkspaceStart, NATIVE_STORAGE_BYTES,
    NATIVE_STORAGE_KEYS, NATIVE_WORKSPACE_ROUTE,
};
use crate::{
    application::native_plugins::{
        buffers::{BufferScope, BufferStore},
        catalog::project_context,
        runtime::{run_dispatch_with_budget, NativeCurrent},
        token,
        workspace::{NativeWorkspace, WorkspaceContext},
    },
    core::{
        action::descriptor::NativePluginCommandRef,
        context::{ContextValue, ResolvedContext},
    },
};
use anyhow::{bail, ensure, Context, Result};
use anywhere_protocol::{
    native_bridge::{NativeContext, NativeDocument, NativeEvent, NativeResponse, NativeSelection},
    native_plugin::{NativeActionKind, NativeCommandRuntime},
    ContextSource as Source, HostView, Revision, SessionId,
};
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

impl NativePluginBroker {
    fn update_workspace_locked<T>(
        service: &mut NativePluginService,
        invocation_id: &str,
        update: impl FnOnce(&mut NativeWorkspace, &mut BufferStore) -> Result<T>,
    ) -> Result<T> {
        let (workspace, buffers) = service.workspace_with_buffers_mut(invocation_id)?;
        workspace.cancel_compute();
        let scope = workspace.workspace.scope();
        let old_output = workspace.workspace.output().cloned();
        let result = update(&mut workspace.workspace, buffers)?;
        let new_output = workspace.workspace.output().cloned();
        retire_handle(buffers, &scope, old_output, new_output.as_ref());
        Ok(result)
    }

    fn update_workspace<T>(
        &self,
        invocation_id: &str,
        update: impl FnOnce(&mut NativeWorkspace, &mut BufferStore) -> Result<T>,
    ) -> Result<T> {
        let mut service = self.lock()?;
        service.ensure_invocation_current(invocation_id)?;
        Self::update_workspace_locked(&mut service, invocation_id, update)
    }

    pub(crate) fn start_workspace(
        &self,
        reference: &NativePluginCommandRef,
        context: &ResolvedContext,
        session_id: SessionId,
        revision: Revision,
        source_app: &str,
        current: NativeCurrent,
    ) -> Result<NativeExecution> {
        self.start_workspace_with_projection(
            WorkspaceStart {
                reference,
                context,
                projection: None,
            },
            session_id,
            revision,
            source_app,
            current,
        )
    }

    fn start_workspace_with_projection(
        &self,
        start: WorkspaceStart<'_>,
        session_id: SessionId,
        revision: Revision,
        source_app: &str,
        current: NativeCurrent,
    ) -> Result<NativeExecution> {
        if !current() {
            bail!("native workspace expired before starting");
        }
        let reference = start.reference;
        let invocation_id = token()?;
        let prepared = {
            let mut service = self.lock()?;
            service.open_workspace_invocation(
                &invocation_id,
                start,
                session_id,
                revision,
                source_app,
            )?
        };
        let (result, created) =
            self.run_workspace_open(&invocation_id, &prepared, &reference.plugin_id, current)?;
        let applied = self.apply_workspace_open(
            &invocation_id,
            &prepared.scope,
            prepared.native_context.as_ref(),
            result,
        );
        if let Ok(mut service) = self.lock() {
            release_transient_handles(&mut service.buffers, &prepared.scope, created, None);
        }
        applied?;
        Ok(NativeExecution {
            view: Some(HostView::NativeTool {
                id: NATIVE_WORKSPACE_ROUTE.into(),
                input: invocation_id,
            }),
            close_window: false,
            message: None,
            usage: Some(prepared.usage),
        })
    }

    fn run_workspace_open(
        &self,
        invocation_id: &str,
        prepared: &PreparedWorkspaceOpen,
        plugin_id: &str,
        current: NativeCurrent,
    ) -> Result<(
        NativeDocument,
        Vec<anywhere_protocol::native_bridge::TextHandle>,
    )> {
        let request_id = format!("open-{invocation_id}");
        let event = NativeEvent::Open {
            request_id: request_id.clone(),
            context: prepared.native_context.clone(),
            mode: Some(prepared.default_mode.clone()),
            formula: None,
            indentation: Some(prepared.initial_indent),
            selection: Some(caret_selection(0)),
        };
        let request = RuntimeRequest::new(StorageAccess::Read);
        let host = Arc::new(ServiceRuntimeHost::new(
            self.clone(),
            invocation_id.to_owned(),
            prepared.scope.clone(),
            Some(1),
            prepared.invocation_active.clone(),
            request.clone(),
        ));
        let runtime_current = Arc::new({
            let invocation = prepared.invocation_active.clone();
            let entry = prepared.entry_active.clone();
            move || invocation.load(Ordering::Acquire) && entry.load(Ordering::Acquire) && current()
        });
        let media = run_runtime(&prepared.entry_file, &event, host, runtime_current);
        let created = request.take_handles();
        let response = match media {
            Ok(value) => parse_response(value, plugin_id).and_then(|response| match response {
                NativeResponse::Open {
                    request_id: actual,
                    result,
                } if actual == request_id => Ok(result),
                _ => bail!("native workspace returned the wrong open response"),
            }),
            Err(error) => Err(error.into()),
        };
        match response {
            Ok(result) => Ok((result, created)),
            Err(error) => {
                self.lock()?.discard_invocation(invocation_id);
                Err(error)
            }
        }
    }

    fn apply_workspace_open(
        &self,
        invocation_id: &str,
        scope: &BufferScope,
        native_context: Option<&NativeContext>,
        result: NativeDocument,
    ) -> Result<()> {
        let mut service = self.lock()?;
        let apply_result = (|| -> Result<()> {
            service.ensure_invocation_current(invocation_id)?;
            let (workspace, buffers) = service.workspace_with_buffers_mut(invocation_id)?;
            workspace
                .workspace
                .apply_open_document(result.clone(), buffers)
                .map_err(anyhow::Error::from)?;
            Ok(())
        })();
        release_context_handle(&mut service, scope, native_context);
        let _ = release_handle(&mut service.buffers, scope, result.source.as_ref());
        if let Err(error) = apply_result {
            service.discard_invocation(invocation_id);
            return Err(error);
        }
        Ok(())
    }

    pub fn workspace_snapshot(&self, invocation_id: &str) -> Result<NativeWorkspaceSnapshot> {
        let service = self.lock()?;
        let (invocation, entry) = service.workspace_invocation(invocation_id)?;
        ensure!(
            invocation.active.load(Ordering::Acquire),
            "native workspace is suspended"
        );
        let workspace = &entry.workspace;
        let registration = service.entry_for_invocation(invocation_id)?;
        let command = registration
            .command(&invocation.command_id)
            .context("native command unavailable")?;
        let output = workspace
            .output()
            .map(|handle| {
                service
                    .buffers
                    .get(&workspace.scope(), handle)
                    .map(str::to_owned)
                    .map_err(anyhow::Error::from)
            })
            .transpose()?;
        let page = entry.page.clone();
        let can_copy_result = registration.allows_clipboard_write()
            && output.is_some()
            && !workspace.composing()
            && workspace.busy_action_id().is_none()
            && page
                .actions
                .iter()
                .any(|action| action.kind == NativeActionKind::CopyResult);
        Ok(NativeWorkspaceSnapshot {
            invocation_id: invocation_id.to_owned(),
            session_id: invocation.session_id,
            page_id: workspace.page_id().to_owned(),
            command_title: command.title.clone(),
            command_localized_titles: command.localized_titles.clone(),
            page,
            generation: workspace.generation(),
            content_version: workspace.content_version(),
            input: workspace.input().to_owned(),
            output,
            mode: workspace.mode().to_owned(),
            formula: workspace.formula().to_owned(),
            formulas: workspace.formulas().clone(),
            indentation: workspace.indentation(),
            selection: *workspace.selection(),
            spans: workspace.spans().to_vec(),
            output_spans: workspace.output_spans().to_vec(),
            count: workspace.count(),
            diagnostics: workspace.diagnostics().to_vec(),
            blocks: workspace.blocks().to_vec(),
            busy_action_id: workspace.busy_action_id().map(str::to_owned),
            composing: workspace.composing(),
            edited: workspace.edited(),
            cleared: workspace.cleared(),
            can_copy_result,
        })
    }

    pub fn workspace_version(&self, invocation_id: &str) -> Result<NativeWorkspaceVersion> {
        let service = self.lock()?;
        service.ensure_invocation_current(invocation_id)?;
        let (invocation, workspace) = service.workspace_invocation(invocation_id)?;
        Ok(NativeWorkspaceVersion {
            invocation_id: invocation_id.to_owned(),
            session_id: invocation.session_id,
            generation: workspace.workspace.generation(),
            content_version: workspace.workspace.content_version(),
        })
    }

    pub fn workspace_edit(
        &self,
        invocation_id: &str,
        text: impl Into<String>,
        selection: NativeSelection,
    ) -> Result<u64> {
        self.update_workspace(invocation_id, |workspace, _| {
            workspace.user_edit(text, selection)?;
            Ok(workspace.content_version())
        })
    }

    pub fn workspace_clear(&self, invocation_id: &str) -> Result<u64> {
        self.workspace_edit(invocation_id, String::new(), caret_selection(0))
    }

    pub fn workspace_set_mode(&self, invocation_id: &str, mode: &str) -> Result<()> {
        self.update_workspace(invocation_id, |workspace, _| {
            workspace.set_mode(mode).map_err(Into::into)
        })
    }

    pub fn workspace_set_formula(&self, invocation_id: &str, formula: &str) -> Result<()> {
        self.update_workspace(invocation_id, |workspace, _| {
            workspace.set_formula(formula).map_err(Into::into)
        })
    }

    pub fn workspace_set_indentation(&self, invocation_id: &str, value: u8) -> Result<()> {
        let mut service = self.lock()?;
        service.ensure_invocation_current(invocation_id)?;
        let (allowed, namespace, storage) = {
            let entry = service.entry_for_invocation(invocation_id)?;
            (
                entry.allows_storage_key("indent"),
                entry.storage_namespace(),
                service.storage.clone(),
            )
        };
        Self::update_workspace_locked(&mut service, invocation_id, |workspace, _| {
            workspace.set_indentation(value).map_err(Into::into)
        })?;
        if allowed {
            if let Some(storage) = storage {
                let store = storage.bind_with_quota(
                    &namespace,
                    NATIVE_STORAGE_BYTES,
                    NATIVE_STORAGE_KEYS,
                )?;
                let bytes = serde_json::to_vec(&value)?;
                store.put("indent", &bytes)?;
            }
        }
        Ok(())
    }

    pub fn workspace_set_composing(&self, invocation_id: &str, composing: bool) -> Result<()> {
        let mut service = self.lock()?;
        service.ensure_invocation_current(invocation_id)?;
        let (workspace, _) = service.workspace_with_buffers_mut(invocation_id)?;
        if composing {
            workspace.cancel_compute();
        }
        workspace.workspace.set_composing(composing)?;
        Ok(())
    }

    pub fn workspace_context_changed(
        &self,
        invocation_id: &str,
        context: &ResolvedContext,
        current: NativeCurrent,
    ) -> Result<bool> {
        if !current() {
            bail!("native workspace expired");
        }
        let session_id = {
            let service = self.lock()?;
            service.ensure_invocation_current(invocation_id)?;
            let (invocation, workspace) = service.workspace_invocation(invocation_id)?;
            let entry = service.entry_for_invocation(invocation_id)?;
            let context_type = context.type_id.as_str();
            ensure!(
                workspace.accepts_context.contains(context_type),
                "native workspace command does not accept this context"
            );
            ensure!(
                entry.allows_context_type(context_type),
                "native plugin lacks context.read permission"
            );
            invocation.session_id
        };
        ensure!(
            context.session_id == 0 || context.session_id == session_id,
            "native context belongs to another session"
        );
        let (scope, native_context) = {
            let mut service = self.lock()?;
            service.ensure_invocation_current(invocation_id)?;
            let (_, workspace) = service.workspace_invocation(invocation_id)?;
            let scope = workspace.workspace.scope();
            let native_context = project_context(context, &mut service.buffers, &scope)?;
            (scope, native_context)
        };
        let result = self.run_context_change(
            invocation_id,
            &scope,
            context,
            native_context.clone(),
            current,
        );
        if let Ok(mut service) = self.lock() {
            release_context_handle(&mut service, &scope, Some(&native_context));
        }
        result
    }

    fn run_context_change(
        &self,
        invocation_id: &str,
        scope: &BufferScope,
        resolved: &ResolvedContext,
        native_context: NativeContext,
        current: NativeCurrent,
    ) -> Result<bool> {
        let update = WorkspaceContext {
            source: if resolved.id.is_empty() {
                format!("{}:{}", resolved.provider_id, resolved.type_id)
            } else {
                resolved.id.clone()
            },
            context: native_context.clone(),
            selection: None,
            indentation: None,
        };
        let (
            request_id,
            mode,
            formula,
            indentation,
            selection,
            generation,
            content_version,
            request_seq,
            event_file,
            event_active,
        ) = {
            let mut service = self.lock()?;
            service.ensure_invocation_current(invocation_id)?;
            let (old_output, new_output, accepted) = {
                let (workspace, buffers) = service.workspace_with_buffers_mut(invocation_id)?;
                let old_output = workspace.workspace.output().cloned();
                let accepted = workspace.workspace.context_changed(&update, buffers)?;
                if accepted {
                    workspace.cancel_compute();
                    workspace.current_context = Some(WorkspaceContextSnapshot {
                        type_id: resolved.type_id.clone(),
                        value: native_context.value.clone(),
                    });
                }
                (old_output, workspace.workspace.output().cloned(), accepted)
            };
            retire_handle(&mut service.buffers, scope, old_output, new_output.as_ref());
            if !accepted {
                return Ok(false);
            }
            // Freeze the accepted context before a paste or action can advance its version.
            let (_, workspace) = service.workspace_invocation(invocation_id)?;
            let entry = service.entry_for_invocation(invocation_id)?;
            (
                format!(
                    "context-{invocation_id}-{}",
                    workspace.workspace.request_seq()
                ),
                workspace.workspace.mode().to_owned(),
                workspace.workspace.formula().to_owned(),
                workspace.workspace.indentation(),
                *workspace.workspace.selection(),
                workspace.workspace.generation(),
                workspace.workspace.content_version(),
                workspace.workspace.request_seq(),
                entry.entry_file.clone(),
                entry.active.clone(),
            )
        };
        let event = NativeEvent::ContextChanged {
            request_id: request_id.clone(),
            context: Some(native_context.clone()),
            mode: Some(mode),
            formula: Some(formula),
            indentation: Some(indentation),
            selection: Some(selection),
        };
        let request = RuntimeRequest::new(StorageAccess::Read);
        let host = Arc::new(ServiceRuntimeHost::new(
            self.clone(),
            invocation_id.to_owned(),
            scope.clone(),
            Some(generation),
            Arc::new(AtomicBool::new(true)),
            request.clone(),
        ));
        let runtime_current = Arc::new({
            let active = event_active.clone();
            move || active.load(Ordering::Acquire) && current()
        });
        let media = run_runtime(&event_file, &event, host, runtime_current);
        let created = request.take_handles();
        let mut service = self.lock()?;
        let response =
            service.parse_invocation_response(invocation_id, media, |response| match response {
                NativeResponse::ContextChanged {
                    request_id: actual,
                    result,
                } if actual == request_id => Ok(result),
                _ => bail!("native workspace returned the wrong context response"),
            });
        let apply = match response {
            Ok(document) => {
                let source = document.source.clone();
                let result = (|| -> Result<()> {
                    service.ensure_invocation_current(invocation_id)?;
                    let current = {
                        let (_, workspace) = service.workspace_invocation(invocation_id)?;
                        workspace.workspace.generation() == generation
                            && workspace.workspace.content_version() == content_version
                            && workspace.workspace.request_seq() == request_seq
                    };
                    if current {
                        let (workspace, buffers) =
                            service.workspace_with_buffers_mut(invocation_id)?;
                        workspace
                            .workspace
                            .apply_open_document(document, buffers)
                            .map_err(anyhow::Error::from)?;
                    }
                    Ok(())
                })();
                let _ = release_handle(&mut service.buffers, scope, source.as_ref());
                result.map(|()| true)
            }
            Err(error) => Err(error),
        };
        release_transient_handles(&mut service.buffers, scope, created, None);
        apply
    }

    pub(in crate::application::native_plugins) fn workspace_context_filter(
        &self,
        invocation_id: &str,
    ) -> Result<WorkspaceContextFilter> {
        let service = self.lock()?;
        service.ensure_invocation_current(invocation_id)?;
        let (invocation, workspace) = service.workspace_invocation(invocation_id)?;
        let entry = service.entry_for_invocation(invocation_id)?;
        let accepted_types = workspace
            .accepts_context
            .iter()
            .filter(|type_id| entry.allows_context_type(type_id))
            .cloned()
            .collect();
        Ok(WorkspaceContextFilter {
            session_id: invocation.session_id,
            accepted_types,
            launch_context_type: workspace
                .launch_context
                .as_ref()
                .map(|snapshot| snapshot.type_id.clone()),
            launch_context_id: workspace.launch_context_id.clone(),
        })
    }

    pub fn take_workspace_dispose(
        &self,
        invocation_id: &str,
    ) -> Option<crate::persistence::native_packages::NativeResourceFile> {
        let mut service = self.lock_for_revoke();
        let invocation = service.invocations.get(invocation_id)?;
        let file = service
            .catalog
            .entries
            .get(&invocation.plugin_id)
            .map(|entry| entry.entry_file.clone());
        service.discard_invocation(invocation_id);
        file
    }

    pub fn run_workspace_dispose(file: &crate::persistence::native_packages::NativeResourceFile) {
        let Ok(bytes) = file.read() else {
            return;
        };
        let Ok(source) = String::from_utf8(bytes) else {
            return;
        };
        let host = Arc::new(DisabledHost);
        let _ = run_dispatch_with_budget(
            &source,
            &serde_json::to_value(NativeEvent::Dispose {}).unwrap_or(Value::Null),
            host,
            Arc::new(|| true),
            Duration::from_millis(50),
        );
    }

    pub fn workspace_dispose(&self, invocation_id: &str) {
        if let Some(file) = self.take_workspace_dispose(invocation_id) {
            Self::run_workspace_dispose(&file);
        }
    }

    pub fn workspace_tool_window(
        &self,
        invocation_id: &str,
        new_session_id: SessionId,
        new_revision: Revision,
        current: NativeCurrent,
    ) -> Result<String> {
        let (reference, context, projection, source_app) = {
            let service = self.lock()?;
            service.ensure_invocation_current(invocation_id)?;
            let (invocation, workspace) = service.workspace_invocation(invocation_id)?;
            let entry = service
                .catalog
                .entries
                .get(&invocation.plugin_id)
                .context("native plugin unavailable")?;
            let command = entry
                .command(&invocation.command_id)
                .context("native command unavailable")?;
            let reference = NativePluginCommandRef {
                plugin_id: invocation.plugin_id.clone(),
                command_id: invocation.command_id.clone(),
                registration: invocation.registration.clone(),
                runtime: NativeCommandRuntime::Workspace,
                input_policy: command.input_policy,
            };
            let input = workspace.workspace.input().to_owned();
            let mut context_type = tool_window_context_type(
                workspace
                    .current_context
                    .as_ref()
                    .map(|snapshot| snapshot.type_id.as_str()),
                workspace
                    .launch_context
                    .as_ref()
                    .map(|snapshot| snapshot.type_id.as_str()),
                &workspace.accepts_context,
                |type_id| entry.allows_context_type(type_id),
            );
            let snapshot_value = workspace
                .current_context
                .as_ref()
                .filter(|snapshot| snapshot.type_id == context_type)
                .or_else(|| {
                    workspace
                        .launch_context
                        .as_ref()
                        .filter(|snapshot| snapshot.type_id == context_type)
                })
                .and_then(|snapshot| snapshot.value.clone());
            let (value, projection) = if context_type == crate::features::tools::ENTRY_CONTEXT
                || context_type == anywhere_protocol::TEXT
            {
                (ContextValue::Text(input.clone().into()), None)
            } else if context_type == anywhere_protocol::URL {
                match url::Url::parse(&input) {
                    Ok(url) => (ContextValue::Url(url), None),
                    Err(_) => {
                        if input.is_empty() {
                            ensure!(
                                command.input_policy.allows_blank_input(),
                                "native command requires a recognized object"
                            );
                            context_type = crate::features::tools::ENTRY_CONTEXT.to_owned();
                        } else {
                            ensure!(
                                workspace.accepts_context.contains(anywhere_protocol::TEXT)
                                    && entry.allows_context_type(anywhere_protocol::TEXT),
                                "native command cannot open this draft as text"
                            );
                            context_type = anywhere_protocol::TEXT.to_owned();
                        }
                        (ContextValue::Text(input.into()), None)
                    }
                }
            } else {
                (
                    ContextValue::Text(input.into()),
                    Some(WorkspaceContextProjection {
                        value: snapshot_value,
                    }),
                )
            };
            let mut context = ResolvedContext::new(
                &context_type,
                value,
                Source::UserInput,
                "native.tool-window",
            );
            context.session_id = new_session_id;
            context.revision = new_revision;
            (
                reference,
                context,
                projection,
                invocation.usage.source_app.clone(),
            )
        };
        let execution = self.start_workspace_with_projection(
            WorkspaceStart {
                reference: &reference,
                context: &context,
                projection,
            },
            new_session_id,
            new_revision,
            &source_app,
            current,
        )?;
        match execution.view {
            Some(HostView::NativeTool { input, .. }) => Ok(input),
            _ => bail!("native tool window did not return a workspace ticket"),
        }
    }
}

fn tool_window_context_type(
    current: Option<&str>,
    launch: Option<&str>,
    accepted: &std::collections::BTreeSet<String>,
    allows: impl Fn(&str) -> bool,
) -> String {
    [current, launch]
        .into_iter()
        .flatten()
        .find(|type_id| {
            *type_id != crate::features::tools::ENTRY_CONTEXT
                && accepted.contains(*type_id)
                && allows(type_id)
        })
        .unwrap_or(crate::features::tools::ENTRY_CONTEXT)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::tool_window_context_type;
    use crate::features::tools::ENTRY_CONTEXT;
    use std::collections::BTreeSet;

    #[test]
    fn tool_window_context_type_never_infers_from_command_accepts() {
        let url_only = BTreeSet::from([anywhere_protocol::URL.to_owned()]);
        let accepted = BTreeSet::from([
            anywhere_protocol::URL.to_owned(),
            anywhere_protocol::TEXT.to_owned(),
        ]);
        assert_eq!(
            tool_window_context_type(
                Some(anywhere_protocol::URL),
                Some(anywhere_protocol::URL),
                &accepted,
                |_| true,
            ),
            anywhere_protocol::URL
        );
        assert_eq!(
            tool_window_context_type(
                Some(anywhere_protocol::TEXT),
                Some(anywhere_protocol::URL),
                &accepted,
                |_| true,
            ),
            anywhere_protocol::TEXT
        );
        assert_eq!(
            tool_window_context_type(
                Some("plugin.dev.example.unsupported"),
                Some(anywhere_protocol::URL),
                &accepted,
                |_| true,
            ),
            anywhere_protocol::URL
        );
        assert_eq!(
            tool_window_context_type(None, None, &url_only, |_| true),
            ENTRY_CONTEXT
        );
        assert_eq!(
            tool_window_context_type(
                Some(anywhere_protocol::TEXT),
                Some(anywhere_protocol::TEXT),
                &url_only,
                |_| true,
            ),
            ENTRY_CONTEXT
        );
        assert_eq!(
            tool_window_context_type(
                Some("plugin.dev.example.unpermitted"),
                Some(anywhere_protocol::URL),
                &accepted,
                |type_id| type_id != anywhere_protocol::URL,
            ),
            ENTRY_CONTEXT
        );
    }
}
