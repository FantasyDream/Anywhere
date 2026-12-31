//! Activation: capture the environment, publish the first snapshot.
//
// The frontmost application identity is captured before the host is told to show
// anything. Platform sources read that app independently; their values reflect
// when each read completes, not necessarily the exact hotkey instant.
use crate::application::launcher_service::Application;
use crate::application::session::model::LauncherSession;
use crate::application::session::resolver::Resolver;
use crate::core::session::facts::{FactValue, GIT};
use crate::features::filesystem::provider::DirectoryMemo;
use anyhow::{Context, Result};
use anywhere_protocol::*;
use std::{sync::Arc, time::Instant};
use tracing::Instrument;

impl Application {
    fn mark_frontmost_ready(sender: &tokio::sync::watch::Sender<SessionId>, session_id: SessionId) {
        sender.send_if_modified(|current| {
            if session_id > *current {
                *current = session_id;
                true
            } else {
                false
            }
        });
    }

    /// Wait until `frontmost_application()` finishes for `session_id` (or a newer
    /// session supersedes it). Returns immediately when already completed.
    pub async fn wait_for_frontmost(&self, session_id: SessionId) {
        if session_id == 0 {
            return;
        }
        let mut receiver = self.frontmost_ready.subscribe();
        while *receiver.borrow_and_update() < session_id {
            if receiver.changed().await.is_err() {
                break;
            }
        }
    }

    /// Reserve a session before any asynchronous work. Hosts can cancel it immediately.
    pub fn begin_activation(&self) -> Result<SessionId> {
        let mut session = self.session()?;
        let session_id = self
            .native_plugins
            .begin_activation(session.state.session_id)?;
        self.file_search_source.clear();
        self.web_plugins.reset()?;
        *session = crate::application::session::model::LauncherSession::reserved(
            session_id,
            self.resolver.base_registry(),
        );
        self.resolver.reset_session(session_id);
        Ok(session_id)
    }

    pub async fn activate_session(
        &self,
        session_id: SessionId,
    ) -> Result<Option<Arc<LauncherState>>> {
        self.activate_session_with(session_id, false).await
    }

    pub async fn activate_session_with(
        &self,
        session_id: SessionId,
        prompt_accessibility: bool,
    ) -> Result<Option<Arc<LauncherState>>> {
        self.activate_session_in_mode(
            session_id,
            prompt_accessibility,
            InputMode::CapturedEnvironment,
        )
        .await
    }

    /// Select the input graph before any asynchronous capture can publish.
    pub async fn activate_session_in_mode(
        &self,
        session_id: SessionId,
        prompt_accessibility: bool,
        input_mode: InputMode,
    ) -> Result<Option<Arc<LauncherState>>> {
        struct FrontmostReadyGuard<'a> {
            sender: &'a tokio::sync::watch::Sender<SessionId>,
            session_id: SessionId,
            done: bool,
        }
        impl Drop for FrontmostReadyGuard<'_> {
            fn drop(&mut self) {
                if !self.done {
                    Application::mark_frontmost_ready(self.sender, self.session_id);
                }
            }
        }
        let mut frontmost_guard = FrontmostReadyGuard {
            sender: &self.frontmost_ready,
            session_id,
            done: false,
        };
        if !self.resolver.is_current(session_id, 0) {
            return Ok(None);
        }
        {
            let mut session = self.session()?;
            if session.state.session_id != session_id || session.activation_started {
                return Ok(None);
            }
            session.input_mode = input_mode;
            session.activation_started = true;
        }
        let start = Instant::now();
        let platform = self.platform.clone();
        let (frontmost, frontmost_capture_status) =
            match tokio::task::spawn_blocking(move || platform.frontmost_application())
                .await
                .context("foreground capture task failed")?
            {
                Ok(frontmost) => (frontmost, None),
                Err(error) => {
                    tracing::warn!(session_id, %error, "frontmost_application_capture_failed");
                    (
                        None,
                        Some(crate::application::session::capture::failure_status(&error)),
                    )
                }
            };
        if !self.resolver.is_current(session_id, 0) {
            return Ok(None);
        }
        let source_app = Self::source_app_of(frontmost.as_ref());
        {
            let mut session = self.session()?;
            if !self.resolver.is_current(session_id, 0) {
                return Ok(None);
            }
            session.identity.frontmost = frontmost.clone();
            session.identity.frontmost_capture_status = frontmost_capture_status;
            session.identity.source_app = source_app.clone();
            session.supplemental_pending = true;
        }
        Self::mark_frontmost_ready(&self.frontmost_ready, session_id);
        frontmost_guard.done = true;
        self.resolver.set_directory(
            frontmost
                .as_ref()
                .map(|app| DirectoryMemo::start(self.platform.clone(), app.clone())),
        );
        tracing::info!(
            session_id,
            duration_us = start.elapsed().as_micros() as u64,
            "activation_context_captured"
        );
        self.context_capture
            .spawn_sources(session_id, frontmost.clone());
        self.prepare_app_actions(session_id, frontmost.as_ref(), prompt_accessibility)
            .await;
        let catalog_generation = self
            .resolver
            .application_index
            .spawn_scan(self.platform.clone());
        let supplemental = self.spawn_supplemental(session_id, source_app);
        let graph_started = Instant::now();
        let execution = self.resolver.execution(session_id, 0);
        let Some(seeds) = self.resolver.seeds_for(session_id, "") else {
            self.finish_supplemental(session_id);
            supplemental.abort();
            return Ok(None);
        };
        let run = self.resolver.build_run(&execution, seeds);
        let state = async {
            tracing::info!("session_created");
            let committed = self
                .publish_resolution(
                    session_id,
                    0,
                    run,
                    graph_started,
                    self.startup_diagnostics.clone(),
                )
                .await?;
            if committed.is_some() {
                tracing::info!(
                    session_id,
                    duration_us = graph_started.elapsed().as_micros() as u64,
                    "activation_actions_ready"
                );
            }
            Ok(committed)
        }
        .instrument(tracing::info_span!("activate", session_id, revision = 0))
        .await;
        self.spawn_index_recompute(session_id, catalog_generation);
        state
    }

    /// Git availability, clipboard and history do not block the first snapshot.
    ///
    /// The graph budget starts when resolution starts, so these probes cannot spend it.
    fn spawn_supplemental(
        &self,
        session_id: SessionId,
        source_app: String,
    ) -> tokio::task::JoinHandle<()> {
        let platform = self.platform.clone();
        let history = self.resolver.history.clone();
        let resolver = self.resolver.clone();
        let clipboard = self.context_capture.prepare_clipboard(session_id);
        tokio::spawn(async move {
            let git_available = tokio::task::spawn_blocking({
                let platform = platform.clone();
                move || platform.git_available()
            });
            let clipboard_refresh = clipboard.start();
            let usage = tokio::task::spawn_blocking(move || {
                let history = history
                    .lock()
                    .map_err(|_| anyhow::anyhow!("history lock poisoned"))?;
                Ok::<_, anyhow::Error>((history.load(&source_app), history.load_global_shared()))
            });
            // Each probe publishes when it finishes. A clipboard permission prompt can remain
            // open indefinitely; it must not keep usage/frecency or Git availability stale.
            let usage_refresh = async {
                let mut diagnostics = Vec::new();
                let (usage_map, app_usage) = match usage.await {
                    Ok(Ok((scoped, global))) => {
                        let scoped = match scoped {
                            Ok(value) => value,
                            Err(error) => {
                                diagnostics
                                    .push(format!("Usage history could not be loaded: {error:#}"));
                                Default::default()
                            }
                        };
                        let global = match global {
                            Ok(value) => value,
                            Err(error) => {
                                diagnostics
                                    .push(format!("Usage history could not be loaded: {error:#}"));
                                Default::default()
                            }
                        };
                        (std::sync::Arc::new(scoped), global)
                    }
                    failure => {
                        diagnostics.push(format!("Usage history task failed: {failure:?}"));
                        (Default::default(), Default::default())
                    }
                };
                publish_supplemental(&resolver, session_id, diagnostics, move |session, _| {
                    session.replace_usage(usage_map, app_usage);
                    true
                });
            };
            let git_refresh = async {
                let mut diagnostics = Vec::new();
                let git_flag = match git_available.await {
                    Ok(available) => Some(available),
                    Err(error) => {
                        diagnostics.push(format!("{GIT}: {error}"));
                        None
                    }
                };
                publish_supplemental(
                    &resolver,
                    session_id,
                    diagnostics,
                    move |session, details| {
                        git_flag.is_some_and(|available| {
                            if let Err(error) = session.record_fact(GIT, FactValue::Flag(available))
                            {
                                details.push(format!("{GIT}: {error:#}"));
                                false
                            } else {
                                true
                            }
                        })
                    },
                );
            };
            tokio::join!(usage_refresh, git_refresh, clipboard_refresh);
            if let Ok(mut session) = resolver.session.access() {
                if session.state.session_id == session_id {
                    session.supplemental_pending = false;
                }
            }
        })
    }

    fn finish_supplemental(&self, session_id: SessionId) {
        if let Ok(mut session) = self.session() {
            if session.state.session_id == session_id {
                session.supplemental_pending = false;
            }
        }
    }
}

/// Merge one late result only into the activation that requested it. `record_fact` and
/// `replace_usage` advance the session input epoch, so a concurrent snapshot commit retries.
fn publish_supplemental(
    resolver: &Resolver,
    session_id: SessionId,
    mut diagnostics: Vec<String>,
    apply: impl FnOnce(&mut LauncherSession, &mut Vec<String>) -> bool,
) {
    let changed = {
        let Ok(mut session) = resolver.session.access() else {
            return;
        };
        if session.state.session_id != session_id || !resolver.is_session_active(session_id) {
            return;
        }
        let changed = apply(&mut session, &mut diagnostics);
        let has_diagnostics = !diagnostics.is_empty();
        if !diagnostics.is_empty() {
            session.state_mut().diagnostics.extend(diagnostics);
        }
        changed || has_diagnostics
    };
    if changed {
        let _ = resolver.recompute_current(session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::session::model::CaptureStatus;
    use crate::core::action::descriptor::ActionRegistry;
    use crate::core::ranking::usage::MemoryUsage;
    use crate::core::session::facts::CLIPBOARD;
    use anywhere_platform::{
        ApplicationCatalog, ApplicationHost, ApplicationInfo, ClipboardHost, ContextReader,
        FileSearchHost, GitHost, MenuHost, ResourceOpener,
    };
    use std::path::Path;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;
    use tokio::sync::Notify;

    struct HeldClipboard {
        text: String,
        released: Mutex<bool>,
        signal: Condvar,
        entered: Notify,
    }

    impl HeldClipboard {
        fn release(&self) {
            *self.released.lock().unwrap() = true;
            self.signal.notify_all();
        }
    }

    impl ApplicationCatalog for HeldClipboard {}
    impl ApplicationHost for HeldClipboard {
        fn frontmost_application(&self) -> Result<Option<ApplicationInfo>> {
            Ok(None)
        }
    }
    impl ContextReader for HeldClipboard {
        fn application_directory(&self, _: &ApplicationInfo) -> Result<Option<std::path::PathBuf>> {
            Ok(None)
        }
    }
    impl ClipboardHost for HeldClipboard {
        fn copy_text(&self, _: &str) -> Result<()> {
            Ok(())
        }
        fn clipboard_text(&self) -> Result<Option<String>> {
            self.entered.notify_one();
            let mut released = self.released.lock().unwrap();
            while !*released {
                released = self.signal.wait(released).unwrap();
            }
            Ok(Some(self.text.clone()))
        }
        fn clipboard_snapshot(&self) -> Result<anywhere_platform::ClipboardSnapshot> {
            Ok(anywhere_platform::ClipboardSnapshot {
                text: self.clipboard_text()?,
                age_ms: Some(123),
            })
        }
    }
    impl FileSearchHost for HeldClipboard {}
    impl ResourceOpener for HeldClipboard {
        fn open_url(&self, _: &str) -> Result<()> {
            Ok(())
        }
        fn open_file(&self, _: &Path) -> Result<()> {
            Ok(())
        }
        fn reveal_file(&self, _: &Path) -> Result<()> {
            Ok(())
        }
        fn open_directory(&self, _: &Path) -> Result<()> {
            Ok(())
        }
        fn open_terminal(&self, _: &Path) -> Result<()> {
            Ok(())
        }
    }
    impl MenuHost for HeldClipboard {}
    impl GitHost for HeldClipboard {}
    impl anywhere_platform::BrowserWorkbenchHost for HeldClipboard {}

    #[tokio::test]
    async fn old_clipboard_result_cannot_modify_a_new_session() {
        let platform = Arc::new(HeldClipboard {
            text: "stale clipboard".into(),
            released: Mutex::new(false),
            signal: Condvar::new(),
            entered: Notify::new(),
        });
        let app = Application::new(
            platform.clone(),
            ActionRegistry::default(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let first = app.begin_activation().unwrap();
        let worker = app.spawn_supplemental(first, String::new());
        let started =
            tokio::time::timeout(Duration::from_secs(2), platform.entered.notified()).await;
        if started.is_err() {
            platform.release();
        }
        started.expect("clipboard probe never started");
        let second = app.begin_activation().unwrap();
        platform.release();
        tokio::time::timeout(Duration::from_secs(2), worker)
            .await
            .expect("old supplemental task did not finish")
            .unwrap();

        let session = app.session().unwrap();
        assert_eq!(session.state.session_id, second);
        assert!(session.environment.is_empty());
        assert!(session.usage.is_empty());
        assert!(session.app_usage.is_empty());
        assert!(session.state.diagnostics.is_empty());
        assert_eq!(session.resolution.inputs_epoch, 0);
    }

    #[tokio::test]
    async fn oversized_clipboard_is_unavailable_in_context_and_facts() {
        let platform = Arc::new(HeldClipboard {
            text: "x".repeat(crate::application::session::capture::MAX_CONTEXT_TEXT_BYTES + 1),
            released: Mutex::new(true),
            signal: Condvar::new(),
            entered: Notify::new(),
        });
        let app = Application::new(
            platform,
            ActionRegistry::default(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let session_id = app.begin_activation().unwrap();
        app.spawn_supplemental(session_id, String::new())
            .await
            .unwrap();
        let session = app.session().unwrap();
        assert!(!session.environment.contains_key(CLIPBOARD));
        let capture = session
            .identity
            .captures
            .iter()
            .find(|capture| capture.source == ContextSource::Clipboard)
            .unwrap();
        assert_eq!(capture.status, CaptureStatus::TooLarge);
        assert!(capture.contexts.is_empty());
    }

    #[tokio::test]
    async fn disabling_clipboard_during_a_read_discards_its_fact() {
        let platform = Arc::new(HeldClipboard {
            text: "https://example.org/copied".into(),
            released: Mutex::new(false),
            signal: Condvar::new(),
            entered: Notify::new(),
        });
        let app = Application::new(
            platform.clone(),
            ActionRegistry::default(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let session_id = app.begin_activation().unwrap();
        let worker = app.spawn_supplemental(session_id, String::new());
        platform.entered.notified().await;
        app.set_capture_sources(true, true, true, false);
        platform.release();
        worker.await.unwrap();
        let session = app.session().unwrap();
        assert!(!session.environment.contains_key(CLIPBOARD));
        assert!(session.identity.captures.is_empty());
    }

    #[tokio::test]
    async fn reenabled_clipboard_rejects_the_old_read_but_accepts_a_new_activation() {
        let platform = Arc::new(HeldClipboard {
            text: "https://example.org/copied".into(),
            released: Mutex::new(false),
            signal: Condvar::new(),
            entered: Notify::new(),
        });
        let app = Application::new(
            platform.clone(),
            ActionRegistry::default(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let first = app.begin_activation().unwrap();
        let worker = app.spawn_supplemental(first, String::new());
        let started =
            tokio::time::timeout(Duration::from_secs(2), platform.entered.notified()).await;
        if started.is_err() {
            platform.release();
        }
        started.unwrap();
        app.set_capture_sources(true, true, true, false);
        app.set_capture_sources(true, true, true, true);
        platform.release();
        tokio::time::timeout(Duration::from_secs(2), worker)
            .await
            .unwrap()
            .unwrap();
        {
            let session = app.session().unwrap();
            assert!(!session.environment.contains_key(CLIPBOARD));
            assert!(session.identity.captures.is_empty());
            assert!(session.identity.clipboard_age_ms.is_none());
        }
        let second = app.begin_activation().unwrap();
        // Search mode records capture metadata without waiting for a provider graph.
        app.session().unwrap().input_mode = InputMode::Search;
        app.spawn_supplemental(second, String::new()).await.unwrap();
        let session = app.session().unwrap();
        assert_eq!(session.identity.clipboard_age_ms, Some(123));
        assert_eq!(
            session.environment.get(CLIPBOARD),
            Some(&FactValue::Text("https://example.org/copied".into()))
        );
        let capture = &session.identity.captures[0];
        assert_eq!(capture.source, ContextSource::Clipboard);
        assert_eq!(capture.status, CaptureStatus::Captured);
        assert_eq!(capture.contexts.len(), 1);
    }

    #[tokio::test]
    async fn queued_clipboard_capture_does_not_adopt_a_new_policy() {
        let app = Application::new(
            Arc::new(HeldClipboard {
                text: "https://example.org/copied".into(),
                released: Mutex::new(true),
                signal: Condvar::new(),
                entered: Notify::new(),
            }),
            ActionRegistry::default(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let id = app.begin_activation().unwrap();
        app.session().unwrap().input_mode = InputMode::Search;
        let worker = app.spawn_supplemental(id, String::new());
        // The worker has not been polled on this current-thread runtime.
        app.set_capture_sources(false, false, false, false);
        app.set_capture_sources(true, true, true, true);
        worker.await.unwrap();
        let session = app.session().unwrap();
        assert!(!session.environment.contains_key(CLIPBOARD));
        assert!(session.identity.captures.is_empty());
        assert!(session.identity.clipboard_age_ms.is_none());
    }
    #[tokio::test]
    async fn command_and_watch_receive_the_same_immutable_snapshot() {
        let app = Application::new(
            Arc::new(crate::application::source_catalog_tests::QuietPlatform),
            crate::application::builtin_registry(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let id = app.begin_activation().unwrap();
        let reply = app
            .update_context_input(id, "first".into(), 1, None, InputMode::Search)
            .await
            .unwrap()
            .unwrap();
        let published = app.state_updates().borrow().clone().unwrap();
        assert!(Arc::ptr_eq(&reply, &published));
        assert!(Arc::ptr_eq(&reply, &app.latest_state(id).unwrap()));
        assert!(Arc::ptr_eq(&reply, &app.session().unwrap().state));

        let next = app
            .update_context_input(id, "second".into(), 2, None, InputMode::Search)
            .await
            .unwrap()
            .unwrap();
        let crate::application::SnapshotWait::Updated(followed) =
            app.wait_for_snapshot(id, reply.cursor()).await
        else {
            panic!("expected the second publication");
        };
        assert!(Arc::ptr_eq(&next, &followed));
        assert_eq!((reply.input.as_str(), reply.revision), ("first", 1));
        assert_eq!((next.input.as_str(), next.revision), ("second", 2));
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_hide_and_policy_changes_keep_the_first_retention_deadline() {
        let app = Application::new(
            Arc::new(crate::application::source_catalog_tests::QuietPlatform),
            crate::application::builtin_registry(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let id = app.begin_activation().unwrap();
        app.session().unwrap().state_mut().input = "kept until the first deadline".into();
        app.suspend_session_now(id).unwrap();
        tokio::time::advance(Duration::from_secs(8)).await;
        let prior = app.resolver.session.execution_epoch();
        app.suspend_session_now(id).unwrap();
        assert_eq!(app.resolver.session.execution_epoch(), prior);
        app.set_capture_sources(false, false, false, false);
        assert_ne!(app.resolver.session.execution_epoch(), prior);

        tokio::time::advance(Duration::from_secs(7)).await;
        tokio::task::yield_now().await;
        assert!(app.resume_session(id).unwrap().is_none());
        assert!(!app.is_session_active(id));
        assert!(app.session().unwrap().state.input.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn hidden_session_retains_for_fifteen_seconds_but_revokes_side_effects() {
        let app = Application::new(
            Arc::new(HeldClipboard {
                text: String::new(),
                released: Mutex::new(true),
                signal: Condvar::new(),
                entered: Notify::new(),
            }),
            crate::application::builtin_registry(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let id = app.begin_activation().unwrap();
        let file = std::env::temp_dir().join("retained-report.txt");
        let rows = crate::features::filesystem::search::file_candidates(
            vec![anywhere_platform::FileSearchHit {
                path: file,
                is_directory: false,
            }],
            "",
            &app.resolver.base_registry(),
        );
        let candidate = rows[0].presentation.id.clone();
        {
            let mut session = app.session().unwrap();
            session.input_mode = InputMode::FileSearch;
            session.state_mut().input = "report".into();
            session.resolution.search_candidates = std::sync::Arc::new(rows);
            session.resolution.committed_revision = Some(0);
        }
        app.resolver.recompute_current(id).unwrap();
        app.suspend_session(id).await.unwrap();
        tokio::task::yield_now().await;
        assert!(app
            .execute_use_case(id, 0, candidate.clone())
            .await
            .is_err());
        tokio::time::advance(Duration::from_secs(14)).await;
        assert_eq!(app.session().unwrap().state.candidates.len(), 1);
        assert_eq!(app.resume_session(id).unwrap().unwrap().input, "report");
        // The first deadline must not clear a resumed session.
        tokio::time::advance(Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        assert!(app.latest_state(id).is_some());
        app.suspend_session(id).await.unwrap();
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(15)).await;
        tokio::task::yield_now().await;
        assert!(app.resume_session(id).unwrap().is_none());
        let session = app.session().unwrap();
        assert!(session.state.input.is_empty() && session.state.candidates.is_empty());
        assert_eq!(session.resolution.search_candidates.capacity(), 0);
        assert_eq!(session.execution.candidates.capacity(), 0);
        assert!(session.identity.captures.is_empty());
        drop(session);
        assert_eq!(app.begin_activation().unwrap(), id + 1);
    }

    #[tokio::test]
    async fn wait_for_frontmost_returns_when_session_is_marked_ready() {
        let (sender, _) = tokio::sync::watch::channel(0_u32);
        let waiter = {
            let sender = sender.clone();
            tokio::spawn(async move {
                let mut rx = sender.subscribe();
                while *rx.borrow_and_update() < 3 {
                    if rx.changed().await.is_err() {
                        break;
                    }
                }
            })
        };
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        Application::mark_frontmost_ready(&sender, 2);
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        Application::mark_frontmost_ready(&sender, 3);
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .unwrap()
            .unwrap();
    }
}
