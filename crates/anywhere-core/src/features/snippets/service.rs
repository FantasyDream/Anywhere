//! Bounded module-owned snippet repository backed by ExtensionStorage.
use crate::core::storage::ExtensionStorage;
use crate::core::sync::lock_state;
use anyhow::{anyhow, ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) const KEY: &str = "items";
pub(crate) const MAX_SNIPPETS: usize = 200;
pub(crate) const MAX_TITLE_CHARS: usize = 120;
pub(crate) const MAX_KEYWORD_CHARS: usize = 64;
pub(crate) const MAX_BODY_BYTES: usize = 16 * 1024;
const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub keyword: String,
    pub body: String,
    #[serde(default)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoredSnippets {
    version: u32,
    items: Vec<Snippet>,
}

struct State {
    storage: Result<Arc<dyn ExtensionStorage>, String>,
    items: Vec<Snippet>,
    loaded: bool,
}

pub struct SnippetsService {
    state: Mutex<State>,
}

impl SnippetsService {
    pub fn pending(storage: Result<Arc<dyn ExtensionStorage>, String>) -> Self {
        Self {
            state: Mutex::new(State {
                storage,
                items: Vec::new(),
                loaded: false,
            }),
        }
    }

    pub fn refresh_binding(
        &self,
        storage: Result<Arc<dyn ExtensionStorage>, String>,
    ) -> Result<()> {
        let mut state = lock_state(&self.state, "snippets")?;
        state.storage = storage;
        let loaded = load_from_storage(&state.storage)?;
        state.items = loaded;
        state.loaded = true;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<Snippet>> {
        let mut state = lock_state(&self.state, "snippets")?;
        if !state.loaded {
            if let Ok(loaded) = load_from_storage(&state.storage) {
                state.items = loaded;
                state.loaded = true;
            }
        }
        Ok(state.items.clone())
    }

    pub fn get(&self, id: &str) -> Result<Option<Snippet>> {
        Ok(self.list()?.into_iter().find(|item| item.id == id))
    }

    pub fn save(&self, title: &str, keyword: &str, body: &str) -> Result<Snippet> {
        let title = title.trim();
        let keyword = keyword.trim().to_ascii_lowercase();
        let body = body.trim();
        ensure!(!title.is_empty(), "snippet title cannot be empty");
        ensure!(!body.is_empty(), "snippet body cannot be empty");
        ensure!(
            title.chars().count() <= MAX_TITLE_CHARS,
            "snippet title is too long"
        );
        ensure!(
            keyword.chars().count() <= MAX_KEYWORD_CHARS,
            "snippet keyword is too long"
        );
        ensure!(body.len() <= MAX_BODY_BYTES, "snippet body is too large");

        let mut state = lock_state(&self.state, "snippets")?;
        if !state.loaded {
            if let Ok(loaded) = load_from_storage(&state.storage) {
                state.items = loaded;
                state.loaded = true;
            }
        }
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let id = slug_id(title);
        let snippet = Snippet {
            id: id.clone(),
            title: title.to_owned(),
            keyword,
            body: body.to_owned(),
            updated_at_ms: now_ms,
        };
        let mut next = state.items.clone();
        if let Some(existing) = next.iter_mut().find(|item| item.id == id) {
            *existing = snippet.clone();
        } else {
            ensure!(next.len() < MAX_SNIPPETS, "snippet limit reached");
            next.insert(0, snippet.clone());
        }
        persist_to_storage(&state.storage, &next)?;
        state.items = next;
        state.loaded = true;
        Ok(snippet)
    }

    pub fn delete(&self, id: &str) -> Result<bool> {
        let mut state = lock_state(&self.state, "snippets")?;
        if !state.loaded {
            if let Ok(loaded) = load_from_storage(&state.storage) {
                state.items = loaded;
                state.loaded = true;
            }
        }
        let mut next = state.items.clone();
        let before = next.len();
        next.retain(|item| item.id != id);
        if next.len() == before {
            return Ok(false);
        }
        persist_to_storage(&state.storage, &next)?;
        state.items = next;
        state.loaded = true;
        Ok(true)
    }
}

fn slug_id(title: &str) -> String {
    let mut id = String::new();
    for ch in title.trim().chars().take(48) {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                id.push(lower);
            }
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    let trimmed = id.trim_matches('-');
    if trimmed.is_empty() {
        format!("snippet-{}", title.len())
    } else {
        trimmed.to_owned()
    }
}

fn load_from_storage(storage: &Result<Arc<dyn ExtensionStorage>, String>) -> Result<Vec<Snippet>> {
    let store = storage
        .as_ref()
        .map_err(|reason| anyhow!("snippet storage unavailable: {reason}"))?;
    let Some(bytes) = store.get(KEY)? else {
        return Ok(Vec::new());
    };
    let stored: StoredSnippets = serde_json::from_slice(&bytes)?;
    ensure!(
        stored.version == SCHEMA_VERSION,
        "unsupported snippets schema version {}",
        stored.version
    );
    ensure!(
        stored.items.len() <= MAX_SNIPPETS,
        "stored snippet count exceeds limit"
    );
    Ok(stored.items)
}

fn persist_to_storage(
    storage: &Result<Arc<dyn ExtensionStorage>, String>,
    items: &[Snippet],
) -> Result<()> {
    let store = storage
        .as_ref()
        .map_err(|reason| anyhow!("snippet storage unavailable: {reason}"))?;
    let payload = serde_json::to_vec(&StoredSnippets {
        version: SCHEMA_VERSION,
        items: items.to_vec(),
    })?;
    store.put(KEY, &payload)
}
