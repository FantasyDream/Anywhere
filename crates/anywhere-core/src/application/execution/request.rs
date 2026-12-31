//! A single committed execution request, frozen before its worker is queued.
//!
//! The request owns the candidate, source identity and authorization versions. Shared
//! handles retain the same application services; they never create another session.
use crate::application::{session::resolver::Resolver, Application};
use crate::{
    core::{
        action::{
            descriptor::ActionRegistry, handler::ExecutionOutput, identity::BusinessActionId,
        },
        context::ExecutionContext,
        execution::ExecutionSessionManager,
        search::candidate::Candidate,
    },
    features::filesystem::search::FileSearchPolicies,
};
use anyhow::{bail, Context, Result};
use anywhere_platform::{ApplicationInfo, Platform};
use anywhere_protocol::*;
use std::sync::Arc;

mod worker;

/// Consumed by spawn; hide/resume cannot refresh an already prepared request.
pub(in crate::application) struct ExecutionRequest {
    resolver: Resolver,
    candidate: Candidate,
    source_app: String,
    captured_app: Option<ApplicationInfo>,
    pub menu_generation: u64,
    pub source_bundle: Option<String>,
    validity: ExecutionValidity,
    file_policy: FileSearchPolicies,
    file_generation: u64,
    platform: Arc<dyn Platform>,
    registry: Arc<ActionRegistry>,
    executions: Arc<ExecutionSessionManager>,
    web_plugins: crate::application::web_plugins::WebPluginBroker,
    native_plugins: crate::application::native_plugins::NativePluginBroker,
    record_id: BusinessActionId,
    context_type: String,
    guarded_target: Option<u64>,
    records_usage: bool,
}

pub(in crate::application) struct ExecutionOutcome {
    pub output: ExecutionOutput,
    pub history_result: Result<()>,
    pub execution_session_id: Option<ExecutionSessionId>,
}

#[derive(Clone)]
pub(in crate::application) struct ExecutionValidity {
    pub(in crate::application) ticket: ExecutionContext,
    pub(in crate::application) catalog_version: u64,
    epoch: u64,
}

impl ExecutionValidity {
    pub(in crate::application) fn capture(
        resolver: &Resolver,
        session: SessionId,
        revision: Revision,
    ) -> Self {
        Self {
            epoch: resolver.session.execution_epoch(),
            catalog_version: resolver.catalog.version(),
            ticket: resolver.execution(session, revision),
        }
    }

    pub(in crate::application) fn is_current(&self, resolver: &Resolver) -> bool {
        self.ticket.is_current()
            && resolver.session.execution_epoch() == self.epoch
            && resolver.catalog.version() == self.catalog_version
    }
}

impl ExecutionRequest {
    pub fn prepare(
        app: &Application,
        session_id: SessionId,
        revision: Revision,
        candidate_id: CandidateId,
    ) -> Result<Self> {
        let validity = ExecutionValidity::capture(&app.resolver, session_id, revision);
        let file_policy = app.file_search_policy.clone();
        let file_generation = file_policy.snapshot()?.generation;
        let (candidate, source_app, captured_app, menu_generation, source_bundle) = {
            let session = app.session()?;
            if session.is_suspended()
                || session.state.session_id != session_id
                || !validity.is_current(&app.resolver)
                || session.state.revision != revision
            {
                bail!("stale session");
            }
            // The revision is current, but its candidates may not be published yet:
            // `update_input` makes the new revision current before it resolves, so the
            // map still holds the previous revision's candidates. They carry the previous
            // context and execution target, so serving them here would execute an action
            // that belongs to an input the user has already replaced.
            if session.execution.revision != Some(revision)
                || session.execution.action_catalog_version != Some(validity.catalog_version)
            {
                bail!("action expired; choose a current action");
            }
            let candidate = session
                .execution_candidate(candidate_id.as_str())
                .cloned()
                .context("action expired; choose a current action")?;
            if let crate::core::search::candidate::CandidateTarget::Action { action, .. } =
                &candidate.target
            {
                if action
                    .contributor()
                    .is_some_and(|id| !app.resolver.catalog.allows(id))
                {
                    bail!("feature is disabled; choose a current action");
                }
            }
            if !candidate.presentation.availability.is_executable() {
                bail!(
                    "{}",
                    candidate
                        .presentation
                        .availability
                        .reason
                        .as_deref()
                        .unwrap_or("action is not available")
                );
            }
            (
                candidate,
                session.identity.source_app.clone(),
                session.identity.frontmost.clone(),
                session.menu.generation,
                session
                    .identity
                    .frontmost
                    .as_ref()
                    .map(|app| app.bundle_id.clone()),
            )
        };
        let platform = app.platform.clone();
        let registry = app.resolver.base_registry();
        let executions = app.executions.clone();
        let guarded_target = candidate.target.execution_token();
        let records_usage = candidate.target.records_usage();
        let web_plugins = app.web_plugins.clone();
        let native_plugins = app.native_plugins.clone();
        let record_id = crate::core::action::identity::BusinessActionId::new(
            candidate
                .presentation
                .command_id
                .clone()
                .or_else(|| {
                    candidate
                        .presentation
                        .bundle_id
                        .as_ref()
                        .map(|bundle| crate::core::ranking::usage::application_usage_id(bundle))
                })
                .context("candidate has no executable identity")?,
        );
        let context_type = candidate
            .context()
            .map(|context| context.type_id.clone())
            .unwrap_or_else(|| crate::core::ranking::usage::APPLICATION_CONTEXT_TYPE.to_owned());
        tracing::info!(
            session_id,
            revision,
            candidate_id,
            command_id = record_id.as_str(),
            "action_execution_started"
        );
        Ok(Self {
            resolver: app.resolver.clone(),
            candidate,
            source_app,
            captured_app,
            menu_generation,
            source_bundle,
            validity,
            file_policy,
            file_generation,
            platform,
            registry,
            executions,
            web_plugins,
            native_plugins,
            record_id,
            context_type,
            guarded_target,
            records_usage,
        })
    }

    fn is_current(&self) -> bool {
        self.validity.is_current(&self.resolver)
    }
}
