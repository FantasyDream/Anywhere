//! Windows file search orchestration across Everything, Windows Search, Ripgrep, and Direct Scan.
use super::{everything::EverythingBackend, windows_search::WindowsSearchBackend};
use crate::{
    file_search::{self, RipgrepBackend},
    FileIndexResults, FileSearchBackend, FileSearchEngine, FileSearchOptions, FileSearchQuery,
};
use anyhow::Result;
use std::{path::PathBuf, time::Duration};

pub(crate) const SUPPORTED_ENGINES: &[FileSearchEngine] = &[
    FileSearchEngine::Combined,
    FileSearchEngine::Everything,
    FileSearchEngine::SystemIndex,
    FileSearchEngine::Ripgrep,
    FileSearchEngine::DirectScan,
];

pub(crate) const DEFAULT_ENGINE: FileSearchEngine = FileSearchEngine::Combined;

const INDEX_TIMEOUT: Duration = Duration::from_millis(1500);
const COMBINED_RIPGREP_TIMEOUT: Duration = Duration::from_millis(1200);

pub(super) fn search_provisional(
    query: &str,
    roots: &[PathBuf],
    options: &FileSearchOptions,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<FileIndexResults> {
    let Some(request) =
        file_search::provisional_query(query, roots, options, INDEX_TIMEOUT, 1, cancelled)
    else {
        return Ok(FileIndexResults::default());
    };
    match options.engine {
        FileSearchEngine::DirectScan => Ok(FileIndexResults::default()),
        FileSearchEngine::Everything => EverythingBackend.search(&request, cancelled),
        FileSearchEngine::SystemIndex => WindowsSearchBackend.search(&request, cancelled),
        FileSearchEngine::Ripgrep => RipgrepBackend.search(&request, cancelled),
        FileSearchEngine::Combined => search_combined(&request, cancelled),
    }
}

fn search_combined(
    request: &FileSearchQuery<'_>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<FileIndexResults> {
    // 1. Prefer Everything when running: instant NTFS index covering arbitrary scopes.
    if EverythingBackend.is_available() {
        if let Ok(results) = EverythingBackend.search(request, cancelled) {
            if !results.hits.is_empty() || cancelled() {
                return Ok(results);
            }
        }
    }
    if cancelled() {
        return Ok(FileIndexResults::default());
    }
    // 2. Query native Windows Search index and Ripgrep concurrently when available.
    let has_rg = RipgrepBackend.is_available();
    if !has_rg {
        return WindowsSearchBackend.search(request, cancelled);
    }
    file_search::search_pair(
        (&WindowsSearchBackend, request),
        (
            &RipgrepBackend,
            &FileSearchQuery {
                timeout: COMBINED_RIPGREP_TIMEOUT,
                ..*request
            },
        ),
        cancelled,
    )
}
