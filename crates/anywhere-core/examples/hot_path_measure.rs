//! Isolated CPU/storage fixtures; never reads native menus or the user's clipboard.
use anyhow::Result;
use anywhere_core::{
    core::{
        action::matcher::ActionMatcher,
        context::{ContextValue, ResolvedContext},
        search::{candidate::deduplicate_actions, engine::ActionSearch, query::Query},
        session::facts::SessionFacts,
    },
    features::clipboard::history::HistoryRepository,
    persistence::clipboard::SqliteHistoryRepository,
};
use anywhere_platform::clipboard::{ClipboardFormat, ClipboardPayload};
use anywhere_protocol::ContextSource;
use serde_json::{json, Value};
use std::time::Instant;

#[path = "support/actions.rs"]
mod actions;

fn measure(mut operation: impl FnMut() -> Result<()>) -> Result<Value> {
    let mut samples = Vec::new();
    for index in 0..110 {
        let started = Instant::now();
        operation()?;
        if index >= 10 {
            samples.push(started.elapsed().as_nanos() as u64);
        }
    }
    samples.sort_unstable();
    Ok(json!({
        "samples": samples.len(),
        "max_us": samples[99] as f64 / 1000.,
        "p50_us": samples[50] as f64 / 1000.,
        "p95_us": samples[94] as f64 / 1000.,
    }))
}
fn main() -> Result<()> {
    let (registry, contexts) = actions::menu()?;
    let facts = SessionFacts::default();
    let usage = |_: &str, _: &str| Default::default();
    let matcher = ActionMatcher::new(&registry, &usage, &facts, 1000, |_| 0);
    let mut matching = Vec::new();
    for text in ["example operation", "operation", "missing"] {
        let query = Query::parse(text);
        let expected = if text == "missing" { 0 } else { 1000 };
        let timing = measure(|| {
            let rows = matcher.match_actions(std::hint::black_box(&query), &contexts);
            anyhow::ensure!(rows.len() == expected, "unexpected matching results");
            std::hint::black_box(rows);
            Ok(())
        })?;
        matching.push(json!({"query":text,"timing":timing}));
    }
    let clipboard = [ResolvedContext::new(
        anywhere_protocol::TEXT,
        ContextValue::Text("x".repeat(128 * 1024).into()),
        ContextSource::Clipboard,
        "synthetic",
    )];
    let empty = Query::default();
    let large_text = measure(|| {
        let rows = matcher.match_actions(&empty, &clipboard);
        anyhow::ensure!(rows.len() == 1000);
        std::hint::black_box(rows);
        Ok(())
    })?;
    let mut distinct = matcher.match_actions(&empty, &contexts);
    let measure_distinct = |rows: &mut Vec<_>| {
        measure(|| {
            deduplicate_actions(std::hint::black_box(rows));
            anyhow::ensure!(rows.len() == 1000);
            Ok(())
        })
    };
    let distinct_actions = measure_distinct(&mut distinct)?;
    // Simulate nonuniform usage ranks, independent of registry iteration order.
    for i in 0..distinct.len() {
        distinct.swap(i, (i * 137 + 53) % 1000);
    }
    let shuffled = measure_distinct(&mut distinct)?;
    let search = ActionSearch::new(&registry, &usage, &facts, 1000, |_| 0);
    let query = Query::parse("operation");
    let ranked = measure(|| {
        let rows = search.search(&query, &contexts, &[]).candidates;
        anyhow::ensure!(rows.len() == 1000);
        std::hint::black_box(rows);
        Ok(())
    })?;
    let root = tempfile::tempdir()?;
    let mut history = SqliteHistoryRepository::open(&root.path().join("fixture.sqlite3"))?;
    let payload = ClipboardPayload {
        formats: vec![ClipboardFormat {
            name: "public.png".into(),
            data: vec![42; 2 * 1024 * 1024],
        }],
    };
    let id = history.record_payload(&payload, 1)?.unwrap();
    let duplicate = measure(|| {
        anyhow::ensure!(history.record_payload(std::hint::black_box(&payload), 2)? == Some(id));
        Ok(())
    })?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "scope":"Release Rust matcher and isolated SQLite duplicate capture; excludes OS, GPUI, GPU and process memory",
            "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "menu_actions":1000,"clipboard_bytes":2*1024*1024,
            "deduplicate_distinct": distinct_actions,
            "deduplicate_shuffled": shuffled, "ranked_with_text_fallback": ranked,
            "text_bytes":128*1024,"large_text":large_text,"matching":matching,"duplicate_clipboard":duplicate,
        }))?
    );
    Ok(())
}
