//! Shared QuickJS sandbox primitives for finite Web background and native plugin runs.
use rquickjs::{Context, Ctx, Runtime};
use std::sync::{
    atomic::{AtomicU64, AtomicU8, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

use crate::{
    application::session::coordinator::SessionCoordinator,
    core::context::{ExecutionContext, ResolvedContext},
};

pub(super) fn detached_text_execution(
    session: &SessionCoordinator,
    text: &str,
) -> Option<(ExecutionContext, ResolvedContext)> {
    let (id, revision, epoch) = {
        let guard = session.access().ok()?;
        (
            guard.state.session_id,
            guard.state.revision,
            session.execution_epoch(),
        )
    };
    let epoch_guard = session.epoch_guard();
    let mut execution = ExecutionContext::detached(id, revision);
    execution.guard = Some(Arc::new(move || {
        epoch_guard.load(Ordering::Acquire) == epoch
    }));
    let input = crate::features::text::provider::text_context(text)?;
    Some((execution, input))
}

pub(super) type SandboxCurrent = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InterruptReason {
    Running = 0,
    Cancelled = 1,
    CpuBudget = 2,
}

impl InterruptReason {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Cancelled,
            2 => Self::CpuBudget,
            _ => Self::Running,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SandboxError {
    Cancelled,
    CpuBudgetExceeded,
    MemoryLimit,
    ScriptException(Option<String>),
}

pub(super) enum RunError<E> {
    Engine(rquickjs::Error),
    Rejected(E),
}

impl<E> From<rquickjs::Error> for RunError<E> {
    fn from(error: rquickjs::Error) -> Self {
        Self::Engine(error)
    }
}

#[derive(Clone, Copy)]
pub(super) enum ExceptionPolicy {
    Web,
    Native,
}

pub(super) struct SandboxVm {
    runtime: Runtime,
    context: Context,
    paused: Arc<AtomicU64>,
    interrupt: Arc<AtomicU8>,
}

impl SandboxVm {
    pub fn new(
        memory_limit: usize,
        stack_limit: usize,
        cpu_budget: Duration,
        current: SandboxCurrent,
    ) -> Result<Self, SandboxError> {
        let runtime = Runtime::new().map_err(|_| SandboxError::MemoryLimit)?;
        runtime.set_memory_limit(memory_limit);
        runtime.set_max_stack_size(stack_limit);
        let started = Instant::now();
        let paused = Arc::new(AtomicU64::new(0));
        let paused_interrupt = paused.clone();
        let interrupt = Arc::new(AtomicU8::new(InterruptReason::Running as u8));
        let interrupted = interrupt.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || {
            if !current() {
                interrupted.store(InterruptReason::Cancelled as u8, Ordering::Relaxed);
                return true;
            }
            if started.elapsed().saturating_sub(Duration::from_nanos(
                paused_interrupt.load(Ordering::Relaxed),
            )) > cpu_budget
            {
                interrupted.store(InterruptReason::CpuBudget as u8, Ordering::Relaxed);
                return true;
            }
            false
        })));
        let context = Context::full(&runtime).map_err(|_| SandboxError::MemoryLimit)?;
        Ok(Self {
            runtime,
            context,
            paused,
            interrupt,
        })
    }

    pub fn paused_counter(&self) -> Arc<AtomicU64> {
        self.paused.clone()
    }

    pub fn run<T, E: From<SandboxError>>(
        self,
        policy: ExceptionPolicy,
        body: impl FnOnce(Ctx<'_>) -> Result<T, RunError<E>>,
    ) -> Result<T, E> {
        let error = match self.context.with(body) {
            Ok(value) => return Ok(value),
            Err(RunError::Rejected(error)) => return Err(error),
            Err(RunError::Engine(error)) => error,
        };
        classify_error(error, &self.interrupt)?;
        // Inspect only after leaving context.with to avoid re-borrowing Runtime.
        self.runtime.set_memory_limit(usize::MAX);
        Err(self
            .context
            .with(|ctx| inspect_exception(&ctx, policy))
            .into())
    }
}

pub(super) fn record_pause(paused: &AtomicU64, started: Instant) {
    let elapsed = started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    paused.fetch_add(elapsed, Ordering::Relaxed);
}

pub(super) fn classify_error(
    error: rquickjs::Error,
    interrupt: &AtomicU8,
) -> Result<(), SandboxError> {
    match InterruptReason::from_u8(interrupt.load(Ordering::Relaxed)) {
        InterruptReason::Cancelled => return Err(SandboxError::Cancelled),
        InterruptReason::CpuBudget => return Err(SandboxError::CpuBudgetExceeded),
        InterruptReason::Running => {}
    }
    if matches!(error, rquickjs::Error::Allocation) {
        return Err(SandboxError::MemoryLimit);
    }
    if matches!(error, rquickjs::Error::Exception) {
        return Ok(());
    }
    Err(SandboxError::ScriptException(None))
}

fn inspect_exception(ctx: &Ctx<'_>, policy: ExceptionPolicy) -> SandboxError {
    // Native also recognizes SDK memory-limit messages and primitive throws.
    // Web jobs only treat QuickJS's exact OOM exception and null as exhaustion.
    let native = matches!(policy, ExceptionPolicy::Native);
    let exception = ctx.catch();
    // QuickJS throws JS_NULL when heap exhaustion prevents allocating InternalError.
    if exception.is_null() || (native && exception.is_undefined()) {
        return SandboxError::MemoryLimit;
    }
    if let Some(exc) = exception.as_exception() {
        if exc
            .message()
            .as_deref()
            .is_some_and(|message| match policy {
                ExceptionPolicy::Web => message == "out of memory",
                ExceptionPolicy::Native => is_memory_message(message),
            })
        {
            return SandboxError::MemoryLimit;
        }
        // Never forward the message, which can include user input.
        // In debug or isolated dev mode, attach only sanitized call-frame locations.
        let stack = dev_stack_enabled()
            .then(|| exc.stack().and_then(|raw| sanitize_stack(&raw)))
            .flatten();
        return SandboxError::ScriptException(stack);
    }
    if native
        && exception
            .as_string()
            .and_then(|message| message.to_string().ok())
            .as_deref()
            .is_some_and(is_memory_message)
    {
        return SandboxError::MemoryLimit;
    }
    SandboxError::ScriptException(None)
}

fn dev_stack_enabled() -> bool {
    cfg!(debug_assertions) || std::env::var_os("ANYWHERE_DATA_DIR").is_some()
}

pub(super) fn is_memory_message(message: &str) -> bool {
    let normalized = message.trim().to_ascii_lowercase();
    normalized.contains("out of memory") || normalized.contains("memory limit")
}

fn sanitize_stack(raw: &str) -> Option<String> {
    let mut out = String::new();
    for line in raw
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("at "))
        .take(8)
    {
        if !out.is_empty() {
            out.push_str("; ");
        }
        // Each frame starts with ASCII "at ", so filtering cannot empty it.
        out.extend(line.chars().filter(|ch| !ch.is_control()).take(1024));
        if out.len() >= 1024 {
            out.truncate(out.floor_char_boundary(1024));
            break;
        }
    }
    if out.is_empty() {
        return None;
    }
    Some(out)
}
