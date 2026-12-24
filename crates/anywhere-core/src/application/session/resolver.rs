//! Resolution engine: context stepping, budget control, snapshot publication.
//!
//! Deliberately separate from the [`Application`](crate::application::launcher_service::Application)
//! facade so a background completion task can own a clone and publish late context
//! without borrowing the facade.
use crate::application::{
    catalog::applications::ApplicationIndex, catalog::features::FeatureCatalog,
    session::model::LauncherSession,
};
use crate::{
    core::action::descriptor::ActionRegistry,
    core::context::engine::{stamp, ContextGraph, ContextGraphRun, GraphStep},
    core::context::provider::ContextProvider,
    core::context::{ExecutionContext, ResolvedContext},
    core::ranking::usage::UsageRepository,
    features::filesystem::provider::DirectoryMemo,
};
use anyhow::{anyhow, Result};
use anywhere_protocol::*;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::watch;
mod publication;

/// Cloneable engine shared by the facade and its background completion tasks.
#[derive(Clone)]
pub struct Resolver {
    pub(in crate::application) catalog: Arc<FeatureCatalog>,
    pub(in crate::application) source_workers: Arc<tokio::sync::Semaphore>,
    pub(in crate::application) session:
        Arc<crate::application::session::coordinator::SessionCoordinator>,
    pub(in crate::application) current: Arc<AtomicU64>,
    pub(in crate::application) latest_tx: watch::Sender<Option<Arc<LauncherState>>>,
    pub(in crate::application) application_index: Arc<ApplicationIndex>,
    pub(in crate::application) shortcut_catalog:
        Arc<Mutex<Vec<crate::application::catalog::shortcuts::ShortcutAction>>>,
    pub(in crate::application) history: Arc<Mutex<Box<dyn UsageRepository>>>,
    directory: Arc<Mutex<Option<Arc<DirectoryMemo>>>>,
    offer_cache: Arc<Mutex<Option<crate::application::session::snapshot::cache::OfferCache>>>,
}

pub struct Resolution {
    pub contexts: Vec<ResolvedContext>,
    pub diagnostics: Vec<String>,
    /// False when the caller's budget cut the pass short.
    pub complete: bool,
    pub run: ContextGraphRun,
}

impl Resolver {
    pub fn new(registry: ActionRegistry, history: Box<dyn UsageRepository>) -> Self {
        let (latest_tx, _) = watch::channel(None);
        Self {
            catalog: Arc::new(FeatureCatalog::new(registry)),
            source_workers: Arc::new(tokio::sync::Semaphore::new(
                anywhere_protocol::policy::MAX_CONCURRENT_SEARCH_SOURCES as usize,
            )),
            session: Arc::new(
                crate::application::session::coordinator::SessionCoordinator::default(),
            ),
            current: Arc::new(AtomicU64::new(0)),
            latest_tx,
            application_index: Arc::new(ApplicationIndex::default()),
            shortcut_catalog: Arc::new(Mutex::new(Vec::new())),
            history: Arc::new(Mutex::new(history)),
            directory: Arc::new(Mutex::new(None)),
            offer_cache: Arc::new(Mutex::new(None)),
        }
    }

    /// Tool windows share definitions, usage and the application index. A window's
    /// cursor, execution cancellation and latest snapshot belong to that window.
    pub(in crate::application) fn tool_window(&self) -> Self {
        Self {
            session: Default::default(),
            current: Default::default(),
            latest_tx: watch::channel(None).0,
            directory: Default::default(),
            offer_cache: Default::default(),
            shortcut_catalog: Default::default(),
            ..self.clone()
        }
    }

    pub fn base_registry(&self) -> Arc<ActionRegistry> {
        self.catalog.registry()
    }

    pub(in crate::application) fn set_directory(&self, directory: Option<Arc<DirectoryMemo>>) {
        *crate::core::sync::lock_cache(&self.directory, "directory_memo") = directory;
    }

    pub(in crate::application) fn directory_capture_state(
        &self,
    ) -> Option<Option<anywhere_protocol::ContextCaptureStatus>> {
        let directory = crate::core::sync::lock_cache(&self.directory, "directory_memo").clone()?;
        Some(directory.capture_status())
    }

    pub(in crate::application) fn clear_directory(&self) {
        self.set_directory(None);
        *crate::core::sync::lock_cache(&self.offer_cache, "offer_cache") = None;
    }

    pub(in crate::application) fn mark_current(&self, session_id: SessionId, revision: Revision) {
        self.current
            .store(stamp(session_id, revision), Ordering::Release);
    }

    pub(in crate::application) fn reset_session(&self, session_id: SessionId) {
        self.clear_directory();
        self.mark_current(session_id, 0);
        self.latest_tx.send_replace(None);
    }

    pub(in crate::application) fn abandon_session(&self) {
        self.current.store(0, Ordering::Release);
        self.clear_directory();
        self.latest_tx.send_replace(None);
    }

    pub(in crate::application) fn is_abandoned(&self) -> bool {
        self.current.load(Ordering::Acquire) == 0
    }

    pub(in crate::application) fn record_usage(
        &self,
        action: &str,
        context: &str,
        source_app: &str,
    ) -> Result<()> {
        self.history
            .lock()
            .map_err(|_| anyhow!("history lock poisoned"))?
            .record(action, context, source_app, now())
    }

    pub fn register_provider(&mut self, provider: Arc<dyn ContextProvider>) -> Result<()> {
        self.catalog.register_provider(provider)
    }

    pub fn execution(&self, session_id: SessionId, revision: Revision) -> ExecutionContext {
        ExecutionContext {
            session_id,
            revision,
            current: self.current.clone(),
            guard: Some(self.catalog.request_guard()),
        }
    }

    pub fn is_current(&self, session_id: SessionId, revision: Revision) -> bool {
        self.current.load(Ordering::Acquire) == stamp(session_id, revision)
    }

    pub fn is_session_active(&self, session_id: SessionId) -> bool {
        let current = self.current.load(Ordering::Acquire);
        current != 0 && (current >> 32) == u64::from(session_id)
    }

    /// Revision currently published for the live session, if any.
    pub fn committed_revision(&self) -> Option<Revision> {
        self.session.access().ok()?.resolution.committed_revision
    }

    /// Rebuild the published snapshot for the revision that is already committed.
    ///
    /// Used when a source the matcher reads — the application index — arrives after the
    /// first snapshot was built. The contexts are the ones that revision already
    /// published; matching them again publishes a new `snapshot_seq`, which is what the
    /// host's late-update path observes. Returns the new snapshot, or `None` when no
    /// revision is committed or it is no longer current.
    pub fn recompute_current(&self, session_id: SessionId) -> Option<Arc<LauncherState>> {
        let (revision, contexts, complete) = {
            let session = self.session.access().ok()?;
            if session.state.session_id != session_id {
                return None;
            }
            let revision = session.resolution.committed_revision?;
            if !self.is_current(session_id, revision) {
                return None;
            }
            (
                revision,
                session.resolution.committed_contexts.clone(),
                session.state.context_complete,
            )
        };
        self.commit(
            session_id,
            revision,
            contexts,
            Vec::new(),
            complete,
            Instant::now(),
        )
        .ok()
        .flatten()
    }

    /// Providers for one revision: stateless built-ins plus the directory memo.
    fn providers_for(&self, _session_id: SessionId) -> Vec<Arc<dyn ContextProvider>> {
        let directory = crate::core::sync::lock_cache(&self.directory, "directory_memo").clone();
        let Ok(providers) = self.catalog.providers() else {
            tracing::error!("providers_lock_poisoned_in_session_providers");
            return Vec::new();
        };
        crate::application::catalog::composition::session_providers(providers.clone(), directory)
    }

    pub fn build_run(
        &self,
        execution: &ExecutionContext,
        seeds: Vec<ResolvedContext>,
    ) -> ContextGraphRun {
        ContextGraph::start(seeds, execution)
    }

    /// Resolve with no time limit: the late pass after a first snapshot.
    pub async fn resolve_until(
        &self,
        session_id: SessionId,
        run: ContextGraphRun,
        started: Instant,
    ) -> Option<Resolution> {
        self.resolve_inner(session_id, run, None, None, started)
            .await
    }

    /// Resolve the first snapshot under a caller-controlled budget.
    ///
    /// When the budget expires while a provider is still in flight, the wait is
    /// extended by `grace`. The graph is sequential, so at most one provider is
    /// ever pending, and a budget that lands mid-call would otherwise publish a
    /// half-finished list: the real machine committed a 3-action snapshot 0ms
    /// before the Git provider ran and would have added 3 more.
    pub async fn resolve_until_with_grace(
        &self,
        session_id: SessionId,
        run: ContextGraphRun,
        budget: Duration,
        grace: Duration,
        started: Instant,
    ) -> Option<Resolution> {
        self.resolve_inner(session_id, run, Some(budget), Some(grace), started)
            .await
    }

    async fn resolve_inner(
        &self,
        session_id: SessionId,
        mut run: ContextGraphRun,
        budget: Option<Duration>,
        grace: Option<Duration>,
        started: Instant,
    ) -> Option<Resolution> {
        let budget_deadline = budget.map(|budget| started + budget);
        let grace_deadline =
            budget_deadline.and_then(|deadline| grace.map(|grace| deadline + grace));
        let revision = run.execution.revision;
        loop {
            if !self.is_current(session_id, revision) {
                tracing::info!(
                    session_id,
                    revision,
                    duration_us = started.elapsed().as_micros() as u64,
                    "context_resolution_abandoned"
                );
                return None;
            }
            let providers = self.providers_for(session_id);
            match run.step(&providers) {
                GraphStep::Done {
                    contexts,
                    diagnostics,
                } => {
                    tracing::info!(
                        session_id,
                        revision,
                        duration_us = started.elapsed().as_micros() as u64,
                        complete = true,
                        "context_resolution_total"
                    );
                    return Some(Resolution {
                        contexts,
                        diagnostics,
                        complete: true,
                        run,
                    });
                }
                GraphStep::Pending => {
                    // Wait on the detached call the run already started: a cut leaves it
                    // running, and the late pass collects this same result.
                    let Some(outcome) = run
                        .await_pending(budget_deadline, grace_deadline, started)
                        .await
                    else {
                        return Some(self.cut_short(session_id, revision, run, started));
                    };
                    run.settle(outcome);
                }
            }
        }
    }

    fn cut_short(
        &self,
        session_id: SessionId,
        revision: Revision,
        run: ContextGraphRun,
        started: Instant,
    ) -> Resolution {
        tracing::info!(
            session_id,
            revision,
            duration_us = started.elapsed().as_micros() as u64,
            contexts = run.contexts().len(),
            complete = false,
            "context_resolution_total"
        );
        // The run travels with the result, including the provider call that was still in
        // flight: the late pass resumes exactly this graph, so that call is polled to
        // completion instead of being discarded and made a second time.
        let contexts = run.contexts().to_vec();
        let diagnostics = run.diagnostics().to_vec();
        Resolution {
            contexts,
            diagnostics,
            complete: false,
            run,
        }
    }

    /// Seed contexts for a session/revision.
    ///
    /// Returns `None` when the session is gone or no longer the current one.
    pub fn seeds_for(&self, session_id: SessionId, input: &str) -> Option<Vec<ResolvedContext>> {
        let session = self.session.access().ok()?;
        if session.state.session_id != session_id {
            return None;
        }
        Some(seeds_from(&session, input))
    }

    /// Publish a snapshot. `None` means this session/revision is no longer current,
    /// which is how stale results are discarded instead of reaching the host.
    pub fn commit(
        &self,
        session_id: SessionId,
        revision: Revision,
        contexts: Vec<ResolvedContext>,
        diagnostics: Vec<String>,
        resolve_complete: bool,
        started: Instant,
    ) -> Result<Option<Arc<LauncherState>>> {
        let mut contexts = contexts;
        let mut resolve_complete = resolve_complete;
        loop {
            // Take only immutable inputs while holding the session lock. Search and
            // sorting can be slow; new input and cancellation must remain able to run.
            let (
                input,
                input_mode,
                selected_scope,
                facts,
                usage,
                app_usage,
                expected_sequence,
                actions,
                prior_diagnostics,
                inputs_epoch,
                action_catalog_version,
                search_candidates,
                object_actions,
                feature_policy,
            ) = {
                let session = self
                    .session
                    .access()
                    .map_err(|_| anyhow!("session lock poisoned"))?;
                if session.state.session_id != session_id
                    || session.state.revision != revision
                    || !self.is_current(session_id, revision)
                {
                    return Ok(None);
                }
                if session.input_mode == InputMode::Environment {
                    contexts.retain(|context| {
                        !matches!(
                            context.source,
                            ContextSource::Clipboard | ContextSource::SelectedText
                        )
                    });
                }
                if session.input_mode == InputMode::FileSearch {
                    contexts.clear();
                }
                if matches!(session.input_mode, InputMode::Content | InputMode::Search) {
                    contexts.retain(|context| context.source == ContextSource::UserInput);
                }
                if session.resolution.committed_revision == Some(revision) {
                    contexts = union_contexts(&session.resolution.committed_contexts, contexts);
                    resolve_complete |= session.state.context_complete;
                }
                (
                    session.state.input.clone(),
                    session.input_mode,
                    session.state.selected_scope.clone(),
                    session.facts(),
                    session.usage.clone(),
                    session.app_usage.clone(),
                    session.resolution.snapshot_seq,
                    session.actions.clone(),
                    session.state.diagnostics.clone(),
                    session.resolution.inputs_epoch,
                    self.catalog.version(),
                    session.resolution.search_candidates.clone(),
                    session.resolution.object_actions.clone(),
                    self.catalog.policy(),
                )
            };
            let index = self.application_index.snapshot()?;
            let sources = self.catalog.synchronous_sources()?;
            let still_current = || self.is_current(session_id, revision);
            let Some(prepared) = crate::application::session::snapshot::prepare(
                crate::application::session::snapshot::SnapshotInput {
                    action_catalog_version,
                    input: &input,
                    input_mode,
                    selected_scope: selected_scope.as_deref(),
                    facts: &facts,
                    usage: &usage,
                    app_usage: &app_usage,
                    actions: &actions,
                    contexts: &contexts,
                    incoming_diagnostics: &diagnostics,
                    prior_diagnostics: &prior_diagnostics,
                    catalog: &index.catalog,
                    sources: &sources,
                    search_candidates: &search_candidates,
                    object_actions: &object_actions,
                    now: now(),
                    should_continue: Some(&still_current),
                },
                &self.offer_cache,
            ) else {
                return Ok(None);
            };

            let mut session = self
                .session
                .access()
                .map_err(|_| anyhow!("session lock poisoned"))?;
            if session.state.session_id != session_id
                || session.state.revision != revision
                || !self.is_current(session_id, revision)
                || !self.catalog.is_policy_current(&feature_policy)
            {
                return Ok(None);
            }
            if session.resolution.snapshot_seq != expected_sequence
                || session.resolution.inputs_epoch != inputs_epoch
                || self.catalog.version() != action_catalog_version
                || !Arc::ptr_eq(&session.actions, &actions)
            {
                continue;
            }
            if !self.application_index.is_current(&index)? {
                continue;
            }
            let state = self.publish_prepared(
                &mut session,
                prepared,
                publication::SnapshotCommit {
                    session_id,
                    revision,
                    contexts,
                    facts,
                    selected_scope,
                    resolve_complete,
                    action_catalog_version,
                    started,
                },
            )?;
            return Ok(Some(state));
        }
    }
}

fn union_contexts(
    committed: &[ResolvedContext],
    incoming: Vec<ResolvedContext>,
) -> Vec<ResolvedContext> {
    let mut merged = committed.to_vec();
    let mut incoming_ids = std::collections::HashMap::new();
    for mut context in incoming {
        let existing = merged.iter().find(|held| {
            held.type_id == context.type_id
                && held.value.shared_text() == context.value.shared_text()
                && held.source == context.source
        });
        if let Some(held) = existing {
            incoming_ids.insert(context.id, held.id.clone());
        } else {
            let old_id = std::mem::take(&mut context.id);
            context.id = format!("c{}", merged.len());
            context.source_context_id = context
                .source_context_id
                .and_then(|parent| incoming_ids.get(&parent).cloned());
            incoming_ids.insert(old_id, context.id.clone());
            merged.push(context);
        }
    }
    merged
}

/// Seed contexts for one revision: memoized environment data, the frozen frontmost
/// application, then the raw input text.
///
/// Callers must already hold the session lock.
pub fn seeds_from(session: &LauncherSession, input: &str) -> Vec<ResolvedContext> {
    if session.input_mode == InputMode::FileSearch {
        return Vec::new();
    }
    if matches!(session.input_mode, InputMode::Content | InputMode::Search) {
        return crate::features::text::provider::text_context(input)
            .into_iter()
            .collect();
    }
    let mut seeds = crate::features::session_seeds(
        session.identity.frontmost.as_ref(),
        session.resolution.context_cache.clone(),
        input,
    );
    for capture in &session.identity.captures {
        if session.input_mode == InputMode::Environment
            && matches!(
                capture.source,
                ContextSource::Clipboard | ContextSource::SelectedText
            )
        {
            continue;
        }
        seeds.extend(capture.contexts.iter().cloned());
    }
    seeds
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .min(i64::MAX as u64) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::context::ContextValue;

    fn fixture() -> LauncherSession {
        LauncherSession {
            state: Arc::new(LauncherState {
                session_id: 1,
                ..Default::default()
            }),
            identity: crate::application::session::model::SessionIdentity {
                frontmost: Some(anywhere_platform::ApplicationInfo {
                    bundle_id: "com.apple.finder".into(),
                    name: "Finder".into(),
                    pid: 1,
                    instance_id: None,
                }),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn directory(path: &str, source: ContextSource) -> ResolvedContext {
        ResolvedContext::new(
            DIRECTORY,
            ContextValue::Directory(path.into()),
            source,
            "test",
        )
    }

    /// The cache is what makes a later revision reuse the environment without new OS
    /// work. Only ambient context may enter it: a directory the user typed is an input,
    /// and caching it made every later revision seed from the previous input, so a path
    /// typed once kept contributing its Folder/Git actions and stayed the execution
    /// target after the input had moved on.
    #[test]
    fn only_ambient_context_is_reusable_across_revisions() {
        let mut session = fixture();
        session.resolution.context_cache =
            vec![directory("/env", ContextSource::ApplicationContext)];

        let seeds = seeds_from(&session, "https://example.com");
        assert!(
            seeds.iter().any(|seed| seed.value.text() == "/env"),
            "the ambient directory is reused: {seeds:?}"
        );

        let mut kept = Vec::new();
        crate::features::remember_environment(
            &mut kept,
            &[
                directory("/env", ContextSource::ApplicationContext),
                directory("/typed", ContextSource::UserInput),
                ResolvedContext::new(
                    GIT_REPOSITORY,
                    ContextValue::Repository("/typed".into()),
                    ContextSource::UserInput,
                    "test",
                ),
                ResolvedContext::new(
                    GIT_REPOSITORY,
                    ContextValue::Repository("/env".into()),
                    ContextSource::ApplicationContext,
                    "test",
                ),
            ],
        );
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().all(|c| !c.value.text().contains("/typed")));

        session.resolution.context_cache = kept;
        let seeds = seeds_from(&session, "chrome");
        assert!(
            !seeds
                .iter()
                .any(|seed| seed.value.text().contains("/typed")),
            "input-derived context leaked into the seeds: {seeds:?}"
        );
    }
}
