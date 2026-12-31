use super::*;

impl LiveLauncher {
    pub fn execute(&self, revision: Revision, candidate_id: String) -> HostRequest<ActionResult> {
        #[cfg(test)]
        if let Ok(mut calls) = self.launcher_diagnostics.execute_calls.lock() {
            calls.push((revision, candidate_id.clone()));
        }
        let application = self.application.application().clone();
        let session_id = self.session_id();
        self.request(async move {
            application
                .execute(session_id, revision, candidate_id)
                .await
        })
    }

    pub fn shortcut_catalog(&self) -> HostRequest<Vec<ShortcutCatalogAction>> {
        let application = self.application.application().clone();
        self.blocking_request(move || application.shortcut_actions())
    }

    pub fn shortcut_input_mode(&self, binding: &ActionShortcutBinding) -> InputMode {
        let routes = binding
            .routes
            .iter()
            .map(|route| ShortcutRoute {
                action_id: route.action_id.clone(),
                app_bundle_id: route.app_bundle_id.clone(),
                context_type: route.context_type.clone(),
            })
            .collect::<Vec<_>>();
        self.application
            .application()
            .shortcut_input_mode(&binding.action_id, &routes)
    }

    pub fn wait_command_binding(
        &self,
        session_id: SessionId,
        revision: Revision,
        action_id: String,
    ) -> HostRequest<BindingResolution> {
        #[cfg(test)]
        self.launcher_diagnostics
            .wait_command_binding_calls
            .fetch_add(1, Ordering::Relaxed);
        let application = self.application.application().clone();
        self.request(async move {
            application
                .wait_action_binding(session_id, revision, &action_id)
                .await
        })
    }

    pub fn wait_action_shortcut(
        &self,
        session_id: SessionId,
        revision: Revision,
        binding: ActionShortcutBinding,
    ) -> HostRequest<BindingResolution> {
        let application = self.application.application().clone();
        self.request(async move {
            let action_id = binding.action_id;
            let routes = binding
                .routes
                .into_iter()
                .map(|route| ShortcutRoute {
                    action_id: route.action_id,
                    app_bundle_id: route.app_bundle_id,
                    context_type: route.context_type,
                })
                .collect::<Vec<_>>();
            if routes.is_empty() {
                application
                    .wait_action_binding(session_id, revision, &action_id)
                    .await
            } else {
                application
                    .wait_shortcut_intent(session_id, revision, &routes)
                    .await
            }
        })
    }

    fn spawn_icon_request(
        &self,
        candidate_id: String,
        kind: &'static str,
        load: fn(
            &anywhere_core::Application,
            &str,
        ) -> Result<Option<anywhere_platform::RawIconImage>>,
    ) -> tokio::sync::oneshot::Receiver<Option<anywhere_platform::RawIconImage>> {
        let application = self.application.application().clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.runtime().spawn_blocking(move || {
            let image = match load(&application, &candidate_id) {
                Ok(image) => image,
                Err(error) => {
                    tracing::debug!(%error, candidate_id, kind, "icon_unavailable");
                    None
                }
            };
            let _ = sender.send(image);
        });
        receiver
    }

    pub fn application_icon(
        &self,
        candidate_id: String,
    ) -> tokio::sync::oneshot::Receiver<Option<anywhere_platform::RawIconImage>> {
        self.spawn_icon_request(
            candidate_id,
            "application",
            anywhere_core::Application::application_icon_bgra,
        )
    }

    pub fn object_actions(
        &self,
        revision: Revision,
        candidate_id: String,
    ) -> HostRequest<Arc<LauncherState>> {
        let application = self.application.application().clone();
        let selection = application.select_action_object(self.session_id(), revision);
        self.blocking_request(move || application.file_actions_snapshot(selection, candidate_id))
    }

    pub fn load_more_files(&self, revision: Revision) -> HostRequest<Option<Arc<LauncherState>>> {
        let application = self.application.application().clone();
        let session_id = self.session_id();
        self.request(async move { application.load_more_files(session_id, revision).await })
    }

    pub fn preview_file(
        &self,
        revision: Revision,
        candidate_id: String,
    ) -> HostRequest<PreviewFile> {
        let application = self.application.application().clone();
        let session = self.session_id();
        self.request(async move {
            application
                .preview_file(session, revision, candidate_id)
                .await
        })
    }

    pub fn preview_clipboard(&self, id: i64) -> HostRequest<PreviewFile> {
        let application = self.application.clone();
        self.blocking_request(move || {
            let history = application.clipboard();
            application
                .application()
                .preview_clipboard(history.as_ref(), id)
        })
    }
}
