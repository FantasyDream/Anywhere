use super::{
    runtime_host::{
        normalize_feedback, parse_response, run_runtime, RuntimeRequest, ServiceRuntimeHost,
        StorageAccess,
    },
    InvocationKind, NativeExecution, NativeInvocation, NativePluginBroker,
};
use crate::{
    application::native_plugins::{
        buffers::BufferScope, catalog::project_context, runtime::NativeCurrent, token,
    },
    core::{action::descriptor::NativePluginCommandRef, context::ResolvedContext},
};
use anyhow::{bail, ensure, Result};
use anywhere_protocol::{
    native_bridge::{NativeEvent, NativeResponse},
    native_plugin::NativeCommandRuntime,
    Revision, SessionId,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

impl NativePluginBroker {
    pub(crate) fn start_background(
        &self,
        reference: &NativePluginCommandRef,
        context: &ResolvedContext,
        session_id: SessionId,
        revision: Revision,
        source_app: &str,
        current: NativeCurrent,
    ) -> Result<NativeExecution> {
        if !current() {
            bail!("native command expired before starting");
        }
        let invocation_id = token()?;
        let scope = BufferScope::new(session_id, format!("background.{invocation_id}"), 1);
        let (entry_file, entry_active, event_input, usage, invocation_active, command_id) = {
            let mut service = self.lock()?;
            let (manifest, digest, registration, source_id, entry_file, entry_active, usage) =
                service.prepare_reference(
                    reference,
                    NativeCommandRuntime::Background,
                    context,
                    session_id,
                    revision,
                    source_app,
                )?;
            let command_id = reference.command_id.clone();
            let input = project_context(context, &mut service.buffers, &scope)?;
            let active = Arc::new(AtomicBool::new(true));
            service.invocations.insert(
                invocation_id.clone(),
                NativeInvocation {
                    plugin_id: reference.plugin_id.clone(),
                    command_id: command_id.clone(),
                    digest,
                    registration,
                    session_id,
                    active: active.clone(),
                    usage: usage.clone(),
                    kind: InvocationKind::Background {
                        scope: scope.clone(),
                    },
                },
            );
            let _ = (manifest, source_id);
            (entry_file, entry_active, input, usage, active, command_id)
        };

        let request_id = format!("command-{invocation_id}");
        let event = NativeEvent::Command {
            request_id: request_id.clone(),
            command_id,
            input: event_input.clone(),
        };
        let request = RuntimeRequest::new(StorageAccess::ReadWrite).with_current(current.clone());
        let host = Arc::new(ServiceRuntimeHost::new(
            self.clone(),
            invocation_id.clone(),
            scope.clone(),
            None,
            invocation_active.clone(),
            request,
        ));
        let runtime_current = Arc::new({
            let invocation = invocation_active.clone();
            let entry = entry_active.clone();
            let current = current.clone();
            move || invocation.load(Ordering::Acquire) && entry.load(Ordering::Acquire) && current()
        });
        let media = run_runtime(&entry_file, &event, host, runtime_current);
        let result = match media {
            Ok(value) => {
                parse_response(value, &reference.plugin_id).and_then(|response| match response {
                    NativeResponse::Command {
                        request_id: actual,
                        result,
                    } if actual == request_id => Ok(result),
                    _ => bail!("native command returned the wrong response kind"),
                })
            }
            Err(error) => Err(error.into()),
        };
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.cleanup_background(&invocation_id, &scope);
                return Err(error);
            }
        };

        let execution = (|| -> Result<NativeExecution> {
            let message = result.message.as_deref().map(normalize_feedback);
            if let Some(copied) = &result.copied {
                if !invocation_active.load(Ordering::Acquire)
                    || !entry_active.load(Ordering::Acquire)
                    || !current()
                {
                    bail!("native command expired before clipboard write");
                }
                let service = self.lock()?;
                service.ensure_invocation_current(&invocation_id)?;
                let entry = service.entry_for_invocation(&invocation_id)?;
                ensure!(
                    entry.allows_clipboard_write(),
                    "native plugin lacks clipboard.writeText permission"
                );
                let text = service.buffers.get(&scope, copied)?.to_owned();
                if !invocation_active.load(Ordering::Acquire)
                    || !entry_active.load(Ordering::Acquire)
                {
                    bail!("native command expired before clipboard write");
                }
                service.platform.copy_text(&text)?;
            }
            Ok(NativeExecution {
                view: None,
                close_window: message.is_none(),
                message,
                usage: Some(usage),
            })
        })();
        self.cleanup_background(&invocation_id, &scope);
        execution
    }

    fn cleanup_background(&self, invocation_id: &str, scope: &BufferScope) {
        if let Ok(mut service) = self.lock() {
            if let Some(invocation) = service.invocations.get(invocation_id) {
                invocation.active.store(false, Ordering::Release);
            }
            service.invocations.remove(invocation_id);
            service.buffers.drop_scope(scope);
        }
    }
}
