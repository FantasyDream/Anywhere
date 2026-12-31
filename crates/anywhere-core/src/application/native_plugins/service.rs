//! Runtime service for installed native plugins.
//!
//! The service owns package grants, per-page text buffers and finite QuickJS
//! dispatches. It is independent from WebView and from any concrete plugin's
//! business identifiers.

mod background;
mod compute;
mod interaction;
mod invocation;
mod network;
mod runtime_host;
mod workspace;

use super::{
    buffers::{BufferScope, BufferStore},
    catalog::NativePluginCatalog,
    workspace::{ComputeToken, NativeWorkspace, WorkspaceLifecycle},
};
use crate::{
    core::{
        action::descriptor::{ActionRegistry, NativePluginCommandRef},
        context::{registry::ContextProviderRegistry, ResolvedContext},
    },
    persistence::module_storage::ModuleStorageHost,
};
use anyhow::{anyhow, bail, Context, Result};
use anywhere_platform::Platform;
use anywhere_protocol::{
    native_bridge::{NativeResponse, NativeSelection},
    native_plugin::{NativePluginManifest, NativeWorkspacePage},
    HostView, SessionId,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

pub const NATIVE_WORKSPACE_ROUTE: &str = "plugin.workspace";
const MAX_FEEDBACK_BYTES: usize = 512;
const NATIVE_STORAGE_BYTES: usize = 64 * 1024;
const NATIVE_STORAGE_KEYS: usize = 16;
const MAX_STORAGE_VALUE_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NativeUsage {
    pub action_id: String,
    pub context_type: String,
    pub source_app: String,
}

#[derive(Debug, Clone)]
pub(crate) struct NativeExecution {
    pub view: Option<HostView>,
    pub close_window: bool,
    pub message: Option<String>,
    pub usage: Option<NativeUsage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeActionExecution {
    pub clipboard_written: bool,
    pub message: Option<String>,
    pub(crate) usage: Option<NativeUsage>,
}

impl NativeActionExecution {
    pub fn recorded_usage(&self) -> Option<(&str, &str, &str)> {
        self.usage.as_ref().map(|usage| {
            (
                usage.action_id.as_str(),
                usage.context_type.as_str(),
                usage.source_app.as_str(),
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeWorkspaceSnapshot {
    pub invocation_id: String,
    pub session_id: SessionId,
    pub page_id: String,
    pub command_title: String,
    pub command_localized_titles: BTreeMap<String, String>,
    pub page: NativeWorkspacePage,
    pub generation: u64,
    pub content_version: u64,
    pub input: String,
    pub output: Option<String>,
    pub mode: String,
    pub formula: String,
    pub formulas: BTreeMap<String, String>,
    pub indentation: u8,
    pub selection: NativeSelection,
    pub spans: Vec<anywhere_protocol::native_bridge::NativeHighlightSpan>,
    pub output_spans: Vec<anywhere_protocol::native_bridge::NativeHighlightSpan>,
    pub count: Option<u32>,
    pub diagnostics: Vec<anywhere_protocol::native_bridge::NativeDiagnostic>,
    pub blocks: Vec<anywhere_protocol::native_bridge::NativeBlock>,
    pub busy_action_id: Option<String>,
    pub composing: bool,
    pub edited: bool,
    pub cleared: bool,
    pub can_copy_result: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeWorkspaceVersion {
    pub invocation_id: String,
    pub session_id: SessionId,
    pub generation: u64,
    pub content_version: u64,
}

#[derive(Clone, Debug)]
struct WorkspaceContextSnapshot {
    type_id: String,
    value: Option<serde_json::Value>,
}

#[derive(Clone, Debug)]
struct WorkspaceContextProjection {
    /// Structured value retained from the source workspace when opening an
    /// independent tool window. The draft is projected separately into the
    /// new BufferScope so no TextHandle crosses scopes.
    value: Option<serde_json::Value>,
}

struct WorkspaceStart<'a> {
    reference: &'a NativePluginCommandRef,
    context: &'a ResolvedContext,
    projection: Option<WorkspaceContextProjection>,
}

struct WorkspaceInvocation {
    page: NativeWorkspacePage,
    workspace: NativeWorkspace,
    active_compute: Option<(ComputeToken, Arc<AtomicBool>)>,
    accepts_context: BTreeSet<String>,
    launch_context: Option<WorkspaceContextSnapshot>,
    current_context: Option<WorkspaceContextSnapshot>,
    launch_context_id: Option<String>,
}

impl WorkspaceInvocation {
    fn cancel_compute(&mut self) {
        if let Some((_, job)) = self.active_compute.take() {
            job.store(false, Ordering::Release);
        }
    }
}

pub(super) struct WorkspaceContextFilter {
    pub(super) session_id: SessionId,
    pub(super) accepted_types: BTreeSet<String>,
    pub(super) launch_context_type: Option<String>,
    pub(super) launch_context_id: Option<String>,
}

enum InvocationKind {
    Background { scope: BufferScope },
    Workspace(Box<WorkspaceInvocation>),
}

struct NativeInvocation {
    plugin_id: String,
    command_id: String,
    digest: String,
    registration: String,
    session_id: SessionId,
    active: Arc<AtomicBool>,
    usage: NativeUsage,
    kind: InvocationKind,
}

type PreparedReference = (
    Arc<NativePluginManifest>,
    String,
    String,
    String,
    crate::persistence::native_packages::NativeResourceFile,
    Arc<AtomicBool>,
    NativeUsage,
);

struct PreparedWorkspaceOpen {
    scope: BufferScope,
    entry_file: crate::persistence::native_packages::NativeResourceFile,
    entry_active: Arc<AtomicBool>,
    native_context: Option<anywhere_protocol::native_bridge::NativeContext>,
    initial_indent: u8,
    default_mode: String,
    usage: NativeUsage,
    invocation_active: Arc<AtomicBool>,
}

pub struct NativePluginService {
    platform: Arc<dyn Platform>,
    storage: Option<ModuleStorageHost>,
    catalog: NativePluginCatalog,
    installed_ids: BTreeSet<String>,
    buffers: BufferStore,
    invocations: BTreeMap<String, NativeInvocation>,
    auth_seq: u64,
}

impl NativePluginService {
    pub fn new(platform: Arc<dyn Platform>) -> Self {
        Self {
            platform,
            storage: None,
            catalog: NativePluginCatalog::default(),
            installed_ids: BTreeSet::new(),
            buffers: BufferStore::new(),
            invocations: BTreeMap::new(),
            auth_seq: 0,
        }
    }

    pub fn configure_storage(&mut self, storage: ModuleStorageHost) {
        self.storage = Some(storage);
    }

    pub(super) fn catalog(&self) -> &NativePluginCatalog {
        &self.catalog
    }

    pub(super) fn set_installed_ids(&mut self, ids: BTreeSet<String>) {
        self.installed_ids = ids;
    }

    pub(super) fn installed_ids(&self) -> &BTreeSet<String> {
        &self.installed_ids
    }

    fn workspace_invocation(
        &self,
        invocation_id: &str,
    ) -> Result<(&NativeInvocation, &WorkspaceInvocation)> {
        let invocation = self
            .invocations
            .get(invocation_id)
            .context("native workspace expired")?;
        let InvocationKind::Workspace(workspace) = &invocation.kind else {
            bail!("native invocation is not a workspace");
        };
        Ok((invocation, workspace))
    }

    fn workspace_opt(&self, invocation_id: &str) -> Option<&WorkspaceInvocation> {
        self.workspace_invocation(invocation_id)
            .ok()
            .map(|(_, workspace)| workspace)
    }

    fn workspace_opt_mut(&mut self, invocation_id: &str) -> Option<&mut WorkspaceInvocation> {
        self.workspace_with_buffers_mut(invocation_id)
            .ok()
            .map(|(workspace, _)| workspace)
    }

    fn workspace_with_buffers_mut(
        &mut self,
        invocation_id: &str,
    ) -> Result<(&mut WorkspaceInvocation, &mut BufferStore)> {
        let Self {
            buffers,
            invocations,
            ..
        } = self;
        let InvocationKind::Workspace(workspace) = &mut invocations
            .get_mut(invocation_id)
            .context("native workspace expired")?
            .kind
        else {
            bail!("native invocation is not a workspace");
        };
        Ok((workspace, buffers))
    }

    fn parse_invocation_response<T>(
        &self,
        invocation_id: &str,
        media: std::result::Result<serde_json::Value, super::runtime::NativeRuntimeError>,
        extract: impl FnOnce(NativeResponse) -> Result<T>,
    ) -> Result<T> {
        let value = media.map_err(anyhow::Error::from)?;
        let invocation = self
            .invocations
            .get(invocation_id)
            .ok_or_else(|| anyhow!("native workspace expired"))?;
        runtime_host::parse_response(value, &invocation.plugin_id).and_then(extract)
    }

    fn invocation_ids(&self, session_id: Option<SessionId>) -> Vec<String> {
        self.invocations
            .iter()
            .filter(|(_, invocation)| {
                session_id.is_none_or(|session_id| invocation.session_id == session_id)
            })
            .map(|(id, _)| id.clone())
            .collect()
    }

    fn discard_invocations(&mut self, ids: impl IntoIterator<Item = String>) {
        for id in ids {
            self.discard_invocation(&id);
        }
    }

    pub(super) fn preserve_matching(&mut self, next: &mut NativePluginCatalog) {
        for (id, entry) in &mut next.entries {
            if let Some(old) = self.catalog.entries.get(id) {
                if old.same_package_state(entry) && old.active.load(Ordering::Acquire) {
                    entry.token.clone_from(&old.token);
                    entry.active = old.active.clone();
                }
            }
        }
    }

    pub(super) fn replace_catalog(&mut self, catalog: NativePluginCatalog) {
        let mut preserved = BTreeSet::new();
        for (id, entry) in &catalog.entries {
            if let Some(old) = self.catalog.entries.get(id) {
                if old.same_package_state(entry) && old.active.load(Ordering::Acquire) {
                    preserved.insert(id.clone());
                }
            }
        }
        for (id, old) in &self.catalog.entries {
            if !preserved.contains(id) {
                old.active.store(false, Ordering::Release);
            }
        }
        let stale: Vec<String> = self
            .invocations
            .iter()
            .filter_map(|(id, invocation)| {
                let keep = preserved.contains(&invocation.plugin_id)
                    && catalog
                        .entries
                        .get(&invocation.plugin_id)
                        .is_some_and(|entry| entry.digest == invocation.digest);
                (!keep).then(|| id.clone())
            })
            .collect();
        for id in stale {
            self.discard_invocation(&id);
        }
        self.catalog = catalog;
    }
}

#[derive(Clone)]
pub struct NativePluginBroker(Arc<Mutex<NativePluginService>>);

impl NativePluginBroker {
    pub fn new(platform: Arc<dyn Platform>) -> Self {
        Self(Arc::new(Mutex::new(NativePluginService::new(platform))))
    }

    pub(super) fn lock(&self) -> Result<MutexGuard<'_, NativePluginService>> {
        self.0
            .lock()
            .map_err(|_| anyhow::anyhow!("native plugin service unavailable"))
    }

    fn lock_for_revoke(&self) -> MutexGuard<'_, NativePluginService> {
        crate::core::sync::lock_for_revoke(&self.0, "native_plugins")
    }

    pub fn configure_storage(&self, storage: ModuleStorageHost) -> Result<()> {
        self.lock()?.storage = Some(storage);
        Ok(())
    }

    pub fn clear_storage_namespace(&self, namespace: &str) -> Result<()> {
        let storage = self.lock()?.storage.clone();
        clear_storage_namespace(storage.as_ref(), namespace)
    }

    pub(in crate::application) fn installed_ids(&self) -> Result<BTreeSet<String>> {
        Ok(self.lock()?.installed_ids().clone())
    }

    #[cfg(test)]
    pub(crate) fn workspace_buffer_stats(&self, invocation_id: &str) -> Result<(usize, usize)> {
        let service = self.lock()?;
        let invocation = service
            .invocations
            .get(invocation_id)
            .ok_or_else(|| anyhow::anyhow!("native workspace expired"))?;
        let InvocationKind::Workspace(workspace) = &invocation.kind else {
            anyhow::bail!("native invocation is not a workspace");
        };
        let scope = workspace.workspace.scope();
        Ok((
            service.buffers.used_bytes(&scope),
            service.buffers.active_handles(&scope),
        ))
    }

    #[cfg(test)]
    pub(crate) fn active_buffer_scopes(&self) -> usize {
        self.lock()
            .map(|service| service.buffers.active_scopes())
            .unwrap_or_default()
    }

    pub(in crate::application) fn restore_actions(
        &self,
        base: &ActionRegistry,
    ) -> Result<ActionRegistry> {
        self.lock()?.catalog.append_to(base)
    }

    pub(in crate::application) fn restore_providers(
        &self,
        base: &ContextProviderRegistry,
        session: Arc<crate::application::session::coordinator::SessionCoordinator>,
    ) -> Result<ContextProviderRegistry> {
        self.lock()?.catalog.append_providers(base, session)
    }

    pub(in crate::application) fn session_in_use(&self, session_id: SessionId) -> bool {
        self.lock().is_ok_and(|service| {
            service
                .invocations
                .values()
                .any(|invocation| invocation.session_id == session_id)
        })
    }

    pub(in crate::application) fn begin_activation(
        &self,
        previous: SessionId,
    ) -> Result<SessionId> {
        let mut service = self.lock()?;
        let mut next = previous
            .checked_add(1)
            .context("session id exhausted; restart launcher")?;
        while service
            .invocations
            .values()
            .any(|item| item.session_id == next)
        {
            next = next
                .checked_add(1)
                .context("session id exhausted; restart launcher")?;
        }
        let ids = service.invocation_ids(Some(previous));
        service.discard_invocations(ids);
        Ok(next)
    }

    pub fn reset(&self) -> Result<()> {
        let mut service = self.lock()?;
        let ids = service.invocation_ids(None);
        service.discard_invocations(ids);
        Ok(())
    }

    pub fn reset_session(&self, session_id: SessionId) {
        self.expire_session(session_id);
    }

    /// Revoke side effects immediately while retaining workspace drafts for
    /// the Launcher's bounded resume window.
    pub fn suspend_session(&self, session_id: SessionId) {
        let mut service = self.lock_for_revoke();
        let ids = service.invocation_ids(Some(session_id));
        for id in ids {
            let (scope, released_output) = match service.invocations.get_mut(&id) {
                Some(invocation) => {
                    invocation.active.store(false, Ordering::Release);
                    match &mut invocation.kind {
                        InvocationKind::Background { scope } => (Some(scope.clone()), None),
                        InvocationKind::Workspace(workspace) => {
                            workspace.cancel_compute();
                            let old = workspace.workspace.output().cloned();
                            let scope = workspace.workspace.scope();
                            workspace.workspace.suspend();
                            (None, old.map(|handle| (scope, handle)))
                        }
                    }
                }
                None => (None, None),
            };
            if let Some(scope) = scope {
                service.buffers.drop_scope(&scope);
                service.invocations.remove(&id);
            }
            if let Some((scope, handle)) = released_output {
                let _ = service.buffers.release(&scope, &handle);
            }
        }
    }

    pub fn resume_session(&self, session_id: SessionId) -> Result<usize> {
        let mut service = self.lock()?;
        let mut restored = 0usize;
        let ids = service.invocation_ids(Some(session_id));
        for id in ids {
            let suspended = service.invocations.get(&id).is_some_and(|invocation| {
                matches!(
                    &invocation.kind,
                    InvocationKind::Workspace(workspace)
                        if workspace.workspace.lifecycle() == WorkspaceLifecycle::Suspended
                )
            });
            if !suspended {
                continue;
            }
            let auth = service.next_auth_generation()?;
            let NativePluginService {
                buffers,
                invocations,
                ..
            } = &mut *service;
            if let Some(invocation) = invocations.get_mut(&id) {
                let InvocationKind::Workspace(workspace) = &mut invocation.kind else {
                    continue;
                };
                workspace.workspace.restore(buffers, auth)?;
                workspace.active_compute = None;
                invocation.active.store(true, Ordering::Release);
                restored += 1;
            }
        }
        Ok(restored)
    }

    pub fn expire_session(&self, session_id: SessionId) {
        let mut service = self.lock_for_revoke();
        let ids = service.invocation_ids(Some(session_id));
        service.discard_invocations(ids);
    }

    pub fn revoke_all(&self) {
        let mut service = self.lock_for_revoke();
        let ids = service.invocation_ids(None);
        service.discard_invocations(ids);
    }
}

fn clear_storage_namespace(storage: Option<&ModuleStorageHost>, namespace: &str) -> Result<()> {
    storage
        .context("native plugin storage is unavailable")?
        .clear_namespace(namespace)
}

#[cfg(test)]
mod tests {
    use super::clear_storage_namespace;
    use crate::persistence::module_storage::ModuleStorageHost;

    #[test]
    fn namespace_cleanup_requires_a_configured_storage_host() {
        let error = clear_storage_namespace(None, "native.test").unwrap_err();
        assert!(
            error.to_string().contains("storage is unavailable"),
            "{error:#}"
        );

        let storage = ModuleStorageHost::memory().unwrap();
        let store = storage.bind_with_quota("native.test", 1024, 4).unwrap();
        store.put("indent", b"4").unwrap();
        clear_storage_namespace(Some(&storage), "native.test").unwrap();
        assert!(store.get("indent").unwrap().is_none());
    }
}
