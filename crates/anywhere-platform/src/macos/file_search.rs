//! macOS file search orchestration across Lightfind and Ripgrep.
use crate::{
    file_search::{self, RipgrepBackend},
    FileIndexResults, FileSearchBackend, FileSearchEngine, FileSearchOptions,
};
use anyhow::Result;
use std::{path::PathBuf, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(2);

pub(super) fn search_provisional(
    query: &str,
    roots: &[PathBuf],
    options: &FileSearchOptions,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<FileIndexResults> {
    let Some(request) =
        file_search::provisional_query(query, roots, options, TIMEOUT, 2, cancelled)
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
