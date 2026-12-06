//! Independent generic source orchestration. Domain workspaces adapt their own queries.
use crate::application::{session::resolver::Resolver, Application};
use crate::core::search::candidate_source::AsyncCandidateSource as _;
use crate::core::search::candidate_source::{AsyncCandidateBatch, AsyncSearchRequest, BatchUpdate};
use anywhere_protocol::*;
use std::{collections::HashSet, sync::Arc};
impl Application {
    pub(in crate::application) fn spawn_search_sources(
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
        let policy = self.file_search_policy.clone();
        let home_policy = policy
            .snapshot()
            .ok()
            .filter(|policy| policy.enabled && policy.home_files)
            .map(|snapshot| (policy, snapshot.generation));
        sources.retain(|source| source.id() != "home-files" || home_policy.is_some());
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
            let home_policy = (id == "home-files").then(|| home_policy.clone()).flatten();
            let valid_policy = home_policy.clone();
            crate::application::session::source_runtime::spawn_source(
                source,
                AsyncSearchRequest {
                    text: input.into(),
                    options: None,
                },
                self.resolver.execution(session_id, revision),
                self.resolver.source_workers.clone(),
                Arc::new(move || {
                    valid_policy
                        .as_ref()
                        .is_none_or(|(policy, generation)| policy.is_current(*generation))
                }),
                Arc::new(move |batch| {
                    let commit = || commit_plain_batch(&resolver, session_id, revision, id, batch);
                    let committed = match &home_policy {
                        Some((policy, generation)) => policy
                            .with_current(*generation, |_| commit())
                            .ok()
                            .flatten()
                            .unwrap_or(false),
                        None => commit(),
                    };
                    if committed {
                        resolver.recompute_current(session_id);
                    }
                }),
            );
        }
    }
}
pub(in crate::application) fn mark_sources_loading(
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
) -> bool {
    let Ok(mut session) = resolver.session.access() else {
        return false;
    };
    if !resolver.is_current(session_id, revision)
        || session.state.session_id != session_id
        || session.state.revision != revision
    {
        return false;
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
}
