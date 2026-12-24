use super::*;
use crate::host::HomePreferences;

#[derive(Debug)]
pub struct SettingsFailure {
    pub message: String,
    pub snapshot: Option<SettingsSnapshot>,
}

impl From<String> for SettingsFailure {
    fn from(message: String) -> Self {
        Self {
            message,
            snapshot: None,
        }
    }
}

impl LiveLauncher {
    pub fn settings_snapshot(&self) -> Result<SettingsSnapshot> {
        #[cfg(test)]
        self.settings_diagnostics
            .snapshot_reads
            .fetch_add(1, Ordering::Relaxed);
        anywhere_core::core::sync::lock_state(&self.settings_cache, "settings_cache")
            .map(|snapshot| snapshot.clone())
    }

    pub fn is_feature_enabled(&self, key: &str) -> bool {
        anywhere_core::core::sync::lock_state(&self.settings_cache, "settings_cache")
            .ok()
            .and_then(|snapshot| {
                snapshot
                    .features
                    .iter()
                    .find(|feature| feature.key == key)
                    .map(|feature| feature.enabled)
            })
            .unwrap_or(true)
    }

    pub fn set_clipboard_recording(
        &self,
        enabled: bool,
    ) -> HostRequest<SettingsSnapshot, SettingsFailure> {
        let application = self.application.clone();
        self.spawn_settings(move || {
            application
                .clipboard()
                .request_recording(enabled, application.application().platform())
        })
    }

    pub fn change_feature(
        &self,
        key: String,
        enabled: bool,
    ) -> HostRequest<SettingsSnapshot, SettingsFailure> {
        let application = self.application.clone();
        self.spawn_settings(move || {
            application.change_feature(
                anywhere_core::application::settings_service::SettingsChange::Enable {
                    key,
                    enabled,
                },
            )
        })
    }

    pub fn retry_login_item(&self) -> HostRequest<Option<String>> {
        let explicit_data_directory = self.explicit_data_directory;
        let preferences = self.preferences_cache.clone();
        let preferences_write = self.preferences_write.clone();
        self.request(async move {
            if explicit_data_directory {
                return Ok(None);
            }
            let _guard = preferences_write.lock().await;
            let Ok(desired) =
                anywhere_core::core::sync::lock_state(&preferences, "preferences_cache")
                    .map(|saved| saved.launch_at_login)
            else {
                anyhow::bail!("preferences cache is unavailable");
            };
            tokio::task::spawn_blocking(move || apply_login_item(desired))
                .await
                .context("login item worker could not finish")
        })
    }

    pub fn set_preferences(
        &self,
        mut preferences: HostPreferences,
    ) -> HostRequest<(HostPreferences, Option<String>)> {
        let locale = preferences.ui_language.locale();
        let application = self.application.clone();
        let path = self.preferences_path.clone();
        let explicit_data_directory = self.explicit_data_directory;
        let directory_access = self.directory_access.clone();
        let access_error = self.search_access_error.clone();
        let preferences_write = self.preferences_write.clone();
        let preferences_cache = self.preferences_cache.clone();
        let settings_cache = self.settings_cache.clone();
        #[cfg(test)]
        let settings_diagnostics = self.settings_diagnostics.clone();
        self.request(async move {
            let _guard = preferences_write.lock().await;
            let event = tokio::task::spawn_blocking(move || {
                let previous = HostPreferences::load(&path)?;
                preferences.home = previous.home.clone();
                let roots = if preferences.file_search_enabled {
                    directory_access.reconcile(&preferences.file_search_roots)?
                } else {
                    directory_access.clear();
                    Vec::new()
                };
                let rollback = || -> Result<()> {
                    let previous_roots = if previous.file_search_enabled {
                        directory_access.reconcile(&previous.file_search_roots)?
                    } else {
                        directory_access.clear();
                        Vec::new()
                    };
                    apply_preferences(&application, &previous, &previous_roots)
                };
                if let Err(error) = apply_preferences(&application, &preferences, &roots) {
                    return match rollback() {
                        Ok(()) => Err(error),
                        Err(rollback_error) => Err(error.context(format!(
                            "preferences rollback also failed: {rollback_error:#}"
                        ))),
                    };
                }
                if let Err(error) = preferences.save(&path) {
                    return match rollback() {
                        Ok(()) => Err(error.context("persist preferences")),
                        Err(rollback_error) => Err(error.context(format!(
                            "persist preferences; rollback also failed: {rollback_error:#}"
                        ))),
                    };
                }
                configure_application_search_paths(&application, &preferences);
                *anywhere_core::core::sync::lock_cache(&access_error, "search_access_error") = None;
                let host_error = if !explicit_data_directory
                    && previous.launch_at_login != preferences.launch_at_login
                {
                    apply_login_item(preferences.launch_at_login)
                } else {
                    None
                };
                let snapshot = settings_snapshot_from(&application)?;
                #[cfg(test)]
                settings_diagnostics
                    .snapshot_builds
                    .fetch_add(1, Ordering::Relaxed);
                *anywhere_core::core::sync::lock_state(&preferences_cache, "preferences_cache")? =
                    preferences.clone();
                *anywhere_core::core::sync::lock_state(&settings_cache, "settings_cache")? =
                    snapshot;
                Ok((preferences, host_error))
            })
            .await;
            match event {
                Ok(result) => result.map_err(|error| {
                    anyhow::anyhow!(super::super::directory_access::localized_error(
                        &error, locale
                    ))
                }),
                Err(error) => anyhow::bail!("preferences worker could not finish: {error}"),
            }
        })
    }

    pub fn set_home_preferences(&self, home: HomePreferences) -> HostRequest<HomePreferences> {
        let path = self.preferences_path.clone();
        let preferences_write = self.preferences_write.clone();
        let preferences_cache = self.preferences_cache.clone();
        self.request(async move {
            let _guard = preferences_write.lock().await;
            let result = tokio::task::spawn_blocking(move || {
                let mut current = HostPreferences::load(&path)?;
                let sanitized = home.sanitized();
                current.home = sanitized.clone();
                current.save(&path)?;
                *anywhere_core::core::sync::lock_state(&preferences_cache, "preferences_cache")? =
                    current;
                Ok::<_, anyhow::Error>(sanitized)
            })
            .await;
            match result {
                Ok(inner) => inner,
                Err(error) => anyhow::bail!("home preferences worker could not finish: {error}"),
            }
        })
    }

    pub fn authorize_search_directories(
        &self,
        selected: Vec<String>,
        roots: Vec<String>,
    ) -> HostRequest<Vec<String>> {
        let directory_access = self.directory_access.clone();
        let path = self.preferences_path.clone();
        let preferences_write = self.preferences_write.clone();
        let locale = self
            .preferences()
            .map(|p| p.ui_language.locale())
            .unwrap_or(crate::l10n::Locale::En);
        self.request(async move {
            let _guard = preferences_write.lock().await;
            match tokio::task::spawn_blocking(move || {
                let saved = HostPreferences::load(&path)?;
                let selected = selected.into_iter().map(PathBuf::from).collect::<Vec<_>>();
                directory_access.authorize(&selected, &roots, &saved.file_search_roots)
            })
            .await
            {
                Ok(result) => result.map_err(|error| {
                    anyhow::anyhow!(super::super::directory_access::localized_error(
                        &error, locale
                    ))
                }),
                Err(error) => {
                    anyhow::bail!("directory authorization worker could not finish: {error}")
                }
            }
        })
    }

    fn spawn_settings(
        &self,
        operation: impl FnOnce() -> Result<()> + Send + 'static,
    ) -> HostRequest<SettingsSnapshot, SettingsFailure> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let application = self.application.clone();
        let settings_cache = self.settings_cache.clone();
        #[cfg(test)]
        let settings_diagnostics = self.settings_diagnostics.clone();
        self.runtime().spawn_blocking(move || {
            let result = match operation() {
                Ok(()) => settings_snapshot_from(&application)
                    .inspect(|snapshot| {
                        #[cfg(test)]
                        settings_diagnostics
                            .snapshot_builds
                            .fetch_add(1, Ordering::Relaxed);
                        if let Ok(mut cached) =
                            anywhere_core::core::sync::lock_state(&settings_cache, "settings_cache")
                        {
                            *cached = snapshot.clone();
                        }
                    })
                    .map_err(|error| SettingsFailure::from(format!("{error:#}"))),
                Err(error) => {
                    let snapshot = settings_snapshot_from(&application).ok();
                    #[cfg(test)]
                    if snapshot.is_some() {
                        settings_diagnostics
                            .snapshot_builds
                            .fetch_add(1, Ordering::Relaxed);
                    }
                    Err(SettingsFailure {
                        message: format!("{error:#}"),
                        snapshot,
                    })
                }
            };
            let _ = sender.send(result);
        });
        receiver
    }
}

fn apply_login_item(desired: bool) -> Option<String> {
    login_item::apply(desired)
        .err()
        .map(|error| format!("{error:#}"))
}
