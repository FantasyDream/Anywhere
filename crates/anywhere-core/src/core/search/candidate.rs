//! Candidate construction: the shape of one row, and how rows are compared.
//!
//! Ordering lives here because it is a property of candidates; *deciding* the order is
//! ranking's job, and *finding* them is the sources' job.
use crate::core::action::descriptor::ActionDescriptor;
use crate::core::context::ResolvedContext;
use crate::core::ranking::usage::UsageStats;
use anywhere_protocol::*;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A candidate and everything needed to present or execute it.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub presentation: CandidatePresentation,
    pub target: CandidateTarget,
    /// Object offers may expire independently of an Action's stable definition.
    pub guard: Option<Arc<dyn CandidateGuard>>,
    /// In-memory ranking data only; never exposed as UI policy or persisted here.
    pub usage: UsageStats,
}

/// Rechecked on the blocking execution worker, including before a planned spawn.
/// Implementations validate caller-owned data; the search engine knows no feature.
pub trait CandidateGuard: std::fmt::Debug + Send + Sync {
    fn validate(&self) -> anyhow::Result<()>;
}

/// Execution data for the two candidate types the product currently supports.
/// Keep this typed until another real execution model requires a wider contract.
#[derive(Debug, Clone)]
pub enum CandidateTarget {
    Action {
        action: Arc<ActionDescriptor>,
        context: Arc<ResolvedContext>,
    },
    LaunchApplication {
        path: String,
        icon_source: String,
    },
}

impl CandidateTarget {
    pub fn uses_usage(&self) -> bool {
        match self {
            Self::Action { action, .. } => action.executor.uses_usage(),
            Self::LaunchApplication { .. } => true,
        }
    }
    pub fn records_usage(&self) -> bool {
        match self {
            Self::Action { action, .. } => action.executor.records_usage(),
            Self::LaunchApplication { .. } => true,
        }
    }

    pub fn execution_token(&self) -> Option<u64> {
        match self {
            Self::Action { action, .. } => action.executor.execution_token(),
            Self::LaunchApplication { .. } => None,
        }
    }

    pub fn from_shared_action(action: Arc<ActionDescriptor>, context: ResolvedContext) -> Self {
        Self::Action {
            action,
            context: Arc::new(context),
        }
    }
}

impl Candidate {
    pub fn validate(&self) -> anyhow::Result<()> {
        self.guard.as_ref().map_or(Ok(()), |guard| guard.validate())
    }

    pub fn context(&self) -> Option<&ResolvedContext> {
        match &self.target {
            CandidateTarget::Action { context, .. } => Some(context),
            CandidateTarget::LaunchApplication { .. } => None,
        }
    }
}

/// Everything the search produced for this revision.
pub struct CandidateSet {
    pub candidates: Vec<Candidate>,
    /// Action matching: applicability, availability and query match per context.
    pub matcher_us: u64,
    /// Every ranked source after the first (application index today, files later).
    pub sources_us: u64,
    /// Scoring and ordering of the candidates that were matched.
    pub ranking_us: u64,
}

/// Stable business identity: survives re-ranking, renumbering and late enrichment.
pub fn action_candidate_id(command: &str, context: &ResolvedContext) -> String {
    candidate_id(
        command,
        &context.type_id,
        context.value.identity_fingerprint(),
    )
}

fn candidate_id(command: &str, type_id: &str, fingerprint: u64) -> String {
    format!("action:{command}:{type_id}:{fingerprint:016x}")
}

pub(crate) fn execution_id(action: &ActionDescriptor, type_id: &str, fingerprint: u64) -> String {
    let id = candidate_id(&action.id, type_id, fingerprint);
    match action.executor.execution_token() {
        Some(token) => format!("{id}:discovery:{token}"),
        None => id,
    }
}

fn candidate_sort_key(candidate: &Candidate) -> (&str, &str) {
    (
        candidate
            .presentation
            .command_id
            .as_deref()
            .unwrap_or_else(|| candidate.presentation.bundle_id.as_deref().unwrap_or("")),
        candidate.presentation.id.as_str(),
    )
}

/// Highest score first; ties broken by a stable business key so the order never depends on
/// the luck of iteration.
pub fn compare_candidates(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    b.presentation
        .score
        .total_cmp(&a.presentation.score)
        .then_with(|| {
            let (a_command, a_id) = candidate_sort_key(a);
            let (b_command, b_id) = candidate_sort_key(b);
            a_command.cmp(b_command).then_with(|| a_id.cmp(b_id))
        })
}

/// Empty action lists share one order across Current App and domain scopes.
/// Exact counts avoid the query scorer's cap and floating-point precision loss.
pub fn compare_empty_query_candidates(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    let last_used = |usage: UsageStats| {
        if usage.execute_count == 0 {
            0
        } else {
            usage.last_executed_at
        }
    };
    b.usage
        .execute_count
        .cmp(&a.usage.execute_count)
        .then_with(|| last_used(b.usage).cmp(&last_used(a.usage)))
        .then_with(|| compare_candidates(a, b))
}

/// Keep one row per action and canonical object, preferring the highest-ranked occurrence.
/// Context root membership is unioned so ownership survives deduplication.
pub fn deduplicate_actions(candidates: &mut Vec<Candidate>) {
    // Equal scores are already ordered by command. Strict ordering proves
    // uniqueness even with application rows interleaved.
    if candidates
        .iter()
        .filter_map(|row| row.presentation.command_id.as_deref())
        .is_sorted_by(|a, b| a < b)
    {
        return;
    }
    // Group lightweight indices, keeping rank as the tie-breaker. Only repeated
    // commands need canonical object text (which can serialize a file selection).
    let command = |i: usize| candidates[i].presentation.command_id.as_deref();
    let mut indices: Vec<_> = (0..candidates.len())
        .filter(|&i| command(i).is_some())
        .collect();
    indices.sort_unstable_by_key(|&i| (command(i), i));
    let mut keep = Vec::new();
    let mut merges = Vec::new();
    for group in indices.chunk_by(|&a, &b| command(a) == command(b)) {
        if group.len() == 1 {
            continue;
        }
        keep.resize(candidates.len(), true);
        let has_object = group.iter().any(|&i| {
            candidates[i]
                .context()
                .is_some_and(|c| c.type_id != LAUNCHER_ENTRY_CONTEXT)
        });
        let mut first = BTreeMap::new();
        for &i in group {
            let context = candidates[i].context();
            if has_object && context.is_some_and(|c| c.type_id == LAUNCHER_ENTRY_CONTEXT) {
                keep[i] = false;
                continue;
            }
            let identity = context
                .map(|c| (c.type_id.as_str(), c.value.shared_text()))
                .unwrap_or_default();
            let winner = *first.entry(identity).or_insert(i);
            if winner != i {
                keep[i] = false;
                merges.push((winner, i));
            }
        }
    }
    for (winner, duplicate) in merges {
        let (before, after) = candidates.split_at_mut(duplicate);
        let row = &mut before[winner].presentation;
        let other = &mut after[0].presentation;
        for key in other.context_keys.drain(..) {
            if !row.context_keys.contains(&key) {
                row.context_keys.push(key);
            }
        }
        if row.owning_app.is_none() {
            row.owning_app = other.owning_app.take();
        }
    }
    if !keep.is_empty() {
        let mut keep = keep.into_iter();
        candidates.retain(|_| keep.next().unwrap());
    }
}
