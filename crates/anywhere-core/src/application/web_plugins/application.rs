use super::{WebDocumentBinding, WebMessageSource, WebPluginCatalog};
use crate::application::Application;
use anyhow::{Context, Result};
use anywhere_protocol::web_plugin::{WebInvocation, WebPlatform};

impl Application {
    pub fn replace_registry(&self, registry: crate::core::action::descriptor::ActionRegistry) {
        let session_id = {
            let Ok(mut session) = self.session() else {
                let mut web = self.web_plugins.lock_for_revoke();
                web.invalidate();
                tracing::error!("replace_registry_session_unavailable");
                return;
            };
            let mut web = match self.web_plugins.lock() {
                Ok(web) => web,
                Err(error) => {
                    tracing::error!(%error, "replace_registry_web_unavailable");
                    let mut web = self.web_plugins.lock_for_revoke();
                    web.invalidate();
                    return;
                }
            };
            let registry = match web.restore_actions(&registry) {
                Ok(registry) => registry,
                Err(error) => {
                    tracing::error!(%error, "replace_registry_restore_web_actions_failed");
                    web.invalidate();
                    return;
                }
            };
            web.invalidate();
            self.revoke_tool_windows();
            // Catalog invalidation and session replacement are one publication boundary.
            self.resolver.catalog.replace_registry(registry);
            session.actions = self.resolver.base_registry();
            session.execution = Default::default();
            session.state.session_id
        };
        // Also rebuild when foreground capture failed and there is no menu discovery.
        self.resolver.recompute_current(session_id);
        self.refresh_app_actions(session_id, None);
    }

    pub(in crate::application) fn publish_selected_catalog(
        &self,
        mut selection: crate::application::catalog::features::CatalogSelection,
        persist: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let mut session = self.session()?;
        let mut web = self
            .web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("Web service unavailable"))?;
        selection.registry = web.restore_actions(&selection.registry)?;
        selection.providers = web.restore_providers(
            &selection.providers,
            self.resolver.session.clone(),
            self.platform.clone(),
        )?;
        let retired = self
            .resolver
            .catalog
            .publish(selection, persist, |registry| {
                web.invalidate();
                self.resolver.session.advance_execution();
                session.actions = registry;
                session.invalidate_execution();
                self.resolver.abandon_session();
            })?;
        self.revoke_tool_windows();
        drop(web);
        drop(session);
        retired.reset();
        self.file_search_source.clear();
        Ok(())
    }

    pub(in crate::application) fn revoke_web_and_tool_windows(&self) {
        let mut web = self.web_plugins.lock_for_revoke();
        self.revoke_tool_windows();
        web.invalidate();
    }

    /// True while an approved background handoff still needs a short completion window.
    pub fn has_background_web_handoff(&self) -> bool {
        self.web_plugins.lock().is_ok_and(|web| {
            web.invocations
                .values()
                .any(|invocation| invocation.handed_off())
        })
    }

    /// Sanitized in-memory background failures for an installed package.
    pub fn web_package_diagnostics(&self, package: &str) -> Vec<String> {
        self.web_plugins
            .lock()
            .ok()
            .map_or_else(Vec::new, |web| web.diagnostics.entries(package))
    }

    pub(super) fn clear_web_package_diagnostics(&self, package: &str) {
        if let Ok(web) = self.web_plugins.lock() {
            web.diagnostics.clear(package);
        }
    }

    /// Resource reads validate identity without cloning the (up to 1 MiB) invocation.
    /// Call again after disk I/O so hiding/revocation cannot publish a stale response.
    pub fn validate_web_document<'src>(
        &self,
        binding: &WebDocumentBinding,
        source: impl Into<Option<WebMessageSource<'src>>>,
    ) -> Result<()> {
        self.web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("Web service unavailable"))?
            .authorize(binding, source)?;
        Ok(())
    }
    pub fn web_document_is_background(&self, binding: &WebDocumentBinding) -> Result<bool> {
        self.web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?
            .is_background(binding, None)
    }
    pub fn close_web_document(&self, binding: &WebDocumentBinding) -> Result<()> {
        self.web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("Web service unavailable"))?
            .close_document(binding);
        Ok(())
    }
    /// Trusted Host composition boundary. No bridge exposes package approval/registration.
    /// Prepare every definition before swapping either catalog; errors leave both unchanged.
    pub fn publish_web_catalog(&self, mut catalog: WebPluginCatalog) -> Result<()> {
        let (session_id, restart) = {
            let mut session = self.session()?;
            let mut web = self
                .web_plugins
                .lock()
                .map_err(|_| anyhow::anyhow!("Web service unavailable"))?;
            web.preserve_matching(&mut catalog);
            let registry = web.prepare_registry(&catalog, &self.resolver.base_registry())?;
            let mut providers = self
                .resolver
                .catalog
                .providers()
                .map_err(|_| anyhow::anyhow!("providers unavailable"))?;
            let next_providers = catalog.append_providers(
                &providers,
                self.resolver.session.clone(),
                self.platform.clone(),
                &web.diagnostics,
            )?;
            let has_resolvers = |entry: &super::catalog::Registration| {
                entry
                    .manifest
                    .background
                    .as_ref()
                    .is_some_and(|b| !b.resolvers.is_empty())
            };
            let old_resolvers: std::collections::BTreeSet<String> = web
                .catalog
                .entries
                .iter()
                .filter(|(_, entry)| has_resolvers(entry))
                .map(|(id, _)| id.clone())
                .collect();
            let preserved = web.replace_catalog(catalog);
            let updated_catalog = web.catalog.clone();
            let restart = updated_catalog
                .entries
                .iter()
                .filter(|(_, entry)| has_resolvers(entry))
                .any(|(id, _)| !preserved.contains_key(id))
                || old_resolvers.iter().any(|id| !preserved.contains_key(id));
            let revision = if restart && !self.resolver.is_abandoned() {
                Some(
                    session
                        .state
                        .revision
                        .checked_add(1)
                        .context("query revision exhausted")?,
                )
            } else {
                None
            };
            *providers = next_providers;
            drop(providers);
            self.revoke_tool_windows_except(&updated_catalog, &preserved);
            self.resolver.catalog.replace_registry(registry);
            self.resolver.session.advance_execution();
            session.actions = self.resolver.base_registry();
            session.execution = Default::default();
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
            let restart = if let Some(revision) = revision {
                let input = session.state.input.clone();
                let selected_scope = session.state.selected_scope.clone();
                let input_mode = session.input_mode;
                self.file_search_source.clear();
                session.begin_revision(revision, input.clone());
                self.resolver
                    .mark_current(session.state.session_id, revision);
                Some((
                    revision,
                    input.clone(),
                    selected_scope,
                    input_mode,
                    crate::application::session::resolver::seeds_from(&session, &input),
                ))
            } else {
                None
            };
            (session.state.session_id, restart)
        };
        if let Some((revision, input, selected_scope, input_mode, seeds)) = restart {
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                self.spawn_search_sources(
                    session_id,
                    revision,
                    &input,
                    selected_scope.as_deref(),
                    input_mode,
                );
                let resolver = self.resolver.clone();
                runtime.spawn(async move {
                    let started = std::time::Instant::now();
                    let run = resolver.build_run(&resolver.execution(session_id, revision), seeds);
                    if let Some(resolution) = resolver.resolve_until(session_id, run, started).await
                    {
                        let _ = resolver.commit(
                            session_id,
                            revision,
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
        Ok(())
    }

    pub fn bind_web_document(
        &self,
        invocation_id: &str,
        platform: WebPlatform,
    ) -> Result<WebDocumentBinding> {
        self.attach_web_document(invocation_id, platform, None)
    }
    pub fn resume_web_document(
        &self,
        old: &WebDocumentBinding,
        platform: WebPlatform,
    ) -> Result<WebDocumentBinding> {
        self.attach_web_document(&old.invocation_id, platform, Some(old))
    }
    fn attach_web_document(
        &self,
        invocation_id: &str,
        platform: WebPlatform,
        old: Option<&WebDocumentBinding>,
    ) -> Result<WebDocumentBinding> {
        let runtime =
            tokio::runtime::Handle::try_current().context("Web Host runtime unavailable")?;
        let session = self.session()?;
        anyhow::ensure!(
            !session.is_suspended() && !self.resolver.is_abandoned(),
            "Launcher is not interactive"
        );
        let binding = {
            let mut web = self
                .web_plugins
                .lock()
                .map_err(|_| anyhow::anyhow!("Web service unavailable"))?;
            web.ensure_document_bindable(invocation_id)?;
            match old {
                Some(old) => web.resume(old, platform)?,
                None => web.bind(invocation_id, platform)?,
            }
        };
        let weak = self.web_plugins.downgrade();
        let document = binding.clone();
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                let Some(web) = weak.upgrade() else { break };
                let active = web
                    .lock()
                    .is_ok_and(|mut web| web.sweep_document(&document));
                if !active {
                    break;
                }
            }
        });
        Ok(binding)
    }

    pub fn web_invocation<'src>(
        &self,
        binding: &WebDocumentBinding,
        source: impl Into<Option<WebMessageSource<'src>>>,
    ) -> Result<WebInvocation> {
        self.web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("Web service unavailable"))?
            .invocation(binding, source)
    }
}
