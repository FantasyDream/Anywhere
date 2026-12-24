//! One-shot context reads made for a frozen activation identity.
//!
//! Platform reads run independently of the first snapshot. A completed read is stored
//! in the session, then its seed is resolved through the ordinary provider graph for
//! whichever query revision is current. A late result never starts a new OS read.
use crate::application::{
    session::model::{ActivationCapture, CaptureStatus},
    session::resolver::Resolver,
};
use crate::core::context::{CaptureMetadata, ContextValue, ResolvedContext};
use anyhow::Result;
use anywhere_platform::{
    ApplicationInfo, ClipboardHost, ContextReadError, ContextReader, Platform,
};
use anywhere_protocol::*;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod clipboard;

pub(in crate::application) const MAX_CONTEXT_TEXT_BYTES: usize = 16 * 1024;
const MAX_FINDER_EXPANSION: usize = 8;
const CAPTURE_WAIT: Duration = Duration::from_secs(15);

const FINDER: u8 = 1;
const SELECTION: u8 = 2;
const BROWSER: u8 = 4;
const CLIPBOARD: u8 = 8;

/// Owns source policy and activation-local OS reads; it never owns a new session.
#[derive(Clone)]
pub(in crate::application) struct ContextCaptureService {
    policy: Arc<Mutex<CapturePolicy>>,
    context_reader: Arc<dyn ContextReader>,
    clipboard: Arc<dyn ClipboardHost>,
    resolver: Resolver,
}

/// A setting change advances the generation, so an in-flight OS read from the
/// previous setting cannot publish even if its source is turned back on quickly.
struct CapturePolicy {
    enabled: u8,
    generation: u64,
}

impl Default for CapturePolicy {
    fn default() -> Self {
        Self {
            enabled: FINDER | SELECTION | BROWSER | CLIPBOARD,
            generation: 0,
        }
    }
}

impl CapturePolicy {
    fn bit(source: ContextSource) -> u8 {
        match source {
            ContextSource::FinderSelection => FINDER,
            ContextSource::SelectedText => SELECTION,
            ContextSource::BrowserCurrentPage => BROWSER,
            ContextSource::Clipboard => CLIPBOARD,
            _ => 0,
        }
    }

    fn token(&self, source: ContextSource) -> Option<u64> {
        (self.enabled & Self::bit(source) != 0).then_some(self.generation)
    }

    fn allows(&self, source: ContextSource, token: u64) -> bool {
        self.generation == token && self.token(source).is_some()
    }

    fn set(&mut self, finder: bool, selected: bool, browser: bool, clipboard: bool) {
        self.enabled = 0;
        for (enabled, bit) in [
            (finder, FINDER),
            (selected, SELECTION),
            (browser, BROWSER),
            (clipboard, CLIPBOARD),
        ] {
            if enabled {
                self.enabled |= bit;
            }
        }
        self.generation = self.generation.wrapping_add(1);
    }
}

impl ContextCaptureService {
    pub fn new(platform: Arc<dyn Platform>, resolver: Resolver) -> Self {
        Self {
            policy: Arc::new(Mutex::new(Default::default())),
            context_reader: platform.clone(),
            clipboard: platform,
            resolver,
        }
    }

    /// Revoke issued execution while holding policy, preserving policy -> session order.
    pub fn set_sources(
        &self,
        finder: bool,
        selected_text: bool,
        browser_page: bool,
        clipboard: bool,
        revoke_execution: impl FnOnce(),
    ) {
        let mut policy = crate::core::sync::lock_for_revoke(&self.policy, "capture_policy");
        policy.set(finder, selected_text, browser_page, clipboard);
        revoke_execution();
    }

    fn token(&self, source: ContextSource) -> Option<u64> {
        crate::core::sync::lock_or_deny(&self.policy, "capture_policy")
            .ok()?
            .token(source)
    }

    #[cfg(test)]
    pub(in crate::application) fn poison_policy_for_test(&self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = self.policy.lock().unwrap();
            panic!("poison capture policy");
        }));
    }

    pub fn spawn_sources(&self, session_id: SessionId, frontmost: Option<ApplicationInfo>) {
        let Some(application) = frontmost else { return };
        let owner = Some(application.bundle_id.clone());

        if self.context_reader.file_selection_supported(&application) {
            if let Some(token) = self.token(ContextSource::FinderSelection) {
                let platform = self.context_reader.clone();
                let target = application.clone();
                self.spawn_capture(
                    token,
                    session_id,
                    ContextSource::FinderSelection,
                    owner.clone(),
                    move || finder_contexts_outcome(platform.selected_file_paths(&target)?),
                );
            }
        }

        if self
            .context_reader
            .browser_current_url_supported(&application)
        {
            if let Some(token) = self.token(ContextSource::BrowserCurrentPage) {
                let platform = self.context_reader.clone();
                let target = application.clone();
                self.spawn_capture(
                    token,
                    session_id,
                    ContextSource::BrowserCurrentPage,
                    owner.clone(),
                    move || {
                        let context = platform
                            .browser_current_url(&target)?
                            .as_deref()
                            .map(browser_context)
                            .transpose()?
                            .flatten();
                        Ok(CaptureRead {
                            contexts: context.into_iter().collect(),
                            truncated: false,
                        })
                    },
                );
            }
        }

        if let Some(token) = self.token(ContextSource::SelectedText) {
            let platform = self.context_reader.clone();
            self.spawn_capture(
                token,
                session_id,
                ContextSource::SelectedText,
                owner,
                move || {
                    let context = platform
                        .selected_text(&application)?
                        .map(|text| text_context(text, ContextSource::SelectedText))
                        .transpose()?
                        .flatten();
                    Ok(CaptureRead {
                        contexts: context.into_iter().collect(),
                        truncated: false,
                    })
                },
            );
        }
    }

    fn begin_pending_capture(
        &self,
        session_id: SessionId,
        source: ContextSource,
    ) -> Option<PendingCaptureGuard> {
        let mut session = self.resolver.session.access().ok()?;
        if session.state.session_id != session_id || !self.resolver.is_session_active(session_id) {
            return None;
        }
        session.pending_context_captures = session.pending_context_captures.saturating_add(1);
        session.identity.begin_capture(source);
        Some(PendingCaptureGuard {
            resolver: self.resolver.clone(),
            session_id,
            source,
        })
    }

    fn spawn_capture(
        &self,
        token: u64,
        session_id: SessionId,
        source: ContextSource,
        owner: Option<String>,
        read: impl FnOnce() -> Result<CaptureRead> + Send + 'static,
    ) {
        let Some(pending) = self.begin_pending_capture(session_id, source) else {
            return;
        };
        let service = self.clone();
        tokio::spawn(async move {
            let _pending = pending;
            if !crate::core::sync::lock_or_deny(&service.policy, "capture_policy")
                .is_ok_and(|policy| policy.allows(source, token))
            {
                return;
            }
            let result = tokio::task::spawn_blocking(read).await;
            let captured_at_ms = now_ms();
            let (status, truncated, mut contexts) = match result {
                Ok(Ok(read)) if read.contexts.is_empty() => {
                    (CaptureStatus::Empty, read.truncated, read.contexts)
                }
                Ok(Ok(read)) => (CaptureStatus::Captured, read.truncated, read.contexts),
                Ok(Err(error)) => (failure_status(&error), false, Vec::new()),
                Err(_) => (CaptureStatus::Failed, false, Vec::new()),
            };
            for context in &mut contexts {
                context.capture = Some(CaptureMetadata {
                    captured_at_ms,
                    owning_app: owner.clone(),
                });
            }
            service
                .publish_capture(
                    token,
                    session_id,
                    ActivationCapture {
                        source,
                        captured_at_ms,
                        status,
                        truncated,
                        contexts,
                    },
                )
                .await;
        });
    }
}

struct PendingCaptureGuard {
    resolver: Resolver,
    session_id: SessionId,
    source: ContextSource,
}

impl Drop for PendingCaptureGuard {
    fn drop(&mut self) {
        if let Ok(mut session) = self.resolver.session.access() {
            if session.state.session_id == self.session_id {
                session.pending_context_captures =
                    session.pending_context_captures.saturating_sub(1);
                session.identity.cancel_pending_capture(self.source);
            }
        }
    }
}

fn text_context(text: String, source: ContextSource) -> Result<Option<ResolvedContext>> {
    if text.len() > MAX_CONTEXT_TEXT_BYTES {
        return Err(ContextReadError::TooLarge.into());
    }
    if text.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(ResolvedContext::new(
        TEXT,
        ContextValue::Text(text.into()),
        source,
        "platform.activation",
    )))
}

fn browser_context(raw: &str) -> Result<Option<ResolvedContext>> {
    if raw.len() > 8 * 1024 {
        return Err(ContextReadError::TooLarge.into());
    }
    let Ok(url) = url::Url::parse(raw) else {
        return Ok(None);
    };
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Ok(None);
    }
    Ok(Some(ResolvedContext::new(
        URL,
        ContextValue::Url(url),
        ContextSource::BrowserCurrentPage,
        "platform.browser_current_page",
    )))
}

struct CaptureRead {
    contexts: Vec<ResolvedContext>,
    truncated: bool,
}

#[cfg(test)]
pub(in crate::application) fn finder_contexts(paths: Vec<PathBuf>) -> Result<Vec<ResolvedContext>> {
    finder_contexts_outcome(paths).map(|read| read.contexts)
}

fn finder_contexts_outcome(paths: Vec<PathBuf>) -> Result<CaptureRead> {
    if paths.is_empty() {
        return Ok(CaptureRead {
            contexts: Vec::new(),
            truncated: false,
        });
    }
    let truncated = paths.len() > MAX_FINDER_EXPANSION;
    let mut contexts = Vec::new();
    if paths.len() > 1 {
        let mut selection = ResolvedContext::new(
            FILE_SELECTION,
            ContextValue::FileSelection(paths.clone().into()),
            ContextSource::FinderSelection,
            "platform.finder_selection",
        );
        selection.id = "capture.finder.selection".into();
        contexts.push(selection);
    }
    let parent = contexts.first().map(|context| context.id.clone());
    for (index, path) in paths.into_iter().take(MAX_FINDER_EXPANSION).enumerate() {
        let value = if path.is_dir() {
            Some((DIRECTORY, ContextValue::Directory(path)))
        } else if path.is_file() {
            Some((FILE, ContextValue::File(path)))
        } else {
            None
        };
        if let Some((type_id, value)) = value {
            let selected_file = match &value {
                ContextValue::File(path) if parent.is_none() => {
                    anywhere_platform::selected_file::SelectedFileIdentity::capture(path).ok()
                }
                _ => None,
            };
            let mut child = ResolvedContext::new(
                type_id,
                value,
                ContextSource::FinderSelection,
                "platform.finder_selection",
            );
            child.id = format!("capture.finder.item.{index}");
            child.selected_file = selected_file;
            child.source_context_id = parent.clone();
            child.depth = u8::from(parent.is_some());
            contexts.push(child);
        }
    }
    Ok(CaptureRead {
        contexts,
        truncated,
    })
}

pub(in crate::application) fn failure_status(error: &anyhow::Error) -> CaptureStatus {
    if let Some(status) = error.downcast_ref::<ContextReadError>() {
        return match status {
            ContextReadError::PermissionDenied => CaptureStatus::PermissionDenied,
            ContextReadError::Unsupported => CaptureStatus::Unsupported,
            ContextReadError::ApplicationChanged => CaptureStatus::ApplicationChanged,
            ContextReadError::Unavailable => CaptureStatus::Unavailable,
            ContextReadError::TimedOut => CaptureStatus::TimedOut,
            ContextReadError::TooLarge => CaptureStatus::TooLarge,
            ContextReadError::TooManyItems => CaptureStatus::TooManyItems,
        };
    }
    CaptureStatus::Failed
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

impl ContextCaptureService {
    /// Store the capture first, then enrich the latest committed revision. The watch
    /// receiver is subscribed before inspecting state so the first commit cannot be missed.
    async fn publish_capture(&self, token: u64, session_id: SessionId, capture: ActivationCapture) {
        let resolver = &self.resolver;
        let contexts = capture.contexts.clone();
        {
            let Ok(policy) = crate::core::sync::lock_or_deny(&self.policy, "capture_policy") else {
                return;
            };
            if !policy.allows(capture.source, token) {
                return;
            }
            let Ok(mut session) = resolver.session.access() else {
                return;
            };
            if session.state.session_id != session_id || !resolver.is_session_active(session_id) {
                return;
            }
            session.record_capture(capture);
        }
        if contexts.is_empty() {
            let _ = resolver.recompute_current(session_id);
            return;
        }
        if resolver.session.access().is_ok_and(|session| {
            matches!(
                session.input_mode,
                InputMode::Content | InputMode::Search | InputMode::FileSearch
            ) || (session.input_mode == InputMode::Environment
                && contexts.iter().all(|context| {
                    matches!(
                        context.source,
                        ContextSource::Clipboard | ContextSource::SelectedText
                    )
                }))
        }) {
            let _ = resolver.recompute_current(session_id);
            return;
        }
        let mut updates = resolver.latest_tx.subscribe();
        loop {
            enum Next {
                Wait,
                Resolved,
                Start(Revision),
            }
            let next = {
                let Ok(session) = resolver.session.access() else {
                    return;
                };
                if session.state.session_id != session_id || !resolver.is_session_active(session_id)
                {
                    return;
                }
                if contexts.iter().all(|seed| {
                    session.resolution.committed_contexts.iter().any(|held| {
                        held.type_id == seed.type_id
                            && held.value.shared_text() == seed.value.shared_text()
                            && held.source == seed.source
                    })
                }) {
                    Next::Resolved
                } else if let Some(revision) = session.resolution.committed_revision {
                    Next::Start(revision)
                } else {
                    Next::Wait
                }
            };
            let revision = match next {
                Next::Resolved => return,
                Next::Wait => {
                    if tokio::time::timeout(CAPTURE_WAIT, updates.changed())
                        .await
                        .is_err()
                    {
                        return;
                    }
                    continue;
                }
                Next::Start(revision) => revision,
            };
            let started = Instant::now();
            let execution = resolver.execution(session_id, revision);
            let run = resolver.build_run(&execution, contexts.clone());
            let Some(resolution) = resolver.resolve_until(session_id, run, started).await else {
                if tokio::time::timeout(CAPTURE_WAIT, updates.changed())
                    .await
                    .is_err()
                {
                    return;
                }
                continue;
            };
            match resolver.commit(
                session_id,
                revision,
                resolution.contexts,
                resolution.diagnostics,
                false,
                started,
            ) {
                Ok(Some(_)) => return,
                Ok(None) => {
                    if tokio::time::timeout(CAPTURE_WAIT, updates.changed())
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    }
}

#[cfg(test)]
mod tests;
