//! Query-local scope preparation and independent verification of provisional index hits.
use super::{query::insert_top, RankedHit, ScanStore, PAGE_SIZE};
use anyhow::{bail, Context, Result};
use anywhere_platform::{FileSearchHit, FileSearchOptions};
use std::path::{Component, Path, PathBuf};

pub(super) struct ScanScope {
    pub(super) options: FileSearchOptions,
    pub(super) canonical_roots: Vec<PathBuf>,
    pub(super) system_exclusions: anywhere_platform::search_exclusions::SearchExclusions,
    pub(super) direct_only: bool,
    pub(super) exact_path: Option<PathBuf>,
}
impl ScanScope {
    pub(super) fn new(
        options: FileSearchOptions,
        direct_only: bool,
        exact_path: Option<PathBuf>,
    ) -> Self {
        let canonical_roots = options
            .roots
            .iter()
            .filter_map(|root| root.canonicalize().ok())
            .collect();
        Self {
            system_exclusions: anywhere_platform::search_exclusions::SearchExclusions::for_search(
                &options.roots,
            ),
            options,
            canonical_roots,
            direct_only,
            exact_path,
        }
    }
    pub(super) fn authorized_link_target(&self, path: &Path) -> bool {
        !self.options.restrict_to_roots
            || path.canonicalize().is_ok_and(|target| {
                if self.canonical_roots.len() == self.options.roots.len() {
                    self.canonical_roots
                        .iter()
                        .zip(&self.options.roots)
                        .any(|(canonical, raw)| {
                            !raw.symlink_metadata()
                                .is_ok_and(|meta| meta.file_type().is_symlink())
                                && target.starts_with(canonical)
                        })
                } else {
                    self.options.roots.iter().any(|root| {
                        !root
                            .symlink_metadata()
                            .is_ok_and(|meta| meta.file_type().is_symlink())
                            && root
                                .canonicalize()
                                .is_ok_and(|root| target.starts_with(root))
                    })
                }
            })
    }
    pub(super) fn canonical_configured_roots(&self) -> Result<Vec<PathBuf>> {
        let explicit = !self.options.roots.is_empty();
        Ok(self
            .configured_roots()?
            .into_iter()
            .filter(|root| {
                !explicit
                    || !root
                        .symlink_metadata()
                        .is_ok_and(|meta| meta.file_type().is_symlink())
            })
            .filter_map(|root| root.canonicalize().ok().filter(|path| path.is_dir()))
            .collect())
    }

    pub(super) fn configured_roots(&self) -> Result<Vec<PathBuf>> {
        if self.options.roots.is_empty() {
            Ok(vec![
                anywhere_platform::paths::home_directory().context("home directory unavailable")?
            ])
        } else {
            Ok(self.options.roots.clone())
        }
    }
}
impl ScanStore {
    #[cfg(test)]
    pub fn verify_index_hits(
        &self,
        hits: Vec<FileSearchHit>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Vec<RankedHit> {
        let roots = self.scope.canonical_configured_roots().unwrap_or_default();
        self.verify_index_hits_in_roots(hits, &roots, cancelled)
    }

    pub(super) fn verify_index_hits_in_roots(
        &self,
        hits: Vec<FileSearchHit>,
        roots: &[PathBuf],
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Vec<RankedHit> {
        let mut top = Vec::with_capacity(PAGE_SIZE + 1);
        let mut seen = std::collections::BTreeSet::new();
        for hit in hits.into_iter().take(PAGE_SIZE) {
            if cancelled() {
                break;
            }
            if !seen.insert(hit.path.clone()) {
                continue;
            }
            if let Some(ranked) = self.rank_index_hit(&hit, roots) {
                insert_top(&mut top, ranked);
            }
        }
        top
    }

    pub(super) fn rank_index_hit(
        &self,
        hit: &FileSearchHit,
        roots: &[PathBuf],
    ) -> Option<RankedHit> {
        if hit.path.starts_with(self.workspace()) {
            return None;
        }
        let ranked = self.query.rank(&hit.path, hit.is_directory)?;
        self.scope.validate_index_hit(hit, roots)?;
        Some(ranked)
    }
}

impl ScanScope {
    pub(super) fn validate_index_hit(&self, hit: &FileSearchHit, roots: &[PathBuf]) -> Option<()> {
        if self.system_exclusions.excludes(&hit.path, hit.is_directory) {
            return None;
        }
        let in_scope = roots.iter().any(|root| {
            let Ok(relative) = hit.path.strip_prefix(root) else {
                return false;
            };
            relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
                && path_components_allowed(
                    &self.options,
                    root,
                    &hit.path,
                    hit.is_directory,
                    relative,
                )
        });
        if !in_scope || !self.authorized_link_target(&hit.path) {
            return None;
        }
        let kind = hit.path.symlink_metadata().ok()?.file_type();
        if kind.is_dir() != hit.is_directory
            || !(kind.is_dir() || kind.is_file() || kind.is_symlink())
        {
            return None;
        }
        if self.options.restrict_to_roots {
            let directory = if kind.is_dir() {
                &hit.path
            } else {
                hit.path.parent()?
            };
            std::fs::read_dir(directory).ok()?;
        }
        Some(())
    }
}

fn path_components_allowed(
    options: &FileSearchOptions,
    root: &Path,
    target: &Path,
    is_directory: bool,
    relative: &Path,
) -> bool {
    let mut path = root.to_owned();
    for name in relative.iter() {
        path.push(name);
        if !options.include_hidden
            && anywhere_platform::search_storage::is_hidden(&path, name).unwrap_or(true)
        {
            return false;
        }
        if (path != target || is_directory)
            && options
                .excluded_directory_names
                .iter()
                .any(|excluded| name == excluded.as_str())
        {
            return false;
        }
        if path != target
            && path
                .symlink_metadata()
                .map_or(true, |meta| meta.file_type().is_symlink())
        {
            return false;
        }
    }
    true
}

pub(in crate::features::filesystem) fn regular_file_allowed_in_scope(
    options: FileSearchOptions,
    path: &Path,
) -> bool {
    path_hit_allowed(&options, path, false)
}

pub(in crate::features::filesystem) fn path_hit_allowed(
    options: &FileSearchOptions,
    path: &Path,
    is_directory: bool,
) -> bool {
    let scope = ScanScope::new(options.clone(), false, None);
    let Ok(roots) = scope.configured_roots() else {
        return false;
    };
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if meta.is_dir() != is_directory || (!is_directory && !meta.is_file()) {
        return false;
    }
    let explicit = !options.roots.is_empty();
    roots.iter().any(|root| {
        if explicit
            && root
                .symlink_metadata()
                .is_ok_and(|meta| meta.file_type().is_symlink())
        {
            return false;
        }
        let Ok(canonical_root) = root.canonicalize() else {
            return false;
        };
        path.strip_prefix(&canonical_root)
            .ok()
            .is_some_and(|relative| {
                if relative.as_os_str().is_empty() {
                    is_directory
                        && !path
                            .symlink_metadata()
                            .is_ok_and(|meta| meta.file_type().is_symlink())
                        && (!scope.options.restrict_to_roots || std::fs::read_dir(path).is_ok())
                } else {
                    path_components_allowed(
                        &scope.options,
                        &canonical_root,
                        path,
                        is_directory,
                        relative,
                    )
                }
            })
    })
}

pub(in crate::features::filesystem) fn validate_target_in_scope(
    options: &FileSearchOptions,
    context: &crate::core::context::ResolvedContext,
) -> bool {
    let Some(path) = context.value.path() else {
        return false;
    };
    let scope = ScanScope::new(options.clone(), false, None);
    if context.provider_id.starts_with("file-search-link:") {
        return scope.authorized_link_target(path);
    }
    let is_directory = context.type_id == anywhere_protocol::DIRECTORY;
    !path
        .symlink_metadata()
        .is_ok_and(|meta| meta.file_type().is_symlink())
        && path_hit_allowed(options, path, is_directory)
}

pub(super) fn prepare_query(
    text: &str,
    mut options: FileSearchOptions,
) -> Result<(String, FileSearchOptions, bool, Option<PathBuf>)> {
    let raw = text.trim();
    let path = anywhere_platform::paths::expand_home(raw).context("home directory unavailable")?;
    if path.components().count() <= 1 && !path.is_absolute() {
        return Ok((raw.into(), options, false, None));
    }
    let path = if path.is_absolute() {
        path
    } else {
        let base = options
            .roots
            .first()
            .cloned()
            .or_else(anywhere_platform::paths::home_directory)
            .context("search directory unavailable")?;
        base.join(path)
    };
    if options.restrict_to_roots {
        let lexical = anywhere_platform::search_storage::lexical_scope_path(&path);
        if !options.roots.iter().any(|root| {
            lexical.starts_with(anywhere_platform::search_storage::lexical_scope_path(root))
        }) {
            bail!("This path is outside the authorized search directories. Update Search settings to authorize it.");
        }
        // A lexical child can be a link into an unapproved directory. Check the
        // resolved target as well, before enumerating it.
        let target = path.canonicalize().or_else(|_| {
            path.parent()
                .context("path has no parent directory")?
                .canonicalize()
                .map_err(anyhow::Error::from)
        })?;
        if !options.roots.iter().any(|root| {
            root.canonicalize()
                .is_ok_and(|root| target.starts_with(root))
        }) {
            bail!("This path is outside the authorized search directories. Update Search settings to authorize it.");
        }
    }
    let (root, name, exact) = if path.is_dir() {
        (path, String::new(), None)
    } else {
        (
            path.parent()
                .context("path has no parent directory")?
                .to_owned(),
            path.file_name()
                .and_then(|name| name.to_str())
                .context("invalid filename")?
                .to_owned(),
            if path.is_file() {
                Some(path.clone())
            } else {
                None
            },
        )
    };
    let root = root.canonicalize().unwrap_or(root);
    let exact = exact.map(|path| root.join(path.file_name().expect("validated filename")));
    options.roots = vec![root];
    Ok((name, options, true, exact))
}
