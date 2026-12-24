use super::*;
use anywhere_core::features::application_history::service::InteractiveSearch;

impl LiveLauncher {
    pub fn app_history_sources(&self) -> HostRequest<Vec<AppHistorySource>> {
        let application = self.application.clone();
        self.blocking_request(move || app_history_sources_from(&application))
    }

    pub fn configure_app_history(
        &self,
        id: String,
        path: String,
        mode: SourceMode,
    ) -> HostRequest<Vec<AppHistorySource>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            {
                application.configure_application_history(
                    &id,
                    mode,
                    (!path.trim().is_empty()).then_some(path.as_str()),
                )?;
            }
            app_history_sources_from(&application)
        })
    }

    pub fn configure_app_history_application(
        &self,
        id: String,
        application_path: Option<String>,
    ) -> HostRequest<Vec<AppHistorySource>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            {
                application
                    .configure_application_history_application(&id, application_path.as_deref())?;
            }
            app_history_sources_from(&application)
        })
    }

    pub fn set_app_history_action_enabled(
        &self,
        id: String,
        enabled: bool,
    ) -> HostRequest<Vec<AppHistorySource>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            {
                application.set_application_history_action_enabled(&id, enabled)?;
            }
            app_history_sources_from(&application)
        })
    }

    pub fn search_app_history(
        &self,
        session_id: u64,
        revision: u64,
        query: String,
        source_id: String,
        force_refresh: bool,
    ) -> HostRequest<AppHistorySnapshot> {
        let application = self.application.clone();
        self.request(async move {
            let result = application
                .history_reader()
                .search_wait(InteractiveSearch {
                    owner: session_id,
                    revision,
                    query,
                    source_id: source_id.clone(),
                    force_refresh,
                })
                .await?;
            let supports_obsidian = application
                .application()
                .platform()
                .supports_obsidian_vault_open();
            Ok(AppHistorySnapshot {
                source_id,
                items: result
                    .items
                    .iter()
                    .map(|item| {
                        let kind = match &item.entry.target {
                            Target::Directory { .. } | Target::ObsidianVault { .. } => "directory",
                            Target::File { .. } => "file",
                            Target::Workspace { .. } => "workspace",
                            Target::Remote { .. } => "remote",
                        };
                        let can_open = match &item.entry.target {
                            Target::Remote { .. } => false,
                            Target::ObsidianVault { .. } => supports_obsidian,
                            _ => true,
                        };
                        AppHistoryItem {
                            id: item.id.clone(),
                            object_key: format!("{}:{}", item.source_id, item.entry.key),
                            source_id: item.source_id.clone(),
                            title: item.entry.title.clone(),
                            value: item.entry.target.text(),
                            kind,
                            can_open,
                        }
                    })
                    .collect(),
                failed_sources: result.failed_sources,
                notice: result.notice,
            })
        })
    }

    pub fn open_app_history_session(&self) -> HostRequest<(u64, Vec<AppHistorySource>)> {
        let application = self.application.clone();
        self.blocking_request(move || {
            let history = application.history_reader();
            let session_id = history.open_session()?;
            app_history_sources_from(&application)
                .map(|sources| (session_id, sources))
                .inspect_err(|_| history.cancel_session(session_id))
        })
    }

    pub fn cancel_app_history_session(&self, session_id: u64) {
        let application = self.application.clone();
        self.runtime().spawn_blocking(move || {
            application.history_reader().cancel_session(session_id);
        });
    }

    pub fn use_app_history_item(&self, id: String, copy: bool) -> HostRequest<()> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application
                .history_reader()
                .use_item(&id, copy, application.application().platform())
        })
    }

    pub fn app_history_object_actions(
        &self,
        session_id: SessionId,
        revision: Revision,
        item_id: String,
    ) -> HostRequest<Vec<AppHistoryObjectAction>> {
        let application = self.application.clone();
        let selection = application
            .application()
            .select_action_object(session_id, revision);
        self.request(async move {
            let history = application.history_reader();
            let actions = application
                .application()
                .history_actions_for_selection(history, selection, item_id)
                .await?;
            Ok(actions
                .iter()
                .filter_map(app_history_object_action)
                .collect())
        })
    }

    pub fn open_app_history_adapters_directory(&self) -> HostRequest<String> {
        let application = self.application.clone();
        self.blocking_request(move || {
            let directory = application
                .paths()
                .data_directory
                .join("application-history-sources");
            std::fs::create_dir_all(&directory)?;
            application
                .application()
                .platform()
                .open_directory(&directory)?;
            Ok(directory.display().to_string())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn open_session_publishes_sources_without_reentering_the_settings_lock() {
        let directory = tempfile::tempdir().unwrap();
        let plugins = directory.path().join("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        let live = LiveLauncher::open_at(RuntimePaths::new(directory.path().join("data"), plugins))
            .unwrap();
        let request = live.open_app_history_session();
        let (session, sources) = live
            .runtime()
            .block_on(async { tokio::time::timeout(Duration::from_secs(2), request).await })
            .expect("opening an application history session must not deadlock")
            .expect("application history request must return")
            .expect("application history session opens");
        assert_ne!(session, 0);
        assert!(!sources.is_empty());
    }
}
