//! One bounded native plugin event dispatch in one QuickJS VM.
//!
//! Control data stays within [`MAX_CONTROL_BYTES`]. Text moves only through
//! opaque [`TextHandle`] references serviced by host callbacks.

use crate::application::js_sandbox::{
    record_pause, ExceptionPolicy, RunError::Rejected, SandboxError, SandboxVm,
};
use anywhere_protocol::native_bridge::{
    NativeEvent, TextHandle, MAX_CONTROL_BYTES, MAX_HIGHLIGHT_SPANS, MAX_TEXT_BYTES,
};
use rquickjs::{Ctx, Exception, Function, Module, Promise};
use serde_json::Value;
use std::{
    fmt,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub const DEFAULT_CPU_BUDGET: Duration = Duration::from_millis(250);
pub const INTERACTIVE_CPU_BUDGET: Duration = if cfg!(debug_assertions) {
    Duration::from_millis(6000)
} else {
    Duration::from_millis(750)
};
pub const RESOLVER_STACK_BUDGET: usize = if cfg!(debug_assertions) {
    4 * 1024 * 1024
} else {
    1024 * 1024
};
pub const INTERACTIVE_STACK_BUDGET: usize = if cfg!(debug_assertions) {
    4 * 1024 * 1024
} else {
    1024 * 1024
};
const MEMORY_LIMIT: usize = 32 * 1024 * 1024;
const MAX_HOST_CALLS: u64 = 1024;
const MAX_HANDLE_JSON_BYTES: usize = 1024;
const MAX_METHOD_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeRuntimeLimits {
    pub cpu_budget: Duration,
    pub stack_budget: usize,
}

impl NativeRuntimeLimits {
    pub const RESOLVER: Self = Self {
        cpu_budget: DEFAULT_CPU_BUDGET,
        stack_budget: RESOLVER_STACK_BUDGET,
    };
    pub const INTERACTIVE: Self = Self {
        cpu_budget: INTERACTIVE_CPU_BUDGET,
        stack_budget: INTERACTIVE_STACK_BUDGET,
    };

    pub fn for_event(event: &NativeEvent) -> Self {
        match event {
            NativeEvent::Resolve { .. } | NativeEvent::Dispose {} => Self::RESOLVER,
            NativeEvent::Open { .. }
            | NativeEvent::ContextChanged { .. }
            | NativeEvent::Paste { .. }
            | NativeEvent::Compute { .. }
            | NativeEvent::Action { .. }
            | NativeEvent::Command { .. } => Self::INTERACTIVE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeRuntimeFailure {
    MissingExport,
    ScriptException,
    Cancelled,
    CpuBudgetExceeded,
    MemoryLimit,
    OutputTooLarge,
    InvalidInput,
    InvalidReturn,
    HostFailure,
    QuotaExceeded,
}

impl NativeRuntimeFailure {
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingExport => "MISSING_EXPORT",
            Self::ScriptException => "SCRIPT_EXCEPTION",
            Self::Cancelled => "CANCELLED",
            Self::CpuBudgetExceeded => "CPU_BUDGET_EXCEEDED",
            Self::MemoryLimit => "MEMORY_LIMIT",
            Self::OutputTooLarge => "OUTPUT_TOO_LARGE",
            Self::InvalidInput => "INVALID_INPUT",
            Self::InvalidReturn => "INVALID_RETURN",
            Self::HostFailure => "HOST_FAILURE",
            Self::QuotaExceeded => "QUOTA_EXCEEDED",
        }
    }
}

impl fmt::Display for NativeRuntimeFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.code())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeRuntimeError {
    pub failure: NativeRuntimeFailure,
    pub stack: Option<String>,
}

impl NativeRuntimeError {
    pub fn new(failure: NativeRuntimeFailure) -> Self {
        Self {
            failure,
            stack: None,
        }
    }

    pub fn code(&self) -> &'static str {
        self.failure.code()
    }
}

impl fmt::Display for NativeRuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.failure, formatter)
    }
}

impl std::error::Error for NativeRuntimeError {}

impl From<NativeRuntimeFailure> for NativeRuntimeError {
    fn from(failure: NativeRuntimeFailure) -> Self {
        Self::new(failure)
    }
}

impl From<SandboxError> for NativeRuntimeError {
    fn from(error: SandboxError) -> Self {
        match error {
            SandboxError::Cancelled => NativeRuntimeFailure::Cancelled.into(),
            SandboxError::CpuBudgetExceeded => NativeRuntimeFailure::CpuBudgetExceeded.into(),
            SandboxError::MemoryLimit => NativeRuntimeFailure::MemoryLimit.into(),
            SandboxError::ScriptException(stack) => Self {
                failure: NativeRuntimeFailure::ScriptException,
                stack,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeHostError {
    PermissionDenied,
    InvalidRequest,
    InvalidHandle,
    TooLarge,
    Cancelled,
    QuotaExceeded,
    Timeout,
    StorageUnavailable,
    HostFailure,
}

impl NativeHostError {
    pub fn code(self) -> &'static str {
        match self {
            Self::PermissionDenied => "PERMISSION_DENIED",
            Self::InvalidRequest => "INVALID_REQUEST",
            Self::InvalidHandle => "INVALID_HANDLE",
            Self::TooLarge => "TOO_LARGE",
            Self::Cancelled => "CANCELLED",
            Self::QuotaExceeded => "QUOTA_EXCEEDED",
            Self::Timeout => "TIMEOUT",
            Self::StorageUnavailable => "STORAGE_UNAVAILABLE",
            Self::HostFailure => "HOST_FAILURE",
        }
    }
}

impl fmt::Display for NativeHostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.code())
    }
}

impl std::error::Error for NativeHostError {}

/// Host-owned bridge for text buffers and explicitly authorized capabilities.
pub trait NativeRuntimeHost: Send + Sync {
    fn read(&self, handle: &TextHandle) -> Result<String, NativeHostError>;
    fn write(&self, text: &str) -> Result<TextHandle, NativeHostError>;
    fn call(&self, method: &str, params: Value) -> Result<Value, NativeHostError>;
}

type ReadFn = Arc<dyn Fn(&TextHandle) -> Result<String, NativeHostError> + Send + Sync>;
type WriteFn = Arc<dyn Fn(&str) -> Result<TextHandle, NativeHostError> + Send + Sync>;
type CallFn = Arc<dyn Fn(&str, Value) -> Result<Value, NativeHostError> + Send + Sync>;

/// Closure-based adapter for callers that already own the buffer and grant checks.
pub struct NativeRuntimeHostFns {
    pub read: ReadFn,
    pub write: WriteFn,
    pub call: CallFn,
}

impl NativeRuntimeHost for NativeRuntimeHostFns {
    fn read(&self, handle: &TextHandle) -> Result<String, NativeHostError> {
        (self.read)(handle)
    }

    fn write(&self, text: &str) -> Result<TextHandle, NativeHostError> {
        (self.write)(text)
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, NativeHostError> {
        (self.call)(method, params)
    }
}

pub type NativeCurrent = Arc<dyn Fn() -> bool + Send + Sync>;

pub fn run_dispatch(
    source: &str,
    event: &Value,
    host: Arc<dyn NativeRuntimeHost>,
    current: NativeCurrent,
) -> Result<Value, NativeRuntimeError> {
    run_dispatch_with_limits(source, event, host, current, NativeRuntimeLimits::RESOLVER)
}

pub fn run_native_event(
    source: &str,
    event: &NativeEvent,
    host: Arc<dyn NativeRuntimeHost>,
    current: NativeCurrent,
) -> Result<Value, NativeRuntimeError> {
    let limits = NativeRuntimeLimits::for_event(event);
    run_native_event_with_limits(source, event, host, current, limits)
}

pub fn run_native_event_with_limits(
    source: &str,
    event: &NativeEvent,
    host: Arc<dyn NativeRuntimeHost>,
    current: NativeCurrent,
    limits: NativeRuntimeLimits,
) -> Result<Value, NativeRuntimeError> {
    event
        .validate()
        .map_err(|_| NativeRuntimeFailure::InvalidInput)?;
    let event = serde_json::to_value(event).map_err(|_| NativeRuntimeFailure::InvalidInput)?;
    run_dispatch_with_limits(source, &event, host, current, limits)
}

pub fn run_dispatch_with_budget(
    source: &str,
    event: &Value,
    host: Arc<dyn NativeRuntimeHost>,
    current: NativeCurrent,
    budget: Duration,
) -> Result<Value, NativeRuntimeError> {
    run_dispatch_with_limits(
        source,
        event,
        host,
        current,
        NativeRuntimeLimits {
            cpu_budget: budget,
            ..NativeRuntimeLimits::RESOLVER
        },
    )
}

pub fn run_dispatch_with_limits(
    source: &str,
    event: &Value,
    host: Arc<dyn NativeRuntimeHost>,
    current: NativeCurrent,
    limits: NativeRuntimeLimits,
) -> Result<Value, NativeRuntimeError> {
    if !current() {
        return Err(NativeRuntimeFailure::Cancelled.into());
    }
    let event = serde_json::to_string(event).map_err(|_| NativeRuntimeFailure::InvalidInput)?;
    if event.len() > MAX_CONTROL_BYTES {
        return Err(NativeRuntimeFailure::InvalidInput.into());
    }

    let vm = SandboxVm::new(
        MEMORY_LIMIT,
        limits.stack_budget,
        limits.cpu_budget,
        current.clone(),
    )?;
    let bridge = Arc::new(HostBridge {
        host,
        calls: AtomicU64::new(0),
        paused: vm.paused_counter(),
        current,
    });
    let output = vm.run::<_, NativeRuntimeError>(ExceptionPolicy::Native, |ctx| {
        let read_bridge = bridge.clone();
        let read = Function::new(
            ctx.clone(),
            move |ctx: Ctx<'_>, handle_json: String| -> rquickjs::Result<String> {
                read_bridge
                    .read(&handle_json)
                    .map_err(|error| Exception::throw_message(&ctx, error.code()))
            },
        )?;
        let write_bridge = bridge.clone();
        let write = Function::new(
            ctx.clone(),
            move |ctx: Ctx<'_>, text: String| -> rquickjs::Result<String> {
                write_bridge
                    .write(text)
                    .map_err(|error| Exception::throw_message(&ctx, error.code()))
            },
        )?;
        let call_bridge = bridge.clone();
        let call = Function::new(
            ctx.clone(),
            move |ctx: Ctx<'_>, method: String, params: String| -> rquickjs::Result<String> {
                call_bridge
                    .call(method, params)
                    .map_err(|error| Exception::throw_message(&ctx, error.code()))
            },
        )?;

        let globals = ctx.globals();
        globals.set("__anywhereNativeRead", read)?;
        globals.set("__anywhereNativeWrite", write)?;
        globals.set("__anywhereNativeCall", call)?;
        let (module, ready) = Module::declare(ctx.clone(), "native-plugin", source)?.eval()?;
        ready.finish::<()>()?;
        let default = module
            .get::<_, rquickjs::Value<'_>>("default")?
            .into_object()
            .ok_or(Rejected(NativeRuntimeFailure::MissingExport.into()))?;
        let dispatch = default
            .get::<_, rquickjs::Value<'_>>("__anywhereDispatch")?
            .into_function()
            .ok_or(Rejected(NativeRuntimeFailure::MissingExport.into()))?;

        let prelude = format!(
            r#"(dispatch, event) => Promise.resolve(dispatch(JSON.parse(event)))
                .then(value => {{
                    const limit = {limit};
                    const maxSpans = {max_spans};
                    const utf8Length = text => {{
                        let bytes = 0;
                        for (let index = 0; index < text.length; index++) {{
                            const code = text.charCodeAt(index);
                            if (code < 0x80) bytes += 1;
                            else if (code < 0x800) bytes += 2;
                            else if (code >= 0xd800 && code <= 0xdbff && index + 1 < text.length) {{
                                const next = text.charCodeAt(index + 1);
                                if (next >= 0xdc00 && next <= 0xdfff) {{
                                    bytes += 4;
                                    index++;
                                }} else {{
                                    bytes += 3;
                                }}
                            }} else {{
                                bytes += 3;
                            }}
                        }}
                        return bytes;
                    }};
                    let text = JSON.stringify(value ?? null);
                    const result =
                        value && value.response === 'compute' ? value.result : null;
                    if (
                        result &&
                        typeof result === 'object' &&
                        !Array.isArray(result)
                    ) {{
                        const spans = Array.isArray(result.spans)
                            ? result.spans
                            : null;
                        const outputSpans = Array.isArray(result.outputSpans)
                            ? result.outputSpans
                            : null;
                        const hasSpans = spans !== null || outputSpans !== null;
                        const overCount =
                            (spans !== null && spans.length > maxSpans) ||
                            (outputSpans !== null && outputSpans.length > maxSpans);
                        if (hasSpans && (overCount || utf8Length(text) > limit)) {{
                            const dropped = Object.assign({{}}, result);
                            delete dropped.spans;
                            delete dropped.outputSpans;
                            value = Object.assign({{}}, value, {{result: dropped}});
                            text = JSON.stringify(value);
                        }}
                    }}
                    return text;
                }})"#,
            limit = MAX_CONTROL_BYTES,
            max_spans = MAX_HIGHLIGHT_SPANS,
        );
        let call: Function = ctx.eval(prelude)?;
        let promise: Promise = call.call((dispatch, event))?;
        let output = promise
            .finish::<rquickjs::Value<'_>>()?
            .into_string()
            .ok_or(Rejected(NativeRuntimeFailure::InvalidReturn.into()))?
            .to_string()?;
        if output.len() > MAX_CONTROL_BYTES {
            return Err(Rejected(NativeRuntimeFailure::OutputTooLarge.into()));
        }
        serde_json::from_str(&output)
            .map_err(|_| Rejected(NativeRuntimeFailure::InvalidReturn.into()))
    })?;
    if !(bridge.current)() {
        return Err(NativeRuntimeFailure::Cancelled.into());
    }
    Ok(output)
}

struct HostBridge {
    host: Arc<dyn NativeRuntimeHost>,
    calls: AtomicU64,
    paused: Arc<AtomicU64>,
    current: NativeCurrent,
}

impl HostBridge {
    fn ensure_current(&self) -> Result<(), NativeHostError> {
        if (self.current)() {
            Ok(())
        } else {
            Err(NativeHostError::Cancelled)
        }
    }

    fn admit_call(&self) -> Result<(), NativeHostError> {
        self.ensure_current()?;
        let sequence = self.calls.fetch_add(1, Ordering::Relaxed);
        if sequence >= MAX_HOST_CALLS {
            return Err(NativeHostError::QuotaExceeded);
        }
        Ok(())
    }

    fn record_pause(&self, started: Instant) {
        record_pause(&self.paused, started);
    }

    fn read(&self, handle_json: &str) -> Result<String, NativeHostError> {
        let started = Instant::now();
        let result = (|| {
            self.admit_call()?;
            if handle_json.len() > MAX_HANDLE_JSON_BYTES {
                return Err(NativeHostError::InvalidRequest);
            }
            let handle: TextHandle =
                serde_json::from_str(handle_json).map_err(|_| NativeHostError::InvalidHandle)?;
            let text = self.host.read(&handle)?;
            if text.len() > MAX_TEXT_BYTES {
                return Err(NativeHostError::TooLarge);
            }
            self.ensure_current()?;
            Ok(text)
        })();
        self.record_pause(started);
        result
    }

    fn write(&self, text: String) -> Result<String, NativeHostError> {
        let started = Instant::now();
        let result = (|| {
            self.admit_call()?;
            if text.len() > MAX_TEXT_BYTES {
                return Err(NativeHostError::TooLarge);
            }
            let handle = self.host.write(&text)?;
            handle
                .validate()
                .map_err(|_| NativeHostError::InvalidHandle)?;
            if handle.bytes as usize != text.len() {
                return Err(NativeHostError::InvalidHandle);
            }
            self.ensure_current()?;
            serde_json::to_string(&handle).map_err(|_| NativeHostError::HostFailure)
        })();
        self.record_pause(started);
        result
    }

    fn call(&self, method: String, params: String) -> Result<String, NativeHostError> {
        let started = Instant::now();
        let result = (|| {
            self.admit_call()?;
            if method.is_empty()
                || method.len() > MAX_METHOD_BYTES
                || params.len() > MAX_CONTROL_BYTES
                || !method.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'.' | b'_' | b'-')
                })
            {
                return Err(NativeHostError::InvalidRequest);
            }
            let params: Value =
                serde_json::from_str(&params).map_err(|_| NativeHostError::InvalidRequest)?;
            let value = self.host.call(&method, params)?;
            let output = serde_json::to_string(&value).map_err(|_| NativeHostError::HostFailure)?;
            if output.len() > MAX_CONTROL_BYTES {
                return Err(NativeHostError::TooLarge);
            }
            self.ensure_current()?;
            Ok(output)
        })();
        self.record_pause(started);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::native_plugins::buffers::{BufferScope, BufferStore};
    use anywhere_protocol::native_bridge::{
        NativeComputeRequest, NativeContext, NativeSelection, NativeSelectionDirection,
    };
    use serde_json::json;
    use std::sync::{atomic::AtomicBool, Mutex};

    struct TestHost {
        buffers: Mutex<BufferStore>,
        scope: BufferScope,
        storage_allowed: AtomicBool,
    }

    impl TestHost {
        fn new(scope: BufferScope) -> Self {
            Self {
                buffers: Mutex::new(BufferStore::new()),
                scope,
                storage_allowed: AtomicBool::new(false),
            }
        }
    }

    impl NativeRuntimeHost for TestHost {
        fn read(&self, handle: &TextHandle) -> Result<String, NativeHostError> {
            self.buffers
                .lock()
                .unwrap()
                .get(&self.scope, handle)
                .map(str::to_owned)
                .map_err(|error| match error {
                    crate::application::native_plugins::buffers::BufferError::TextTooLarge => {
                        NativeHostError::TooLarge
                    }
                    _ => NativeHostError::InvalidHandle,
                })
        }

        fn write(&self, text: &str) -> Result<TextHandle, NativeHostError> {
            self.buffers
                .lock()
                .unwrap()
                .put(&self.scope, text)
                .map_err(|error| match error {
                    crate::application::native_plugins::buffers::BufferError::TextTooLarge
                    | crate::application::native_plugins::buffers::BufferError::ScopeLimitExceeded => {
                        NativeHostError::TooLarge
                    }
                    _ => NativeHostError::HostFailure,
                })
        }

        fn call(&self, method: &str, _: Value) -> Result<Value, NativeHostError> {
            if method != "storage.get" {
                return Err(NativeHostError::InvalidRequest);
            }
            if !self.storage_allowed.load(Ordering::Acquire) {
                return Err(NativeHostError::PermissionDenied);
            }
            Ok(json!(4))
        }
    }

    fn always_current() -> NativeCurrent {
        Arc::new(|| true)
    }

    fn compute_event(source: TextHandle) -> NativeEvent {
        NativeEvent::Compute {
            request_id: "compute-1".into(),
            request: NativeComputeRequest {
                source,
                mode: "jsonpath".into(),
                formula: "$[0]".into(),
                indentation: 2,
                selection: NativeSelection {
                    start: 0,
                    end: 0,
                    direction: NativeSelectionDirection::None,
                },
                source_formatted: false,
            },
        }
    }

    #[test]
    fn large_text_moves_through_buffers_without_growing_control_messages() {
        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope.clone()));
        let source = "x".repeat(MAX_TEXT_BYTES);
        let input = host
            .buffers
            .lock()
            .unwrap()
            .put(&scope, source.as_str())
            .unwrap();
        let event = json!({"source": input});
        assert!(serde_json::to_vec(&event).unwrap().len() < 512);
        let code = r#"
            export default {
                __anywhereDispatch(event) {
                    const text = __anywhereNativeRead(JSON.stringify(event.source));
                    const handle = JSON.parse(__anywhereNativeWrite(text));
                    return { output: handle, length: text.length };
                }
            };
        "#;
        let result = run_dispatch(code, &event, host.clone(), always_current()).unwrap();
        assert_eq!(result["length"], MAX_TEXT_BYTES);
        let output: TextHandle = serde_json::from_value(result["output"].clone()).unwrap();
        let stored = host
            .buffers
            .lock()
            .unwrap()
            .get(&scope, &output)
            .unwrap()
            .to_owned();
        assert_eq!(stored.len(), MAX_TEXT_BYTES);
        assert_eq!(stored.as_bytes()[0], b'x');
    }

    #[test]
    fn oversized_write_and_control_reply_are_rejected() {
        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope));
        let code = r#"
            export default {
                __anywhereDispatch() {
                    try {
                        __anywhereNativeWrite('x'.repeat(1048577));
                        return { code: 'none' };
                    } catch (error) {
                        return { code: error.message };
                    }
                }
            };
        "#;
        let result = run_dispatch(code, &json!({}), host.clone(), always_current()).unwrap();
        assert_eq!(result["code"], "TOO_LARGE");

        let code = r#"
            export default {
                __anywhereDispatch() {
                    return { value: 'x'.repeat(65537) };
                }
            };
        "#;
        let error = run_dispatch(code, &json!({}), host, always_current()).unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::OutputTooLarge);
    }

    #[test]
    fn oversized_highlight_spans_degrade_without_losing_compute_result() {
        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope));
        let code = r#"
            export default {
                __anywhereDispatch(event) {
                    const spans = [];
                    for (let index = 0; index < event.count; index++)
                        spans.push({start: index, end: index + 1, kind: 'number'});
                    return {
                        response: 'compute',
                        requestId: 'compute-1',
                        result: {count: 7, spanCount: spans.length, spans},
                    };
                }
            };
        "#;

        let small =
            run_dispatch(code, &json!({"count": 2}), host.clone(), always_current()).unwrap();
        assert_eq!(small["result"]["spanCount"], 2);
        assert_eq!(small["result"]["spans"].as_array().map(Vec::len), Some(2));

        let large = run_dispatch(
            code,
            &json!({"count": 1801}),
            host.clone(),
            always_current(),
        )
        .unwrap();
        assert_eq!(large["result"]["count"], 7);
        assert_eq!(large["result"]["spanCount"], 1801);
        assert!(large["result"].get("spans").is_none());

        let large = run_dispatch(
            code,
            &json!({"count": MAX_HIGHLIGHT_SPANS + 1}),
            host.clone(),
            always_current(),
        )
        .unwrap();
        assert_eq!(large["result"]["count"], 7);
        assert_eq!(large["result"]["spanCount"], MAX_HIGHLIGHT_SPANS + 1);
        assert!(large["result"].get("spans").is_none());

        let code = r#"
            export default {
                __anywhereDispatch() {
                    return {
                        response: 'compute',
                        requestId: 'compute-2',
                        result: {
                            count: 1,
                            diagnostics: [{
                                target: 'formula',
                                message: 'x'.repeat(70000),
                                code: 'QUERY_ERROR',
                            }],
                        },
                    };
                }
            };
        "#;
        let error = run_dispatch(code, &json!({}), host, always_current()).unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::OutputTooLarge);
    }

    #[test]
    fn dead_loop_cancellation_and_cpu_budget_are_distinct() {
        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope));
        let code = "export default { __anywhereDispatch() { while (true) {} } };";
        let active = Arc::new(AtomicBool::new(true));
        let flag = active.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            flag.store(false, Ordering::Release);
        });
        let error = run_dispatch(
            code,
            &json!({}),
            host.clone(),
            Arc::new(move || active.load(Ordering::Acquire)),
        )
        .unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::Cancelled);

        let error = run_dispatch_with_budget(
            code,
            &json!({}),
            host,
            always_current(),
            Duration::from_millis(10),
        )
        .unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::CpuBudgetExceeded);
    }

    #[test]
    fn native_event_limits_keep_resolvers_short_and_apply_explicit_budgets() {
        let resolve = NativeEvent::Resolve {
            request_id: "resolve-1".into(),
            resolver_id: "json-document".into(),
            input: NativeContext::default(),
        };
        let compute_source = TextHandle {
            id: "source".into(),
            generation: 1,
            bytes: 2,
        };
        let compute = compute_event(compute_source.clone());
        let resolver_limits = NativeRuntimeLimits::for_event(&resolve);
        let interactive_limits = NativeRuntimeLimits::for_event(&compute);
        assert_eq!(resolver_limits, NativeRuntimeLimits::RESOLVER);
        assert_eq!(interactive_limits, NativeRuntimeLimits::INTERACTIVE);
        assert!(interactive_limits.cpu_budget > resolver_limits.cpu_budget);
        assert!(resolver_limits.stack_budget > 0 && interactive_limits.stack_budget > 0);

        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope));
        let dead_loop = "export default { __anywhereDispatch() { while (true) {} } };";
        let error = run_native_event_with_limits(
            dead_loop,
            &compute_event(compute_source),
            host,
            always_current(),
            NativeRuntimeLimits {
                cpu_budget: Duration::from_millis(10),
                stack_budget: INTERACTIVE_STACK_BUDGET,
            },
        )
        .unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::CpuBudgetExceeded);
    }

    #[test]
    fn dispatch_limits_supply_the_quickjs_stack_budget() {
        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope));
        let code = r#"
            export default {
                __anywhereDispatch() {
                    const dive = depth => depth === 0 ? 0 : 1 + dive(depth - 1);
                    return dive(2048);
                }
            };
        "#;
        let error = run_dispatch_with_limits(
            code,
            &json!({}),
            host,
            always_current(),
            NativeRuntimeLimits {
                cpu_budget: DEFAULT_CPU_BUDGET,
                stack_budget: 64 * 1024,
            },
        )
        .unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::ScriptException);
    }

    #[test]
    fn host_capability_call_is_explicitly_authorized() {
        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope));
        let denied = r#"
            export default {
                async __anywhereDispatch() {
                    try {
                        __anywhereNativeCall('storage.get', '{"key":"indent"}');
                        return { error: 'none' };
                    } catch (error) {
                        return { error: error.message };
                    }
                }
            };
        "#;
        let result = run_dispatch(denied, &json!({}), host.clone(), always_current()).unwrap();
        assert_eq!(result["error"], "PERMISSION_DENIED");

        host.storage_allowed.store(true, Ordering::Release);
        let allowed = r#"
            export default {
                async __anywhereDispatch() {
                    return JSON.parse(
                        __anywhereNativeCall('storage.get', '{"key":"indent"}')
                    );
                }
            };
        "#;
        let result = run_dispatch(allowed, &json!({}), host, always_current()).unwrap();
        assert_eq!(result, json!(4));
    }

    #[test]
    fn fixed_dispatch_requires_default_export_and_bounds_event_control_json() {
        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope));
        let error = run_dispatch(
            "export const other = 1;",
            &json!({}),
            host.clone(),
            always_current(),
        )
        .unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::MissingExport);

        let oversized = json!({"padding": "x".repeat(MAX_CONTROL_BYTES)});
        let error = run_dispatch(
            "export default {__anywhereDispatch(){return null;}}",
            &oversized,
            host,
            always_current(),
        )
        .unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::InvalidInput);
    }

    #[test]
    fn closure_host_adapter_supports_async_dispatch() {
        let scope = BufferScope::new(1, "workspace", 1);
        let buffers = Arc::new(Mutex::new(BufferStore::new()));
        let read_buffers = buffers.clone();
        let read_scope = scope.clone();
        let write_buffers = buffers.clone();
        let write_scope = scope.clone();
        let host = Arc::new(NativeRuntimeHostFns {
            read: Arc::new(move |handle| {
                read_buffers
                    .lock()
                    .unwrap()
                    .get(&read_scope, handle)
                    .map(str::to_owned)
                    .map_err(|_| NativeHostError::InvalidHandle)
            }),
            write: Arc::new(move |text| {
                write_buffers
                    .lock()
                    .unwrap()
                    .put(&write_scope, text)
                    .map_err(|_| NativeHostError::HostFailure)
            }),
            call: Arc::new(|_, _| Err(NativeHostError::PermissionDenied)),
        });
        let code = r#"
            export default {
                async __anywhereDispatch() {
                    await Promise.resolve();
                    return { ok: true };
                }
            };
        "#;
        let result = run_dispatch(code, &json!({}), host, always_current()).unwrap();
        assert_eq!(result["ok"], true);
    }

    #[test]
    fn memory_failures_are_classified_independently_of_message_case() {
        use crate::application::js_sandbox::{
            classify_error, is_memory_message, InterruptReason, SandboxError,
        };
        use std::sync::atomic::AtomicU8;

        assert!(is_memory_message("Out of memory"));
        assert!(is_memory_message("InternalError: out of memory"));
        assert!(is_memory_message("Native plugin Memory Limit exceeded"));
        assert!(!is_memory_message("ordinary script failure"));

        let interrupt = AtomicU8::new(InterruptReason::Running as u8);
        let outcome = classify_error(rquickjs::Error::Allocation, &interrupt);
        assert!(matches!(outcome, Err(SandboxError::MemoryLimit)));
    }

    #[test]
    fn real_quickjs_memory_exhaustion_maps_to_memory_limit() {
        let scope = BufferScope::new(1, "workspace", 1);
        let host = Arc::new(TestHost::new(scope));
        let code = r#"
            export default {
                __anywhereDispatch() {
                    const values = [];
                    for (;;) values.push('x'.repeat(65536));
                }
            };
        "#;
        let error = run_dispatch_with_limits(
            code,
            &json!({}),
            host,
            always_current(),
            NativeRuntimeLimits {
                cpu_budget: Duration::from_secs(30),
                stack_budget: INTERACTIVE_STACK_BUDGET,
            },
        )
        .unwrap_err();
        assert_eq!(error.failure, NativeRuntimeFailure::MemoryLimit);
    }
}
