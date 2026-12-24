use super::LauncherView;
use std::sync::atomic::{AtomicU64, Ordering};

static WEBVIEW_CREATED_COUNT: AtomicU64 = AtomicU64::new(0);

/// Returns the total number of native WebView instances constructed in this process.
pub fn webview_creation_count() -> u64 {
    WEBVIEW_CREATED_COUNT.load(Ordering::Acquire)
}

#[cfg(feature = "legacy-webview")]
pub(in crate::launcher::view) fn record_webview_creation() {
    WEBVIEW_CREATED_COUNT.fetch_add(1, Ordering::AcqRel);
}

/// Snapshot of runtime observability counters used by acceptance tests and probes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ViewObservabilityCounters {
    pub webview_created_count: u64,
    pub focus_transitions: u64,
    pub loaded_file_pages: usize,
    pub loaded_file_candidates: usize,
    pub icon_cache_entries: usize,
    pub icon_cache_inflight: usize,
}

impl LauncherView {
    pub fn observability_counters(&self) -> ViewObservabilityCounters {
        ViewObservabilityCounters {
            webview_created_count: webview_creation_count(),
            focus_transitions: self.focus_transitions.get(),
            loaded_file_pages: self.model.loaded_file_page_count(),
            loaded_file_candidates: self.model.loaded_file_candidate_count(),
            icon_cache_entries: self.icons.cache.len(),
            icon_cache_inflight: self.icons.requested.len(),
        }
    }

    pub(super) fn record_focus_transition(&self) {
        self.focus_transitions
            .set(self.focus_transitions.get().wrapping_add(1));
    }
}
