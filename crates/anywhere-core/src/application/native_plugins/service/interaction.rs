use super::{
    runtime_host::{
        release_transient_handles, retire_handle, run_runtime, RuntimeRequest, RuntimeRequestToken,
        ServiceRuntimeHost, StorageAccess,
    },
    NativeActionExecution, NativePluginBroker,
};
use crate::application::native_plugins::{
    buffers::BufferScope,
    runtime::NativeCurrent,
    workspace::{ActionOutcome, ActionToken, PasteOutcome},
};
use anyhow::{anyhow, bail, ensure, Context, Result};
use anywhere_protocol::{
    native_bridge::{NativeActionResult, NativeEvent, NativeResponse, NativeSelection, TextHandle},
    native_plugin::NativeActionKind,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

enum PreparedAction {
    HostCopy {
        token: ActionToken,
        copied: Option<TextHandle>,
    },
    Plugin {
        token: ActionToken,
        source: TextHandle,
        request_id: String,
        event: Box<NativeEvent>,
        entry_file: crate::persistence::native_packages::NativeResourceFile,
        entry_active: Arc<AtomicBool>,
        scope: BufferScope,
    },
}

struct ExecutedAction {
    token: ActionToken,
    result: Result<NativeActionResult, String>,
    transient_source: Option<TextHandle>,
    transient_created: Vec<TextHandle>,
    scope: Option<BufferScope>,
    entry_active: Option<Arc<AtomicBool>>,
}

impl NativePluginBroker {
    pub fn workspace_paste(
        &self,
        invocation_id: &str,
        text: impl Into<String>,
        selection: NativeSelection,
        whole_document: bool,
        current: NativeCurrent,
    ) -> Result<PasteOutcome> {
        if !current() {
            bail!("native workspace expired");
        }
        let text = text.into();
        let (scope, token, source_handle, request_id, event, entry_file, entry_active) = {
            let mut service = self.lock()?;
            service.ensure_invocation_current(invocation_id)?;
            let (entry_file, entry_active) = {
                let entry = service.entry_for_invocation(invocation_id)?;
                (entry.entry_file.clone(), entry.active.clone())
            };
            let (workspace, buffers) = service.workspace_with_buffers_mut(invocation_id)?;
            let scope = workspace.workspace.scope();
            let old_output = workspace.workspace.output().cloned();
            let token = workspace
                .workspace
                .begin_user_paste(text, selection, whole_document)?;
            workspace.cancel_compute();
            let workspace = &mut workspace.workspace;
            retire_handle(buffers, &scope, old_output, workspace.output());
            let Some(token) = token else {
                return Ok(PasteOutcome::Original { consumed: false });
            };
            let source_handle = match buffers.put(&scope, workspace.input()) {
                Ok(handle) => handle,
                Err(error) => {
                    workspace.cancel_paste_if_current(&token);
                    return Err(error.into());
                }
            };
            let request_id = format!("paste-{invocation_id}-{}", token.request_seq());
            let event = NativeEvent::Paste {
                request_id: request_id.clone(),
                source: source_handle.clone(),
                selection,
                whole_document,
            };
            (
                scope,
                token,
                source_handle,
                request_id,
                event,
                entry_file,
                entry_active,
            )
        };
        let request = RuntimeRequest::new(StorageAccess::None)
            .with_token(RuntimeRequestToken::Paste(token.clone()));
        let host = Arc::new(ServiceRuntimeHost::new(
            self.clone(),
            invocation_id.to_owned(),
            scope.clone(),
            Some(token.generation()),
            Arc::new(AtomicBool::new(true)),
            request.clone(),
        ));
        let runtime_current = Arc::new({
            let active = entry_active.clone();
            move || active.load(Ordering::Acquire) && current()
        });
        let media = run_runtime(&entry_file, &event, host, runtime_current);
        let created = request.take_handles();
        let mut service = self.lock()?;
        let response =
            service.parse_invocation_response(invocation_id, media, |response| match response {
                NativeResponse::Paste {
                    request_id: actual,
                    result,
                } if actual == request_id => Ok(result),
                _ => bail!("native workspace returned the wrong paste response"),
            });
        let mut transient = created;
        transient.push(source_handle);
        let outcome = response.and_then(|reply| {
            transient.extend(reply.replacement.clone());
            let (workspace, buffers) = service
                .workspace_with_buffers_mut(invocation_id)
                .map_err(|_| super::super::workspace::WorkspaceError::Inactive)?;
            Ok(workspace.workspace.apply_paste(&token, reply, buffers)?)
        });
        if outcome.is_err() {
            if let Some(workspace) = service.workspace_opt_mut(invocation_id) {
                workspace.workspace.cancel_paste_if_current(&token);
            }
        }
        release_transient_handles(&mut service.buffers, &scope, transient, None);
        outcome
    }

    pub fn workspace_action(
        &self,
        invocation_id: &str,
        action_id: &str,
        current: NativeCurrent,
    ) -> Result<NativeActionExecution> {
        if !current() {
            bail!("native workspace expired");
        }
        let prepared = self.prepare_workspace_action(invocation_id, action_id)?;
        let executed = self.execute_workspace_action(invocation_id, prepared, current.clone());
        self.finish_workspace_action(invocation_id, executed, current)
    }

    fn prepare_workspace_action(
        &self,
        invocation_id: &str,
        action_id: &str,
    ) -> Result<PreparedAction> {
        let mut service = self.lock()?;
        service.ensure_invocation_current(invocation_id)?;
        let entry = service.entry_for_invocation(invocation_id)?;
        let entry_file = entry.entry_file.clone();
        let entry_active = entry.active.clone();
        let (workspace, buffers) = service.workspace_with_buffers_mut(invocation_id)?;
        let kind = workspace
            .page
            .actions
            .iter()
            .find(|action| action.id == action_id)
            .context("native workspace action is unavailable")?
            .kind;
        let token = workspace.workspace.begin_action(action_id)?;
        workspace.cancel_compute();
        let workspace = &mut workspace.workspace;
        let output = workspace.output().cloned();
        if kind == NativeActionKind::CopyResult {
            return Ok(PreparedAction::HostCopy {
                token,
                copied: output,
            });
        }
        let scope = workspace.scope();
        let source = match buffers.put(&scope, workspace.input()) {
            Ok(source) => source,
            Err(error) => {
                workspace.cancel_action_if_current(&token);
                return Err(error.into());
            }
        };
        let request_id = format!("action-{invocation_id}-{}", token.action_seq);
        let event = NativeEvent::Action {
            request_id: request_id.clone(),
            action_id: action_id.to_owned(),
            content_version: workspace.content_version(),
            source: source.clone(),
            mode: workspace.mode().to_owned(),
            formula: workspace.formula().to_owned(),
            indentation: workspace.indentation(),
            selection: *workspace.selection(),
            formatted: None,
            output,
        };
        Ok(PreparedAction::Plugin {
            token,
            source,
            request_id,
            event: Box::new(event),
            entry_file,
            entry_active,
            scope,
        })
    }

    fn execute_workspace_action(
        &self,
        invocation_id: &str,
        prepared: PreparedAction,
        current: NativeCurrent,
    ) -> ExecutedAction {
        match prepared {
            PreparedAction::HostCopy { token, copied } => {
                let result = match copied {
                    Some(handle) => Ok(NativeActionResult {
                        copied: Some(handle),
                        message: None,
                    }),
                    None => Err("Nothing to copy".to_owned()),
                };
                ExecutedAction {
                    token,
                    result,
                    transient_source: None,
                    transient_created: Vec::new(),
                    scope: None,
                    entry_active: None,
                }
            }
            PreparedAction::Plugin {
                token,
                source,
                request_id,
                event,
                entry_file,
                entry_active,
                scope,
            } => {
                let request = RuntimeRequest::new(StorageAccess::ReadWrite)
                    .with_current(current.clone())
                    .with_token(RuntimeRequestToken::Action(token.clone()));
                let host = Arc::new(ServiceRuntimeHost::new(
                    self.clone(),
                    invocation_id.to_owned(),
                    scope.clone(),
                    Some(token.generation()),
                    Arc::new(AtomicBool::new(true)),
                    request.clone(),
                ));
                let runtime_current = Arc::new({
                    let active = entry_active.clone();
                    let current = current.clone();
                    move || active.load(Ordering::Acquire) && current()
                });
                let media = run_runtime(&entry_file, &event, host, runtime_current);
                let result = self
                    .lock()
                    .and_then(|service| {
                        service.parse_invocation_response(invocation_id, media, |response| {
                            match response {
                                NativeResponse::Action {
                                    request_id: actual,
                                    result,
                                } if actual == request_id => Ok(result),
                                _ => bail!("native workspace returned the wrong action response"),
                            }
                        })
                    })
                    .map_err(|error| error.to_string());
                let transient_created = request.take_handles();
                ExecutedAction {
                    token,
                    result,
                    transient_source: Some(source),
                    transient_created,
                    scope: Some(scope),
                    entry_active: Some(entry_active),
                }
            }
        }
    }

    fn finish_workspace_action(
        &self,
        invocation_id: &str,
        executed: ExecutedAction,
        current: NativeCurrent,
    ) -> Result<NativeActionExecution> {
        let ExecutedAction {
            token,
            result,
            transient_source,
            transient_created,
            scope,
            entry_active,
        } = executed;
        let mut service = self.lock()?;
        let mut transient = transient_created;
        if let Some(source) = transient_source {
            transient.push(source);
        }
        if !service
            .invocations
            .get(invocation_id)
            .is_some_and(|invocation| invocation.active.load(Ordering::Acquire))
        {
            if let Some(scope) = scope.as_ref() {
                release_transient_handles(&mut service.buffers, scope, transient, None);
            }
            return Err(anyhow!("native workspace expired"));
        }
        let outcome_result =
            service
                .workspace_with_buffers_mut(invocation_id)
                .and_then(|(workspace, buffers)| {
                    workspace
                        .workspace
                        .apply_action(&token, result, buffers)
                        .map_err(anyhow::Error::from)
                });
        let outcome = match outcome_result {
            Ok(outcome) => outcome,
            Err(error) => {
                if let Some(scope) = scope.as_ref() {
                    release_transient_handles(&mut service.buffers, scope, transient, None);
                }
                return Err(error);
            }
        };
        let copied_to_release = match &outcome {
            ActionOutcome::Completed {
                clipboard: Some(pending),
                ..
            } => Some(pending.handle().clone()),
            _ => None,
        };
        let current_output = service
            .workspace_opt(invocation_id)
            .and_then(|workspace| workspace.workspace.output().cloned());
        if let Some(copied) = copied_to_release {
            transient.push(copied);
        }
        if let Some(scope) = scope.as_ref() {
            release_transient_handles(
                &mut service.buffers,
                scope,
                transient,
                current_output.as_ref(),
            );
        }
        let usage = service
            .invocations
            .get(invocation_id)
            .map(|invocation| invocation.usage.clone());
        let entry_active = entry_active.or_else(|| {
            service
                .entry_for_invocation(invocation_id)
                .ok()
                .map(|entry| entry.active.clone())
        });

        match outcome {
            ActionOutcome::Completed {
                clipboard: Some(pending),
                message,
            } => {
                let entry = service.entry_for_invocation(invocation_id)?;
                ensure!(
                    entry.allows_clipboard_write(),
                    "native plugin lacks clipboard.writeText permission"
                );
                let platform = service.platform.clone();
                let valid = service.workspace_invocation(invocation_id).is_ok_and(
                    |(invocation, workspace)| {
                        workspace.workspace.can_write_clipboard(&pending)
                            && invocation.active.load(Ordering::Acquire)
                    },
                );
                ensure!(valid, "native action expired before clipboard write");
                let text = pending.text().to_owned();
                if !entry_active
                    .as_ref()
                    .is_some_and(|active| active.load(Ordering::Acquire))
                    || !current()
                {
                    bail!("native action expired before clipboard write");
                }
                platform.copy_text(&text)?;
                drop(service);
                Ok(NativeActionExecution {
                    clipboard_written: true,
                    message,
                    usage,
                })
            }
            ActionOutcome::Completed {
                clipboard: None,
                message,
            } => Ok(NativeActionExecution {
                clipboard_written: false,
                message,
                usage,
            }),
            ActionOutcome::Failed { message } => Err(anyhow!(message)),
            ActionOutcome::Discarded => Err(anyhow!("native action expired")),
        }
    }
}
