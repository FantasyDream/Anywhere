//! Clipboard History and Shelf interaction and async ordering regressions.
use super::*;

mod async_results;
mod interaction;

pub(super) fn clipboard_snapshot(ids: &[i64]) -> crate::host::ClipboardSnapshot {
    crate::host::ClipboardSnapshot {
        recording: false,
        recording_enabled: false,
        available: true,
        paused_until_ms: None,
        retention_days: 30,
        storage_usage: Some((ids.len() as u32, 0)),
        notice: None,
        items: ids
            .iter()
            .map(|id| crate::host::ClipboardItem {
                id: *id,
                summary: format!("entry {id}"),
                kind: "text".to_owned(),
                copied_at_ms: 0,
                byte_count: 1,
            })
            .collect(),
    }
}
