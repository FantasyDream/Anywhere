//! A normal tool window has a separate session while the launcher remains available.
use crate::application::{
    native_plugins::NativePluginBroker,
    session::{model::LauncherSession, resolver::Resolver},
    web_plugins::{WebDocumentBinding, WebPluginBroker},
    Application,
};
use anyhow::{ensure, Result};
use anywhere_protocol::{InputMode, Revision, SessionId};
use std::sync::{Arc, MutexGuard};

pub(in crate::application) struct PluginCatalogRestart {
    revision: Revision,
    input: String,
    selected_scope: Option<String>,
    input_mode: InputMode,
    seeds: Vec<crate::core::context::ResolvedContext>,
}

impl Application {
    // Registration and catalog revocation must be serialized by the same session lock.
    pub(in crate::application) fn tool_window_parent(
        &self,
    ) -> Result<MutexGuard<'_, LauncherSession>> {
        let parent = self.session()?;
        let id = parent.state.session_id;
        ensure!(
            id != 0 && !parent.is_suspended() && self.resolver.is_session_active(id),
            "launcher session expired"
        );
        Ok(parent)
    }

    pub(in crate::application) fn init_tool_window_resolver(
        &self,
        parent: &LauncherSession,
        session_id: SessionId,
        input: String,
    ) -> Result<Resolver> {
        let resolver = self.resolver.tool_window();
        let revision = parent.state.revision;
        {
            let mut session = resolver.session.access()?;
            *session = LauncherSession::reserved(session_id, resolver.base_registry());
            session.state_mut().input = input;
            session.state_mut().revision = revision;
            session.identity.source_app = parent.identity.source_app.clone();
            session.identity.frontmost = parent.identity.frontmost.clone();
            session.usage = parent.usage.clone();
            session.app_usage = parent.app_usage.clone();
            session.resolution.committed_revision = Some(revision);
            session.execution.revision = Some(revision);
            session.execution.action_catalog_version = Some(resolver.catalog.version());
            resolver.mark_current(session_id, revision);
        }
        Ok(resolver)
    }

    pub(in crate::application) fn spawn_tool_window_child(
        &self,
        resolver: Resolver,
        web_plugins: WebPluginBroker,
        native_plugins: NativePluginBroker,
    ) -> Arc<Self> {
        let child = Arc::new(Self {
            tool_windows: Default::default(),
            object_selection_order: Default::default(),
            previews: self.previews.clone(),
            web_rpc_workers: self.web_rpc_workers.clone(),
            web_plugins,
            native_plugins,
            executions: self.executions.clone(),
            platform: self.platform.clone(),
            startup_diagnostics: Vec::new(),
            budget: self.budget,
            content_grace: self.content_grace,
            app_actions: self.app_actions.clone(),
            file_search_policy: self.file_search_policy.clone(),
            file_search_source: Arc::new(self.file_search_source.tool_window()),
            isolated_file_search: true,
            preview_worker: self.preview_worker.clone(),
            context_capture: crate::application::session::capture::ContextCaptureService::new(
                self.platform.clone(),
                resolver.clone(),
            ),
            resolver,
            frontmost_ready: tokio::sync::watch::channel(0).0,
        });
        let mut windows = crate::core::sync::lock_for_revoke(&self.tool_windows, "tool_windows");
        windows.retain(|window| window.strong_count() != 0);
        windows.push(Arc::downgrade(&child));
        child
    }

    pub(in crate::application) fn prepare_plugin_catalog_restart(
        &self,
        session: &mut LauncherSession,
        restart: bool,
        revision: Option<Revision>,
    ) -> (SessionId, Option<PluginCatalogRestart>) {
        if restart {
            session
                .resolution
                .committed_contexts
                .retain(|context| !context.type_id.starts_with("plugin."));
            session
                .resolution
                .context_cache
                .retain(|context| !context.type_id.starts_with("plugin."));
        }
        let pending = revision.map(|revision| {
            let input = session.state.input.clone();
            let selected_scope = session.state.selected_scope.clone();
            let input_mode = session.input_mode;
            self.file_search_source.clear();
            session.begin_revision(revision, input.clone());
            self.resolver
                .mark_current(session.state.session_id, revision);
            PluginCatalogRestart {
                revision,
                seeds: crate::application::session::resolver::seeds_from(session, &input),
                input,
                selected_scope,
                input_mode,
            }
        });
        (session.state.session_id, pending)
    }

    pub(in crate::application) fn finish_plugin_catalog_publish(
        &self,
        session_id: SessionId,
        restart: Option<PluginCatalogRestart>,
    ) {
        if let Some(restart) = restart {
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                self.spawn_search_sources(
                    session_id,
                    restart.revision,
                    &restart.input,
                    restart.selected_scope.as_deref(),
                    restart.input_mode,
                );
                let resolver = self.resolver.clone();
                runtime.spawn(async move {
                    let started = std::time::Instant::now();
                    let run = resolver.build_run(
                        &resolver.execution(session_id, restart.revision),
                        restart.seeds,
                    );
                    if let Some(resolution) = resolver.resolve_until(session_id, run, started).await
                    {
                        let _ = resolver.commit(
                            session_id,
                            restart.revision,
                            resolution.contexts,
                            resolution.diagnostics,
                            resolution.complete,
                            started,
                        );
                    }
                });
            } else {
                // Synchronous embedders without a scheduler must reactivate rather
                // than reuse a graph whose third-party authority has changed.
                self.resolver.abandon_session();
            }
        } else {
            self.resolver.recompute_current(session_id);
        }
        self.refresh_app_actions(session_id, None);
    }

    pub(in crate::application) fn tool_window(
        &self,
        document: &WebDocumentBinding,
    ) -> Result<(Arc<Self>, Arc<anywhere_protocol::LauncherState>, String)> {
        let parent = self.tool_window_parent()?;
        let id = parent.state.session_id;
        let (web, invocation) =
            self.web_plugins
                .tool_window(document, id, parent.state.revision)?;
        let resolver = self.init_tool_window_resolver(&parent, id, parent.state.input.clone())?;
        let child = self.spawn_tool_window_child(
            resolver,
            web,
            NativePluginBroker::new(self.platform.clone()),
        );
        drop(parent);
        let state = child.session()?.state.clone();
        Ok((child, state, invocation))
    }

    pub fn standalone_tool_session(&self) -> Result<(Arc<Self>, SessionId)> {
        let parent = self.tool_window_parent()?;
        let id = parent.state.session_id;
        let resolver = self.init_tool_window_resolver(&parent, id, String::new())?;
        let child = self.spawn_tool_window_child(
            resolver,
            Default::default(),
            NativePluginBroker::new(self.platform.clone()),
        );
        Ok((child, id))
    }

    // Called under the parent's publication lock. Existing windows keep their UI
    // while work authorized by the previous configuration is revoked immediately.
    pub(in crate::application) fn revoke_tool_windows(&self) {
        let windows = std::mem::take(&mut *crate::core::sync::lock_for_revoke(
            &self.tool_windows,
            "tool_windows",
        ));
        for child in windows.into_iter().filter_map(|window| window.upgrade()) {
            let id = child.resolver.session.access_for_revoke().state.session_id;
            let _ = child.deactivate(id);
        }
    }

    pub(in crate::application) fn revoke_tool_windows_except(
        &self,
        catalog: &crate::application::web_plugins::WebPluginCatalog,
        preserved: &std::collections::BTreeMap<String, String>,
    ) {
        let mut windows = crate::core::sync::lock_for_revoke(&self.tool_windows, "tool_windows");
        windows.retain(|weak| {
            let Some(child) = weak.upgrade() else {
                return false;
            };
            let id = child.resolver.session.access_for_revoke().state.session_id;
            // Native workspaces share the native catalog; Web windows own their document.
            let keep = child.native_plugins.session_in_use(id)
                || child
                    .web_plugins
                    .retain_tool_window_catalog(catalog, preserved);
            if !keep {
                let _ = child.deactivate(id);
            }
            keep
        });
    }
}
