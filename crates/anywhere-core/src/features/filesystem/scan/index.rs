//! Verify a provisional filename result batch against the shared query and scope.
use super::{scope::ScanScope, RankedHit, ScanStore};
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
        let Some((roots, results)) = self
            .scope
            .provisional_batch(platform, text, options, cancelled)?
        else {
            return Ok(Vec::new());
        };
        Ok(self.verify_index_hits_in_roots(results.hits, &roots, cancelled))
    }
}

impl ScanScope {
    fn provisional_batch(
        &self,
        platform: &dyn FileSearchHost,
        text: &str,
        options: &FileSearchOptions,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Option<(Vec<std::path::PathBuf>, anywhere_platform::FileIndexResults)>> {
        let mut roots = self.canonical_configured_roots()?;
        if roots.is_empty() || cancelled() {
            return Ok(None);
        }
        let results = platform.search_provisional(text.trim(), &roots, options, cancelled)?;
        if self.options.restrict_to_roots {
            let current = self.canonical_configured_roots()?;
            roots.retain(|root| current.contains(root));
        }
        Ok(Some((roots, results)))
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
    let Some((roots, results)) = scope.provisional_batch(platform, trimmed, options, cancelled)?
    else {
        return Ok(Vec::new());
    };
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
