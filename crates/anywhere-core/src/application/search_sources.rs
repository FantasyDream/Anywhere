//! Independent generic source orchestration. Domain workspaces adapt their own queries.
use super::{session_runtime::Resolver, Application};
use crate::core::search::candidate_source::AsyncCandidateSource as _;
use crate::core::search::candidate_source::{AsyncCandidateBatch, AsyncSearchRequest, BatchUpdate};
use anywhere_protocol::*;
use std::{collections::HashSet, sync::Arc};
impl Application {
    pub(super) fn spawn_search_sources(
        &self,
        session_id: SessionId,
        revision: Revision,
        input: &str,
        scope: Option<&str>,
        mode: InputMode,
    ) {
        if scope.is_some() || mode == InputMode::Content {
            return;
        }
        let Ok(asynchronous) = self.resolver.catalog.asynchronous_sources() else {
            tracing::error!("asynchronous_sources_lock_poisoned");
            return;
        };
        let mut sources: Vec<_> = asynchronous
            .into_iter()
            .filter(|s| s.accepts_mode(mode) && s.accepts(input))
            .collect();
        // Product workspace dispatch lives at the Application boundary, never in
        // the generic runner, request or publication protocol.
        if mode == InputMode::FileSearch {
            // Main sessions retain registered test and extension sources. Only an
            // explicitly isolated tool window swaps in its own active scan store.
            if self.isolated_file_search {
                for source in &mut sources {
                    if source.id() == self.file_search_source.id() {
                        *source = self.file_search_source.clone();
                    }
                }
            }
            self.spawn_file_search_sources(session_id, revision, input, sources);
            return;
        }
        mark_sources_loading(
            &self.resolver,
            session_id,
            revision,
            &sources
                .iter()
                .map(|s| SearchSourcePresentation {
                    id: s.id().into(),
                    state: SearchSourceState::Loading,
                })
                .collect::<Vec<_>>(),
        );
        for source in sources {
            let id = source.id();
            let resolver = self.resolver.clone();
            let valid: Arc<dyn Fn() -> bool + Send + Sync> = if id == "home-files" {
                let policy = self.file_search_policy.clone();
                let guard = policy.read().ok();
                let Some((generation, active)) =
                    guard.map(|p| (p.generation, p.enabled && p.home_files))
                else {
                    continue;
                };
                if !active {
                    continue;
                }
                Arc::new(move || {
                    policy
                        .read()
                        .is_ok_and(|p| p.generation == generation && p.enabled && p.home_files)
                })
            } else {
                Arc::new(|| true)
            };
            super::source_runtime::spawn_source(
                source,
                AsyncSearchRequest {
                    text: input.into(),
                    options: None,
                },
                self.resolver.execution(session_id, revision),
                self.resolver.source_workers.clone(),
                valid,
                Arc::new(move |batch| {
                    commit_plain_batch(&resolver, session_id, revision, id, batch)
                }),
            );
        }
    }
}
pub(super) fn mark_sources_loading(
    resolver: &Resolver,
    session_id: SessionId,
    revision: Revision,
    states: &[SearchSourcePresentation],
) {
    let Ok(mut session) = resolver.session.access() else {
        return;
    };
    if !resolver.is_current(session_id, revision) {
        return;
    }
    session.resolution.search_sources = states.to_vec();
    session.note_snapshot_inputs();
}
fn commit_plain_batch(
    resolver: &Resolver,
    session_id: SessionId,
    revision: Revision,
    id: &str,
    batch: AsyncCandidateBatch,
) {
    let committed = {
        let Ok(mut session) = resolver.session.access() else {
            return;
        };
        if !resolver.is_current(session_id, revision)
            || session.state.session_id != session_id
            || session.state.revision != revision
        {
            return;
        }
        let rows = session
            .resolution
            .source_candidates
            .entry(id.into())
            .or_default();
        match batch.update {
            BatchUpdate::Replace => {
                *rows = batch
                    .candidates
                    .into_iter()
                    .take(policy::MAX_SEARCH_SOURCE_ROWS as usize)
                    .collect()
            }
            BatchUpdate::Append => {
                let mut ids: HashSet<_> = rows.iter().map(|c| c.presentation.id.clone()).collect();
                for c in batch.candidates {
                    if rows.len() >= policy::MAX_SEARCH_SOURCE_ROWS as usize {
                        break;
                    }
                    if ids.insert(c.presentation.id.clone()) {
                        rows.push(c);
                    }
                }
            }
        }
        session.resolution.search_candidates = std::sync::Arc::new(
            session
                .resolution
                .source_candidates
                .values()
                .flatten()
                .cloned()
                .collect(),
        );
        if let Some(s) = session
            .resolution
            .search_sources
            .iter_mut()
            .find(|s| s.id == id)
        {
            s.state = batch.state;
        }
        session.note_snapshot_inputs();
        session.resolution.committed_revision == Some(revision)
    };
    if committed {
        resolver.recompute_current(session_id);
    }
}
