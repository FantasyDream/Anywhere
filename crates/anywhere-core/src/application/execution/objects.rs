//! Resolve operations only for the object the user opened, not every loaded row.
use crate::application::Application;
#[cfg(test)]
use crate::core::ranking::score::UsageStats;
use crate::{
    core::{
        action::descriptor::ActionRegistry,
        ranking::usage::{lookup_usage, UsageSnapshot},
        search::{candidate::Candidate, engine::ActionSearch},
        session::facts::SessionFacts,
    },
    features::filesystem::search,
};
use anyhow::{bail, Context, Result};
use anywhere_protocol::*;
use std::sync::{atomic::Ordering, Arc};

/// Issued at selection time, before workers can reorder two user requests.
pub struct ObjectActionSelection {
    pub(in crate::application) session_id: SessionId,
    pub(in crate::application) revision: Revision,
    order: u64,
}

pub(in crate::application) struct ObjectActionTicket {
    pub session_id: SessionId,
    pub revision: Revision,
    pub registry: Arc<ActionRegistry>,
    pub facts: SessionFacts,
    pub usage: Arc<UsageSnapshot>,
    validity: crate::application::execution::request::ExecutionValidity,
    pub inputs: u64,
    pub generation: Arc<std::sync::atomic::AtomicU64>,
    pub expected: u64,
}
struct ObjectActionRequest {
    ticket: ObjectActionTicket,
    file: Candidate,
    file_policy: Option<search::FileSearchPolicy>,
}

pub(in crate::application) fn resolve_offers(
    registry: &ActionRegistry,
    facts: &SessionFacts,
    usage: &UsageSnapshot,
    resolve: impl FnOnce(&ActionSearch<'_>) -> Vec<Candidate>,
) -> Vec<Candidate> {
    let usage_of = |command: &str, kind: &str| lookup_usage(usage, command, kind);
    let engine = ActionSearch::new(
        registry,
        &usage_of,
        facts,
        crate::application::session::resolver::now(),
        crate::features::context_semantic,
    );
    resolve(&engine)
}

impl Application {
    pub fn select_action_object(
        &self,
        session_id: SessionId,
        revision: Revision,
    ) -> ObjectActionSelection {
        ObjectActionSelection {
            session_id,
            revision,
            order: self.object_selection_order.fetch_add(1, Ordering::Relaxed) + 1,
        }
    }

    pub(in crate::application) fn object_action_ticket_locked(
        &self,
        session: &mut crate::application::session::model::LauncherSession,
        selection: ObjectActionSelection,
    ) -> Result<ObjectActionTicket> {
        let ObjectActionSelection {
            session_id,
            revision,
            order,
        } = selection;
        anyhow::ensure!(
            !session.is_suspended()
                && self.resolver.is_current(session_id, revision)
                && session.execution.revision == Some(revision)
                && order > session.resolution.last_object_selection,
            "object actions expired"
        );
        session.resolution.last_object_selection = order;
        let generation = session.resolution.object_action_epoch.clone();
        let expected = generation.fetch_add(1, Ordering::AcqRel) + 1;
        Ok(ObjectActionTicket {
            session_id,
            revision,
            registry: session.actions.clone(),
            facts: session.facts(),
            usage: session.usage.clone(),
            validity: crate::application::execution::request::ExecutionValidity::capture(
                &self.resolver,
                session_id,
                revision,
            ),
            inputs: session.resolution.inputs_epoch,
            generation,
            expected,
        })
    }

    pub(in crate::application) fn publish_object_actions(
        &self,
        ticket: &ObjectActionTicket,
        actions: Vec<Candidate>,
    ) -> Result<Arc<LauncherState>> {
        self.commit_object_actions(ticket, actions)?;
        self.object_actions_state(ticket)
    }

    fn commit_object_actions(
        &self,
        ticket: &ObjectActionTicket,
        actions: Vec<Candidate>,
    ) -> Result<()> {
        let mut session = self.session()?;
        anyhow::ensure!(
            !session.is_suspended()
                && ticket.validity.is_current(&self.resolver)
                && session.resolution.inputs_epoch == ticket.inputs
                && ticket.generation.load(Ordering::Acquire) == ticket.expected,
            "object actions expired"
        );
        session.resolution.object_actions = Arc::new(actions);
        session.note_snapshot_inputs();
        Ok(())
    }

    fn object_actions_state(&self, ticket: &ObjectActionTicket) -> Result<Arc<LauncherState>> {
        let state = self
            .resolver
            .recompute_current(ticket.session_id)
            .context("object actions expired")?;
        anyhow::ensure!(state.revision == ticket.revision, "object actions expired");
        Ok(state)
    }

    pub fn file_actions(
        &self,
        session_id: SessionId,
        revision: Revision,
        candidate_id: CandidateId,
    ) -> Result<Vec<CandidatePresentation>> {
        let selection = self.select_action_object(session_id, revision);
        let state = self.file_actions_snapshot(selection, candidate_id)?;
        Ok((*state.result_actions).clone())
    }

    /// The native view consumes the exact snapshot validated for the selected
    /// object, even if another query publishes before the reply is delivered.
    pub fn file_actions_snapshot(
        &self,
        selection: ObjectActionSelection,
        candidate_id: CandidateId,
    ) -> Result<Arc<LauncherState>> {
        let request = self.prepare_object_actions(selection, candidate_id)?;
        self.resolve_object_actions(request)
    }

    fn prepare_object_actions(
        &self,
        selection: ObjectActionSelection,
        candidate_id: CandidateId,
    ) -> Result<ObjectActionRequest> {
        let file_policy = self.file_search_policy.snapshot();
        let mut session = self.session()?;
        let ticket = self.object_action_ticket_locked(&mut session, selection)?;
        let file = session
            .execution_candidate(candidate_id.as_str())
            .context("file expired")?
            .clone();
        if !file.presentation.primary_action || file.context().is_none() {
            bail!("choose an object result");
        }
        let file_policy = search::is_search_target(&file)
            .then_some(file_policy)
            .transpose()?;
        Ok(ObjectActionRequest {
            ticket,
            file,
            file_policy,
        })
    }

    fn resolve_object_actions(&self, request: ObjectActionRequest) -> Result<Arc<LauncherState>> {
        let ObjectActionRequest {
            ticket,
            mut file,
            file_policy,
        } = request;
        if let Some(policy) = file_policy.as_ref() {
            if let crate::core::search::candidate::CandidateTarget::Action {
                ref mut context, ..
            } = file.target
            {
                let mut enriched = (**context).clone();
                enriched.selected_file = search::authorize_single_file(&enriched, policy);
                *context = Arc::new(enriched);
            }
        }
        let object_context = file.context().expect("validated object context");
        let (expanded, _) = ticket
            .registry
            .for_contexts(std::slice::from_ref(object_context));
        let mut actions = resolve_offers(&expanded, &ticket.facts, &ticket.usage, |engine| {
            if file.presentation.kind == CandidateKind::File {
                search::result_actions(std::slice::from_ref(&file), engine)
            } else {
                engine
                    .search(
                        &crate::core::search::query::Query::parse(""),
                        std::slice::from_ref(object_context),
                        &[],
                    )
                    .candidates
            }
        });
        // Opening an object's actions preserves its default operation first.
        // Other operations retain the shared ranking, including Usage. A new
        // object's default must not become Forget merely due to an ID tie.
        actions
            .sort_by_key(|action| action.presentation.command_id != file.presentation.command_id);
        if let Some(policy) = file_policy.as_ref() {
            self.file_search_policy
                .with_current(policy.generation, |_| {
                    self.commit_object_actions(&ticket, actions)
                })?
                .context("file search settings changed; search again")??
        } else {
            self.commit_object_actions(&ticket, actions)?;
        }
        let state = self.object_actions_state(&ticket)?;
        anyhow::ensure!(
            file_policy
                .as_ref()
                .is_none_or(|policy| self.file_search_policy.is_current(policy.generation)),
            "file search settings changed; search again"
        );
        if state.revision != ticket.revision
            || state
                .result_actions
                .iter()
                .any(|a| a.execution_context_id != file.presentation.execution_context_id)
        {
            bail!("object actions changed");
        }
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::{builtin_registry, source_catalog_tests::QuietPlatform},
        core::{
            context::{ContextValue, ResolvedContext},
            ranking::usage::MemoryUsage,
            search::query::Query,
        },
    };

    fn directory_actions() -> (Application, [Candidate; 2]) {
        let registry = builtin_registry();
        let facts = SessionFacts::default();
        let usage = |_: &str, _: &str| UsageStats::default();
        let engine = ActionSearch::new(
            &registry,
            &usage,
            &facts,
            0,
            crate::features::context_semantic,
        );
        let contexts = ["/fixtures/alpha", "/fixtures/beta"].map(|path| {
            ResolvedContext::new(
                DIRECTORY,
                ContextValue::Directory(path.into()),
                ContextSource::UserInput,
                "test",
            )
        });
        let objects = contexts.clone().map(|context| {
            engine
                .search(&Query::parse(""), &[context], &[])
                .candidates
                .into_iter()
                .find(|candidate| {
                    candidate.presentation.command_id.as_deref() == Some("core.directory.open")
                })
                .unwrap()
        });
        let app = Application::new(
            Arc::new(QuietPlatform),
            registry,
            Box::<MemoryUsage>::default(),
            vec![],
        );
        app.resolver.mark_current(1, 0);
        {
            let mut session = app.session().unwrap();
            session.state_mut().session_id = 1;
            session.actions = app.resolver.base_registry();
            session.execution.revision = Some(0);
            session.resolution.committed_revision = Some(0);
            session.resolution.committed_contexts = contexts.to_vec();
            for object in &objects {
                session
                    .execution
                    .candidates
                    .insert(object.presentation.id.clone().into(), object.clone());
            }
        }
        (app, objects)
    }

    #[test]
    fn latest_object_request_wins_before_either_result_is_published() {
        let (app, objects) = directory_actions();
        let queued_first = app.select_action_object(1, 0);
        let old = app
            .prepare_object_actions(
                app.select_action_object(1, 0),
                objects[0].presentation.id.clone(),
            )
            .unwrap();
        let current = app
            .prepare_object_actions(
                app.select_action_object(1, 0),
                objects[1].presentation.id.clone(),
            )
            .unwrap();
        // The worker for the earliest selection starts last.
        assert!(app
            .prepare_object_actions(queued_first, objects[0].presentation.id.clone())
            .is_err());
        // Hold the newer resolution open while the old one reaches publication.
        // The old request must not change inputs_epoch and invalidate the new one.
        assert!(app.resolve_object_actions(old).is_err());
        let resolved = app.resolve_object_actions(current).unwrap();
        let later = app.resolver.recompute_current(1).unwrap();
        assert!(later.snapshot_seq > resolved.snapshot_seq);
        assert!(Arc::ptr_eq(&resolved.result_actions, &later.result_actions));
        let actions = &resolved.result_actions;
        assert!(!actions.is_empty());
        assert!(actions
            .iter()
            .all(|action| action.execution_context_id
                == objects[1].presentation.execution_context_id));
    }

    #[test]
    fn policy_change_between_prepare_and_resolve_rejects_stale_file_actions() {
        let root_a = tempfile::tempdir().unwrap();
        let root_b = tempfile::tempdir().unwrap();
        let file = root_a.path().canonicalize().unwrap().join("sample.txt");
        std::fs::write(&file, "sample").unwrap();

        let registry = builtin_registry();
        let facts = SessionFacts::default();
        let usage = |_: &str, _: &str| UsageStats::default();
        let engine = ActionSearch::new(
            &registry,
            &usage,
            &facts,
            0,
            crate::features::context_semantic,
        );
        let context = ResolvedContext::new(
            FILE,
            ContextValue::File(file),
            ContextSource::UserInput,
            "file-search",
        );
        let candidate = engine
            .search(&Query::parse(""), &[context], &[])
            .candidates
            .into_iter()
            .find(|c| c.presentation.command_id.as_deref() == Some("core.file.open"))
            .unwrap();

        let app = Application::new(
            Arc::new(QuietPlatform),
            registry,
            Box::<MemoryUsage>::default(),
            vec![],
        );
        app.configure_file_search(
            true,
            anywhere_platform::FileSearchOptions {
                roots: vec![root_a.path().canonicalize().unwrap()],
                restrict_to_roots: true,
                ..Default::default()
            },
        )
        .unwrap();
        app.resolver.mark_current(1, 0);
        {
            let mut session = app.session().unwrap();
            session.state_mut().session_id = 1;
            session.actions = app.resolver.base_registry();
            session.execution.revision = Some(0);
            session.resolution.committed_revision = Some(0);
            session
                .execution
                .candidates
                .insert(candidate.presentation.id.clone().into(), candidate.clone());
        }
        let prepared = app
            .prepare_object_actions(
                app.select_action_object(1, 0),
                candidate.presentation.id.clone(),
            )
            .unwrap();
        app.configure_file_search(
            true,
            anywhere_platform::FileSearchOptions {
                roots: vec![root_b.path().canonicalize().unwrap()],
                restrict_to_roots: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(app.resolve_object_actions(prepared).is_err());
    }

    #[test]
    fn object_actions_reject_stale_selection_and_revalidate_on_catalog_or_fact_changes() {
        let (app, objects) = directory_actions();
        let first = app
            .file_actions_snapshot(
                app.select_action_object(1, 0),
                objects[0].presentation.id.clone(),
            )
            .unwrap();
        let first_action_id = first.result_actions[0].id.clone();
        assert!(!first_action_id.contains(":catalog:"));

        // Replacing object_actions with the second object makes the first object's selection stale.
        let second = app
            .file_actions_snapshot(
                app.select_action_object(1, 0),
                objects[1].presentation.id.clone(),
            )
            .unwrap();
        assert!(second
            .result_actions
            .iter()
            .all(|action| action.id != first_action_id));
        assert!(
            crate::application::execution::request::ExecutionRequest::prepare(
                &app,
                1,
                0,
                first_action_id,
            )
            .is_err()
        );

        // Reloading the catalog stamps candidate IDs on revalidation and blocks old IDs.
        let old_action_id = second.result_actions[0].id.clone();
        let updated_registry = builtin_registry();
        app.resolver.catalog.replace_registry(updated_registry);
        let bumped = app.resolver.recompute_current(1).unwrap();
        assert!(bumped
            .result_actions
            .iter()
            .all(|action| action.id.contains(":catalog:2")));
        assert!(
            crate::application::execution::request::ExecutionRequest::prepare(
                &app,
                1,
                0,
                old_action_id,
            )
            .is_err()
        );

        // Removing the underlying action revokes it cleanly on revalidation.
        {
            let mut session = app.session().unwrap();
            session.actions = Arc::new(ActionRegistry::default());
        }
        app.resolver
            .catalog
            .replace_registry(ActionRegistry::default());
        let revoked = app.resolver.recompute_current(1).unwrap();
        assert!(revoked.result_actions.is_empty());
    }
}
