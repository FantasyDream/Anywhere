//! Closed Rust capability broker. Installed grants authorize clipboard operations.
use super::{
    catalog::Registration,
    invocation::Invocation,
    rpc_state::{RequestTicket, RpcState},
    transfer::bounded_json,
    WebDocumentBinding, WebMessageSource, WebPluginService,
};
use crate::{core::storage::ExtensionStorage, persistence::module_storage::ModuleStorageHost};
use anywhere_protocol::{web_bridge::*, web_plugin::WebPermission};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone, Default)]
pub(crate) struct WebPluginBroker(Arc<Mutex<WebPluginService>>);

impl WebPluginBroker {
    pub(super) fn lock(&self) -> anyhow::Result<MutexGuard<'_, WebPluginService>> {
        crate::core::sync::lock_or_deny(&self.0, "web_plugins")
    }

    pub(super) fn lock_for_revoke(&self) -> MutexGuard<'_, WebPluginService> {
        crate::core::sync::lock_for_revoke(&self.0, "web_plugins")
    }

    pub(super) fn downgrade(&self) -> std::sync::Weak<Mutex<WebPluginService>> {
        Arc::downgrade(&self.0)
    }

    pub(super) fn service(&self) -> anyhow::Result<MutexGuard<'_, WebPluginService>> {
        self.lock()
            .map_err(|_| anyhow::anyhow!("Web service unavailable"))
    }

    pub(super) fn plugin_service(&self) -> anyhow::Result<MutexGuard<'_, WebPluginService>> {
        self.lock()
            .map_err(|_| anyhow::anyhow!("plugin service unavailable"))
    }

    pub(super) fn rpc_service(&self) -> WebResult<MutexGuard<'_, WebPluginService>> {
        self.lock().map_err(|_| error(WebErrorCode::HostFailure))
    }

    pub(in crate::application) fn reset(&self) -> anyhow::Result<()> {
        self.lock()?.invalidate();
        Ok(())
    }

    pub(in crate::application) fn revoke(&self) {
        self.lock_for_revoke().invalidate();
    }

    pub(in crate::application) fn suspend(&self) -> anyhow::Result<()> {
        self.lock()?.suspend();
        Ok(())
    }

    pub(in crate::application) fn set_web_ui_supported(&self, supported: bool) {
        self.lock_for_revoke().web_ui_supported = supported;
    }

    pub(in crate::application) fn tool_window(
        &self,
        binding: &WebDocumentBinding,
        session: anywhere_protocol::SessionId,
        revision: anywhere_protocol::Revision,
    ) -> anyhow::Result<(Self, String)> {
        let (web, invocation) = self.lock()?.tool_window(binding, session, revision)?;
        Ok((Self(Arc::new(Mutex::new(web))), invocation))
    }

    pub(in crate::application) fn retain_tool_window_catalog(
        &self,
        catalog: &super::WebPluginCatalog,
        preserved: &std::collections::BTreeMap<String, String>,
    ) -> bool {
        self.lock()
            .is_ok_and(|mut web| web.retain_tool_window_catalog(catalog.clone(), preserved))
    }

    /// Remove Web packages superseded by installed native packages. Returns the
    /// reduced catalog and the preserved package digests for tool-window cleanup.
    pub(in crate::application) fn exclude_ids(
        &self,
        excluded: &std::collections::BTreeSet<String>,
    ) -> anyhow::Result<(
        super::WebPluginCatalog,
        std::collections::BTreeMap<String, String>,
    )> {
        let mut web = self.lock()?;
        let mut catalog = web.catalog.clone();
        catalog.retain_entries(|id| !excluded.contains(id));
        let preserved = web.replace_catalog(catalog);
        Ok((web.catalog.clone(), preserved))
    }

    pub(in crate::application) fn start(
        &self,
        command: &crate::core::action::web_command::WebCommandRef,
        context: &crate::core::context::ResolvedContext,
        session: anywhere_protocol::SessionId,
        revision: anywhere_protocol::Revision,
        captured_app: Option<&anywhere_platform::ApplicationInfo>,
        source_app: &str,
    ) -> anyhow::Result<anywhere_protocol::HostView> {
        self.lock()?.start(
            command,
            context,
            session,
            revision,
            captured_app,
            source_app,
        )
    }

    #[cfg(test)]
    pub(super) fn mutex(&self) -> &Mutex<WebPluginService> {
        &self.0
    }

    #[cfg(test)]
    pub(super) fn has_pending_rpc(&self, invocation_id: &str, request_id: &str) -> bool {
        self.lock().is_ok_and(|web| {
            web.invocations
                .get(invocation_id)
                .is_some_and(|inv| inv.rpc.pending.contains_key(request_id))
        })
    }

    #[cfg(test)]
    pub(super) fn has_no_pending_rpcs(&self, invocation_id: &str) -> bool {
        self.lock().is_ok_and(|web| {
            web.invocations
                .get(invocation_id)
                .is_some_and(|inv| inv.rpc.pending.is_empty())
        })
    }

    #[cfg(test)]
    pub(super) fn has_background(&self, runtime_id: &str) -> bool {
        self.lock()
            .is_ok_and(|web| web.backgrounds.contains_key(runtime_id))
    }

    #[cfg(test)]
    pub(super) fn is_idle(&self) -> bool {
        self.lock()
            .is_ok_and(|web| web.invocations.is_empty() && web.backgrounds.is_empty())
    }

    #[cfg(test)]
    pub(super) fn has_no_backgrounds(&self) -> bool {
        self.lock().is_ok_and(|web| web.backgrounds.is_empty())
    }

    #[cfg(test)]
    pub(super) fn begin_test_text(&self, invocation_id: &str, bytes: usize) {
        self.lock()
            .unwrap()
            .invocations
            .get_mut(invocation_id)
            .unwrap()
            .rpc
            .begin_text(bytes)
            .unwrap();
    }

    #[cfg(test)]
    pub(super) fn has_transfer_or_pending(&self, invocation_id: &str) -> bool {
        self.lock().is_ok_and(|web| {
            web.invocations
                .get(invocation_id)
                .is_some_and(|inv| inv.rpc.transfer.is_some() || !inv.rpc.pending.is_empty())
        })
    }
}

#[derive(Clone)]
pub(super) enum Source {
    Host,
    Webview {
        runtime: String,
        epoch: u64,
        origin: String,
        main: bool,
    },
}
impl Source {
    pub(super) fn new(source: WebMessageSource<'_>) -> Self {
        Self::Webview {
            runtime: source.runtime_id.into(),
            epoch: source.document_epoch,
            origin: source.origin.into(),
            main: source.main_frame,
        }
    }
    pub(super) fn get(&self) -> Option<WebMessageSource<'_>> {
        match self {
            Self::Host => None,
            Self::Webview {
                runtime,
                epoch,
                origin,
                main,
            } => Some(WebMessageSource {
                runtime_id: runtime,
                document_epoch: *epoch,
                origin,
                main_frame: *main,
            }),
        }
    }
}

pub(super) enum Plan {
    Value(Value),
    Ready,
    Snapshot,
    Context,
    Input,
    SetInput(String),
    FrontmostApp,
    Get(Arc<dyn ExtensionStorage>, String),
    Set(Arc<dyn ExtensionStorage>, String, Vec<u8>),
    Remove(Arc<dyn ExtensionStorage>, String),
    ReadClipboard,
    WriteClipboard(String),
    OpenUrl(url::Url),
    Stat(super::resources::SelectedResource),
    ReadText(super::resources::SelectedResource, usize),
    Preview(super::resources::SelectedResource),
}
pub(super) fn error(code: WebErrorCode) -> WebError {
    WebError::new(code)
}

impl WebPluginService {
    pub(super) fn sweep_document(&mut self, binding: &WebDocumentBinding) -> bool {
        self.rpc(binding, None).is_ok()
    }
    pub(super) fn rpc(
        &mut self,
        binding: &WebDocumentBinding,
        source: Option<WebMessageSource<'_>>,
    ) -> WebResult<&mut RpcState> {
        let rpc = &mut self
            .authorize(binding, source)
            .map_err(|_| error(WebErrorCode::UntrustedDocument))?
            .rpc;
        rpc.prune();
        Ok(rpc)
    }
    pub(super) fn admit_request(
        &mut self,
        binding: &WebDocumentBinding,
        source: &Source,
        call: WebResult<(String, WebCall)>,
    ) -> WebResult<(RequestTicket, WebCall)> {
        let invocation = self
            .authorize(binding, source.get())
            .map_err(|_| error(WebErrorCode::UntrustedDocument))?;
        if invocation.is_draining() {
            return Err(error(WebErrorCode::Inactive));
        }
        let (id, call) = call?;
        let request = invocation.rpc.admit_call(&id, &call)?;
        Ok((request, call))
    }
    pub(super) fn require(
        &mut self,
        binding: &WebDocumentBinding,
        source: Option<WebMessageSource<'_>>,
        permission: WebPermission,
    ) -> WebResult<()> {
        let (_, entry) = self
            .authorized(binding, source)
            .map_err(|_| error(WebErrorCode::UntrustedDocument))?;
        if !entry.manifest.permissions.contains(&permission) {
            return Err(error(WebErrorCode::PermissionDenied));
        }
        Ok(())
    }

    pub(super) fn check_url(entry: &Registration, value: &str) -> WebResult<url::Url> {
        let origins = entry
            .manifest
            .permissions
            .iter()
            .find_map(|permission| {
                if let WebPermission::UrlOpen { origins } = permission {
                    Some(origins)
                } else {
                    None
                }
            })
            .ok_or_else(|| error(WebErrorCode::PermissionDenied))?;
        let (url, allowed) = anywhere_plugin::web::granted_url(value, origins)
            .map_err(|_| error(WebErrorCode::InvalidRequest))?;
        if !allowed {
            return Err(error(WebErrorCode::PermissionDenied));
        }
        Ok(url)
    }
    fn selected_resource(
        invocation: &Invocation,
        handle: &str,
    ) -> WebResult<super::resources::SelectedResource> {
        if !anywhere_plugin::web::wire::valid_id(handle) {
            return Err(error(WebErrorCode::InvalidRequest));
        }
        invocation
            .resource
            .as_ref()
            .filter(|resource| resource.handle == handle)
            .cloned()
            .ok_or_else(|| error(WebErrorCode::Expired))
    }

    fn storage_for(
        storage: Option<&ModuleStorageHost>,
        entry: &Registration,
        key: &str,
    ) -> WebResult<Arc<dyn ExtensionStorage>> {
        if key.is_empty()
            || key.len() > crate::core::storage::MAX_KEY_BYTES
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return Err(error(WebErrorCode::InvalidRequest));
        }
        let namespace = super::storage_namespace(&entry.manifest.id, &entry.source_id);
        storage
            .ok_or_else(|| error(WebErrorCode::StorageUnavailable))?
            .bind_with_quota(&namespace, 1024 * 1024, 256)
            .map_err(|_| error(WebErrorCode::StorageUnavailable))
    }
    pub(super) fn prepare_call(
        &mut self,
        binding: &WebDocumentBinding,
        source: &Source,
        request: &RequestTicket,
        call: WebCall,
    ) -> WebResult<Plan> {
        request.control.check()?;
        let storage = self.storage.clone();
        let (invocation, entry) = self
            .authorized(binding, source.get())
            .map_err(|_| error(WebErrorCode::UntrustedDocument))?;
        let spec = call.spec();
        if !spec.roles.contains(&invocation.lifecycle.role()) {
            return Err(error(WebErrorCode::PermissionDenied));
        }
        if let Some(name) = spec.permission {
            if !entry
                .manifest
                .permissions
                .iter()
                .any(|permission| permission.name() == name)
            {
                return Err(error(WebErrorCode::PermissionDenied));
            }
        }
        let value = match call {
            WebCall::WindowBack {} | WebCall::WindowClose {} => Value::Null,
            WebCall::ResourceStat { handle } => {
                return Self::selected_resource(invocation, &handle).map(Plan::Stat)
            }
            WebCall::ResourceReadText { handle, max_bytes } => {
                let limit = max_bytes.unwrap_or(MAX_TEXT_BYTES);
                if !(1..=MAX_TEXT_BYTES).contains(&limit) {
                    return Err(error(WebErrorCode::InvalidRequest));
                }
                return Self::selected_resource(invocation, &handle)
                    .map(|file| Plan::ReadText(file, limit));
            }
            WebCall::PreviewOpen { handle } => {
                return Self::selected_resource(invocation, &handle).map(Plan::Preview)
            }
            WebCall::UrlOpen { url } => return Self::check_url(entry, &url).map(Plan::OpenUrl),
            WebCall::InvocationGet {} => serde_json::to_value(&invocation.input)
                .map_err(|_| error(WebErrorCode::HostFailure))?,
            WebCall::SourceApp {} => serde_json::to_value(&invocation.app)
                .map_err(|_| error(WebErrorCode::HostFailure))?,
            WebCall::StateGet {} | WebCall::StateSubscribe {} => return Ok(Plan::Snapshot),
            WebCall::ContextGet {} => return Ok(Plan::Context),
            WebCall::InputGet {} => {
                return Ok(Plan::Input);
            }
            WebCall::InputSet { text } => {
                if text.len() > MAX_TEXT_BYTES {
                    return Err(error(WebErrorCode::TooLarge));
                }
                return Ok(Plan::SetInput(text));
            }
            WebCall::FrontmostApp {} => {
                return Ok(Plan::FrontmostApp);
            }
            WebCall::Ready {} => return Ok(Plan::Ready),
            WebCall::ClipboardRead {} => {
                return Ok(Plan::ReadClipboard);
            }
            WebCall::ClipboardWrite { text } => {
                if text.len() > MAX_TEXT_BYTES {
                    return Err(error(WebErrorCode::TooLarge));
                }
                return Ok(Plan::WriteClipboard(text));
            }
            WebCall::StorageGet { key } => {
                return Ok(Plan::Get(
                    Self::storage_for(storage.as_ref(), entry, &key)?,
                    key,
                ))
            }
            WebCall::StorageSet { key, value } => {
                let store = Self::storage_for(storage.as_ref(), entry, &key)?;
                let bytes =
                    bounded_json(&value, crate::core::storage::MAX_VALUE_BYTES)?.into_bytes();
                return Ok(Plan::Set(store, key, bytes));
            }
            WebCall::StorageRemove { key } => {
                return Ok(Plan::Remove(
                    Self::storage_for(storage.as_ref(), entry, &key)?,
                    key,
                ))
            }
            WebCall::TextBegin { bytes } => invocation.rpc.begin_text(bytes)?,
            WebCall::TextChunk {
                ticket,
                sequence,
                text,
            } => invocation.rpc.push_text(&ticket, sequence, &text)?,
            WebCall::TextCommit { ticket } => {
                let text = invocation.rpc.commit_text(&ticket)?;
                return Ok(Plan::WriteClipboard(text));
            }
            WebCall::TextRead { ticket, sequence } => {
                invocation.rpc.read_text(&ticket, sequence)?
            }
            WebCall::TextCancel { ticket } => {
                invocation.rpc.prune();
                invocation.rpc.cancel_text(&ticket)?
            }
            WebCall::Cancel { request_id } => {
                if !anywhere_plugin::web::wire::valid_id(&request_id) || request_id == request.id {
                    return Err(error(WebErrorCode::InvalidRequest));
                }
                json!({"cancelled": invocation.rpc.cancel(&request_id)})
            }
        };
        Ok(Plan::Value(value))
    }
    pub(super) fn finish_call<Reply>(
        &mut self,
        binding: &WebDocumentBinding,
        source: &Source,
        request: &RequestTicket,
        value: WebResult<Value>,
        allow_past_deadline: bool,
        reply: impl FnOnce(&mut RpcState, &str, Value) -> WebResult<Reply>,
    ) -> WebResult<Reply> {
        let gate = if allow_past_deadline {
            Ok(())
        } else {
            request.control.check()
        };
        let mut finished = false;
        let result = gate.and_then(|_| {
            let invocation = self
                .authorize(binding, source.get())
                .map_err(|_| error(WebErrorCode::UntrustedDocument))?;
            invocation.rpc.prune();
            invocation.rpc.finish(request);
            finished = true;
            value.and_then(|value| reply(&mut invocation.rpc, &request.id, value))
        });
        if !finished {
            if let Some(invocation) = self.invocations.get_mut(&binding.invocation_id) {
                invocation.rpc.finish(request);
            }
        }
        result
    }

    pub(super) fn dispatch_immediate_call<Reply>(
        &mut self,
        binding: &WebDocumentBinding,
        source: &Source,
        request: &RequestTicket,
        call: WebCall,
        reply: impl FnOnce(&mut RpcState, &str, Value) -> WebResult<Reply>,
    ) -> WebResult<Reply> {
        let value = match request.control.check() {
            Ok(()) => {
                let invocation = self
                    .authorize(binding, source.get())
                    .map_err(|_| error(WebErrorCode::UntrustedDocument))?;
                invocation.rpc.prune();
                let result = match call {
                    WebCall::WindowBack {} | WebCall::WindowClose {} => Ok(Value::Null),
                    WebCall::Cancel { request_id } => {
                        if !anywhere_plugin::web::wire::valid_id(&request_id)
                            || request_id == request.id
                        {
                            Err(error(WebErrorCode::InvalidRequest))
                        } else {
                            Ok(json!({"cancelled": invocation.rpc.cancel(&request_id)}))
                        }
                    }
                    _ => Err(error(WebErrorCode::HostFailure)),
                };
                invocation.rpc.finish(request);
                return result.and_then(|value| reply(&mut invocation.rpc, &request.id, value));
            }
            Err(err) => Err(err),
        };
        if let Some(invocation) = self.invocations.get_mut(&binding.invocation_id) {
            invocation.rpc.finish(request);
        }
        value
    }
}
