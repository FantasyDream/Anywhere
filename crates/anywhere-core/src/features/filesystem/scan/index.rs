//! Verify a provisional filename result batch against the shared query and scope.
use super::{RankedHit, ScanStore};
use anyhow::Result;
use anywhere_platform::{FileSearchHost, FileSearchOptions};

impl ScanStore {
    pub(in crate::features::filesystem) fn provisional_hits(
        &self,
        platform: &dyn FileSearchHost,
        text: &str,
        options: &FileSearchOptions,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<RankedHit>> {
        let roots: Vec<_> = self
            .scope
            .configured_roots()?
            .into_iter()
            .filter_map(|root| root.canonicalize().ok().filter(|path| path.is_dir()))
            .collect();
        if roots.is_empty() {
            return Ok(Vec::new());
        }
        let results = platform.search_provisional(text.trim(), &roots, options, cancelled)?;
        Ok(self.verify_index_hits(results.hits, cancelled))
    }

    #[cfg(test)]
    pub(in crate::features::filesystem) fn provisional_index_hits(
        &self,
        index: &dyn anywhere_platform::FileSearchIndex,
        text: &str,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<RankedHit>> {
        let roots: Vec<_> = self
            .scope
            .configured_roots()?
            .into_iter()
            .filter_map(|root| root.canonicalize().ok().filter(|path| path.is_dir()))
            .collect();
        if roots.is_empty() {
            return Ok(Vec::new());
        }
        let results = index.search_index(text.trim(), &roots, cancelled)?;
        Ok(self.verify_index_hits(results.hits, cancelled))
    }
}

pub(in crate::features::filesystem) fn home_provisional_hits(
    platform: &dyn FileSearchHost,
    text: &str,
    options: &FileSearchOptions,
    max_hits: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<RankedHit>> {
    if max_hits == 0 || cancelled() {
        return Ok(Vec::new());
    }
    let trimmed = text.trim();
    let scope = super::scope::ScanScope::new(options.clone(), false, None);
    let roots: Vec<_> = scope
        .configured_roots()?
        .into_iter()
        .filter_map(|root| root.canonicalize().ok().filter(|path| path.is_dir()))
        .collect();
    if roots.is_empty() || cancelled() {
        return Ok(Vec::new());
    }
    let results = platform.search_provisional(trimmed, &roots, options, cancelled)?;
    let query = super::NameQuery::new(trimmed, anywhere_protocol::FileSearchFilter::All);
    let mut ranked = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for hit in results.hits {
        if cancelled() {
            break;
        }
        if !seen.insert(hit.path.clone()) || scope.validate_index_hit(&hit, &roots).is_none() {
            continue;
        }
        if let Some(scored) = query.rank(&hit.path, hit.is_directory) {
            ranked.push(scored);
        }
    }
    ranked.sort_by(RankedHit::compare);
    ranked.truncate(max_hits);
    Ok(ranked)
}
