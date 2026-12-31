use super::{
    runtime_host::{
        release_transient_handles, retire_handle, run_runtime, RuntimeRequest, RuntimeRequestToken,
        ServiceRuntimeHost, StorageAccess,
    },
    NativePluginBroker,
};
use crate::application::native_plugins::{
    runtime::NativeCurrent,
    workspace::{ComputeOutcome, ComputeTrigger},
};
use anyhow::{bail, Result};
use anywhere_protocol::native_bridge::{NativeComputeRequest, NativeEvent, NativeResponse};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

impl NativePluginBroker {
    pub fn workspace_compute(
        &self,
        invocation_id: &str,
        trigger: ComputeTrigger,
        current: NativeCurrent,
    ) -> Result<ComputeOutcome> {
        if !current() {
            bail!("native workspace expired");
        }
        let started = std::time::Instant::now();
        let (scope, token, source_handle, request_id, event, job_active, entry_file, entry_active) = {
            let mut service = self.lock()?;
            service.ensure_invocation_current(invocation_id)?;
            let (workspace, buffers) = service.workspace_with_buffers_mut(invocation_id)?;
            workspace.cancel_compute();
            let workspace = &mut workspace.workspace;
            let scope = workspace.scope();
            let old_output = workspace.output().cloned();
            let token = match trigger {
                ComputeTrigger::Automatic => workspace.schedule_compute()?,
                ComputeTrigger::Manual => workspace.run_compute()?,
            };
            retire_handle(buffers, &scope, old_output, workspace.output());
            let source = match buffers.put(&scope, workspace.input()) {
                Ok(source) => source,
                Err(error) => {
                    workspace.finish_compute(&token);
                    return Err(error.into());
                }
            };
            let request = NativeComputeRequest {
                source: source.clone(),
                mode: token.mode.clone(),
                formula: token.formula.clone(),
                indentation: token.indentation,
                selection: token.selection,
                source_formatted: workspace.input_formatted(),
            };
            let request_id = format!("compute-{invocation_id}-{}", token.request_seq());
            let event = NativeEvent::Compute {
                request_id: request_id.clone(),
                request,
            };
            let job = Arc::new(AtomicBool::new(true));
            let entry = service.entry_for_invocation(invocation_id)?;
            let entry_file = entry.entry_file.clone();
            let entry_active = entry.active.clone();
            if let Some(workspace) = service.workspace_opt_mut(invocation_id) {
                workspace.active_compute = Some((token.clone(), job.clone()));
            }
            (
                scope,
                token,
                source,
                request_id,
                event,
                job,
                entry_file,
                entry_active,
            )
        };
        let request = RuntimeRequest::new(StorageAccess::Read)
            .with_token(RuntimeRequestToken::Compute(token.clone()));
        let host = Arc::new(ServiceRuntimeHost::new(
            self.clone(),
            invocation_id.to_owned(),
            scope.clone(),
            Some(token.generation()),
            Arc::new(AtomicBool::new(true)),
            request.clone(),
        ));
        let runtime_current = Arc::new({
            let job = job_active.clone();
            let entry = entry_active.clone();
            move || job.load(Ordering::Acquire) && entry.load(Ordering::Acquire) && current()
        });
        let prepare_us = started.elapsed().as_micros() as u64;
        let runtime_started = std::time::Instant::now();
        let media = run_runtime(&entry_file, &event, host, runtime_current);
        let quickjs_us = runtime_started.elapsed().as_micros() as u64;
        let parse_started = std::time::Instant::now();
        let created = request.take_handles();
        let mut service = self.lock()?;
        let response =
            service.parse_invocation_response(invocation_id, media, |response| match response {
                NativeResponse::Compute {
                    request_id: actual,
                    result,
                } if actual == request_id => Ok(result),
                _ => bail!("native workspace returned the wrong compute response"),
            });
        let parse_us = parse_started.elapsed().as_micros() as u64;
        let apply_started = std::time::Instant::now();
        let outcome = (|| -> Result<ComputeOutcome> {
            let response = response?;
            let (workspace, buffers) = service.workspace_with_buffers_mut(invocation_id)?;
            workspace
                .workspace
                .apply_compute(&token, response, buffers)
                .map_err(anyhow::Error::from)
        })();
        let apply_us = apply_started.elapsed().as_micros() as u64;
        let outcome_label = match &outcome {
            Ok(ComputeOutcome::Applied { .. }) => "applied",
            Ok(ComputeOutcome::Stale) => "stale",
            Err(_) => "error",
        };
        tracing::debug!(
            invocation_id,
            request_id,
            prepare_us,
            quickjs_us,
            parse_us,
            apply_us,
            outcome = outcome_label,
            "native workspace compute stages"
        );
        if let Some(workspace) = service.workspace_opt_mut(invocation_id) {
            if workspace
                .active_compute
                .as_ref()
                .is_some_and(|(current, _)| current == &token)
            {
                workspace.active_compute = None;
                workspace.workspace.finish_compute(&token);
            }
        }
        let retained = match &outcome {
            Ok(ComputeOutcome::Applied { .. }) => service
                .workspace_opt(invocation_id)
                .and_then(|workspace| workspace.workspace.output().cloned()),
            _ => None,
        };
        release_transient_handles(
            &mut service.buffers,
            &scope,
            created.into_iter().chain(std::iter::once(source_handle)),
            retained.as_ref(),
        );
        outcome
    }
}
