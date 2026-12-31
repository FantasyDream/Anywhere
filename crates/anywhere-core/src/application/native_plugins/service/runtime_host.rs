use super::{
    NativePluginBroker, NativePluginService, MAX_FEEDBACK_BYTES, NATIVE_STORAGE_BYTES,
    NATIVE_STORAGE_KEYS,
};
use crate::application::native_plugins::{
    buffers::{BufferError, BufferScope, BufferStore},
    runtime::{
        run_dispatch_with_limits, NativeCurrent, NativeHostError, NativeRuntimeFailure,
        NativeRuntimeHost, NativeRuntimeLimits,
    },
    workspace::{ActionToken, ComputeToken, PasteToken},
};
use anyhow::{Context, Result};
use anywhere_protocol::native_bridge::{NativeContext, NativeEvent, NativeResponse, TextHandle};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StorageAccess {
    None,
    Read,
    ReadWrite,
}

impl StorageAccess {
    fn allows(self, method: &str) -> bool {
        matches!(
            (self, method),
            (
                Self::ReadWrite,
                "storage.get" | "storage.set" | "storage.remove"
            ) | (Self::Read, "storage.get")
        )
    }
}

#[derive(Clone, Default)]
pub(super) struct RequestHandles(Arc<Mutex<Vec<TextHandle>>>);

impl RequestHandles {
    fn record(&self, handle: &TextHandle) -> Result<(), NativeHostError> {
        self.0
            .lock()
            .map_err(|_| NativeHostError::HostFailure)?
            .push(handle.clone());
        Ok(())
    }

    fn take(&self) -> Vec<TextHandle> {
        self.0
            .lock()
            .map(|mut handles| std::mem::take(&mut *handles))
            .unwrap_or_default()
    }
}

#[derive(Clone)]
pub(super) enum RuntimeRequestToken {
    Compute(ComputeToken),
    Paste(PasteToken),
    Action(ActionToken),
}

#[derive(Clone)]
pub(super) struct RuntimeRequest {
    storage: StorageAccess,
    handles: RequestHandles,
    token: Option<RuntimeRequestToken>,
    current: Option<NativeCurrent>,
}

impl RuntimeRequest {
    pub(super) fn new(storage: StorageAccess) -> Self {
        Self {
            storage,
            handles: RequestHandles::default(),
            token: None,
            current: None,
        }
    }

    pub(super) fn with_current(mut self, current: NativeCurrent) -> Self {
        self.current = Some(current);
        self
    }

    pub(super) fn with_token(mut self, token: RuntimeRequestToken) -> Self {
        self.token = Some(token);
        self
    }

    pub(super) fn take_handles(&self) -> Vec<TextHandle> {
        self.handles.take()
    }
}

pub(super) struct ServiceRuntimeHost {
    broker: NativePluginBroker,
    invocation_id: String,
    scope: BufferScope,
    generation: Option<u64>,
    active: Arc<AtomicBool>,
    request: RuntimeRequest,
    tasks: super::network::Tasks,
}

impl ServiceRuntimeHost {
    pub(super) fn new(
        broker: NativePluginBroker,
        invocation_id: String,
        scope: BufferScope,
        generation: Option<u64>,
        active: Arc<AtomicBool>,
        request: RuntimeRequest,
    ) -> Self {
        Self {
            broker,
            invocation_id,
            scope,
            generation,
            active,
            request,
            tasks: Default::default(),
        }
    }

    fn ensure_current_locked(&self, service: &NativePluginService) -> Result<(), NativeHostError> {
        service.ensure_runtime_request_current(
            &self.invocation_id,
            &self.scope,
            self.generation,
            self.request.token.as_ref(),
        )
    }

    fn network(&self, method: &str, params: Value) -> Result<Value, NativeHostError> {
        let current = self
            .request
            .current
            .clone()
            .ok_or(NativeHostError::PermissionDenied)?;
        let (domains, active) = {
            let service = self
                .broker
                .lock()
                .map_err(|_| NativeHostError::HostFailure)?;
            self.ensure_current_locked(&service)?;
            let entry = service
                .entry_for_invocation(&self.invocation_id)
                .map_err(|_| NativeHostError::PermissionDenied)?;
            let domains = entry
                .manifest
                .permissions
                .iter()
                .find_map(|permission| {
                    if let anywhere_protocol::native_plugin::NativePermission::Https { domains } =
                        permission
                    {
                        Some(domains.clone())
                    } else {
                        None
                    }
                })
                .ok_or(NativeHostError::PermissionDenied)?;
            (domains, entry.active.clone())
        };
        match method {
            "https.start" => {
                let broker = self.broker.clone();
                let id = self.invocation_id.clone();
                let scope = self.scope.clone();
                let generation = self.generation;
                let token = self.request.token.clone();
                self.tasks.start(
                    params,
                    &domains,
                    Arc::new(move || {
                        active.load(Ordering::Acquire)
                            && current()
                            && broker.lock().is_ok_and(|service| {
                                service
                                    .ensure_runtime_request_current(
                                        &id,
                                        &scope,
                                        generation,
                                        token.as_ref(),
                                    )
                                    .is_ok()
                            })
                    }),
                )
            }
            "https.wait" | "https.cancel" => {
                self.tasks.finish(params, method == "https.cancel", || {
                    if !current() {
                        return Err(NativeHostError::Cancelled);
                    }
                    self.ensure_current()
                })
            }
            _ => Err(NativeHostError::InvalidRequest),
        }
    }

    fn ensure_current(&self) -> Result<(), NativeHostError> {
        if !self.active.load(Ordering::Acquire) {
            return Err(NativeHostError::Cancelled);
        }
        let service = self
            .broker
            .lock()
            .map_err(|_| NativeHostError::HostFailure)?;
        self.ensure_current_locked(&service)
    }
}

impl NativeRuntimeHost for ServiceRuntimeHost {
    fn read(&self, handle: &TextHandle) -> Result<String, NativeHostError> {
        let service = self
            .broker
            .lock()
            .map_err(|_| NativeHostError::HostFailure)?;
        self.ensure_current_locked(&service)?;
        service
            .buffers
            .get(&self.scope, handle)
            .map(str::to_owned)
            .map_err(Into::into)
    }

    fn write(&self, text: &str) -> Result<TextHandle, NativeHostError> {
        let handle = {
            let mut service = self
                .broker
                .lock()
                .map_err(|_| NativeHostError::HostFailure)?;
            self.ensure_current_locked(&service)?;
            service
                .buffers
                .put(&self.scope, text)
                .map_err(NativeHostError::from)?
        };
        if let Err(error) = self.request.handles.record(&handle) {
            if let Ok(mut service) = self.broker.lock() {
                let _ = service.buffers.release(&self.scope, &handle);
            }
            return Err(error);
        }
        Ok(handle)
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, NativeHostError> {
        self.ensure_current()?;
        if method.starts_with("https.") {
            return self.network(method, params);
        }
        if !self.request.storage.allows(method) {
            return Err(NativeHostError::PermissionDenied);
        }
        let object = params.as_object().ok_or(NativeHostError::InvalidRequest)?;
        let key = object
            .get("key")
            .and_then(Value::as_str)
            .ok_or(NativeHostError::InvalidRequest)?
            .to_owned();
        let write_value = if method == "storage.set" {
            Some(
                object
                    .get("value")
                    .cloned()
                    .ok_or(NativeHostError::InvalidRequest)?,
            )
        } else {
            None
        };
        let (storage, namespace) = {
            let service = self
                .broker
                .lock()
                .map_err(|_| NativeHostError::HostFailure)?;
            self.ensure_current_locked(&service)?;
            let entry = service
                .entry_for_invocation(&self.invocation_id)
                .map_err(|_| NativeHostError::PermissionDenied)?;
            if !entry.allows_storage_key(&key) {
                return Err(NativeHostError::PermissionDenied);
            }
            let storage = service
                .storage
                .clone()
                .ok_or(NativeHostError::StorageUnavailable)?;
            (storage, entry.storage_namespace())
        };
        let store = storage
            .bind_with_quota(&namespace, NATIVE_STORAGE_BYTES, NATIVE_STORAGE_KEYS)
            .map_err(|_| NativeHostError::StorageUnavailable)?;
        match method {
            "storage.get" => {
                let bytes = store
                    .get(&key)
                    .map_err(|_| NativeHostError::StorageUnavailable)?;
                self.ensure_current()?;
                match bytes {
                    Some(bytes) => serde_json::from_slice(&bytes)
                        .map_err(|_| NativeHostError::StorageUnavailable),
                    None => Ok(Value::Null),
                }
            }
            "storage.set" | "storage.remove" => {
                let bytes = serde_json::to_vec(&write_value.unwrap_or(Value::Null))
                    .map_err(|_| NativeHostError::InvalidRequest)?;
                if bytes.len() > super::MAX_STORAGE_VALUE_BYTES {
                    return Err(NativeHostError::TooLarge);
                }
                let service = self
                    .broker
                    .lock()
                    .map_err(|_| NativeHostError::HostFailure)?;
                self.ensure_current_locked(&service)?;
                let entry = service
                    .entry_for_invocation(&self.invocation_id)
                    .map_err(|_| NativeHostError::PermissionDenied)?;
                if !self.request.storage.allows(method) || !entry.allows_storage_key(&key) {
                    return Err(NativeHostError::PermissionDenied);
                }
                if method == "storage.remove" {
                    store.remove(&key)
                } else {
                    store.put(&key, &bytes)
                }
                .map_err(|_| NativeHostError::StorageUnavailable)?;
                Ok(Value::Null)
            }
            _ => Err(NativeHostError::PermissionDenied),
        }
    }
}

pub(super) struct DisabledHost;

impl NativeRuntimeHost for DisabledHost {
    fn read(&self, _: &TextHandle) -> Result<String, NativeHostError> {
        Err(NativeHostError::PermissionDenied)
    }

    fn write(&self, _: &str) -> Result<TextHandle, NativeHostError> {
        Err(NativeHostError::PermissionDenied)
    }

    fn call(&self, _: &str, _: Value) -> Result<Value, NativeHostError> {
        Err(NativeHostError::PermissionDenied)
    }
}

pub(super) fn run_runtime(
    file: &crate::persistence::native_packages::NativeResourceFile,
    event: &NativeEvent,
    host: Arc<dyn NativeRuntimeHost>,
    current: NativeCurrent,
) -> Result<Value, super::super::runtime::NativeRuntimeError> {
    event
        .validate()
        .map_err(|_| NativeRuntimeFailure::InvalidInput)?;
    let value = serde_json::to_value(event).map_err(|_| NativeRuntimeFailure::InvalidInput)?;
    let source = String::from_utf8(file.read().map_err(|_| NativeRuntimeFailure::HostFailure)?)
        .map_err(|_| NativeRuntimeFailure::InvalidInput)?;
    run_dispatch_with_limits(
        &source,
        &value,
        host,
        current,
        NativeRuntimeLimits::for_event(event),
    )
}

pub(super) fn parse_response(value: Value, plugin_id: &str) -> Result<NativeResponse> {
    let response =
        serde_json::from_value::<NativeResponse>(value).context("invalid native response")?;
    response
        .validate_for_plugin(plugin_id)
        .map_err(anyhow::Error::msg)?;
    Ok(response)
}

pub(super) fn release_context_handle(
    service: &mut NativePluginService,
    scope: &BufferScope,
    context: Option<&NativeContext>,
) {
    if let Some(handle) = context.and_then(|context| context.text.as_ref()) {
        let _ = service.buffers.release(scope, handle);
    }
}

pub(super) fn release_handle(
    buffers: &mut BufferStore,
    scope: &BufferScope,
    handle: Option<&TextHandle>,
) -> Result<()> {
    if let Some(handle) = handle {
        match buffers.release(scope, handle) {
            Ok(()) | Err(BufferError::Missing) => Ok(()),
            Err(error) => Err(error.into()),
        }
    } else {
        Ok(())
    }
}

pub(super) fn release_transient_handles(
    buffers: &mut BufferStore,
    scope: &BufferScope,
    handles: impl IntoIterator<Item = TextHandle>,
    retained: Option<&TextHandle>,
) {
    for handle in handles {
        if retained == Some(&handle) {
            continue;
        }
        let _ = release_handle(buffers, scope, Some(&handle));
    }
}

pub(super) fn retire_handle(
    buffers: &mut BufferStore,
    scope: &BufferScope,
    old: Option<TextHandle>,
    current: Option<&TextHandle>,
) {
    if let Some(old) = old {
        if current.map(|current| &current.id) != Some(&old.id) {
            let _ = buffers.release(scope, &old);
        }
    }
}

impl From<BufferError> for NativeHostError {
    fn from(error: BufferError) -> Self {
        match error {
            BufferError::TextTooLarge
            | BufferError::ScopeLimitExceeded
            | BufferError::HandleLimitExceeded => Self::TooLarge,
            BufferError::Missing
            | BufferError::CorruptHandle
            | BufferError::GenerationMismatch
            | BufferError::ScopeMismatch => Self::InvalidHandle,
            BufferError::EntropyUnavailable => Self::HostFailure,
        }
    }
}

pub(super) fn normalize_feedback(message: &str) -> String {
    super::super::workspace::sanitize_bounded_text(message, MAX_FEEDBACK_BYTES)
}
