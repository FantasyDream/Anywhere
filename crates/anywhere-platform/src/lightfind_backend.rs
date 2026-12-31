//! Cross-platform zero-copy mmap filename search backend powered by `lightfind`.
//!
//! Indexes authorized roots into an on-disk binary database (`index.lfdb`) with a
//! bounded build memory budget and queries it directly via `memmap2` so the
//! resident heap stays minimal even on large directory trees.
use crate::{
    file_search, FileIndexResults, FileSearchBackend, FileSearchEngine, FileSearchHit,
    FileSearchOptions, FileSearchQuery,
};
use anyhow::{anyhow, Context, Result};
use lightfind::{
    builder::cleanup_orphan_staging_dirs,
    exclude::ExcludeRules,
    format::MmapDatabase,
    query::{search_database, SearchRequest},
    refresh::{refresh_database_with_options, RefreshOptions},
    scanner::{scan_roots_to_database, ScanOptions},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

const INDEX_FILE_NAME: &str = "index.lfdb";
const CONFIG_FILE_NAME: &str = "config.json";
const BUILD_MEMORY_BUDGET_MB: usize = 32;
const BUILD_CONCURRENCY: usize = 4;
const REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const MAX_RAW_CANDIDATE_FACTOR: usize = 4;

const HEAVY_CACHE_EXCLUDES: &[&str] = &[
    "*.app",
    "*.framework",
    "*.photoslibrary",
    ".git",
    ".hg",
    ".svn",
    ".cargo",
    ".rustup",
    ".cache",
    ".npm",
    ".pnpm-store",
    ".yarn",
    ".gradle",
    ".m2",
    ".ivy2",
    ".sbt",
    ".venv",
    "venv",
    ".tox",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".docker",
    ".orbstack",
    ".colima",
    ".local",
    ".Trash",
    ".cocoapods",
    ".pub-cache",
    ".android",
    ".nvm",
    ".pyenv",
    ".rbenv",
    ".sdkman",
    ".jdep",
    ".dartServer",
    "Pods",
    "DerivedData",
    "Caches",
    ".next",
    ".nuxt",
    ".turbo",
    ".parcel-cache",
    ".webpack",
    "__pycache__",
];

static GLOBAL_BACKEND: OnceLock<LightfindBackend> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PersistedIndexConfig {
    roots: Vec<PathBuf>,
    excluded_directory_names: Vec<String>,
    include_hidden: bool,
}

impl PersistedIndexConfig {
    fn from_options(roots: &[PathBuf], options: &FileSearchOptions) -> Self {
        let mut sorted_roots = roots.to_vec();
        sorted_roots.sort();
        sorted_roots.dedup();
        let mut excluded: Vec<String> = options
            .excluded_directory_names
            .iter()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        excluded.sort();
        excluded.dedup();
        Self {
            roots: sorted_roots,
            excluded_directory_names: excluded,
            include_hidden: options.include_hidden,
        }
    }
}

struct LoadedIndex {
    config: PersistedIndexConfig,
    database: Arc<MmapDatabase>,
    last_refreshed: Instant,
}

struct BackendState {
    data_dir: PathBuf,
    loaded: Mutex<Option<LoadedIndex>>,
    rebuilding: AtomicBool,
}

/// Platform-independent `lightfind` mmap search backend.
pub struct LightfindBackend {
    state: Arc<BackendState>,
}

impl LightfindBackend {
    /// Shared process-wide backend storing its mmap index under Anywhere's private config directory.
    pub fn global() -> &'static Self {
        GLOBAL_BACKEND.get_or_init(|| Self::with_data_dir(default_data_dir()))
    }

    /// Create a backend isolated to a specific data directory (useful for tests).
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        Self {
            state: Arc::new(BackendState {
                data_dir,
                loaded: Mutex::new(None),
                rebuilding: AtomicBool::new(false),
            }),
        }
    }

    fn ensure_database(
        &self,
        roots: &[PathBuf],
        options: &FileSearchOptions,
    ) -> Result<Arc<MmapDatabase>> {
        let desired = PersistedIndexConfig::from_options(roots, options);
        let mut should_refresh = false;
        {
            let guard = self
                .state
                .loaded
                .lock()
                .map_err(|_| anyhow!("lightfind index lock is poisoned"))?;
            if let Some(loaded) = guard.as_ref() {
                if loaded.config == desired {
                    if loaded.last_refreshed.elapsed() >= REFRESH_INTERVAL {
                        should_refresh = true;
                    }
                    let db = Arc::clone(&loaded.database);
                    drop(guard);
                    if should_refresh {
                        self.spawn_background_refresh(desired);
                    }
                    return Ok(db);
                }
            }
        }

        let db_path = self.state.data_dir.join(INDEX_FILE_NAME);
        let config_path = self.state.data_dir.join(CONFIG_FILE_NAME);
        std::fs::create_dir_all(&self.state.data_dir).with_context(|| {
            format!(
                "create lightfind index dir {}",
                self.state.data_dir.display()
            )
        })?;
        cleanup_orphan_staging_dirs(&db_path);

        let persisted_matches = read_persisted_config(&config_path).is_some_and(|c| c == desired);
        let database = if persisted_matches && db_path.is_file() {
            match MmapDatabase::open(&db_path) {
                Ok(db) => {
                    should_refresh = true;
                    Arc::new(db)
                }
                Err(_) => build_database(&db_path, &config_path, &desired)?,
            }
        } else {
            build_database(&db_path, &config_path, &desired)?
        };

        {
            let mut guard = self
                .state
                .loaded
                .lock()
                .map_err(|_| anyhow!("lightfind index lock is poisoned"))?;
            *guard = Some(LoadedIndex {
                config: desired.clone(),
                database: Arc::clone(&database),
                last_refreshed: Instant::now(),
            });
        }
        if should_refresh {
            self.spawn_background_refresh(desired);
        }
        Ok(database)
    }

    fn spawn_background_refresh(&self, desired: PersistedIndexConfig) {
        if self
            .state
            .rebuilding
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let state = Arc::clone(&self.state);
        let _ = std::thread::Builder::new()
            .name("anywhere-lightfind-refresh".into())
            .spawn(move || {
                struct ResetFlag<'a>(&'a AtomicBool);
                impl Drop for ResetFlag<'_> {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                let _reset = ResetFlag(&state.rebuilding);
                let db_path = state.data_dir.join(INDEX_FILE_NAME);
                let excludes = build_exclude_rules(&desired);
                let refresh_options = RefreshOptions {
                    concurrency: BUILD_CONCURRENCY,
                    memory_budget_mb: BUILD_MEMORY_BUDGET_MB,
                    background: true,
                    ..RefreshOptions::default()
                };
                if refresh_database_with_options(&db_path, &excludes, &refresh_options).is_ok() {
                    if let Ok(reopened) = MmapDatabase::open(&db_path) {
                        if let Ok(mut guard) = state.loaded.lock() {
                            if let Some(loaded) = guard.as_mut() {
                                if loaded.config == desired {
                                    loaded.database = Arc::new(reopened);
                                    loaded.last_refreshed = Instant::now();
                                }
                            }
                        }
                    }
                }
            });
    }
}

impl FileSearchBackend for LightfindBackend {
    fn engine(&self) -> FileSearchEngine {
        FileSearchEngine::Lightfind
    }

    fn is_available(&self) -> bool {
        true
    }

    fn search(
        &self,
        query: &FileSearchQuery<'_>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<FileIndexResults> {
        if cancelled() || query.limit == 0 {
            return Ok(FileIndexResults::default());
        }
        let roots = file_search::normalize_roots(query.roots)?;
        let database = self.ensure_database(&roots, query.options)?;
        if cancelled() {
            return Ok(FileIndexResults::default());
        }
        let raw_cap = query
            .limit
            .saturating_mul(MAX_RAW_CANDIDATE_FACTOR)
            .max(query.limit);
        let request = SearchRequest {
            query: query.text.to_owned(),
            limit: raw_cap,
            ..SearchRequest::default()
        };
        let response = search_database(&database, &request);
        let mut seen = BTreeSet::new();
        let mut hits = Vec::with_capacity(query.limit.min(response.hits.len()));
        for hit in response.hits {
            if cancelled() {
                break;
            }
            let path = Path::new(&hit.path);
            let Some(accepted) = accept_in_any_root(path, query.options, &roots) else {
                continue;
            };
            if seen.insert(accepted.path.clone()) {
                hits.push(accepted);
                if hits.len() >= query.limit {
                    break;
                }
            }
        }
        database.advise_dontneed();
        Ok(FileIndexResults {
            truncated: response.total > hits.len() || hits.len() >= query.limit,
            hits,
        })
    }
}

fn default_data_dir() -> PathBuf {
    crate::paths::configuration_directory()
        .unwrap_or_else(std::env::temp_dir)
        .join("Anywhere")
        .join("lightfind-index")
}

fn read_persisted_config(path: &Path) -> Option<PersistedIndexConfig> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn build_exclude_rules(config: &PersistedIndexConfig) -> ExcludeRules {
    let mut rules = ExcludeRules::with_defaults();
    rules.exclude_hidden = !config.include_hidden;
    for name in file_search::NOISE_DIRECTORIES
        .iter()
        .chain(HEAVY_CACHE_EXCLUDES.iter())
    {
        if name.contains('*') || name.contains('?') {
            rules.add_wildcard(name);
        } else {
            rules.add_basename(name);
        }
    }
    for excluded in &config.excluded_directory_names {
        if excluded.contains('*') || excluded.contains('?') {
            rules.add_wildcard(excluded);
        } else {
            rules.add_basename(excluded);
        }
    }
    rules
}

fn build_database(
    db_path: &Path,
    config_path: &Path,
    config: &PersistedIndexConfig,
) -> Result<Arc<MmapDatabase>> {
    let excludes = build_exclude_rules(config);
    let scan_options = ScanOptions {
        concurrency: BUILD_CONCURRENCY,
        memory_budget_mb: BUILD_MEMORY_BUDGET_MB,
        background: true,
    };
    scan_roots_to_database(db_path, &config.roots, &excludes, &scan_options)
        .map_err(|error| anyhow!("build lightfind database: {error}"))?;
    if let Ok(bytes) = serde_json::to_vec(config) {
        let _ = crate::private_storage::replace_file(config_path, &bytes);
    }
    let database =
        MmapDatabase::open(db_path).map_err(|error| anyhow!("open lightfind database: {error}"))?;
    Ok(Arc::new(database))
}

fn accept_in_any_root(
    path: &Path,
    options: &FileSearchOptions,
    roots: &[PathBuf],
) -> Option<FileSearchHit> {
    roots
        .iter()
        .find_map(|root| file_search::accept_path(path, options, root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn query_for<'a>(
        text: &'a str,
        roots: &'a [PathBuf],
        options: &'a FileSearchOptions,
    ) -> FileSearchQuery<'a> {
        FileSearchQuery {
            text,
            roots,
            limit: 20,
            options,
            timeout: Duration::from_secs(5),
        }
    }

    #[test]
    fn indexes_and_searches_filenames_including_unicode() {
        let root = tempfile::tempdir().expect("temp root");
        let index_dir = tempfile::tempdir().expect("temp index dir");
        let report_path = root.path().join("quarterly-report.txt");
        let cjk_path = root.path().join("年度总结.md");
        fs::write(&report_path, "body").expect("write report");
        fs::write(&cjk_path, "body").expect("write cjk");

        let backend = LightfindBackend::with_data_dir(index_dir.path().to_path_buf());
        let roots = vec![root.path().to_path_buf()];
        let options = FileSearchOptions {
            roots: roots.clone(),
            engine: FileSearchEngine::Lightfind,
            ..FileSearchOptions::default()
        };

        let by_ascii = backend
            .search(&query_for("quarterly", &roots, &options), &|| false)
            .expect("ascii search");
        assert_eq!(by_ascii.hits.len(), 1);
        assert_eq!(
            by_ascii.hits[0].path,
            report_path.canonicalize().expect("canonical report")
        );

        let by_cjk = backend
            .search(&query_for("年度", &roots, &options), &|| false)
            .expect("cjk search");
        assert_eq!(by_cjk.hits.len(), 1);
        assert_eq!(
            by_cjk.hits[0].path,
            cjk_path.canonicalize().expect("canonical cjk")
        );
    }

    #[test]
    fn respects_excluded_directories_and_hidden_files() {
        let root = tempfile::tempdir().expect("temp root");
        let index_dir = tempfile::tempdir().expect("temp index dir");
        let visible = root.path().join("needle-visible.txt");
        let hidden = root.path().join(".needle-hidden.txt");
        let skipped_dir = root.path().join("ignored_folder");
        fs::create_dir_all(&skipped_dir).expect("create ignored_folder");
        let skipped = skipped_dir.join("needle-ignored.txt");
        fs::write(&visible, "ok").expect("write visible");
        fs::write(&hidden, "ok").expect("write hidden");
        fs::write(&skipped, "ok").expect("write skipped");

        let backend = LightfindBackend::with_data_dir(index_dir.path().to_path_buf());
        let roots = vec![root.path().to_path_buf()];
        let options = FileSearchOptions {
            roots: roots.clone(),
            excluded_directory_names: vec!["ignored_folder".to_owned()],
            engine: FileSearchEngine::Lightfind,
            include_hidden: false,
            search_contents: false,
            restrict_to_roots: true,
        };

        let results = backend
            .search(&query_for("needle", &roots, &options), &|| false)
            .expect("filtered search");
        let paths: Vec<PathBuf> = results.hits.into_iter().map(|hit| hit.path).collect();
        assert_eq!(
            paths,
            vec![visible.canonicalize().expect("canonical visible")]
        );
    }

    #[test]
    fn lightfind_is_default_and_legacy_engines_deserialize_to_lightfind() {
        assert_eq!(
            crate::default_file_search_engine(),
            FileSearchEngine::Lightfind
        );
        assert_eq!(
            crate::supported_file_search_engines(),
            &[FileSearchEngine::Lightfind, FileSearchEngine::Ripgrep]
        );
        for legacy in [
            "\"anything\"",
            "\"system_index\"",
            "\"systemIndex\"",
            "\"everything\"",
            "\"combined\"",
            "\"auto\"",
            "\"direct_scan\"",
            "\"direct\"",
        ] {
            let parsed: FileSearchEngine = serde_json::from_str(legacy).expect("legacy engine");
            assert_eq!(parsed, FileSearchEngine::Lightfind, "legacy={legacy}");
        }
        let ripgrep: FileSearchEngine =
            serde_json::from_str("\"ripgrep\"").expect("ripgrep engine");
        assert_eq!(ripgrep, FileSearchEngine::Ripgrep);
    }
}
