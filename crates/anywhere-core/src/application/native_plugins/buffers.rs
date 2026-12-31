//! Immutable, bounded text buffers scoped to one native plugin page generation.
//!
//! A [`TextHandle`] is only a serialized capability. Access still requires the
//! exact Host-owned [`BufferScope`], so a handle copied to another page or
//! generation cannot reveal its body.

use anywhere_protocol::{native_bridge::TextHandle, SessionId};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fmt,
    sync::{Arc, Weak},
};

pub const MAX_TEXT_BYTES: usize = anywhere_protocol::native_bridge::MAX_TEXT_BYTES;
pub const MAX_SCOPE_BYTES: usize = 4 * MAX_TEXT_BYTES;
pub const MAX_HANDLES_PER_SCOPE: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BufferScope {
    pub session_id: SessionId,
    pub page_id: String,
    pub generation: u64,
}

impl BufferScope {
    pub fn new(session_id: SessionId, page_id: impl Into<String>, generation: u64) -> Self {
        Self {
            session_id,
            page_id: page_id.into(),
            generation,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferError {
    TextTooLarge,
    ScopeLimitExceeded,
    HandleLimitExceeded,
    CorruptHandle,
    Missing,
    GenerationMismatch,
    ScopeMismatch,
    EntropyUnavailable,
}

impl fmt::Display for BufferError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TextTooLarge => "text exceeds 1 MiB",
            Self::ScopeLimitExceeded => "scope exceeds 4 MiB of active text",
            Self::HandleLimitExceeded => "scope has too many active text handles",
            Self::CorruptHandle => "text handle is invalid",
            Self::Missing => "text handle is unavailable",
            Self::GenerationMismatch => "text handle belongs to another generation",
            Self::ScopeMismatch => "text handle belongs to another scope",
            Self::EntropyUnavailable => "text handle identity unavailable",
        })
    }
}

impl std::error::Error for BufferError {}

struct HandleEntry {
    scope: BufferScope,
    digest: [u8; 32],
    text: Arc<str>,
}

#[derive(Default)]
struct ScopeState {
    /// Logical active bytes: every live handle counts, even when immutable
    /// bodies are shared by reference.
    used_bytes: usize,
    handles: BTreeSet<String>,
    interned: HashMap<[u8; 32], Vec<Weak<str>>>,
}

#[derive(Default)]
pub struct BufferStore {
    handles: HashMap<String, HandleEntry>,
    scopes: HashMap<BufferScope, ScopeState>,
}

impl BufferStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put(
        &mut self,
        scope: &BufferScope,
        text: impl AsRef<str>,
    ) -> Result<TextHandle, BufferError> {
        let text = text.as_ref();
        let bytes = text.len();
        if bytes > MAX_TEXT_BYTES {
            return Err(BufferError::TextTooLarge);
        }

        let id = self.new_id()?;
        let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        let state = self.scopes.entry(scope.clone()).or_default();
        if state.handles.len() >= MAX_HANDLES_PER_SCOPE {
            return Err(BufferError::HandleLimitExceeded);
        }
        let next_bytes = state
            .used_bytes
            .checked_add(bytes)
            .ok_or(BufferError::ScopeLimitExceeded)?;
        if next_bytes > MAX_SCOPE_BYTES {
            return Err(BufferError::ScopeLimitExceeded);
        }

        let candidates = state.interned.entry(digest).or_default();
        let body = candidates
            .iter()
            .filter_map(Weak::upgrade)
            .find(|existing| existing.as_ref() == text)
            .unwrap_or_else(|| {
                let body: Arc<str> = Arc::from(text);
                candidates.push(Arc::downgrade(&body));
                body
            });

        let handle = TextHandle {
            id: id.clone(),
            generation: scope.generation,
            bytes: u32::try_from(bytes).map_err(|_| BufferError::TextTooLarge)?,
        };
        state.used_bytes = next_bytes;
        state.handles.insert(id.clone());
        self.handles.insert(
            id,
            HandleEntry {
                scope: scope.clone(),
                digest,
                text: body,
            },
        );
        Ok(handle)
    }

    fn entry(&self, scope: &BufferScope, handle: &TextHandle) -> Result<&HandleEntry, BufferError> {
        handle.validate().map_err(|_| BufferError::CorruptHandle)?;
        let entry = self.handles.get(&handle.id).ok_or(BufferError::Missing)?;
        if &entry.scope != scope {
            return Err(BufferError::ScopeMismatch);
        }
        if scope.generation != handle.generation {
            return Err(BufferError::GenerationMismatch);
        }
        if entry.text.len() != handle.bytes as usize {
            return Err(BufferError::CorruptHandle);
        }
        Ok(entry)
    }

    pub fn get(&self, scope: &BufferScope, handle: &TextHandle) -> Result<&str, BufferError> {
        Ok(self.entry(scope, handle)?.text.as_ref())
    }

    /// Release one handle only from its owning scope and generation.
    pub fn release(&mut self, scope: &BufferScope, handle: &TextHandle) -> Result<(), BufferError> {
        let entry = self.entry(scope, handle)?;
        let bytes = entry.text.len();
        let digest = entry.digest;

        self.handles.remove(&handle.id);
        if let Some(state) = self.scopes.get_mut(scope) {
            state.used_bytes = state.used_bytes.saturating_sub(bytes);
            state.handles.remove(&handle.id);
            if let Some(candidates) = state.interned.get_mut(&digest) {
                candidates.retain(|candidate| candidate.strong_count() > 0);
                if candidates.is_empty() {
                    state.interned.remove(&digest);
                }
            }
            if state.handles.is_empty() {
                self.scopes.remove(scope);
            }
        }
        Ok(())
    }

    /// Drop every handle owned by an exact session/page/generation scope.
    pub fn drop_scope(&mut self, scope: &BufferScope) -> usize {
        let Some(state) = self.scopes.remove(scope) else {
            return 0;
        };
        for id in &state.handles {
            self.handles.remove(id);
        }
        state.handles.len()
    }

    pub fn used_bytes(&self, scope: &BufferScope) -> usize {
        self.scopes.get(scope).map_or(0, |state| state.used_bytes)
    }

    pub fn active_handles(&self, scope: &BufferScope) -> usize {
        self.scopes
            .get(scope)
            .map_or(0, |state| state.handles.len())
    }

    pub fn active_scopes(&self) -> usize {
        self.scopes.len()
    }

    fn new_id(&self) -> Result<String, BufferError> {
        loop {
            let mut bytes = [0u8; 24];
            getrandom::fill(&mut bytes).map_err(|_| BufferError::EntropyUnavailable)?;
            let id = hex::encode(bytes);
            if !self.handles.contains_key(&id) {
                return Ok(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(page: &str, generation: u64) -> BufferScope {
        BufferScope::new(7, page, generation)
    }

    #[test]
    fn identical_content_shares_storage_but_handles_are_independent() {
        let mut store = BufferStore::new();
        let scope = scope("workspace", 1);
        let first = store.put(&scope, "{\"a\":1}").unwrap();
        let second = store.put(&scope, "{\"a\":1}").unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(first.bytes, second.bytes);
        assert_eq!(store.used_bytes(&scope), 14);
        assert_eq!(store.active_handles(&scope), 2);

        let first_entry = store.handles.get(&first.id).unwrap();
        let second_entry = store.handles.get(&second.id).unwrap();
        assert!(Arc::ptr_eq(&first_entry.text, &second_entry.text));

        store.release(&scope, &first).unwrap();
        assert_eq!(store.get(&scope, &first), Err(BufferError::Missing));
        assert_eq!(store.get(&scope, &second).unwrap(), "{\"a\":1}");
        assert_eq!(store.used_bytes(&scope), 7);
        store.release(&scope, &second).unwrap();
        assert_eq!(store.active_scopes(), 0);
        assert!(store.handles.is_empty());
    }

    #[test]
    fn byte_limit_and_scope_limit_reject_without_partial_inserts() {
        let mut store = BufferStore::new();
        let scope = scope("workspace", 1);
        assert_eq!(
            store.put(&scope, "x".repeat(MAX_TEXT_BYTES + 1)),
            Err(BufferError::TextTooLarge)
        );
        assert_eq!(store.used_bytes(&scope), 0);

        let one_mib = "x".repeat(MAX_TEXT_BYTES);
        for _ in 0..4 {
            store.put(&scope, one_mib.as_str()).unwrap();
        }
        assert_eq!(store.used_bytes(&scope), MAX_SCOPE_BYTES);
        assert_eq!(
            store.put(&scope, one_mib.as_str()),
            Err(BufferError::ScopeLimitExceeded)
        );
        assert_eq!(store.active_handles(&scope), 4);
    }

    #[test]
    fn handles_cannot_cross_page_generation_or_release_from_another_scope() {
        let mut store = BufferStore::new();
        let page_a = scope("page-a", 1);
        let page_b = scope("page-b", 1);
        let next_generation = scope("page-a", 2);
        let handle = store.put(&page_a, "secret").unwrap();

        assert_eq!(store.get(&page_b, &handle), Err(BufferError::ScopeMismatch));
        assert_eq!(
            store.get(&next_generation, &handle),
            Err(BufferError::ScopeMismatch)
        );
        assert_eq!(
            store.release(&page_b, &handle),
            Err(BufferError::ScopeMismatch)
        );
        assert_eq!(store.get(&page_a, &handle).unwrap(), "secret");

        let mut forged = handle.clone();
        forged.generation = 2;
        assert_eq!(
            store.get(&page_a, &forged),
            Err(BufferError::GenerationMismatch)
        );
        let mut wrong_size = handle.clone();
        wrong_size.bytes += 1;
        assert_eq!(
            store.get(&page_a, &wrong_size),
            Err(BufferError::CorruptHandle)
        );
    }

    #[test]
    fn dropping_a_scope_releases_only_its_handles() {
        let mut store = BufferStore::new();
        let page_a = scope("page-a", 1);
        let page_b = scope("page-b", 1);
        let a = store.put(&page_a, "a").unwrap();
        let b = store.put(&page_b, "b").unwrap();

        assert_eq!(store.drop_scope(&page_a), 1);
        assert_eq!(store.used_bytes(&page_a), 0);
        assert_eq!(store.get(&page_a, &a), Err(BufferError::Missing));
        assert_eq!(store.get(&page_b, &b).unwrap(), "b");
        assert_eq!(store.drop_scope(&page_a), 0);
    }
}
