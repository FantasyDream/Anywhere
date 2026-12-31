//! Debounced async sources enrich only the query and policy that started them.
use crate::application::Application;
use crate::core::search::candidate_source::AsyncCandidateSource;
use anyhow::{bail, Result};
use anywhere_protocol::{
    InputMode, LauncherState, Revision, SearchSourcePresentation, SearchSourceState, SessionId,
};
use std::{path::PathBuf, sync::Arc};

impl Application {
    /// Reconfiguration revokes cached file targets and running search publications.
    pub fn set_file_search(
        &self,
        enabled: bool,
        roots: Vec<PathBuf>,
        names: Vec<String>,
    ) -> Result<()> {
        self.configure_file_search(
            enabled,
            anywhere_platform::FileSearchOptions {
                roots,
                excluded_directory_names: names,
                ..Default::default()
            },
        )
    }

    pub fn configure_file_search(
        &self,
        enabled: bool,
        options: anywhere_platform::FileSearchOptions,
    ) -> Result<()> {
        self.configure_file_search_with_home(enabled, false, options)
    }

    pub fn configure_file_search_with_home(
        &self,
        enabled: bool,
        home_files: bool,
        options: anywhere_platform::FileSearchOptions,
    ) -> Result<()> {
        let anywhere_platform::FileSearchOptions {
            roots,
            excluded_directory_names: names,
            engine,
            include_hidden,
            search_contents,
            restrict_to_roots,
        } = options;
        if enabled && restrict_to_roots && roots.is_empty() {
            bail!("Authorize at least one search directory before enabling file search");
        }
        if roots.len() > anywhere_protocol::policy::MAX_SEARCH_ROOTS as usize
            || names.len() > anywhere_protocol::policy::MAX_SEARCH_EXCLUSIONS as usize
        {
            bail!("Use at most 8 directories and 32 exclusions");
        }
        let mut canonical = Vec::new();
        for root in roots {
            if !root.is_absolute() {
                bail!("Search directories must be absolute paths");
            }
            if root.as_os_str().len() > anywhere_protocol::policy::MAX_SEARCH_PATH_BYTES as usize
                || root.to_string_lossy().chars().any(char::is_control)
            {
                bail!("Search directory is invalid");
            }
            if !canonical.contains(&root) {
                canonical.push(root);
            }
        }
        if names.iter().any(|n| {
            n.trim().is_empty()
                || n.len() > anywhere_protocol::policy::MAX_SEARCH_EXCLUSION_BYTES as usize
                || n.contains(['/', '\\'])
                || n.chars().any(char::is_control)
                || n == "."
                || n == ".."
        }) {
            bail!("Exclusions must be directory names, one per line");
        }
        let mut names = names;
        names.sort();
        names.dedup();
        let options = anywhere_platform::FileSearchOptions {
            roots: canonical,
            excluded_directory_names: names,
            engine,
            include_hidden,
            search_contents,
            restrict_to_roots,
        };
        let Some((id, scan)) =
            self.file_search_policy
                .configure(enabled, home_files, options, || {
                    let mut session = self.session()?;
                    let scan = self.file_search_source.take_cancelled_scan();
                    self.revoke_tool_windows();
                    if !session.resolution.object_actions.is_empty() {
                        session.resolution.object_actions = Arc::default();
                    }
                    for rows in session.resolution.source_candidates.values_mut() {
                        rows.retain(|c| !crate::features::filesystem::search::is_search_target(c));
                    }
                    session.resolution.file_search = None;
                    session.resolution.file_search_seq = None;
                    session.resolution.file_results_frozen = false;
                    session.resolution.displayed_file_paths.clear();
                    session.resolution.file_displayed_seeded_query = None;
                    std::sync::Arc::make_mut(&mut session.resolution.search_candidates)
                        .retain(|c| !crate::features::filesystem::search::is_search_target(c));
                    session
                        .resolution
                        .search_sources
                        .retain(|s| s.id != "files" && s.id != "home-files");
                    session.execution.file_candidate_indices.clear();
                    session.execution.file_candidates = Vec::new();
                    session
                        .execution
                        .candidates
                        .retain(|_, c| !crate::features::filesystem::search::is_search_target(c));
                    session.note_snapshot_inputs();
                    Ok((session.state.session_id, scan))
                })?
        else {
            return Ok(());
        };
        drop(scan);
        self.resolver.recompute_current(id);
        Ok(())
    }

    pub fn freeze_file_results(&self, session_id: SessionId, revision: Revision) -> Result<()> {
        let mut session = self.session()?;
        if !self.resolver.is_current(session_id, revision)
            || session.input_mode != InputMode::FileSearch
        {
            bail!("file search expired");
        }
        session.resolution.file_results_frozen = true;
        Ok(())
    }

    /// Append unseen targets from query-local storage without replacing displayed rows.
    pub async fn load_more_files(
        &self,
        session_id: SessionId,
        revision: Revision,
    ) -> Result<Option<Arc<LauncherState>>> {
        let ticket = self.resolver.execution(session_id, revision);
        // Each request must collect the displayed rows after the previous
        // cursor advance and publication have both completed.
        let permit = self.file_search_source.reserve_page(&ticket).await?;
        let generation = self.file_search_policy.snapshot()?.generation;
        let (query_id, seed) = {
            let mut session = self.session()?;
            if !ticket.is_current() || session.input_mode != InputMode::FileSearch {
                bail!("file search expired");
            }
            let query_id = session
                .resolution
                .file_search
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("file search not ready"))?
                .query_id;
            session.resolution.file_results_frozen = true;
            let need_seed = self.file_search_source.needs_displayed_seed(query_id)
                || session.resolution.file_displayed_seeded_query != Some(query_id);
            let seed = if need_seed {
                if !session.resolution.displayed_file_paths.is_empty() {
                    Some(std::mem::take(&mut session.resolution.displayed_file_paths))
                } else {
                    Some(
                        session
                            .resolution
                            .search_candidates
                            .iter()
                            .filter_map(|candidate| {
                                candidate.context()?.value.path().map(PathBuf::from)
                            })
                            .collect(),
                    )
                }
            } else {
                None
            };
            (query_id, seed)
        };
        let source = self.file_search_source.clone();
        let resolver = self.resolver.clone();
        let policy = self.file_search_policy.clone();
        // The worker owns read and publication together, including when the
        // awaiting caller drops its future after the cursor has advanced.
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let batch = source.read_page_incremental(query_id, seed.as_ref(), &ticket)?;
            if !ticket.is_current() {
                return Ok(None);
            }
            Ok(finish_load_more_files(
                &resolver, &policy, generation, session_id, revision, &ticket, batch,
            ))
        })
        .await?
    }
}

fn finish_load_more_files(
    resolver: &crate::application::session::resolver::Resolver,
    policy: &crate::features::filesystem::search::FileSearchPolicies,
    generation: u64,
    session_id: SessionId,
    revision: Revision,
    ticket: &crate::core::context::ExecutionContext,
    batch: crate::core::search::candidate_source::AsyncCandidateBatch,
) -> Option<Arc<LauncherState>> {
    commit_file_batch(
        resolver,
        policy,
        generation,
        session_id,
        revision,
        SourcePublication {
            id: "files",
            append_results: true,
        },
        batch,
    );
    let state = resolver.latest_tx.borrow().clone()?;
    (state.session_id == session_id
        && state.revision == revision
        && ticket.is_current()
        && policy.is_current(generation))
    .then_some(state)
}

struct SourcePublication<'a> {
    id: &'a str,
    append_results: bool,
}

fn extract_file_progress(
    batch: &crate::core::search::candidate_source::AsyncCandidateBatch,
) -> (Option<anywhere_protocol::FileSearchProgress>, Option<u64>) {
    if let Some(state) =
        batch.metadata::<crate::features::filesystem::search::FileSearchBatchState>()
    {
        (Some(state.progress.clone()), Some(state.seq))
    } else {
        (
            batch
                .metadata::<anywhere_protocol::FileSearchProgress>()
                .cloned(),
            None,
        )
    }
}

fn merge_append_progress(
    old: &anywhere_protocol::FileSearchProgress,
    old_seq: Option<u64>,
    new: &mut anywhere_protocol::FileSearchProgress,
    new_seq: &mut Option<u64>,
    state: &mut SearchSourceState,
) -> bool {
    if old.query_id != new.query_id {
        return false;
    }
    let newer_seq = matches!((old_seq, *new_seq), (Some(o), Some(n)) if o > n);
    if newer_seq
        || old.scanned_entries > new.scanned_entries
        || old.confirmed_matches > new.confirmed_matches
        || (old.finished && !new.finished)
        || old.issue_count > new.issue_count
        || old.inaccessible_count > new.inaccessible_count
    {
        new.needs_refresh = true;
        if new.issue_count <= old.issue_count && old.confirmed_matches > new.confirmed_matches {
            new.next_cursor = Some(new.query_id.to_string());
        }
        new.scanned_entries = new.scanned_entries.max(old.scanned_entries);
        new.confirmed_matches = new.confirmed_matches.max(old.confirmed_matches);
        new.finished = new.finished || old.finished;
        if old.issue_count >= new.issue_count {
            new.issue_count = old.issue_count;
            new.issue_examples = old.issue_examples.clone();
        }
        new.inaccessible_count = new.inaccessible_count.max(old.inaccessible_count);
        if let (Some(o), Some(n)) = (old_seq, new_seq) {
            *n = (*n).max(o);
        }
        *state = if !new.finished {
            SearchSourceState::Loading
        } else if new.issue_count > 0 {
            SearchSourceState::Partial
        } else {
            SearchSourceState::Ready
        };
    }
    true
}

fn is_stale_file_progress(
    old: &anywhere_protocol::FileSearchProgress,
    old_seq: Option<u64>,
    new: &anywhere_protocol::FileSearchProgress,
    new_seq: Option<u64>,
) -> bool {
    let stale_seq = matches!((old_seq, new_seq), (Some(o), Some(n)) if n <= o);
    old.query_id != new.query_id
        || stale_seq
        || new.scanned_entries < old.scanned_entries
        || new.confirmed_matches < old.confirmed_matches
        || (old.finished && !new.finished)
        || new.issue_count < old.issue_count
        || new.inaccessible_count < old.inaccessible_count
}

fn commit_file_batch(
    resolver: &crate::application::session::resolver::Resolver,
    policy: &crate::features::filesystem::search::FileSearchPolicies,
    generation: u64,
    session_id: SessionId,
    revision: Revision,
    publication: SourcePublication<'_>,
    mut batch: crate::core::search::candidate_source::AsyncCandidateBatch,
) {
    let SourcePublication {
        id: source,
        append_results,
    } = publication;
    let (mut file_search, mut progress_seq) = extract_file_progress(&batch);
    let mut fast_published = false;
    let mut should_recompute = false;
    let _ = policy.with_current(generation, |_| {
        let Ok(mut session) = resolver.session.access() else {
            return;
        };
        if session.state.session_id != session_id
            || session.state.revision != revision
            || !resolver.is_current(session_id, revision)
        {
            return;
        }
        // Appends and their publication share the policy/session lock.
        // A scan update arriving during disk reading must not undo user navigation.
        if append_results {
            if let (Some(old), Some(new)) = (&session.resolution.file_search, &mut file_search) {
                if !merge_append_progress(
                    old,
                    session.resolution.file_search_seq,
                    new,
                    &mut progress_seq,
                    &mut batch.state,
                ) {
                    return;
                }
            }
        }
        if batch.state == SearchSourceState::Unavailable && file_search.is_none() {
            if let Some(old) = &session.resolution.file_search {
                let mut progress = old.clone();
                progress.finished = true;
                progress.issue_count += 1;
                if progress.issue_examples.len() < 8 {
                    progress
                        .issue_examples
                        .push("File search interrupted. Retry to search the full range.".into());
                }
                file_search = Some(progress);
                progress_seq = session
                    .resolution
                    .file_search_seq
                    .map(|seq| seq.saturating_add(1));
                batch.state = SearchSourceState::Partial;
            }
        }
        if !append_results {
            if let (Some(old), Some(new)) = (&session.resolution.file_search, &file_search) {
                if is_stale_file_progress(
                    old,
                    session.resolution.file_search_seq,
                    new,
                    progress_seq,
                ) {
                    return;
                }
            }
        }
        let session = &mut *session;
        let frozen = session.resolution.file_results_frozen;
        let prior_rows = session.resolution.search_candidates.len();
        if append_results {
            let resolution = &mut session.resolution;
            // `ContinuousResults::seen` owns full-set deduplication once pagination
            // starts; keep only a single index instead of duplicating displayed paths.
            resolution.displayed_file_paths.clear();
            let mut batch_seen = std::collections::HashSet::with_capacity(batch.candidates.len());
            std::sync::Arc::make_mut(&mut resolution.search_candidates).extend(
                batch.candidates.into_iter().filter(|c| {
                    c.context()
                        .and_then(|context| context.value.path())
                        .is_some_and(|path| batch_seen.insert(path.to_owned()))
                }),
            );
        } else if frozen {
            if let (Some(old), Some(new)) = (&session.resolution.file_search, &mut file_search) {
                new.next_cursor = old.next_cursor.clone().or_else(|| {
                    (new.confirmed_matches > old.confirmed_matches)
                        .then(|| new.query_id.to_string())
                });
                new.needs_refresh = old.needs_refresh
                    || new.confirmed_matches != old.confirmed_matches
                    || new.finished != old.finished;
            }
        } else {
            // Once visible, rows keep their position for this revision. Initial
            // batches may improve ranking, but only unseen targets are appended.
            // Automatic head growth remains bounded; more() reaches all matches.
            let resolution = &mut session.resolution;
            let displayed = &mut resolution.displayed_file_paths;
            let search_candidates = std::sync::Arc::make_mut(&mut resolution.search_candidates);
            for candidate in batch.candidates {
                if search_candidates.len() >= crate::features::filesystem::scan::PAGE_SIZE {
                    break;
                }
                if candidate
                    .context()
                    .and_then(|c| c.value.path())
                    .is_some_and(|path| displayed.insert(path.to_owned()))
                {
                    search_candidates.push(candidate);
                    resolution.file_displayed_seeded_query = None;
                }
            }
        }
        if file_search.is_some() {
            session.resolution.file_search = file_search;
            if let Some(seq) = progress_seq {
                session.resolution.file_search_seq = Some(seq);
            }
        }
        if let Some(s) = session
            .resolution
            .search_sources
            .iter_mut()
            .find(|s| s.id == source)
        {
            s.state = batch.state;
        }
        if append_results {
            session.resolution.file_results_frozen = true;
            if let Some(progress) = &session.resolution.file_search {
                session.resolution.file_displayed_seeded_query = Some(progress.query_id);
            }
        }
        session.note_snapshot_inputs();
        let committed = session.resolution.committed_revision == Some(revision);
        if committed
            && (frozen || append_results)
            && session.execution.action_catalog_version == Some(resolver.catalog.version())
        {
            if append_results {
                // Revalidate only the new offers; existing rows retain the same
                // definition/Revision credentials. Catalog changes take the full path.
                let registry = session.actions.clone();
                let facts = session.facts();
                let catalog = resolver.catalog.version();
                let mut rows = session.resolution.search_candidates[prior_rows..].to_vec();
                crate::application::session::snapshot::validate_ready_candidates(
                    &mut rows, &registry, &facts,
                );
                crate::application::session::snapshot::stamp_candidate_ids(
                    rows.iter_mut(),
                    catalog,
                );
                let execution = &mut session.execution;
                rows.retain(|row| {
                    !execution
                        .file_candidate_indices
                        .contains_key(row.presentation.id.as_str())
                });
                if !rows.is_empty() {
                    let presentations: Vec<_> =
                        rows.iter().map(|c| c.presentation.clone()).collect();
                    let base_index = execution.file_candidates.len();
                    execution
                        .file_candidate_indices
                        .extend(rows.iter().enumerate().map(|(offset, row)| {
                            (row.presentation.id.clone().into(), base_index + offset)
                        }));
                    execution.file_candidates.extend(rows);
                    session.state_mut().candidates.append_page(presentations);
                }
            }
            // Metadata updates retain the immutable rows and execution map.
            session.resolution.snapshot_seq = session.resolution.snapshot_seq.saturating_add(1);
            let state = Arc::make_mut(&mut session.state);
            state.snapshot_seq = session.resolution.snapshot_seq;
            state.file_search = session.resolution.file_search.clone().map(Box::new);
            state
                .search_sources
                .clone_from(&session.resolution.search_sources);
            // Publish while holding the session/policy guards, just like a full
            // commit. Unlocking first could publish past a new query or session.
            resolver.publish_state(session);

            fast_published = true;
        }
        should_recompute = committed && !fast_published;
    });
    if should_recompute {
        resolver.recompute_current(session_id);
    }
}

impl Application {
    pub(in crate::application) fn spawn_file_search_sources(
        &self,
        session_id: SessionId,
        revision: Revision,
        input: &str,
        sources: Vec<
            std::sync::Arc<dyn crate::core::search::candidate_source::AsyncCandidateSource>,
        >,
    ) {
        let resolver = self.resolver.clone();
        let policy = self.file_search_policy.clone();
        let Ok(guard) = policy.snapshot() else {
            return;
        };
        if !guard.enabled {
            return;
        }
        let generation = guard.generation;
        if sources.is_empty() {
            if crate::features::filesystem::search::eligible_query(input) {
                crate::application::session::sources::mark_sources_loading(
                    &resolver,
                    session_id,
                    revision,
                    &[SearchSourcePresentation {
                        id: self.file_search_source.id().into(),
                        state: SearchSourceState::Unavailable,
                    }],
                );
            }
            return;
        }
        let filter = resolver
            .session
            .access()
            .map(|s| s.file_filter)
            .unwrap_or_default();
        crate::application::session::sources::mark_sources_loading(
            &resolver,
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
            let r = resolver.clone();
            let p = policy.clone();
            let valid_policy = policy.clone();
            crate::application::session::source_runtime::spawn_source(
                source,
                crate::core::search::candidate_source::AsyncSearchRequest {
                    text: input.into(),
                    options: Some(std::sync::Arc::new(
                        crate::features::filesystem::search::FileSearchRequest { filter },
                    )),
                },
                resolver.execution(session_id, revision),
                resolver.source_workers.clone(),
                std::sync::Arc::new(move || valid_policy.is_current(generation)),
                std::sync::Arc::new(move |batch| {
                    commit_file_batch(
                        &r,
                        &p,
                        generation,
                        session_id,
                        revision,
                        SourcePublication {
                            id,
                            append_results: false,
                        },
                        batch,
                    )
                }),
            );
        }
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;
    use crate::application::session::resolver::Resolver;
    use crate::core::{action::descriptor::ActionRegistry, ranking::usage::MemoryUsage};
    use std::sync::Arc;
    #[test]
    fn a_finished_page_reopens_when_the_scan_commits_more_matches() {
        use crate::core::search::candidate_source::{AsyncCandidateBatch, BatchUpdate};
        use anywhere_protocol::FileSearchProgress;

        let resolver = Resolver::new(ActionRegistry::default(), Box::new(MemoryUsage::default()));
        resolver.reset_session(1);
        let policy = crate::features::filesystem::search::FileSearchPolicies::default();
        {
            let mut session = resolver.session.access().unwrap();
            session.state_mut().session_id = 1;
            session.input_mode = InputMode::FileSearch;
            session.resolution.committed_revision = Some(0);
            session.resolution.file_results_frozen = true;
            session.resolution.file_search = Some(FileSearchProgress {
                query_id: 42,
                confirmed_matches: 64,
                scanned_entries: 100,
                ..Default::default()
            });
            session.execution.action_catalog_version = Some(resolver.catalog.version());
        }
        let publish = |scanned_entries, confirmed_matches, append_results| {
            commit_file_batch(
                &resolver,
                &policy,
                0,
                1,
                0,
                SourcePublication {
                    id: "files",
                    append_results,
                },
                AsyncCandidateBatch {
                    update: BatchUpdate::Replace,
                    candidates: vec![],
                    state: SearchSourceState::Loading,
                    metadata: Some(Arc::new(FileSearchProgress {
                        query_id: 42,
                        scanned_entries,
                        confirmed_matches,
                        ..Default::default()
                    })),
                },
            );
            resolver
                .latest_tx
                .borrow()
                .as_ref()
                .unwrap()
                .file_search
                .clone()
                .unwrap()
        };

        assert!(publish(110, 64, false).next_cursor.is_none());
        assert_eq!(publish(120, 65, false).next_cursor.as_deref(), Some("42"));
        let late_page = publish(110, 64, true);
        assert_eq!(late_page.confirmed_matches, 65);
        assert_eq!(late_page.next_cursor.as_deref(), Some("42"));
        assert!(publish(120, 65, true).next_cursor.is_none());
    }

    #[test]
    fn pagination_append_retains_candidates_when_newer_scan_progress_commits_first() {
        use crate::core::search::candidate_source::{AsyncCandidateBatch, BatchUpdate};
        use crate::features::filesystem::search::{file_candidates, FileSearchBatchState};
        use anywhere_protocol::FileSearchProgress;

        let resolver = Resolver::new(
            crate::application::builtin_registry(),
            Box::new(MemoryUsage::default()),
        );
        resolver.reset_session(1);
        let policy = crate::features::filesystem::search::FileSearchPolicies::default();
        let initial = file_candidates(
            vec![anywhere_platform::FileSearchHit {
                path: PathBuf::from("/synthetic/first.txt"),
                is_directory: false,
            }],
            "txt",
            &resolver.base_registry(),
        );
        {
            let mut session = resolver.session.access().unwrap();
            *session = crate::application::session::model::LauncherSession::reserved(
                1,
                resolver.base_registry(),
            );
            session.input_mode = InputMode::FileSearch;
            session.resolution.committed_revision = Some(0);
            session.resolution.file_results_frozen = true;
            session.resolution.search_candidates = Arc::new(initial);
            session.resolution.file_search = Some(FileSearchProgress {
                query_id: 42,
                scanned_entries: 100,
                confirmed_matches: 64,
                next_cursor: Some("42".into()),
                ..Default::default()
            });
            session.resolution.file_search_seq = Some(10);
            session.resolution.search_sources = vec![SearchSourcePresentation {
                id: "files".into(),
                state: SearchSourceState::Loading,
            }];
            session.execution.revision = Some(0);
            session.execution.action_catalog_version = Some(resolver.catalog.version());
        }
        let _ = resolver.recompute_current(1).unwrap();

        commit_file_batch(
            &resolver,
            &policy,
            0,
            1,
            0,
            SourcePublication {
                id: "files",
                append_results: false,
            },
            AsyncCandidateBatch {
                update: BatchUpdate::Replace,
                candidates: vec![],
                state: SearchSourceState::Ready,
                metadata: Some(Arc::new(FileSearchBatchState {
                    progress: FileSearchProgress {
                        query_id: 42,
                        scanned_entries: 150,
                        confirmed_matches: 80,
                        finished: true,
                        ..Default::default()
                    },
                    seq: 11,
                })),
            },
        );

        let paged = file_candidates(
            vec![
                anywhere_platform::FileSearchHit {
                    path: PathBuf::from("/synthetic/second.txt"),
                    is_directory: false,
                },
                anywhere_platform::FileSearchHit {
                    path: PathBuf::from("/synthetic/third.txt"),
                    is_directory: false,
                },
            ],
            "txt",
            &resolver.base_registry(),
        );
        let state = finish_load_more_files(
            &resolver,
            &policy,
            0,
            1,
            0,
            &resolver.execution(1, 0),
            AsyncCandidateBatch {
                update: BatchUpdate::Replace,
                candidates: paged,
                state: SearchSourceState::Loading,
                metadata: Some(Arc::new(FileSearchBatchState {
                    progress: FileSearchProgress {
                        query_id: 42,
                        scanned_entries: 100,
                        confirmed_matches: 64,
                        next_cursor: None,
                        ..Default::default()
                    },
                    seq: 10,
                })),
            },
        )
        .unwrap();

        assert_eq!(state.candidates.len(), 3);
        let progress = state.file_search.as_deref().unwrap();
        assert_eq!(progress.scanned_entries, 150);
        assert_eq!(progress.confirmed_matches, 80);
        assert!(progress.finished);
        assert_eq!(progress.next_cursor.as_deref(), Some("42"));
        assert_eq!(
            resolver
                .session
                .access()
                .unwrap()
                .resolution
                .file_search_seq,
            Some(11)
        );
    }

    #[test]
    fn file_row_ids_survive_full_recomputes_and_page_appends() {
        use crate::core::search::candidate_source::{AsyncCandidateBatch, BatchUpdate};
        use crate::features::filesystem::search::file_candidates;

        let resolver = Resolver::new(
            crate::application::builtin_registry(),
            Box::new(MemoryUsage::default()),
        );
        resolver.reset_session(1);
        let candidates = |name: &str| {
            file_candidates(
                vec![anywhere_platform::FileSearchHit {
                    path: PathBuf::from("/synthetic").join(name),
                    is_directory: false,
                }],
                "",
                &resolver.base_registry(),
            )
        };
        let initial = candidates("first.txt");
        let raw_id = initial[0].presentation.id.clone();
        {
            let mut session = resolver.session.access().unwrap();
            resolver
                .catalog
                .replace_registry(crate::application::builtin_registry());
            *session = crate::application::session::model::LauncherSession::reserved(
                1,
                resolver.base_registry(),
            );
            session.input_mode = InputMode::FileSearch;
            session.resolution.committed_revision = Some(0);
            session.resolution.search_candidates = Arc::new(initial);
        }
        let first = resolver.recompute_current(1).unwrap();
        assert_eq!(first.candidates[0].id, format!("{raw_id}:catalog:2"));
        let policy = crate::features::filesystem::search::FileSearchPolicies::default();
        let appended = finish_load_more_files(
            &resolver,
            &policy,
            0,
            1,
            0,
            &resolver.execution(1, 0),
            AsyncCandidateBatch {
                update: BatchUpdate::Replace,
                candidates: candidates("second.txt"),
                state: SearchSourceState::Ready,
                metadata: None,
            },
        )
        .unwrap();
        assert!(Arc::ptr_eq(
            &appended,
            resolver.latest_tx.borrow().as_ref().unwrap()
        ));
        assert_eq!(appended.candidates.len(), 2);
        assert!(Arc::ptr_eq(
            &appended,
            &resolver.session.access().unwrap().state
        ));
        assert_eq!(first.candidates.len(), 1);
        assert_eq!(appended.candidates[0].id, first.candidates[0].id);
        let recomputed = resolver.recompute_current(1).unwrap();
        assert!(anywhere_protocol::CandidateList::ptr_eq(
            &appended.candidates,
            &recomputed.candidates
        ));
        assert_eq!(
            recomputed.candidate_list_version,
            first.candidate_list_version
        );
        {
            let mut session = resolver.session.access().unwrap();
            assert_eq!(
                session.resolution.search_candidates[0].presentation.id,
                raw_id
            );
            for row in recomputed.candidates.iter() {
                assert_eq!(
                    session
                        .execution_candidate(&row.id)
                        .unwrap()
                        .presentation
                        .id,
                    row.id
                );
            }
            resolver
                .catalog
                .replace_registry(crate::application::builtin_registry());
            session.actions = resolver.base_registry();
        }
        assert_eq!(
            resolver.recompute_current(1).unwrap().candidates[0].id,
            format!("{raw_id}:catalog:3")
        );
        assert!(resolver
            .session
            .access()
            .unwrap()
            .execution_candidate(&first.candidates[0].id)
            .is_none());
    }

    #[test]
    fn progress_commits_reuse_large_row_arrays_and_do_not_rebuild_execution() {
        for count in [1000, 10000] {
            let resolver =
                Resolver::new(ActionRegistry::default(), Box::new(MemoryUsage::default()));
            resolver.reset_session(1);
            let sample: anywhere_protocol::CandidatePresentation =
                serde_json::from_value(serde_json::json!({
                    "id":"fixture", "kind":"file", "title":"report.txt", "icon":{"key":"file"},
                    "score":0.0,"group_id":"files","availability":{"state":"enabled"}
                }))
                .unwrap();
            let rows = anywhere_protocol::CandidateList::from(vec![sample; count]);
            {
                let mut session = resolver.session.access().unwrap();
                session.state_mut().session_id = 1;
                session.input_mode = InputMode::FileSearch;
                session.state_mut().candidates = rows.clone();
                session.state_mut().candidate_list_version = 1;
                session.resolution.committed_revision = Some(0);
                session.resolution.file_results_frozen = true;
                session.resolution.file_search = Some(anywhere_protocol::FileSearchProgress {
                    query_id: 77,
                    ..Default::default()
                });
                session.execution.action_catalog_version = Some(1);
            }
            let policy = crate::features::filesystem::search::FileSearchPolicies::default();
            let start = std::time::Instant::now();
            for scanned in 1..=100 {
                commit_file_batch(
                    &resolver,
                    &policy,
                    0,
                    1,
                    0,
                    SourcePublication {
                        id: "files",
                        append_results: false,
                    },
                    crate::core::search::candidate_source::AsyncCandidateBatch {
                        update: crate::core::search::candidate_source::BatchUpdate::Replace,
                        candidates: vec![],
                        state: SearchSourceState::Loading,
                        metadata: Some(Arc::new(anywhere_protocol::FileSearchProgress {
                            query_id: 77,
                            scanned_entries: scanned,
                            ..Default::default()
                        })),
                    },
                );
            }
            println!(
                "{count} retained rows / 100 progress commits: {}us",
                start.elapsed().as_micros()
            );
            let state = resolver.latest_tx.borrow().clone().unwrap();
            assert!(anywhere_protocol::CandidateList::ptr_eq(
                &state.candidates,
                &rows
            ));
            assert_eq!(state.snapshot_seq, 100);
            assert!(resolver
                .session
                .access()
                .unwrap()
                .execution
                .candidates
                .is_empty());
            assert_eq!(state.file_search.as_ref().unwrap().scanned_entries, 100);
        }
    }

    #[test]
    fn load_more_files_returns_none_after_policy_reconfiguration() {
        let app = Application::new(
            Arc::new(crate::application::source_catalog_tests::QuietPlatform),
            crate::application::builtin_registry(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let root_a = tempfile::tempdir().unwrap();
        let root_b = tempfile::tempdir().unwrap();
        app.configure_file_search(
            true,
            anywhere_platform::FileSearchOptions {
                roots: vec![root_a.path().canonicalize().unwrap()],
                restrict_to_roots: true,
                ..Default::default()
            },
        )
        .unwrap();
        let session_id = app.begin_activation().unwrap();
        app.resolver.mark_current(session_id, 1);
        {
            let mut session = app.session().unwrap();
            session.input_mode = InputMode::FileSearch;
            session.resolution.committed_revision = Some(1);
            session.execution.revision = Some(1);
            session.execution.action_catalog_version = Some(app.resolver.catalog.version());
        }
        let ticket = app.resolver.execution(session_id, 1);
        let stale_generation = app.file_search_policy.snapshot().unwrap().generation;

        // Reconfigure policy between reading a page and committing/returning it.
        app.configure_file_search(
            true,
            anywhere_platform::FileSearchOptions {
                roots: vec![root_b.path().canonicalize().unwrap()],
                restrict_to_roots: true,
                ..Default::default()
            },
        )
        .unwrap();

        let batch = crate::core::search::candidate_source::AsyncCandidateBatch {
            update: crate::core::search::candidate_source::BatchUpdate::Replace,
            candidates: vec![],
            state: SearchSourceState::Ready,
            metadata: Some(Arc::new(anywhere_protocol::FileSearchProgress {
                query_id: 1,
                scanned_entries: 1,
                ..Default::default()
            })),
        };
        assert!(finish_load_more_files(
            &app.resolver,
            &app.file_search_policy,
            stale_generation,
            session_id,
            1,
            &ticket,
            batch,
        )
        .is_none());
    }

    struct PaginationFixture {
        _directory: tempfile::TempDir,
        app: Application,
        session_id: SessionId,
        snapshot: anywhere_protocol::FileSearchProgress,
        seq: u64,
    }

    fn pagination_at_storage_limit(scan_seq: Option<u64>) -> PaginationFixture {
        use std::io::Write as _;

        let app = Application::new(
            Arc::new(crate::application::source_catalog_tests::QuietPlatform),
            crate::application::builtin_registry(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let mut store = crate::features::filesystem::scan::ScanStore::new(
            "report",
            anywhere_protocol::FileSearchFilter::All,
            anywhere_platform::FileSearchOptions {
                roots: vec![root.clone()],
                restrict_to_roots: true,
                ..Default::default()
            },
        )
        .unwrap();
        let mut boundary = 0u64;
        let first_hit = store
            .query
            .rank(&root.join("report-000.txt"), false)
            .unwrap();
        {
            let mut writer = std::io::BufWriter::new(
                store.writer(std::fs::File::create(store.matches_path()).unwrap()),
            );
            for i in 0..128 {
                let hit = store
                    .query
                    .rank(&root.join(format!("report-{i:03}.txt")), false)
                    .unwrap();
                boundary +=
                    crate::features::filesystem::scan::write_match_record(&mut writer, &hit)
                        .unwrap();
            }
            writer.flush().unwrap();
        }
        {
            let mut progress = store.progress.lock().unwrap();
            progress.boundary = boundary;
            progress.scanned = 128;
            progress.matches = 128;
            progress.finished = true;
            if let Some(seq) = scan_seq {
                progress.seq = seq;
            }
        }
        let query_id = store.query_id;
        // Snapshot the zero-issue finished scan progress BEFORE pagination fails.
        let (mut stale_scan_progress, stale_scan_seq) = store.progress_with_seq();
        stale_scan_progress.next_cursor = Some(query_id.to_string());
        // Now force pagination to exceed budget and fail.
        store.set_storage_budget(boundary);
        let initial_candidates = crate::features::filesystem::search::file_candidates(
            vec![first_hit.hit()],
            "report",
            &app.resolver.base_registry(),
        );
        let initial_presentations: Arc<Vec<_>> = Arc::new(
            initial_candidates
                .iter()
                .map(|c| c.presentation.clone())
                .collect(),
        );
        let session_id = app.begin_activation().unwrap();
        app.file_search_source
            .set_active_store_for_test(Arc::new(store));
        app.resolver.mark_current(session_id, 1);
        {
            let mut session = app.session().unwrap();
            session.input_mode = InputMode::FileSearch;
            session.state_mut().session_id = session_id;
            session.state_mut().revision = 1;
            session.state_mut().candidates = initial_presentations.into();
            session.resolution.committed_revision = Some(1);
            session.resolution.search_candidates = Arc::new(initial_candidates);
            session.resolution.file_search = Some(anywhere_protocol::FileSearchProgress {
                query_id,
                confirmed_matches: 128,
                scanned_entries: 128,
                finished: true,
                next_cursor: Some(query_id.to_string()),
                ..Default::default()
            });
            session.resolution.file_search_seq = scan_seq;
            session.resolution.search_sources = vec![SearchSourcePresentation {
                id: "files".into(),
                state: SearchSourceState::Ready,
            }];
            session.execution.revision = Some(1);
            session.execution.action_catalog_version = Some(app.resolver.catalog.version());
        }

        PaginationFixture {
            _directory: dir,
            app,
            session_id,
            snapshot: stale_scan_progress,
            seq: stale_scan_seq,
        }
    }

    #[tokio::test]
    async fn load_more_files_publishes_partial_results_with_issue_on_non_cancellation_failure() {
        let PaginationFixture {
            app,
            session_id,
            _directory,
            ..
        } = pagination_at_storage_limit(None);
        let state = app.load_more_files(session_id, 1).await.unwrap().unwrap();
        let progress = state.file_search.as_deref().unwrap();
        assert_eq!(progress.issue_count, 1);
        assert!(!progress.issue_examples.is_empty());
        assert!(progress.next_cursor.is_none());
        assert_eq!(state.candidates.len(), 1);
        assert_eq!(
            state
                .search_sources
                .iter()
                .find(|s| s.id == "files")
                .map(|s| s.state),
            Some(SearchSourceState::Partial)
        );
    }

    #[tokio::test]
    async fn late_zero_issue_scan_snapshot_does_not_overwrite_pagination_failure() {
        let PaginationFixture {
            app,
            session_id,
            _directory,
            snapshot: stale_scan_progress,
            seq: stale_scan_seq,
        } = pagination_at_storage_limit(Some(5));
        assert_eq!(stale_scan_progress.issue_count, 0);
        assert!(stale_scan_progress.finished);

        let failed_state = app.load_more_files(session_id, 1).await.unwrap().unwrap();
        assert_eq!(failed_state.file_search.as_deref().unwrap().issue_count, 1);
        assert!(failed_state
            .file_search
            .as_deref()
            .unwrap()
            .next_cursor
            .is_none());
        assert_eq!(
            failed_state
                .search_sources
                .iter()
                .find(|s| s.id == "files")
                .map(|s| s.state),
            Some(SearchSourceState::Partial)
        );

        // Publish the delayed zero-issue scan snapshot after pagination failure.
        let generation = app.file_search_policy.snapshot().unwrap().generation;
        commit_file_batch(
            &app.resolver,
            &app.file_search_policy,
            generation,
            session_id,
            1,
            SourcePublication {
                id: "files",
                append_results: false,
            },
            crate::core::search::candidate_source::AsyncCandidateBatch {
                update: crate::core::search::candidate_source::BatchUpdate::Replace,
                candidates: vec![],
                state: SearchSourceState::Ready,
                metadata: Some(Arc::new(
                    crate::features::filesystem::search::FileSearchBatchState {
                        progress: stale_scan_progress,
                        seq: stale_scan_seq,
                    },
                )),
            },
        );

        let latest = app.resolver.latest_tx.borrow().clone().unwrap();
        let progress = latest.file_search.as_deref().unwrap();
        assert_eq!(progress.issue_count, 1);
        assert!(progress.next_cursor.is_none());
        assert_eq!(
            latest
                .search_sources
                .iter()
                .find(|s| s.id == "files")
                .map(|s| s.state),
            Some(SearchSourceState::Partial)
        );
    }
}
