//! Blocking execution and handoff to independent Web/process lifetimes.
use super::{ExecutionOutcome, ExecutionRequest};
use anyhow::{bail, Context, Result};
use std::sync::Arc;

impl ExecutionRequest {
    pub fn spawn(self) -> tokio::task::JoinHandle<Result<ExecutionOutcome>> {
        tokio::task::spawn_blocking(move || self.run())
    }

    fn ensure_execution_current(&self) -> Result<()> {
        anyhow::ensure!(self.is_current(), "action expired before it started");
        Ok(())
    }

    fn run(self) -> Result<ExecutionOutcome> {
        let candidate = &self.candidate;
        let resolver = &self.resolver;
        let execution_ticket = &self.validity.ticket;
        let session_id = execution_ticket.session_id;
        let revision = execution_ticket.revision;
        let session_for_execution = &resolver.session;
        // The opening gate ran when the request arrived; this one runs when the worker
        // actually starts. A blocking worker can wait behind other work, and the user
        // can dismiss the launcher in that gap — acting then would open a window, or
        // overwrite the clipboard, for a session that no longer exists.
        if !self.is_current() {
            bail!("action expired before it started");
        }
        if let Some(token) = self.guarded_target {
            let session = session_for_execution
                .access()
                .map_err(|_| anyhow::anyhow!("session lock poisoned"))?;
            if !self.is_current()
                || session.state.session_id != session_id
                || session.state.revision != revision
                || session
                    .actions
                    .get(self.record_id.as_str())
                    .and_then(|action| action.executor.execution_token())
                    != Some(token)
            {
                bail!("menu discovery expired; choose a current action");
            }
        }
        candidate.validate()?;
        let mut output = match &candidate.target {
            crate::core::search::candidate::CandidateTarget::Action { action, context } => {
                if crate::features::filesystem::search::is_search_target(candidate) {
                    let policy = self.file_policy.snapshot()?;
                    if !policy.enabled || policy.generation != self.file_generation {
                        bail!("file search settings changed; search again");
                    }
                    crate::features::filesystem::search::validate_target(context)?;
                    crate::features::filesystem::search::validate_in_scope(context, &policy)?;
                    if !self.file_policy.is_current(self.file_generation) {
                        bail!("file search settings changed; search again");
                    }
                }
                self.ensure_execution_current()?;
                crate::core::action::execute::execute(
                    &action.executor,
                    context,
                    self.platform.as_ref(),
                    &self.registry,
                )?
            }
            crate::core::search::candidate::CandidateTarget::LaunchApplication { path, .. } => {
                self.ensure_execution_current()?;
                crate::features::applications::launch::execute(path, self.platform.as_ref())?
            }
        };
        let mut native_usage = None;
        if let Some(command) = output.native_command.take() {
            candidate.validate()?;
            let context = candidate
                .context()
                .context("native action has no invocation input")?;
            let runtime = command.runtime;
            let current: crate::application::native_plugins::NativeCurrent = Arc::new({
                let resolver = self.resolver.clone();
                let validity = self.validity.clone();
                move || validity.is_current(&resolver)
            });
            let execution = match runtime {
                anywhere_protocol::native_plugin::NativeCommandRuntime::Background => {
                    self.native_plugins.start_background(
                        &command,
                        context,
                        session_id,
                        revision,
                        &self.source_app,
                        current,
                    )?
                }
                anywhere_protocol::native_plugin::NativeCommandRuntime::Workspace => {
                    self.native_plugins.start_workspace(
                        &command,
                        context,
                        session_id,
                        revision,
                        &self.source_app,
                        current,
                    )?
                }
            };
            output.view = execution.view;
            output.close_window = execution.close_window;
            output.text = execution.message;
            native_usage = execution.usage;
        }
        if let Some(command) = output.web_command.take() {
            candidate.validate()?;
            // Mint the invocation under the same lock used by hide/activation/catalog
            // publication. A queued worker cannot recreate a ticket after revocation.
            let session = session_for_execution
                .access()
                .map_err(|_| anyhow::anyhow!("session unavailable"))?;
            if session.is_suspended() || !self.is_current() {
                bail!("Web action expired before opening");
            }
            let context = candidate
                .context()
                .context("Web action has no invocation input")?;
            output.view = Some(self.web_plugins.start(
                &command,
                context,
                session.state.session_id,
                revision,
                self.captured_app.as_ref(),
                &self.source_app,
            )?);
        }
        // Planning a process is still side-effect free. Revalidate just before spawn;
        // the newly started process then has its own lifetime and identity.
        let execution_session_id = if let Some(request) = output.process.take() {
            candidate.validate()?;
            anyhow::ensure!(self.is_current(), "action expired before the task started");
            Some(self.executions.start(request)?)
        } else {
            None
        };
        // No currency re-check *after* the side effect. By then refusing cannot prevent
        // anything; it only loses the usage record. Every action that closes the window
        // ends its own session (the host dismisses on focus loss), so checking here
        // would fail exactly the successful executions whose frequency the ranking
        // needs, and report "expired" for an action the user watched succeed. Currency
        // is enforced before the side effect: once when the request arrives, once when
        // the worker starts.
        let history_result = if let Some(usage) = native_usage {
            resolver.record_usage(&usage.action_id, &usage.context_type, &usage.source_app)
        } else if self.records_usage {
            resolver.record_usage(
                self.record_id.as_str(),
                &self.context_type,
                &self.source_app,
            )
        } else {
            Ok(())
        };
        Ok(ExecutionOutcome {
            output,
            history_result,
            execution_session_id,
        })
    }
}
