use super::*;
use anywhere_protocol::ContextCapturePresentation;

impl LiveLauncher {
    pub fn reserve_activation(&self) -> Result<SessionId> {
        let session_id = self
            .application
            .application()
            .begin_activation()
            .context("reserve launcher session")?;
        self.session_id.store(session_id, Ordering::Release);
        Ok(session_id)
    }

    pub fn activate_session(
        &self,
        session_id: SessionId,
        input_mode: InputMode,
    ) -> HostRequest<Option<Arc<LauncherState>>> {
        let application = self.application.application().clone();
        self.request(async move {
            Ok(Some(
                application
                    .activate_session_in_mode(session_id, false, input_mode)
                    .await?
                    .context("Launcher session was superseded")?,
            ))
        })
    }

    pub fn wait_for_frontmost(&self, session_id: SessionId) -> HostRequest<()> {
        let application = self.application.application().clone();
        self.request(async move {
            let _ = tokio::time::timeout(
                std::time::Duration::from_millis(500),
                application.wait_for_frontmost(session_id),
            )
            .await;
            Ok(())
        })
    }

    pub fn resume_current(&self) -> HostRequest<Option<Arc<LauncherState>>> {
        let application = self.application.application().clone();
        let session_id = self.session_id();
        self.request(async move {
            Ok(Some(application.resume_session(session_id)?.context(
                "Launcher session expired before it could resume",
            )?))
        })
    }

    pub fn choose_activation_input(
        &self,
        captures: Vec<ContextCapturePresentation>,
        now_ms: i64,
        selected_enabled: bool,
        clipboard_enabled: bool,
        allow_pending_selection: bool,
    ) -> HostRequest<Option<ActivationInput>> {
        let application = self.application.application().clone();
        self.blocking_request(move || {
            Ok(application.choose_activation_input(
                &captures,
                now_ms,
                selected_enabled,
                clipboard_enabled,
                allow_pending_selection,
            ))
        })
    }

    pub fn suspend_current_now(&self) -> Result<()> {
        let session_id = self.session_id();
        if session_id == 0 {
            return Ok(());
        }
        // This method is called from GPUI/AppKit's main thread. Core may
        // schedule follow-up work with `tokio::spawn`, so enter the runtime
        // that owns `ApplicationRuntime` before crossing the synchronous API.
        let _runtime = self.runtime().enter();
        self.application
            .application()
            .suspend_session_now(session_id)
    }

    pub fn discard_session_now(&self, session_id: SessionId) -> Result<()> {
        let _runtime = self.runtime().enter();
        self.application.application().deactivate(session_id)
    }

    pub fn update_input(
        &self,
        input: String,
        revision: Revision,
        scope: Option<GroupId>,
        mode: InputMode,
    ) -> HostRequest<Option<Arc<LauncherState>>> {
        let application = self.application.application().clone();
        let session_id = self.session_id();
        self.request(async move {
            application
                .update_context_input(session_id, input, revision, scope, mode)
                .await
        })
    }

    pub fn update_file_input(
        &self,
        input: String,
        revision: Revision,
        filter: anywhere_protocol::FileSearchFilter,
    ) -> HostRequest<Option<Arc<LauncherState>>> {
        let application = self.application.application().clone();
        let session_id = self.session_id();
        self.request(async move {
            application
                .update_file_search_input(session_id, input, revision, filter)
                .await
        })
    }

    /// Direct watch subscription to Core's shared snapshot stream.
    /// GPUI awaits `watch::Receiver::changed()` directly on its own executor,
    /// avoiding an intermediate Tokio relay task and `mpsc` hop.
    pub fn subscribe_snapshots(
        &self,
    ) -> (
        SessionId,
        tokio::sync::watch::Receiver<Option<Arc<LauncherState>>>,
    ) {
        (
            self.session_id(),
            self.application.application().state_updates(),
        )
    }

    pub fn is_session_active(&self, session_id: SessionId) -> bool {
        self.application.application().is_session_active(session_id)
    }
}
