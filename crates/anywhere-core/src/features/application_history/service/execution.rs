//! Revalidate the offered object before copying or opening its source application.
use super::{same_application_path, HistoryService};
use crate::features::application_history::model::{Cancelled, Item, Target};
use anyhow::{bail, ensure, Result};
use std::{path::Path, sync::atomic::Ordering};

impl HistoryService {
    pub fn use_item(
        &self,
        id: &str,
        copy: bool,
        platform: &dyn anywhere_platform::Platform,
    ) -> Result<()> {
        self.with_validated_item_and_config(id, |item, application_path, cancelled| {
            self.use_validated_item(item, application_path, cancelled, copy, platform)
        })
    }

    /// The callback runs while holding the shared read admission. It must not
    /// reenter this service. Callers cannot substitute an arbitrary target path.
    pub(crate) fn with_validated_item<T>(
        &self,
        id: &str,
        use_item: impl FnOnce(&Item, &Cancelled) -> Result<T>,
    ) -> Result<T> {
        self.with_validated_item_and_config(id, |item, _, cancelled| use_item(item, cancelled))
    }

    fn with_validated_item_and_config<T>(
        &self,
        id: &str,
        use_item: impl FnOnce(&Item, Option<&Path>, &Cancelled) -> Result<T>,
    ) -> Result<T> {
        let epoch = self.epoch.load(Ordering::Acquire);
        ensure!(
            self.enabled.load(Ordering::Acquire),
            "history feature disabled"
        );
        let (item, source, application_path) = {
            let state = crate::core::sync::lock_state(&self.state, "history_state")?;
            let item = state
                .items
                .iter()
                .find(|i| i.id == id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("history selection expired"))?;
            let source = state
                .sources
                .iter()
                .find(|s| s.id == item.source_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("history source disabled"))?;
            let application_path = state
                .configurations
                .iter()
                .find(|config| config.id == item.source_id)
                .and_then(|config| config.application_path.clone());
            (item, source, application_path)
        };
        let cancelled = self.cancellation(epoch);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        let _worker = loop {
            if let Ok(permit) = self.worker.try_acquire() {
                break permit;
            }
            if cancelled() || std::time::Instant::now() >= deadline {
                bail!("history reader busy");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let fresh = self.read_for_query(&source, cancelled.clone())?;
        ensure!(
            !cancelled()
                && fresh.iter().any(|indexed| {
                    indexed.entry.key == item.entry.key && indexed.entry.target == item.entry.target
                }),
            "history target changed"
        );
        use_item(&item, application_path.as_deref(), &cancelled)
    }

    fn use_validated_item(
        &self,
        item: &Item,
        configured_app_path: Option<&Path>,
        cancelled: &Cancelled,
        copy: bool,
        platform: &dyn anywhere_platform::Platform,
    ) -> Result<()> {
        if copy {
            return platform.copy_text(&item.entry.target.text());
        }
        let Some(path) = item.entry.target.local_path() else {
            bail!("remote history targets are not supported yet");
        };
        ensure!(
            match item.entry.target {
                Target::Directory { .. } | Target::ObsidianVault { .. } => path.is_dir(),
                _ => path.is_file(),
            },
            "history target unavailable"
        );
        let descriptor = self
            .loader
            .descriptors()
            .into_iter()
            .find(|d| d.id == item.source_id)
            .ok_or_else(|| anyhow::anyhow!("source unavailable"))?;
        let apps = if let Some(lookup) = &self.application_lookup {
            lookup(&descriptor.applications)
        } else {
            platform.installed_applications().applications
        };
        let matches: Vec<_> = apps
            .iter()
            .filter(|app| {
                app.path.as_deref().is_some_and(|p| !p.is_empty())
                    && descriptor
                        .applications
                        .iter()
                        .any(|id| app.matches_bundle_id(id))
            })
            .collect();
        let selected = resolve_application_target(&matches, configured_app_path, cancelled)?;
        let app = selected
            .path
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("application path unavailable"))?;
        if let Target::ObsidianVault { vault_id, .. } = &item.entry.target {
            ensure!(
                selected.matches_bundle_id("md.obsidian"),
                "vault target requires Obsidian"
            );
            let mut uri = url::Url::parse("obsidian://open")?;
            uri.query_pairs_mut().append_pair("vault", vault_id);
            return platform.open_url_in_application(Path::new(app), uri.as_str());
        }
        platform
            .open_file_in_application(Path::new(app), path)
            .map_err(|_| anyhow::anyhow!("history open could not be submitted"))
    }
}

fn resolve_application_target<'a>(
    matches: &[&'a anywhere_platform::BundleApplication],
    configured: Option<&Path>,
    cancelled: &Cancelled,
) -> Result<&'a anywhere_platform::BundleApplication> {
    let mut distinct: Vec<&'a anywhere_platform::BundleApplication> =
        Vec::with_capacity(matches.len());
    for app in matches {
        let Some(candidate) = app.path.as_deref() else {
            continue;
        };
        let path = Path::new(candidate);
        if !distinct.iter().any(|existing| {
            existing
                .path
                .as_deref()
                .is_some_and(|known| same_application_path(Path::new(known), path))
        }) {
            distinct.push(app);
        }
    }
    if let Some(configured) = configured {
        let mut selected = distinct
            .into_iter()
            .filter(|app| {
                app.path.as_deref().is_some_and(|candidate| {
                    same_application_path(Path::new(candidate), configured)
                })
            })
            .collect::<Vec<_>>();
        ensure!(
            selected.len() == 1 && !cancelled(),
            "configured application installation is unavailable"
        );
        return Ok(selected.swap_remove(0));
    }
    ensure!(
        distinct.len() == 1 && !cancelled(),
        if distinct.len() > 1 {
            "multiple source applications installed; select one in Settings"
        } else {
            "source application unavailable"
        }
    );
    Ok(distinct[0])
}
