//! A headless command uses the same grant-checked broker as a Web document.
//! The async driver owns Host work; the blocking VM only exchanges bounded messages.
use super::{
    background_runtime::{self, BackgroundFailure},
    invocation::UsageRecord,
    WebDocumentBinding,
};
use crate::application::Application;
use anyhow::{ensure, Context, Result};
use anywhere_protocol::{web_bridge::*, web_plugin::PluginRuntime};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::{mpsc, oneshot};

pub(super) struct BackgroundJob {
    active: Arc<AtomicBool>,
}
impl BackgroundJob {
    pub(super) fn cancel(&self) {
        self.active.store(false, Ordering::Release);
    }
}
impl Drop for BackgroundJob {
    fn drop(&mut self) {
        self.cancel();
    }
}
pub(super) struct Running(pub(super) Arc<BackgroundJob>);
impl Drop for Running {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
// A cancelled execution future must retire its binding as well as its VM job.
struct HeadlessDocument {
    service: super::WebPluginBroker,
    binding: WebDocumentBinding,
}
impl Drop for HeadlessDocument {
    fn drop(&mut self) {
        let mut service = self.service.lock_for_revoke();
        service.close_document(&self.binding);
    }
}
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BackgroundFeedback {
    #[serde(default, deserialize_with = "present")]
    pub(super) message: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) close_window: Option<bool>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

impl BackgroundFeedback {
    pub(super) fn parse(value: Value) -> Result<Self, BackgroundFailure> {
        if value.is_null() {
            return Ok(Self::default());
        }
        if !value.is_object() {
            return Err(BackgroundFailure::InvalidReturn);
        }
        let feedback: Self =
            serde_json::from_value(value).map_err(|_| BackgroundFailure::InvalidReturn)?;
        if feedback
            .message
            .as_ref()
            .is_some_and(|message| message.len() > 512)
        {
            return Err(BackgroundFailure::InvalidReturn);
        }
        Ok(feedback)
    }
}

#[derive(Debug)]
pub(crate) struct BackgroundCompletion {
    pub(crate) message: Option<String>,
    pub(crate) close_window: bool,
    pub(crate) usage: UsageRecord,
}

impl Application {
    pub(crate) async fn run_headless_web_action(
        &self,
        view: Option<&anywhere_protocol::HostView>,
        session_id: anywhere_protocol::SessionId,
        revision: anywhere_protocol::Revision,
    ) -> Result<Option<BackgroundCompletion>> {
        let Some(anywhere_protocol::HostView::WebPlugin { invocation_id }) = view else {
            return Ok(None);
        };
        let binding = {
            let session = self.session()?;
            ensure!(
                !session.is_suspended()
                    && session.state.session_id == session_id
                    && session.state.revision == revision,
                "plugin execution expired"
            );
            let mut web = self
                .web_plugins
                .lock()
                .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?;
            let invocation = web
                .invocations
                .get(invocation_id)
                .context("plugin invocation expired")?;
            let entry = &web.catalog.entries[&invocation.command.plugin_id];
            if !entry.manifest.commands.iter().any(|command| {
                command.id == invocation.command.command_id
                    && command.runtime == PluginRuntime::Background
            }) {
                return Ok(None);
            }
            let platform = entry.platform;
            web.bind(invocation_id, platform)?
        };
        let document = HeadlessDocument {
            service: self.web_plugins.clone(),
            binding,
        };
        let result = self.run_background_command(&document.binding).await?;
        let mut web = self
            .web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?;
        let diagnostics = web.diagnostics.clone();
        let invocation = web.authorize(&document.binding, None)?;
        let feedback = BackgroundFeedback::parse(result).inspect_err(|&error| {
            diagnostics.record(
                &invocation.command.plugin_id,
                &invocation.input.entrypoint,
                error,
            );
        })?;
        let message = feedback
            .message
            .filter(|message| !message.trim().is_empty());
        Ok(Some(BackgroundCompletion {
            close_window: feedback.close_window.unwrap_or(message.is_none()),
            message,
            usage: invocation.usage.clone(),
        }))
    }

    pub(super) async fn run_background_command(
        &self,
        binding: &WebDocumentBinding,
    ) -> Result<Value> {
        self.run_entrypoint(binding, PluginRuntime::Background, None, false)
            .await
    }

    pub(super) async fn run_entrypoint(
        &self,
        binding: &WebDocumentBinding,
        expected_runtime: PluginRuntime,
        payload_override: Option<Value>,
        read_only_query: bool,
    ) -> Result<Value> {
        let (file, entrypoint, input, registered, job, package, diagnostics) = {
            let mut web = self
                .web_plugins
                .lock()
                .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?;
            ensure!(
                !web.backgrounds.contains_key(binding.runtime_id()),
                "background command already started"
            );
            let (invocation, registration) = web.authorized(binding, None)?;
            ensure!(
                matches!(
                    (&invocation.lifecycle, expected_runtime),
                    (
                        super::invocation::RuntimeLifecycle::Background { .. },
                        PluginRuntime::Background
                    ) | (
                        super::invocation::RuntimeLifecycle::List,
                        PluginRuntime::List
                    )
                ),
                "plugin runtime does not match invocation"
            );
            let reference = invocation.command.clone();
            let input = payload_override.unwrap_or_else(|| json!(invocation.input));
            let command = registration
                .manifest
                .commands
                .iter()
                .find(|c| c.id == reference.command_id && c.runtime == expected_runtime)
                .context("background command missing")?;
            let file = registration
                .background_file
                .clone()
                .context("background resource unavailable")?;
            let values = (
                file,
                command.entrypoint.clone(),
                input,
                registration.active.clone(),
            );
            let job = Arc::new(BackgroundJob {
                active: Arc::new(AtomicBool::new(true)),
            });
            web.backgrounds
                .insert(binding.runtime_id().into(), job.clone());
            (
                values.0,
                values.1,
                values.2,
                values.3,
                job,
                reference.plugin_id,
                web.diagnostics.clone(),
            )
        };
        let _running = Running(job.clone());
        let (sender, mut calls) = mpsc::channel::<(WebCall, oneshot::Sender<WebResult<Value>>)>(1);
        let invoke: background_runtime::HostInvoke = Arc::new(move |call| {
            let (reply, result) = oneshot::channel();
            sender
                .blocking_send((call, reply))
                .map_err(|_| WebError::new(WebErrorCode::Cancelled))?;
            result
                .blocking_recv()
                .unwrap_or_else(|_| Err(WebError::new(WebErrorCode::Cancelled)))
        });
        let active = job.active.clone();
        let current =
            Arc::new(move || active.load(Ordering::Acquire) && registered.load(Ordering::Acquire));
        let mut worker = tokio::task::spawn_blocking(move || -> Result<Value> {
            let code = String::from_utf8(file.read()?)?;
            Ok(
                background_runtime::run(&code, &entrypoint, &input, invoke, current)
                    .inspect_err(|error| diagnostics.record_error(&package, &entrypoint, error))?,
            )
        });
        let mut sequence = 0u64;
        let result = loop {
            tokio::select! {
                result = &mut worker => break result.context("background worker failed")?,
                call = calls.recv() => {
                    let Some((call, reply)) = call else { break worker.await.context("background worker failed")? };
                    if read_only_query && !is_read_only_list_query_call(&call) {
                        let _ = reply.send(Err(WebError::new(WebErrorCode::PermissionDenied)));
                        continue;
                    }
                    sequence += 1;
                    let result = self
                        .dispatch_background_call(binding, format!("background_{sequence}"), call)
                        .await;
                    let _ = reply.send(result);
                }
            }
        };
        self.web_plugins
            .lock_for_revoke()
            .backgrounds
            .remove(binding.runtime_id());
        result
    }
}

fn is_read_only_list_query_call(call: &WebCall) -> bool {
    matches!(
        call,
        WebCall::InvocationGet {}
            | WebCall::StateGet {}
            | WebCall::StateSubscribe {}
            | WebCall::ContextGet {}
            | WebCall::InputGet {}
            | WebCall::SourceApp {}
            | WebCall::FrontmostApp {}
            | WebCall::StorageGet { .. }
            | WebCall::ResourceStat { .. }
            | WebCall::ResourceReadText { .. }
            | WebCall::TextRead { .. }
            | WebCall::TextCancel { .. }
            | WebCall::Cancel { .. }
    )
}
