use super::{
    candidate::{CandidatePresentation, Scope, ScopeEntry},
    context::{ContextCapturePresentation, ContextPresentation},
    identifiers::{ContextKey, GroupId, Revision, SessionId},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{ops::Index, sync::Arc};

/// Immutable paged list of candidate presentations.
///
/// Appending a file-search page adds a new `Arc` chunk and copies only the outer
/// page-pointer slice instead of cloning every previously displayed candidate.
#[derive(Debug, Clone, Default)]
pub struct CandidateList {
    pages: Arc<Vec<Arc<Vec<CandidatePresentation>>>>,
    total: usize,
}

impl CandidateList {
    pub fn ptr_eq(left: &Self, right: &Self) -> bool {
        Arc::ptr_eq(&left.pages, &right.pages)
    }

    pub fn extends(next: &Self, previous: &Self) -> bool {
        next.pages.len() >= previous.pages.len()
            && next.total >= previous.total
            && next
                .pages
                .iter()
                .zip(previous.pages.iter())
                .all(|(left, right)| Arc::ptr_eq(left, right))
    }

    pub fn append_page(&mut self, page: Vec<CandidatePresentation>) {
        if page.is_empty() {
            return;
        }
        self.total += page.len();
        Arc::make_mut(&mut self.pages).push(Arc::new(page));
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn page(&self, index: usize) -> Option<&Arc<Vec<CandidatePresentation>>> {
        self.pages.get(index)
    }

    pub fn len(&self) -> usize {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    pub fn first(&self) -> Option<&CandidatePresentation> {
        self.pages.first().and_then(|page| page.first())
    }

    pub fn last(&self) -> Option<&CandidatePresentation> {
        self.pages.last().and_then(|page| page.last())
    }

    pub fn get(&self, mut index: usize) -> Option<&CandidatePresentation> {
        for page in self.pages.iter() {
            if index < page.len() {
                return Some(&page[index]);
            }
            index -= page.len();
        }
        None
    }

    pub fn iter(&self) -> impl Iterator<Item = &CandidatePresentation> + '_ {
        self.pages.iter().flat_map(|page| page.iter())
    }

    pub fn starts_with(&self, prefix: &Self) -> bool {
        if self.total < prefix.total {
            return false;
        }
        if self.pages.len() >= prefix.pages.len()
            && self
                .pages
                .iter()
                .zip(prefix.pages.iter())
                .all(|(left, right)| Arc::ptr_eq(left, right))
        {
            return true;
        }
        self.iter()
            .zip(prefix.iter())
            .all(|(left, right)| left == right)
    }
}

impl Index<usize> for CandidateList {
    type Output = CandidatePresentation;

    fn index(&self, index: usize) -> &Self::Output {
        self.get(index).expect("candidate index out of bounds")
    }
}

impl PartialEq for CandidateList {
    fn eq(&self, other: &Self) -> bool {
        Self::ptr_eq(self, other) || (self.total == other.total && self.iter().eq(other.iter()))
    }
}

impl From<Vec<CandidatePresentation>> for CandidateList {
    fn from(items: Vec<CandidatePresentation>) -> Self {
        if items.is_empty() {
            return Self::default();
        }
        let total = items.len();
        Self {
            pages: Arc::new(vec![Arc::new(items)]),
            total,
        }
    }
}

impl From<Arc<Vec<CandidatePresentation>>> for CandidateList {
    fn from(items: Arc<Vec<CandidatePresentation>>) -> Self {
        if items.is_empty() {
            return Self::default();
        }
        let total = items.len();
        Self {
            pages: Arc::new(vec![items]),
            total,
        }
    }
}

impl Serialize for CandidateList {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for CandidateList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<CandidatePresentation>::deserialize(deserializer).map(Self::from)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchSourceState {
    Loading,
    Ready,
    Unavailable,
    Partial,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchSourcePresentation {
    pub id: String,
    pub state: SearchSourceState,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSearchProgress {
    pub query_id: u64,
    #[serde(default)]
    pub roots: Vec<String>,
    pub scanned_entries: u64,
    pub confirmed_matches: u64,
    pub finished: bool,
    pub issue_count: u64,
    #[serde(default)]
    pub inaccessible_count: u64,
    pub issue_examples: Vec<String>,
    pub next_cursor: Option<String>,
    pub previous_cursor: Option<String>,
    pub page: u32,
    pub needs_refresh: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LauncherState {
    pub session_id: SessionId,
    pub revision: Revision,
    /// Monotonic within a session/revision; a higher value always supersedes a lower one.
    #[serde(default)]
    pub snapshot_seq: u32,
    pub input: String,
    /// True once the context graph for this revision has no pending work.
    #[serde(default)]
    pub context_complete: bool,
    #[serde(default)]
    pub search_sources: Vec<SearchSourcePresentation>,
    #[serde(default)]
    pub file_search: Option<Box<FileSearchProgress>>,
    #[serde(default)]
    pub result_actions: Arc<Vec<CandidatePresentation>>,
    pub context_summary: Vec<ContextPresentation>,
    #[serde(default)]
    pub context_candidates: Arc<Vec<CandidatePresentation>>,
    pub preferred_context_key: Option<ContextKey>,
    #[serde(default)]
    pub scopes: Vec<ScopeEntry>,
    pub selected_scope: Option<GroupId>,
    #[serde(default)]
    pub context_captures: Vec<ContextCapturePresentation>,
    pub candidates: CandidateList,
    /// Stable across append/progress; changes when the object list is replaced.
    #[serde(default)]
    pub candidate_list_version: u32,
    /// Whether the prepared candidate set contains real execution Usage counts.
    #[serde(default)]
    pub has_usage: bool,
    pub diagnostics: Vec<String>,
}

impl LauncherState {
    /// Order snapshots from the same session by revision, then by publication.
    pub fn cursor(&self) -> u64 {
        (u64::from(self.revision) << 32) | u64::from(self.snapshot_seq)
    }

    pub fn candidate(&self, id: &str) -> Option<&CandidatePresentation> {
        self.candidates
            .iter()
            .chain(self.context_candidates.iter())
            .find(|candidate| candidate.id == id)
    }
    /// Missing groups remain empty; they never widen to Universal.
    pub fn scoped_candidates(&self, scope: &Scope) -> Vec<&CandidatePresentation> {
        match scope {
            Scope::Universal => self
                .candidates
                .iter()
                .filter(|candidate| candidate.availability.is_visible())
                .collect(),
            Scope::Group(key) => match self.scopes.iter().find(|entry| entry.id == *key) {
                Some(entry) => self
                    .context_candidates
                    .iter()
                    .filter(|candidate| entry.contains(candidate))
                    .collect(),
                None => Vec::new(),
            },
        }
    }
}
