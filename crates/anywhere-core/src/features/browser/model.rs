//! Shared domain models for Chrome/Edge Tabs, Bookmarks, and History views.
use anyhow::Result;
use anywhere_platform::{BrowserKind, BrowserProfile, BrowserTabTarget};
use serde::{Deserialize, Serialize};
use std::sync::{atomic::AtomicBool, Arc};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserMode {
    Tabs,
    Bookmarks,
    History,
}

impl BrowserMode {
    pub const ALL: [Self; 3] = [Self::Tabs, Self::Bookmarks, Self::History];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Tabs => "tabs",
            Self::Bookmarks => "bookmarks",
            Self::History => "history",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tabs" => Some(Self::Tabs),
            "bookmarks" => Some(Self::Bookmarks),
            "history" => Some(Self::History),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserWorkbenchInput {
    pub browser: BrowserKind,
    pub mode: BrowserMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserEntryKind {
    Tab,
    Bookmark,
    History,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserProfileSummary {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserItem {
    pub id: String,
    pub kind: BrowserEntryKind,
    pub browser: BrowserKind,
    pub title: String,
    pub url: String,
    pub subtitle: String,
    pub location_label: String,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub active: bool,
    pub incognito: bool,
    pub visit_count: i64,
    pub timestamp_ms: i64,
    pub tab_target: Option<BrowserTabTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum BrowserAvailabilityState {
    Ready,
    NotRunning,
    PermissionDenied,
    UnsupportedPlatform,
    NoProfiles,
    Disabled,
    Unavailable { reason: String },
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserWorkbenchSnapshot {
    pub revision: u64,
    pub browser: BrowserKind,
    pub mode: BrowserMode,
    pub query: String,
    pub availability: BrowserAvailabilityState,
    pub truncated: bool,
    pub warnings: Vec<String>,
    pub profiles: Vec<BrowserProfileSummary>,
    pub selected_profile_id: Option<String>,
    pub items: Vec<BrowserItem>,
}

#[derive(Debug, Clone)]
pub struct BrowserQueryRequest {
    pub session: u64,
    pub revision: u64,
    pub browser: BrowserKind,
    pub mode: BrowserMode,
    pub profile_id: Option<String>,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserHistoryHit {
    pub browser: BrowserKind,
    pub profile_id: String,
    pub profile_name: String,
    pub title: String,
    pub url: String,
    pub visit_count: i64,
    pub last_visit_unix_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserHistoryQueryResult {
    pub hits: Vec<BrowserHistoryHit>,
    pub truncated: bool,
    pub warnings: Vec<String>,
}

/// Narrow domain port implemented by `persistence::browser_history`.
pub trait BrowserHistoryReader: Send + Sync {
    fn query_history(
        &self,
        profiles: &[BrowserProfile],
        query: &str,
        limit: usize,
        cancelled: Arc<AtomicBool>,
    ) -> Result<BrowserHistoryQueryResult>;
}
