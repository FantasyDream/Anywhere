use super::{
    catalog::NativePluginCatalog,
    service::{NativeWorkspaceSnapshot, NativeWorkspaceVersion},
    workspace::{ComputeOutcome, ComputeTrigger, PasteOutcome},
};
use crate::{
    application::Application,
    core::context::{ContextValue, ResolvedContext},
    persistence::module_storage::ModuleStorageHost,
};
use anyhow::{bail, ensure, Context, Result};
use anywhere_protocol::{native_bridge::NativeSelection, SessionId};
use std::{collections::BTreeSet, sync::Arc};

impl Application {
    pub fn configure_native_storage(&self, storage: ModuleStorageHost) -> Result<()> {
        self.native_plugins.configure_storage(storage)
    }

    pub fn clear_native_storage_namespace(&self, namespace: &str) -> Result<()> {
        self.native_plugins.clear_storage_namespace(namespace)
    }

    /// Publish the approved native package catalog under the same Session ->
    /// plugin -> Context catalog ordering used by the rest of Application.
    pub fn publish_native_catalog(&self, catalog: NativePluginCatalog) -> Result<()> {
        let installed_ids = catalog.ids().map(str::to_owned).collect();
        self.publish_native_catalog_with_installed(catalog, installed_ids)
    }

    /// Publish the enabled native catalog while also reserving every installed
    /// native package id (including disabled packages) against Web conflicts.
    pub(super) fn publish_native_catalog_with_installed(
        &self,
        mut catalog: NativePluginCatalog,
        installed_ids: BTreeSet<String>,
    ) -> Result<()> {
        let (session_id, restart) = {
            let mut session = self.session()?;
            let mut native = self.native_plugins.lock()?;
            native.preserve_matching(&mut catalog);
            let mut base_registry = (*self.resolver.base_registry()).clone();
            base_registry.retain_contributors(|contributor| {
                contributor
                    .strip_prefix("web:")
                    .is_none_or(|id| !installed_ids.contains(id))
            });
            let registry = catalog.append_to(&base_registry)?;
            let (updated_web_catalog, preserved) = self.web_plugins.exclude_ids(&installed_ids)?;
            let mut providers = self
                .resolver
                .catalog
                .providers()
                .map_err(|_| anyhow::anyhow!("providers unavailable"))?;
            let mut base_providers = providers.clone();
            base_providers.retain_contributors(|contributor| {
                contributor
                    .strip_prefix("web:")
                    .is_none_or(|id| !installed_ids.contains(id))
            });
            let next_providers =
                catalog.append_providers(&base_providers, self.resolver.session.clone())?;
            let restart = native.catalog().resolver_signature() != catalog.resolver_signature();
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
            native.replace_catalog(catalog);
            native.set_installed_ids(installed_ids);
            *providers = next_providers;
            drop(providers);
            self.resolver.catalog.replace_registry(registry);
            self.resolver.session.advance_execution();
            session.actions = self.resolver.base_registry();
            session.execution = Default::default();
            // Native windows share this broker. Cleanup may expire their sessions.
            drop(native);
            self.revoke_tool_windows_except(&updated_web_catalog, &preserved);
            self.prepare_plugin_catalog_restart(&mut session, restart, revision)
        };
        self.finish_plugin_catalog_publish(session_id, restart);
        Ok(())
    }

    fn native_workspace_current(&self, invocation_id: &str) -> Result<super::NativeCurrent> {
        let session_id = self.native_workspace_version(invocation_id)?.session_id;
        let resolver = self.resolver.clone();
        Ok(Arc::new(move || resolver.is_session_active(session_id)))
    }

    pub fn open_clipboard_in_native_workspace(
        &self,
        history: &crate::features::clipboard::service::HistoryService,
        id: i64,
        action_id: &str,
        session_id: Option<SessionId>,
    ) -> Result<Option<anywhere_protocol::ActionResult>> {
        let verified_text = history.inspect_payload(id, |item, payload| {
            let kind_ok = matches!(item.kind.as_str(), "text" | "rich_text" | "link" | "color");
            if !kind_ok {
                return Ok(None);
            }
            Ok(payload
                .plain_text()
                .filter(|t| !t.trim().is_empty())
                .map(str::to_owned))
        })?;
        let Some(Some(text)) = verified_text else {
            return Ok(None);
        };
        ensure!(
            text.len() <= super::MAX_TEXT_BYTES,
            "clipboard payload exceeds 1 MiB"
        );
        let registry = self.resolver.base_registry();
        let Some(descriptor) = registry.get(action_id) else {
            bail!("native workspace command not registered: {action_id}");
        };
        let crate::core::action::descriptor::ActionExecutor::NativePlugin(reference) =
            &descriptor.executor
        else {
            bail!("action is not a native workspace command: {action_id}");
        };
        let active_session = match session_id {
            Some(id) => id,
            None => self.session()?.state.session_id,
        };
        let revision = self.session()?.state.revision;
        let current: super::NativeCurrent = if active_session == 0 {
            Arc::new(|| true)
        } else {
            let resolver = self.resolver.clone();
            Arc::new(move || resolver.is_session_active(active_session))
        };
        let mut context = ResolvedContext::new(
            anywhere_protocol::TEXT,
            ContextValue::Text(Arc::from(text)),
            anywhere_protocol::ContextSource::Clipboard,
            "clipboard",
        );
        context.id = format!("clipboard.{id}");
        context.session_id = active_session;
        context.revision = revision;
        let execution = self.native_plugins.start_workspace(
            reference,
            &context,
            active_session,
            revision,
            "Clipboard",
            current,
        )?;
        Ok(Some(anywhere_protocol::ActionResult {
            session_id: active_session,
            revision,
            status: anywhere_protocol::ActionStatus::Succeeded,
            error: None,
            warning: None,
            output_text: execution.message,
            view: execution.view,
            close_window: execution.close_window,
            execution_session_id: None,
        }))
    }

    pub fn native_workspace_snapshot(
        &self,
        invocation_id: &str,
    ) -> Result<NativeWorkspaceSnapshot> {
        self.native_plugins.workspace_snapshot(invocation_id)
    }

    pub fn native_workspace_version(&self, invocation_id: &str) -> Result<NativeWorkspaceVersion> {
        self.native_plugins.workspace_version(invocation_id)
    }

    pub fn native_workspace_edit(
        &self,
        invocation_id: &str,
        text: impl Into<String>,
        selection: NativeSelection,
    ) -> Result<u64> {
        self.native_plugins
            .workspace_edit(invocation_id, text, selection)
    }

    pub fn native_workspace_clear(&self, invocation_id: &str) -> Result<u64> {
        self.native_plugins.workspace_clear(invocation_id)
    }

    pub fn native_workspace_set_mode(&self, invocation_id: &str, mode: &str) -> Result<()> {
        self.native_plugins.workspace_set_mode(invocation_id, mode)
    }

    pub fn native_workspace_set_formula(&self, invocation_id: &str, formula: &str) -> Result<()> {
        self.native_plugins
            .workspace_set_formula(invocation_id, formula)
    }

    pub fn native_workspace_set_indentation(&self, invocation_id: &str, value: u8) -> Result<()> {
        self.native_plugins
            .workspace_set_indentation(invocation_id, value)
    }

    pub fn native_workspace_set_composing(
        &self,
        invocation_id: &str,
        composing: bool,
    ) -> Result<()> {
        self.native_plugins
            .workspace_set_composing(invocation_id, composing)
    }

    pub fn native_workspace_compute(
        &self,
        invocation_id: &str,
        trigger: ComputeTrigger,
    ) -> Result<ComputeOutcome> {
        let current = self.native_workspace_current(invocation_id)?;
        self.native_plugins
            .workspace_compute(invocation_id, trigger, current)
    }

    pub fn native_workspace_paste(
        &self,
        invocation_id: &str,
        text: impl Into<String>,
        selection: NativeSelection,
        whole_document: bool,
    ) -> Result<PasteOutcome> {
        let current = self.native_workspace_current(invocation_id)?;
        self.native_plugins
            .workspace_paste(invocation_id, text, selection, whole_document, current)
    }

    pub fn native_workspace_context_changed(
        &self,
        invocation_id: &str,
        context: &crate::core::context::ResolvedContext,
    ) -> Result<bool> {
        let current = self.native_workspace_current(invocation_id)?;
        self.native_plugins
            .workspace_context_changed(invocation_id, context, current)
    }

    /// Apply the current committed Context to an open native workspace when
    /// neither the user nor an in-flight operation has taken ownership of the
    /// draft. Returns `None` when no accepted Context is available or the
    /// workspace must keep its current input.
    pub fn native_workspace_sync_context(
        &self,
        invocation_id: &str,
    ) -> Result<Option<NativeWorkspaceSnapshot>> {
        let filter = self
            .native_plugins
            .workspace_context_filter(invocation_id)?;
        let context = {
            let session = self.session()?;
            if session.state.session_id != filter.session_id || session.is_suspended() {
                return Ok(None);
            }
            select_current_context(&session.resolution.committed_contexts, &filter).cloned()
        };
        let Some(context) = context else {
            return Ok(None);
        };
        let current = self.native_workspace_current(invocation_id)?;
        if !self
            .native_plugins
            .workspace_context_changed(invocation_id, &context, current)?
        {
            return Ok(None);
        }
        self.native_workspace_snapshot(invocation_id).map(Some)
    }

    pub fn native_workspace_action(
        &self,
        invocation_id: &str,
        action_id: &str,
    ) -> Result<super::service::NativeActionExecution> {
        let current = self.native_workspace_current(invocation_id)?;
        let execution = self
            .native_plugins
            .workspace_action(invocation_id, action_id, current)?;
        if let Some((action, context, source)) = execution.recorded_usage() {
            if let Err(error) = self.resolver.record_usage(action, context, source) {
                tracing::error!(invocation_id, %error, "native_action_usage_failed");
            }
        }
        Ok(execution)
    }

    pub fn native_workspace_dispose(&self, invocation_id: &str) {
        self.native_plugins.workspace_dispose(invocation_id);
    }

    /// Synchronously revoke the workspace invocation and drop its buffers, then
    /// return the plugin's Dispose runner for execution off the UI thread.
    pub fn native_workspace_take_dispose(
        &self,
        invocation_id: &str,
    ) -> Option<impl FnOnce() + Send + 'static> {
        let file = self.native_plugins.take_workspace_dispose(invocation_id)?;
        Some(move || super::NativePluginBroker::run_workspace_dispose(&file))
    }

    /// Open an independent tool-window workspace with a fresh session, page
    /// generation and BufferStore scope while sharing package grants and usage.
    pub fn native_workspace_tool_window(
        &self,
        invocation_id: &str,
    ) -> Result<(Arc<Application>, NativeWorkspaceSnapshot)> {
        let parent = self.tool_window_parent()?;
        let snapshot = self.native_workspace_snapshot(invocation_id)?;
        let parent_id = parent.state.session_id;
        anyhow::ensure!(
            snapshot.session_id == parent_id,
            "native workspace belongs to another session"
        );
        let revision = parent.state.revision;
        let epoch = self.resolver.session.execution_epoch();
        let new_session_id = self.fresh_native_tool_session(parent_id)?;
        let resolver = self.init_tool_window_resolver(&parent, new_session_id, snapshot.input)?;
        // Opening a native workspace runs plugin code. Revalidate before publishing it.
        drop(parent);
        let current: super::NativeCurrent = Arc::new({
            let resolver = resolver.clone();
            move || resolver.is_session_active(new_session_id)
        });
        let invocation = self.native_plugins.workspace_tool_window(
            invocation_id,
            new_session_id,
            revision,
            current,
        )?;
        let parent = self.tool_window_parent();
        if !parent.as_ref().is_ok_and(|session| {
            session.state.session_id == parent_id
                && session.state.revision == revision
                && self.resolver.session.execution_epoch() == epoch
        }) {
            drop(parent);
            self.native_workspace_dispose(&invocation);
            bail!("launcher session expired");
        }
        let child =
            self.spawn_tool_window_child(resolver, Default::default(), self.native_plugins.clone());
        drop(parent);
        let snapshot = child.native_workspace_snapshot(&invocation)?;
        Ok((child, snapshot))
    }

    fn fresh_native_tool_session(&self, parent: SessionId) -> Result<SessionId> {
        for _ in 0..32 {
            let token = super::token()?;
            let candidate = SessionId::from_str_radix(&token[..8], 16)
                .ok()
                .filter(|id| *id != 0 && *id != parent);
            if let Some(candidate) = candidate {
                if !self.native_plugins.session_in_use(candidate) {
                    return Ok(candidate);
                }
            }
        }
        bail!("unable to allocate an independent native workspace session")
    }
}

fn select_current_context<'a>(
    contexts: &'a [ResolvedContext],
    filter: &super::service::WorkspaceContextFilter,
) -> Option<&'a ResolvedContext> {
    let mut selected: Option<(&ResolvedContext, i32)> = None;
    for context in contexts {
        let type_id = context.type_id.as_str();
        if !filter.accepted_types.contains(type_id)
            || !super::catalog::context_value_has_text(&context.value)
        {
            continue;
        }
        let mut score = 0;
        if !context.id.is_empty()
            && filter.launch_context_id.as_deref() == Some(context.id.as_str())
        {
            score += 100;
        }
        if filter.launch_context_type.as_deref() == Some(type_id) {
            score += 50;
        }
        if type_id.starts_with("plugin.") {
            score += 20;
        }
        if matches!(context.value, ContextValue::Text(_)) {
            score += 10;
        }
        if selected.is_none_or(|(_, best)| score > best) {
            selected = Some((context, score));
        }
    }
    selected.map(|(context, _)| context)
}
