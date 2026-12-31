//! Windows file search orchestration across Lightfind and Ripgrep.
use crate::{
    file_search::{self, RipgrepBackend},
    FileIndexResults, FileSearchBackend, FileSearchEngine, FileSearchOptions,
};
use anyhow::Result;
use std::{path::PathBuf, time::Duration};

const INDEX_TIMEOUT: Duration = Duration::from_millis(1500);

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
        FileSearchEngine::Lightfind => {
            crate::LightfindBackend::global().search(&request, cancelled)
        }
        FileSearchEngine::Ripgrep => RipgrepBackend.search(&request, cancelled),
    }
}
