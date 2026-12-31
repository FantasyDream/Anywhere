//! Counts requested Rust heap bytes in isolated fixtures. Excludes C/SQLite, VM,
//! GPUI, GPU and allocator overhead; this is not process RSS or footprint.
use anyhow::{ensure, Result};
use anywhere_core::core::{
    action::matcher::ActionMatcher,
    search::{candidate::deduplicate_actions, query::Query},
    session::facts::SessionFacts,
};
use anywhere_core::{
    features::{
        application_history::{model::*, service::HistoryService},
        clipboard::history::HistoryRepository,
    },
    persistence::{clipboard::SqliteHistoryRepository, module_storage::ModuleStorageHost},
};
use anywhere_platform::clipboard::{ClipboardFormat, ClipboardPayload};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};
#[path = "support/actions.rs"]
mod actions;
#[path = "support/heap.rs"]
mod heap;
use heap::{live, peak, start};

struct Source;
impl SourceLoader for Source {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        vec![SourceDescriptor {
            id: "bench".into(),
            title: "Synthetic".into(),
            file_hint: String::new(),
            applications: vec!["bench.app".into()],
            action: SourceAction {
                title: "History".into(),
                localized_titles: Default::default(),
                aliases: vec![],
            },
            built_in: false,
        }]
    }
    fn detect(&self, _: &str) -> Option<PathBuf> {
        Some("/synthetic/source.json".into())
    }
    fn read(&self, _: &SourcePreference, _: Cancelled) -> Result<Vec<Entry>> {
        Ok((0..1024)
            .map(|i| Entry {
                key: i.to_string(),
                title: format!("Project {i}"),
                target: Target::Directory {
                    path: PathBuf::from(format!("/synthetic/{}/{i}", "x".repeat(1000))),
                },
                last_used_at: None,
            })
            .collect())
    }
}
fn action_heap() -> Result<(usize, usize)> {
    let (registry, contexts) = actions::menu()?;
    let facts = SessionFacts::default();
    let matcher = ActionMatcher::new(&registry, &|_, _| Default::default(), &facts, 1000, |_| 0);
    let base = start();
    let mut rows = matcher.match_actions(&Query::default(), &contexts);
    let matching_peak = peak(base);
    let base = start();
    deduplicate_actions(&mut rows);
    let dedup_peak = peak(base);
    ensure!(rows.len() == 1000);
    Ok((matching_peak, dedup_peak))
}

fn main() -> Result<()> {
    let (matching_peak, dedup_peak) = action_heap()?;
    let root = tempfile::tempdir()?;
    let mut repo = SqliteHistoryRepository::open(&root.path().join("clipboard.sqlite3"))?;
    let payload = ClipboardPayload {
        formats: vec![ClipboardFormat {
            name: "application/synthetic".into(),
            data: vec![42; 16 * 1024 * 1024],
        }],
    };
    let id = repo.record_payload(&payload, 1)?.unwrap();
    let base = start();
    ensure!(repo.record_payload(&payload, 2)? == Some(id));
    let clipboard_peak = peak(base);
    drop(payload);
    let rich = ClipboardPayload {
        formats: vec![ClipboardFormat {
            name: "text/html".into(),
            data: vec![b'A'; 16 * 1024 * 1024],
        }],
    };
    let base = start();
    ensure!(repo.record_payload(&rich, 3)?.is_some());
    let rich_peak = peak(base);
    drop(repo);
    drop(rich);
    let storage = ModuleStorageHost::open(&root.path().join("modules.sqlite3"))?.bind("history")?;
    let service = HistoryService::new(Ok(storage), Arc::new(Source))
        .with_installed_applications(["bench.app".into()]);
    let owner = service.open_session()?;
    let base = start();
    let result = service.search(owner, "", "bench")?;
    let history_peak = peak(base);
    ensure!(result.items.len() == 1024);
    let history_live = live(base);
    drop(result);
    service.cancel_session(owner);
    let history_idle = live(base);
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "scope":"Requested Rust heap bytes only; excludes SQLite/C allocations, allocator overhead, VM, OS, GPUI and GPU. Not RSS or physical footprint.",
            "distinct_actions":1000,"matching_peak_extra_bytes":matching_peak,
            "dedup_peak_extra_bytes":dedup_peak,
            "clipboard_payload_bytes":16*1024*1024,"duplicate_clipboard_peak_extra_bytes":clipboard_peak,
            "rich_clipboard_insert_peak_extra_bytes":rich_peak,
            "history_entries":1024,"history_query_peak_extra_bytes":history_peak,
            "history_result_and_service_live_extra_bytes":history_live,"history_after_result_drop_and_cancel_extra_bytes":history_idle,
        }))?
    );
    Ok(())
}
