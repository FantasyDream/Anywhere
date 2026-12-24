//! File rows reuse existing Open File / Open Directory execution and Usage.
use crate::core::{
    action::descriptor::ActionRegistry,
    context::{ContextValue, ExecutionContext, ResolvedContext},
    ranking::score::{self, UsageStats},
    search::{
        candidate::{Candidate, CandidateTarget},
        candidate_source::{AsyncCandidateBatch, AsyncCandidateSource, AsyncSearchRequest},
        query::{Query, SearchFields},
    },
};
use anyhow::{Context, Result};
use anywhere_platform::{paths::display_path, FileSearchHit, FileSearchHost};
use anywhere_protocol::*;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Clone, Copy, Default)]
pub struct FileSearchRequest {
    pub filter: FileSearchFilter,
}

#[derive(Clone)]
pub struct FileSearchSource {
    platform: Arc<dyn FileSearchHost>,
    actions: Arc<ActionRegistry>,
    worker: Arc<Semaphore>,
    index_worker: Arc<Semaphore>,
    page_worker: Arc<Semaphore>,
    preparation_worker: Arc<Semaphore>,
    active: Arc<std::sync::Mutex<Option<Arc<super::scan::ScanStore>>>>,
    pub(crate) policy: FileSearchPolicies,
}

#[derive(Debug, Clone)]
pub struct FileSearchPolicy {
    pub enabled: bool,
    pub home_files: bool,
    pub generation: u64,
    pub options: anywhere_platform::FileSearchOptions,
}
#[derive(Clone, Default)]
pub(crate) struct FileSearchPolicies(Arc<std::sync::RwLock<FileSearchPolicy>>);

impl FileSearchPolicies {
    pub(crate) fn snapshot(&self) -> Result<FileSearchPolicy> {
        crate::core::sync::read_or_deny(&self.0, "file_search_policy").map(|policy| policy.clone())
    }

    pub(crate) fn with_current<Output>(
        &self,
        generation: u64,
        apply: impl FnOnce(&FileSearchPolicy) -> Output,
    ) -> Result<Option<Output>> {
        let policy = crate::core::sync::read_or_deny(&self.0, "file_search_policy")?;
        Ok((policy.enabled && policy.generation == generation).then(|| apply(&policy)))
    }

    pub(crate) fn is_current(&self, generation: u64) -> bool {
        self.with_current(generation, |_| ())
            .is_ok_and(|value| value.is_some())
    }

    pub(crate) fn configure<Output>(
        &self,
        enabled: bool,
        home_files: bool,
        options: anywhere_platform::FileSearchOptions,
        invalidate: impl FnOnce() -> Result<Output>,
    ) -> Result<Option<Output>> {
        let mut policy = crate::core::sync::write_or_deny(&self.0, "file_search_policy")?;
        if policy.enabled == enabled && policy.home_files == home_files && policy.options == options
        {
            return Ok(None);
        }
        let generation = policy
            .generation
            .checked_add(1)
            .context("file search policy generation exhausted")?;
        let invalidated = invalidate()?;
        *policy = FileSearchPolicy {
            enabled,
            home_files,
            options,
            generation,
        };
        Ok(Some(invalidated))
    }
}

impl Default for FileSearchPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            home_files: false,
            generation: 0,
            options: anywhere_platform::FileSearchOptions {
                include_hidden: true,
                ..Default::default()
            },
        }
    }
}

struct CancelOnDrop(Arc<AtomicBool>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub fn eligible_query(query: &str) -> bool {
    if query.len() > 4096 {
        return false;
    }
    let query = query.trim();
    !query.is_empty()
        && (query.len() <= 256 || std::path::Path::new(query).components().count() > 1)
        && !query.chars().any(char::is_control)
}

/// Execution ownership is domain data, independent of the Host's object icon.
pub fn is_search_target(candidate: &Candidate) -> bool {
    candidate.context().is_some_and(|c| {
        c.provider_id == "file-search" || c.provider_id.starts_with("file-search-link:")
    })
}

pub fn validate_target(context: &ResolvedContext) -> Result<()> {
    let path = context
        .value
        .path()
        .ok_or_else(|| anyhow::anyhow!("file target missing"))?;
    let canonical = path.canonicalize()?;
    let metadata = canonical.metadata()?;
    let link = path.symlink_metadata()?.file_type().is_symlink();
    let known_link = link
        && context.provider_id
            == format!(
                "file-search-link:{:016x}",
                anywhere_platform::search_storage::path_fingerprint(&canonical)
            );
    if (canonical != path && !known_link)
        || (context.type_id == FILE && !known_link && !metadata.is_file())
        || (context.type_id == DIRECTORY && !metadata.is_dir())
    {
        anyhow::bail!("file search target changed; search again");
    }
    Ok(())
}

pub(crate) fn authorize_single_file(
    context: &ResolvedContext,
    policy: &FileSearchPolicy,
) -> Option<anywhere_platform::selected_file::SelectedFileIdentity> {
    if !policy.enabled
        || context.source != ContextSource::UserInput
        || context.provider_id != "file-search"
        || context.type_id != FILE
        || context.depth != 0
        || context.source_context_id.is_some()
    {
        return None;
    }
    let path = context.value.path()?;
    validate_target(context).ok()?;
    if !super::scan::regular_file_allowed_in_scope(policy.options.clone(), path) {
        return None;
    }
    anywhere_platform::selected_file::SelectedFileIdentity::capture(path).ok()
}

pub fn validate_in_scope(context: &ResolvedContext, policy: &FileSearchPolicy) -> Result<()> {
    if policy.options.roots.is_empty()
        || super::scan::validate_target_in_scope(&policy.options, context)
    {
        Ok(())
    } else {
        anyhow::bail!("file search target outside configured roots")
    }
}
impl FileSearchSource {
    pub fn new(platform: Arc<dyn FileSearchHost>, actions: Arc<ActionRegistry>) -> Self {
        Self {
            platform,
            actions,
            worker: Arc::new(Semaphore::new(1)),
            index_worker: Arc::new(Semaphore::new(1)),
            page_worker: Arc::new(Semaphore::new(1)),
            preparation_worker: Arc::new(Semaphore::new(1)),
            active: Arc::new(std::sync::Mutex::new(None)),
            policy: FileSearchPolicies::default(),
        }
    }
    pub(crate) fn tool_window(&self) -> Self {
        Self {
            active: Default::default(),
            ..self.clone()
        }
    }

    pub fn home_source(&self) -> HomeFileSearchSource {
        HomeFileSearchSource {
            platform: self.platform.clone(),
            actions: self.actions.clone(),
            policy: self.policy.clone(),
        }
    }

    pub fn clear(&self) {
        drop(self.take_cancelled_scan());
    }

    #[cfg(test)]
    pub(crate) fn set_active_store_for_test(&self, store: Arc<super::scan::ScanStore>) {
        *crate::core::sync::lock_for_revoke(&self.active, "file_search_active") = Some(store);
    }

    pub(crate) fn take_cancelled_scan(&self) -> Option<Arc<super::scan::ScanStore>> {
        let store =
            crate::core::sync::lock_for_revoke(&self.active, "file_search_active").take()?;
        store.cancel();
        Some(store)
    }
    pub(crate) async fn reserve_page(
        &self,
        execution: &ExecutionContext,
    ) -> Result<OwnedSemaphorePermit> {
        tokio::select! {
            permit = self.page_worker.clone().acquire_owned() => Ok(permit?),
            _ = execution.superseded() => anyhow::bail!("search expired"),
        }
    }

    pub(crate) fn needs_displayed_seed(&self, query_id: u64) -> bool {
        crate::core::sync::lock_state(&self.active, "file_search_active")
            .ok()
            .and_then(|guard| guard.clone())
            .is_none_or(|store| store.query_id != query_id || store.needs_displayed_seed())
    }

    pub(crate) fn read_page_incremental(
        &self,
        query_id: u64,
        seed: Option<&std::collections::HashSet<std::path::PathBuf>>,
        execution: &ExecutionContext,
    ) -> Result<AsyncCandidateBatch> {
        let store = crate::core::sync::lock_state(&self.active, "file_search_active")?
            .clone()
            .ok_or_else(|| anyhow::anyhow!("search expired"))?;
        if store.query_id != query_id || !execution.is_current() {
            anyhow::bail!("search expired");
        }
        let page = match store.more_incremental(seed, &|| !execution.is_current()) {
            Ok(page) => page,
            Err(error) => {
                if store.cancelled.load(Ordering::Acquire) || !execution.is_current() {
                    return Err(error);
                }
                let (mut progress, seq) = store.progress_with_seq();
                progress.next_cursor = None;
                progress.needs_refresh = false;
                super::scan::ScanPage {
                    hits: Vec::new(),
                    progress,
                    seq,
                }
            }
        };
        Ok(scan_batch(page, &self.actions, &store))
    }

    #[cfg(test)]
    pub(crate) fn read_page(
        &self,
        query_id: u64,
        displayed: &std::collections::HashSet<std::path::PathBuf>,
        execution: &ExecutionContext,
    ) -> Result<AsyncCandidateBatch> {
        let store = crate::core::sync::lock_state(&self.active, "file_search_active")?
            .clone()
            .ok_or_else(|| anyhow::anyhow!("search expired"))?;
        if store.query_id != query_id || !execution.is_current() {
            anyhow::bail!("search expired");
        }
        let page = store.more(displayed, &|| !execution.is_current())?;
        Ok(scan_batch(page, &self.actions, &store))
    }
}

/// Opt-in bounded fast-index hits in empty-scope Home Search.
/// Scores stay strictly below matched Applications and Actions (`< 1000.0`).
#[derive(Clone)]
pub struct HomeFileSearchSource {
    platform: Arc<dyn FileSearchHost>,
    actions: Arc<ActionRegistry>,
    policy: FileSearchPolicies,
}

pub const MAX_HOME_FILE_HITS: usize = 5;
const HOME_FILE_FLOOR: f32 = 620.0;
const HOME_FILE_CEILING: f32 = 940.0;

#[async_trait::async_trait]
impl AsyncCandidateSource for HomeFileSearchSource {
    fn id(&self) -> &'static str {
        "home-files"
    }
    fn accepts_mode(&self, mode: InputMode) -> bool {
        matches!(
            mode,
            InputMode::Search | InputMode::CapturedEnvironment | InputMode::Environment
        )
    }
    fn accepts(&self, query: &str) -> bool {
        eligible_query(query)
            && self
                .policy
                .snapshot()
                .is_ok_and(|policy| policy.enabled && policy.home_files)
    }
    fn debounce(&self) -> std::time::Duration {
        std::time::Duration::from_millis(80)
    }
    fn timeout(&self) -> Option<std::time::Duration> {
        Some(std::time::Duration::from_millis(800))
    }
    async fn candidates(&self, query: &str, execution: ExecutionContext) -> Result<Vec<Candidate>> {
        let policy = self.policy.snapshot()?;
        if !policy.enabled || !policy.home_files || !eligible_query(query) {
            return Ok(Vec::new());
        }
        let platform = self.platform.clone();
        let actions = self.actions.clone();
        let options = policy.options.clone();
        let generation = policy.generation;
        let query_text = query.to_owned();
        let exec = execution.clone();
        let ranked = tokio::task::spawn_blocking(move || {
            super::scan::home_provisional_hits(
                platform.as_ref(),
                &query_text,
                &options,
                MAX_HOME_FILE_HITS,
                &|| !exec.is_current(),
            )
        })
        .await??;
        let current = self.policy.snapshot()?;
        if !execution.is_current()
            || !current.enabled
            || !current.home_files
            || current.generation != generation
        {
            return Ok(Vec::new());
        }
        let scores: Vec<u16> = ranked.iter().map(|hit| hit.score).collect();
        let hits: Vec<FileSearchHit> = ranked.into_iter().map(|hit| hit.hit()).collect();
        let mut candidates = file_candidates(hits, query, &actions);
        for (candidate, rank_score) in candidates.iter_mut().zip(scores) {
            let normalized = (f32::from(rank_score) / 1000.0).clamp(0.0, 1.0);
            candidate.presentation.score =
                HOME_FILE_FLOOR + normalized * (HOME_FILE_CEILING - HOME_FILE_FLOOR);
        }
        Ok(candidates)
    }
}

#[async_trait::async_trait]
impl AsyncCandidateSource for FileSearchSource {
    fn reset(&self) {
        self.clear();
    }
    fn accepts_mode(&self, mode: InputMode) -> bool {
        mode == InputMode::FileSearch
    }
    fn id(&self) -> &'static str {
        "files"
    }
    fn accepts(&self, query: &str) -> bool {
        eligible_query(query) && self.policy.snapshot().is_ok_and(|policy| policy.enabled)
    }
    fn debounce(&self) -> std::time::Duration {
        std::time::Duration::from_millis(40)
    }
    fn timeout(&self) -> Option<std::time::Duration> {
        None
    }
    async fn candidates(&self, query: &str, execution: ExecutionContext) -> Result<Vec<Candidate>> {
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        let request = AsyncSearchRequest {
            text: query.into(),
            options: Some(Arc::new(FileSearchRequest::default())),
        };
        let stream = self.stream(request, execution, tx);
        tokio::pin!(stream);
        let mut rows = Vec::new();
        loop {
            tokio::select! {
                batch = rx.recv() => if let Some(batch) = batch { rows = batch.candidates; } else { break; },
                result = &mut stream => { result?; while let Ok(batch) = rx.try_recv() { rows = batch.candidates; } break; },
            }
        }
        Ok(rows)
    }
    async fn stream(
        &self,
        request: AsyncSearchRequest,
        execution: ExecutionContext,
        sender: tokio::sync::mpsc::Sender<AsyncCandidateBatch>,
    ) -> Result<()> {
        let policy = self.policy.snapshot()?;
        if !policy.enabled {
            return Ok(());
        }
        let permit = tokio::select! { p = self.preparation_worker.clone().acquire_owned() => p?, _ = execution.superseded() => return Ok(()), };
        let preparation = request.clone();
        let options = policy.options.clone();
        let store = Arc::new(
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                super::scan::ScanStore::new(
                    &preparation.text,
                    preparation
                        .options::<FileSearchRequest>()
                        .copied()
                        .unwrap_or_default()
                        .filter,
                    options,
                )
            })
            .await??,
        );
        let activate = self.policy.with_current(policy.generation, |_| {
            if !execution.is_current() {
                return Ok::<_, anyhow::Error>(false);
            }
            let mut active = crate::core::sync::lock_state(&self.active, "file_search_active")?;
            if let Some(old) = active.replace(store.clone()) {
                old.cancel();
            }
            Ok(true)
        })?;
        if !activate.transpose()?.unwrap_or(false) {
            return Ok(());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let _cancel_on_drop = CancelOnDrop(cancelled.clone());
        let current = {
            let execution = execution.clone();
            let policy_lock = self.policy.clone();
            let store = store.clone();
            let cancelled = cancelled.clone();
            Arc::new(move || {
                cancelled.load(Ordering::Acquire)
                    || store.cancelled.load(Ordering::Acquire)
                    || !execution.is_current()
                    || !policy_lock.is_current(policy.generation)
            })
        };
        let index = async {
            if store.is_path_query()
                || policy.options.engine == anywhere_platform::FileSearchEngine::DirectScan
            {
                return Ok(());
            }
            let permit = tokio::select! { p = self.index_worker.clone().acquire_owned() => p?, _ = execution.superseded() => return Ok::<_, anyhow::Error>(()), };
            if current() {
                return Ok(());
            }
            let platform = self.platform.clone();
            let query = request.text.clone();
            let check = current.clone();
            let options = policy.options.clone();
            let index_store = store.clone();
            let result = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                index_store.provisional_hits(platform.as_ref(), &query, &options, &*check)
            })
            .await?;
            // A late index batch must never replace confirmed traversal results.
            let (progress, seq) = store.progress_with_seq();
            if !current() && progress.scanned_entries == 0 && !progress.finished {
                if let Ok(hits) = result {
                    let _ = sender
                        .send(scan_batch(
                            super::scan::ScanPage {
                                hits,
                                progress,
                                seq,
                            },
                            &self.actions,
                            &store,
                        ))
                        .await;
                }
            }
            Ok(())
        };
        let scan = async {
            if !store.is_path_query()
                && policy.options.engine != anywhere_platform::FileSearchEngine::DirectScan
            {
                tokio::select! { _ = tokio::time::sleep(std::time::Duration::from_millis(110)) => {}, _ = execution.superseded() => return Ok::<_, anyhow::Error>(()), }
            }
            let permit = tokio::select! { p = self.worker.clone().acquire_owned() => p?, _ = execution.superseded() => return Ok(()), };
            if current() {
                return Ok(());
            }
            let store = store.clone();
            let check = current.clone();
            let tx = sender.clone();
            let actions = self.actions.clone();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let publish = |page| {
                    if check() {
                        anyhow::bail!("search cancelled");
                    }
                    tx.blocking_send(scan_batch(page, &actions, &store))
                        .map_err(|_| anyhow::anyhow!("search receiver closed"))
                };
                let result = store.run(&*check, publish);
                if let Err(error) = result {
                    if !check() {
                        store.fail(&error);
                        match store.first_page(&*check) {
                            Ok(page) => {
                                let _ = tx.blocking_send(scan_batch(page, &actions, &store));
                            }
                            Err(error) => {
                                store.fail(&error);
                                let _ = tx.blocking_send(AsyncCandidateBatch {
                                    update:
                                        crate::core::search::candidate_source::BatchUpdate::Replace,
                                    candidates: Vec::new(),
                                    state: SearchSourceState::Partial,
                                    metadata: Some(Arc::new(store.progress())),
                                });
                            }
                        }
                    }
                }
            })
            .await?;
            Ok(())
        };
        let (_, result) = tokio::join!(index, scan);
        result
    }
}

pub(crate) struct FileSearchBatchState {
    pub progress: FileSearchProgress,
    pub seq: u64,
}

fn scan_batch(
    page: super::scan::ScanPage,
    actions: &ActionRegistry,
    store: &super::scan::ScanStore,
) -> AsyncCandidateBatch {
    // The walker owns stable page order; matching and filtering have already happened.
    let candidates = page
        .hits
        .iter()
        .flat_map(|hit| {
            let key = (hit.path.clone(), hit.is_directory);
            let cached =
                crate::core::sync::lock_cache(&store.projections, "file_search_projections")
                    .get(&key)
                    .cloned();
            let mut candidate = cached.or_else(|| {
                let candidate = file_candidates(vec![hit.hit()], "", actions)
                    .into_iter()
                    .next()?;
                let mut cache =
                    crate::core::sync::lock_cache(&store.projections, "file_search_projections");
                if cache.len() >= 128 {
                    cache.clear();
                }
                cache.insert(key, candidate.clone());
                Some(candidate)
            });
            if let Some(candidate) = &mut candidate {
                candidate.presentation.score = f32::from(hit.score);
            }
            candidate
        })
        .collect();
    AsyncCandidateBatch {
        update: crate::core::search::candidate_source::BatchUpdate::Replace,
        candidates,
        state: if !page.progress.finished {
            SearchSourceState::Loading
        } else if page.progress.issue_count > 0 {
            SearchSourceState::Partial
        } else {
            SearchSourceState::Ready
        },
        metadata: Some(Arc::new(FileSearchBatchState {
            progress: page.progress,
            seq: page.seq,
        })),
    }
}

pub fn file_candidates(
    hits: Vec<FileSearchHit>,
    text: &str,
    actions: &ActionRegistry,
) -> Vec<Candidate> {
    let query = Query::parse(text);
    let mut seen = std::collections::BTreeSet::new();
    let mut candidates = Vec::new();
    for hit in hits.into_iter().take(64) {
        if !seen.insert(hit.path.clone()) {
            continue;
        }
        let Some(name) = hit.path.file_name().and_then(|v| v.to_str()) else {
            continue;
        };
        let matched = SearchFields::new(name, &[], &[]).matched(&query);
        if !text.is_empty() && matched.is_none() {
            continue;
        }
        let (id, kind, value) = if hit.is_directory {
            (
                "core.directory.open",
                DIRECTORY,
                ContextValue::Directory(hit.path.clone()),
            )
        } else {
            ("core.file.open", FILE, ContextValue::File(hit.path.clone()))
        };
        let Some(action) = actions.get_shared(id) else {
            continue;
        };
        let mut context =
            ResolvedContext::new(kind, value, ContextSource::UserInput, "file-search");
        let fingerprint = anywhere_platform::search_storage::path_fingerprint(&hit.path);
        context.id = format!("file-target:{fingerprint:016x}");
        if hit
            .path
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            if let Ok(target) = hit.path.canonicalize() {
                context.provider_id = format!(
                    "file-search-link:{:016x}",
                    anywhere_platform::search_storage::path_fingerprint(&target)
                );
            }
        }
        candidates.push(Candidate {
            guard: None,
            usage: Default::default(),
            presentation: CandidatePresentation {
                localized_titles: Default::default(),
                id: format!("action:{id}:{kind}:{fingerprint:016x}"),
                kind: CandidateKind::File,
                is_menu: false,
                file_kind: Some(if hit.is_directory {
                    FileObjectKind::Directory
                } else {
                    FileObjectKind::File
                }),
                title: name.to_owned(),
                subtitle: hit.path.parent().map(|v| v.to_string_lossy().into_owned()),
                icon: IconDescriptor {
                    key: if hit.is_directory { "folder" } else { "file" }.into(),
                },
                score: score::score(
                    matched,
                    true,
                    ContextSource::ForegroundApplication,
                    0,
                    0,
                    UsageStats::default(),
                    0,
                ),
                group_id: "files".into(),
                availability: Availability::enabled(),
                command_id: Some(id.into()),
                bundle_id: None,
                owning_app: None,
                menu_path: Vec::new(),
                context_keys: Vec::new(),
                execution_context_id: Some(context.id.clone()),
                execution_target_label: None,
                primary_action: true,
                section_label: Some("Files".into()),
                shortcut: None,
            },
            target: CandidateTarget::from_shared_action(action, context),
        });
    }
    if !text.is_empty() {
        candidates.sort_by(crate::core::search::candidate::compare_candidates);
    }
    candidates.truncate(64);
    candidates
}

/// Common file operations for the selected search object. These are execution
/// targets, not Context graph nodes or additional ranked search results.
pub fn result_actions(
    candidates: &[Candidate],
    search: &crate::core::search::engine::ActionSearch<'_>,
) -> Vec<Candidate> {
    // Result-object actions never become activation Contexts or scopes. Each one
    // retains the exact resolved target and uses the normal Registry/availability.
    let mut result_actions = Vec::new();
    for file in candidates
        .iter()
        .filter(|c| c.presentation.kind == CandidateKind::File)
    {
        let Some(context) = file.context() else {
            continue;
        };
        let offers = search.search(&Query::parse(""), std::slice::from_ref(context), &[]);
        for mut offer in offers.candidates {
            let web_command = matches!(
                offer.target,
                CandidateTarget::Action { ref action, .. }
                    if matches!(
                        action.executor,
                        crate::core::action::descriptor::ActionExecutor::WebCommand(_)
                    )
            );
            if !web_command
                && !matches!(
                    offer.presentation.command_id.as_deref(),
                    Some(
                        "core.file.open"
                            | "core.file.reveal"
                            | "core.file.inspect_web_package"
                            | "core.file.copy"
                            | "core.directory.open"
                            | "core.directory.copy"
                            | "core.directory.terminal"
                    )
                )
            {
                continue;
            }
            if let (Some(command), Some(path)) =
                (&offer.presentation.command_id, context.value.path())
            {
                let fingerprint = anywhere_platform::search_storage::path_fingerprint(path);
                let display_path = display_path(Path::new(path)).to_string_lossy().into_owned();
                offer.presentation.id = format!(
                    "file-action:{command}:{}:{fingerprint:016x}",
                    context.type_id
                );
                offer.presentation.subtitle = Some(display_path.clone());
                offer.presentation.execution_target_label = Some(display_path);
            }
            offer.presentation.kind = CandidateKind::Action;
            offer.presentation.file_kind = file.presentation.file_kind;
            offer.presentation.group_id = "files".into();
            offer.presentation.execution_context_id = Some(context.id.clone());
            offer.presentation.context_keys.clear();
            offer.presentation.shortcut = None;
            result_actions.push(offer);
        }
    }
    result_actions
}

#[cfg(test)]
mod poison_tests {
    use super::*;
    use crate::core::{action::descriptor::ActionRegistry, context::engine::ExecutionContext};

    struct QuietFileHost;
    impl FileSearchHost for QuietFileHost {}

    #[test]
    fn poisoned_active_lock_returns_error_and_allows_revoke() {
        let source =
            FileSearchSource::new(Arc::new(QuietFileHost), Arc::new(ActionRegistry::default()));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = source.active.lock().unwrap();
            panic!("poison active scan");
        }));
        let execution = ExecutionContext::detached(1, 1);
        assert!(source
            .read_page(1, &Default::default(), &execution)
            .is_err());
        assert!(source.take_cancelled_scan().is_none());
    }
}
