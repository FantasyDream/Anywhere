use super::surface::{ActiveWebBinding, WebIpcRequest};
use super::*;
use crate::host::WebPackageOperation;
use crate::host::{HostRequest, WebPackage};
use anywhere_core::application::web_plugins::WebDispatchOutcome;
use std::sync::Mutex;

impl LauncherView {
    pub(in crate::launcher::view) fn poll_web_packages(
        &mut self,
        receiver: HostRequest<Vec<WebPackage>>,
        cx: &mut Context<Self>,
    ) {
        let generation = self.live_state.generation;
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("web packages request closed".to_owned()));
            let _ = this.update(cx, |this, cx| {
                if this.live_state.generation == generation && this.screen == Screen::WebPackages {
                    this.apply_package_result(result);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn apply_package_result(
        &mut self,
        result: Result<Vec<WebPackage>, String>,
    ) {
        match result {
            Ok(packages) => {
                self.web.apply(packages);
                self.clear_notice();
            }
            Err(error) => self.set_notice(error, components::NoticeKind::Error),
        }
    }

    pub(in crate::launcher::view) fn close_web_surface(&mut self, cx: &mut Context<Self>) {
        self.drop_web_host_interaction(cx);
        if self.preview.web_owner.is_some() {
            self.close_preview(cx);
        }
        tracing::debug!(
            screen = ?self.screen,
            has_view = self.web_surface.view.is_some(),
            document = self.web_surface.document.as_ref().map(|document| document.handle.as_str()),
            "web_surface_closing"
        );
        if let Some(view) = self.web_surface.view.as_ref() {
            let _ = view
                .read(cx)
                .raw()
                .evaluate_script(&visibility_script(false));
        }
        if let (Some(live), Some(document)) =
            (self.live.clone(), self.web_surface.document.as_ref())
        {
            live.close_web_document(document.handle.clone());
        }
        self.web_surface.retire_document();
    }

    pub(in crate::launcher::view) fn toggle_web_actions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.web_surface.actions_open = !self.web_surface.actions_open;
        let open = self.web_surface.actions_open;
        self.web_surface.actions_replace_body = open && Self::narrow_web_actions(window);
        self.surface_focus_handle.focus(window, cx);
        self.sync_web_view_visibility(cx);
        if let Some(view) = &self.web_surface.view {
            let raw = view.read(cx).raw();
            let _ = raw.evaluate_script(&format!(
                "window.dispatchEvent(new CustomEvent('anywhere:actions',{{detail:{open}}}));"
            ));
            if open {
                let _ = raw.focus_parent();
            } else if self.web_surface.interaction.is_none() {
                let _ = raw.focus();
            }
        }
        self.web_surface.action_selected = 0;
        cx.notify();
    }

    pub(in crate::launcher::view) fn reload_web_tool(&mut self, cx: &mut Context<Self>) {
        if self.web_surface.opening || self.web_surface.resume_busy {
            return;
        }
        let Some(invocation_id) = self.web_surface.invocation_id.clone() else {
            return;
        };
        self.drop_web_host_interaction(cx);
        if self.preview.web_owner.is_some() {
            self.close_preview(cx);
        }
        // Binding the replacement revokes the old document. Closing first would
        // delete the invocation that the replacement needs to bind.
        if let Some(live) = self.live.clone() {
            let receiver = live.open_web_document(invocation_id, None);
            self.poll_web_document(receiver, cx);
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn execute_web_action(
        &mut self,
        action: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_web_actions(window, cx);
        match action {
            0 => self.reload_web_tool(cx),
            1 => self.open_tool_window(window, cx),
            _ => {}
        }
    }

    pub(in crate::launcher::view) fn resume_retained_web(&mut self, cx: &mut Context<Self>) {
        let (Some(live), Some(document)) = (self.live.clone(), self.web_surface.document.clone())
        else {
            return;
        };
        let receiver = live.resume_web_document(document.handle.clone());
        self.poll_web_resume(receiver, document.handle, cx);
    }

    pub(in crate::launcher::view) fn toggle_selected_web_package(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if let (Some(live), Some(package)) =
            (self.live.clone(), self.web.packages.get(self.web.selected))
        {
            let id = package.id.clone();
            let operation = if package.enabled {
                WebPackageOperation::Disable
            } else {
                WebPackageOperation::Enable
            };
            let receiver = live.change_web_package(id, operation);
            self.poll_web_packages(receiver, cx);
        }
    }

    pub(crate) fn open_package_review(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.screen != Screen::WebPackages || !self.presence.presented {
            if !self.open_settings(window, cx) {
                return false;
            }
            self.open_screen(Screen::WebPackages, window, cx);
        }
        self.inspect_package(path, cx);
        true
    }

    pub(in crate::launcher::view) fn inspect_package(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        if !self.presence.presented || self.screen != Screen::WebPackages {
            return;
        }
        if self.web_surface.review_loading
            || self.web_surface.review_approving
            || self.web_surface.review.is_some()
        {
            self.set_notice(
                l10n::plugin_review_pending(self.locale),
                components::NoticeKind::Warning,
            );
            cx.notify();
            return;
        }
        let Some(live) = self.live.clone() else {
            return;
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.web_surface.review_loading = true;
        self.web_surface.review_cancel = Some(cancel.clone());
        self.web_surface.review_generation = self.web_surface.review_generation.wrapping_add(1);
        let generation = self.web_surface.review_generation;
        let receiver = live.inspect_web_package(path, cancel);
        cx.notify();
        cx.spawn(async move |view, cx| {
            let mut event = receiver.await.ok();
            let _ = view.update(cx, |this, cx| {
                if this.web_surface.review_generation != generation
                    || this.screen != Screen::WebPackages
                    || !this.presence.presented
                {
                    return;
                }
                this.web_surface.review_loading = false;
                this.web_surface.review_cancel = None;
                match event.take() {
                    Some(Ok(Some(review))) => {
                        this.web_surface.review = Some(review);
                        this.notice = None;
                    }
                    Some(Err(error)) => this.set_notice(error, components::NoticeKind::Error),
                    Some(Ok(None)) | None => {}
                }
                cx.notify();
            });
            if let Some(Ok(Some(review))) = event {
                live.cancel_web_review(review.token);
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn retire_package_review(&mut self) -> bool {
        self.web_surface.review_generation = self.web_surface.review_generation.wrapping_add(1);
        if let Some(cancel) = self.web_surface.review_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        let checking = std::mem::take(&mut self.web_surface.review_loading);
        let review = self.web_surface.review.take();
        let cancelled = checking || review.is_some();
        if let (Some(live), Some(review)) = (&self.live, review) {
            live.cancel_web_review(review.token);
        }
        cancelled
    }

    pub(in crate::launcher::view) fn cancel_web_package_review(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.retire_package_review() {
            return false;
        }
        self.surface_focus_handle.focus(window, cx);
        cx.notify();
        true
    }

    pub(in crate::launcher::view) fn change_web_package_operation(
        &mut self,
        id: String,
        operation: WebPackageOperation,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = self.live.clone() {
            let receiver = live.change_web_package(id, operation);
            self.poll_web_packages(receiver, cx);
        }
    }

    pub(in crate::launcher::view) fn ensure_web_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.presence.presented
            || self.web_surface.opening
            || self.web_surface.resume_busy
            || self.web_surface.needs_resume
            || self.web_surface.view.is_some()
        {
            return;
        }
        let (Some(document), Some(live)) = (self.web_surface.document.clone(), self.live.clone())
        else {
            return;
        };
        let policy = match WebDocumentPolicy::new(document.origin.clone(), document.entry.clone()) {
            Ok(policy) => policy,
            Err(error) => {
                self.web_surface.error = Some(l10n::web_document_failed(
                    self.locale,
                    &format!("{error:#}"),
                ));
                return;
            }
        };
        self.web_surface.opaque_canvas = self.uses_opaque_canvas(window);
        let policy = policy.with_appearance(self.web_surface.opaque_canvas, self.reading_scale());
        let runtime = live.web_runtime();
        let protocol_policy = policy.clone();
        let entry_url = policy.url();
        let protocol_runtime = runtime;
        let nav_policy = policy.clone();
        let ipc_policy = policy;
        let active_binding = Arc::new(Mutex::new(ActiveWebBinding {
            handle: document.handle.clone(),
            origin: document.origin.clone(),
        }));
        let protocol_binding = active_binding.clone();
        let ipc_binding = active_binding.clone();
        let (ipc_sender, ipc_receiver) = tokio::sync::mpsc::channel(WEB_IPC_QUEUE_CAPACITY);
        let language = match self.locale {
            Locale::En => "en",
            Locale::Zh => "zh",
        };
        let builder = crate::platform::configure_webview_builder(wry::WebViewBuilder::new())
            .with_transparent(true)
            .with_incognito(true)
            .with_devtools(cfg!(debug_assertions))
            .with_autoplay(false)
            .with_initialization_script(bootstrap_script(language))
            .with_navigation_handler(move |candidate| nav_policy.accepts_navigation(&candidate))
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_custom_protocol("anywhere-plugin".to_owned(), move |_, request| {
                let Some(path) = protocol_policy.resource_path(&request.uri().to_string()) else {
                    return plain_response(404, "Not found");
                };
                if let Some(response) = protocol_policy.presentation_response(&path) {
                    return response;
                }
                let handle = protocol_binding
                    .lock()
                    .map(|binding| binding.handle.clone())
                    .unwrap_or_default();
                match protocol_runtime.web_resource(handle.as_str(), &path) {
                    Ok(bytes) => protocol_policy.response(&path, bytes),
                    Err(_) => plain_response(404, "Not found"),
                }
            })
            .with_ipc_handler(move |request| {
                let source = request.uri().to_string();
                let frame = request.body();
                if frame.len() > WEB_FRAME_BYTES {
                    tracing::warn!(frame_bytes = frame.len(), "web_ipc_frame_rejected");
                    return;
                }
                if !ipc_policy.accepts_source(&source) {
                    tracing::warn!("web_ipc_source_rejected");
                    return;
                }
                let Ok(binding) = ipc_binding.lock() else {
                    tracing::warn!("web_ipc_binding_unavailable");
                    return;
                };
                if ipc_sender
                    .try_send(WebIpcRequest {
                        handle: binding.handle.clone(),
                        origin: binding.origin.clone(),
                        frame: frame.clone(),
                    })
                    .is_err()
                {
                    tracing::warn!("web_ipc_queue_full");
                }
            })
            .with_url(entry_url);
        let web_view = match gpui_webview::WebView::build(builder, window, cx) {
            Ok(web_view) => web_view,
            Err(error) => {
                self.web_surface.error =
                    Some(l10n::web_view_start_failed(self.locale, &error.to_string()));
                return;
            }
        };
        let web_theme = if theme::surface_is_light() {
            wry::Theme::Light
        } else {
            wry::Theme::Dark
        };
        if let Err(error) = web_view.set_theme(web_theme) {
            self.web_surface.error = Some(l10n::web_theme_failed(self.locale, &error.to_string()));
        }
        tracing::debug!(
            document = %document.handle,
            origin = %document.origin,
            entry = %document.entry,
            "web_view_created"
        );
        self.web_surface.view = Some(cx.new(|_| web_view));
        self.web_surface.binding = Some(active_binding);
        self.platform_appearance_changed(cx);
        self.poll_web_ipc(ipc_receiver, cx);
    }

    pub(in crate::launcher::view) fn evaluate_web_script(
        &self,
        script: &str,
        cx: &Context<Self>,
    ) -> anyhow::Result<()> {
        let web_view = self
            .web_surface
            .view
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Web view is not mounted"))?;
        web_view
            .read(cx)
            .raw()
            .evaluate_script(script)
            .map_err(anyhow::Error::from)
    }

    pub(in crate::launcher::view) fn poll_web_ipc(
        &mut self,
        mut receiver: Receiver<WebIpcRequest>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Some(request) = receiver.recv().await {
                let reply = this.update(cx, |this, cx| {
                    tracing::debug!(
                        document = %request.handle,
                        origin = %request.origin,
                        frame_bytes = request.frame.len(),
                        current_document = this
                            .web_surface
                            .document
                            .as_ref()
                            .map(|document| document.handle.as_str()),
                        "web_ipc_request_received"
                    );
                    if this
                        .web_surface
                        .document
                        .as_ref()
                        .map(|document| document.handle.as_str())
                        != Some(request.handle.as_str())
                    {
                        return None;
                    }
                    if request.frame == r#"{"method":"host.dismissActions"}"# {
                        if this.web_surface.actions_open {
                            let window_handle = this.window_handle;
                            let entity = cx.weak_entity();
                            let handle = request.handle.clone();
                            cx.defer(move |cx| {
                                let _ = window_handle.update(cx, |_, window, cx| {
                                    let _ =
                                        entity.update(cx, |this, cx| {
                                            if this.web_surface.actions_open
                                                && this.web_surface.document.as_ref().is_some_and(
                                                    |document| document.handle == handle,
                                                )
                                            {
                                                this.toggle_web_actions(window, cx);
                                            }
                                        });
                                });
                            });
                        }
                        return Some(());
                    }
                    if crate::web_tool::is_host_escape_frame(&request.frame) {
                        tracing::debug!(
                            document = %request.handle,
                            "web_view_escape_requested"
                        );
                        cx.emit(LauncherEvent::WebViewEscapeRequested);
                        return Some(());
                    }
                    let live = this.live.clone()?;
                    let generation = this.live_state.generation;
                    let receiver = live.dispatch_web_frame(
                        request.handle.clone(),
                        request.origin.clone(),
                        true,
                        request.frame.clone(),
                    );
                    this.poll_web_reply(receiver, request.handle, request.frame, generation, cx);
                    Some(())
                });
                if reply.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn poll_web_reply(
        &mut self,
        receiver: HostRequest<WebDispatchOutcome>,
        handle: String,
        request: String,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let Ok(event) = receiver.await else { return };
            match event {
                Ok(WebDispatchOutcome {
                    reply_frame: frame,
                    host_action,
                }) => {
                    let request_value = serde_json::from_str::<serde_json::Value>(&request).ok();
                    let reply_value = serde_json::from_str::<serde_json::Value>(&frame).ok();
                    let acknowledgement = request_value
                        .as_ref()
                        .zip(reply_value.as_ref())
                        .and_then(|(request, response)| {
                            accepted_web_acknowledgement_values(request, response)
                        });
                    if tracing::enabled!(tracing::Level::DEBUG) {
                        let request_method = request_value.as_ref().and_then(|value| {
                            value
                                .get("method")
                                .and_then(|method| method.as_str())
                                .map(str::to_owned)
                        });
                        let reply = &reply_value;
                        let reply_error = reply
                            .as_ref()
                            .and_then(|value| value.get("error"))
                            .and_then(|error| error.get("code"))
                            .and_then(|code| code.as_str());
                        let reply_result_kind = reply
                            .as_ref()
                            .and_then(|value| value.get("result"))
                            .map(|result| match result {
                                serde_json::Value::Null => "null",
                                serde_json::Value::Bool(_) => "bool",
                                serde_json::Value::Number(_) => "number",
                                serde_json::Value::String(_) => "string",
                                serde_json::Value::Array(_) => "array",
                                serde_json::Value::Object(_) => "object",
                            })
                            .unwrap_or("missing");
                        tracing::debug!(
                            document = %handle,
                            method = request_method.as_deref().unwrap_or("unknown"),
                            reply_bytes = frame.len(),
                            reply_error = reply_error.unwrap_or("none"),
                            reply_result = reply_result_kind,
                            "web_ipc_reply_received"
                        );
                    }
                    let _ = this.update(cx, |this, cx| {
                        if generation != this.live_state.generation
                            || this
                                .web_surface
                                .document
                                .as_ref()
                                .map(|document| document.handle.as_str())
                                != Some(handle.as_str())
                        {
                            return;
                        }
                        if let Err(error) = this.evaluate_web_script(&reply_script(&frame), cx) {
                            tracing::warn!(
                                %error,
                                document = %handle,
                                "web_ipc_reply_delivery_failed"
                            );
                            this.web_surface.error =
                                Some(l10n::web_tool_closed_unexpectedly(this.locale));
                        }
                        tracing::debug!(
                            document = %handle,
                            method = acknowledgement.as_deref().unwrap_or("other"),
                            acknowledgement = acknowledgement.as_deref().unwrap_or("none"),
                            "web_ipc_reply_applied"
                        );
                        match acknowledgement.as_deref() {
                            Some("lifecycle.ready") => {
                                this.web_surface.ready = true;
                                let _ = this.evaluate_web_script(
                                    &crate::web_tool::web_theme_script(
                                        &this.web_window_palette(),
                                        theme::fixed(),
                                        theme::surface_is_light(),
                                        this.reading_scale(),
                                    ),
                                    cx,
                                );
                                if this
                                    .evaluate_web_script(
                                        &canvas_script(!this.web_surface.opaque_canvas),
                                        cx,
                                    )
                                    .is_err()
                                {
                                    this.web_surface.error =
                                        Some(l10n::web_tool_background_failed(this.locale));
                                }
                            }
                            Some("state.subscribe")
                                if this.web_surface.state_handle.as_deref()
                                    != Some(handle.as_str()) =>
                            {
                                this.web_surface.state_handle = Some(handle.clone());
                                this.web_surface.state_version = 0;
                                this.follow_web_state(handle.clone(), 0, generation, cx);
                            }
                            _ => {}
                        }
                        if let Some(action) = host_action {
                            this.schedule_web_host_action(action, generation, cx);
                        }
                        cx.notify();
                    });
                }
                Err(error) => {
                    tracing::warn!(
                        %error,
                        document = %handle,
                        "web_ipc_dispatch_failed"
                    );
                    let _ = this.update(cx, |this, cx| {
                        if generation == this.live_state.generation
                            && event_handle_matches(this, &handle)
                        {
                            this.web_surface.error = Some(error);
                            this.web_surface.state_handle = None;
                            cx.notify();
                        }
                    });
                }
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn follow_web_state(
        &mut self,
        handle: String,
        after: u64,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let receiver = live.wait_web_state(handle.clone(), after);
        self.poll_web_state(receiver, handle, after, generation, cx);
    }

    pub(in crate::launcher::view) fn poll_web_state(
        &mut self,
        receiver: HostRequest<Option<String>>,
        handle: String,
        after: u64,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("web state stream closed".to_owned()));
            match result {
                Ok(Some(frame)) => {
                    let next = this.update(cx, |this, cx| {
                        if generation != this.live_state.generation
                            || !event_handle_matches(this, &handle)
                        {
                            return None;
                        }
                        let version = web_state_version(&frame).unwrap_or(after);
                        if let Err(error) = this.evaluate_web_script(&state_script(&frame), cx) {
                            this.web_surface.error = Some(error.to_string());
                            this.web_surface.state_handle = None;
                            cx.notify();
                            return None;
                        }
                        this.web_surface.state_version = version;
                        cx.notify();
                        Some(version)
                    });
                    if let Ok(Some(version)) = next {
                        let _ = this.update(cx, |this, cx| {
                            if generation == this.live_state.generation
                                && event_handle_matches(this, &handle)
                            {
                                this.follow_web_state(handle.clone(), version, generation, cx);
                            }
                        });
                    }
                }
                Ok(None) => {
                    let _ = this.update(cx, |this, cx| {
                        if generation == this.live_state.generation
                            && event_handle_matches(this, &handle)
                        {
                            this.follow_web_state(handle.clone(), after, generation, cx);
                        }
                    });
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        if generation == this.live_state.generation
                            && event_handle_matches(this, &handle)
                        {
                            this.web_surface.error = Some(error);
                            this.web_surface.state_handle = None;
                            cx.notify();
                        }
                    });
                }
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn handle_web_overlay_keys(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if self.screen != Screen::WebTool
            || !self.web_surface.actions_open
            || input.modifiers.modified
        {
            return KeyFlow::Continue;
        }
        match input.key {
            "down" | "up" => {
                let count = if self.can_open_tool_window() { 2 } else { 1 };
                let step = if input.key == "down" { 1 } else { count - 1 };
                self.web_surface.action_selected =
                    (self.web_surface.action_selected + step) % count;
                cx.notify();
            }
            "enter" | "return" => {
                self.execute_web_action(self.web_surface.action_selected, window, cx);
            }
            "escape" => {
                self.toggle_web_actions(window, cx);
            }
            _ => {}
        }
        KeyFlow::Handled
    }

    pub(in crate::launcher::view) fn close_web_uninstall_prompt(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.web_surface.uninstall_target = None;
        if self
            .web
            .packages
            .get(self.web.selected)
            .is_some_and(|pkg| !pkg.builtin)
        {
            self.settings_editor
                .controls()
                .package_more_focus
                .focus(window, cx);
        } else {
            self.surface_focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn confirm_web_uninstall(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.web_surface.uninstall_target.as_deref() != Some(id) {
            return;
        }
        self.close_web_uninstall_prompt(window, cx);
        if self
            .web
            .packages
            .iter()
            .any(|package| package.id == id && !package.builtin)
        {
            self.change_web_package_operation(id.to_owned(), WebPackageOperation::Uninstall, cx);
        }
    }

    pub(in crate::launcher::view) fn handle_web_packages_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modified = input.modifiers.modified;
        match input.key {
            "escape" => self.go_back(window, cx),
            _ if self.web_surface.review.is_some()
                || self.web_surface.review_loading
                || self.web_surface.review_approving => {}
            "down" if !modified => {
                self.web.select_next();
                self.reveal_result_row(self.web.selected);
                cx.notify();
            }
            "up" if !modified => {
                self.web.select_previous();
                self.reveal_result_row(self.web.selected);
                cx.notify();
            }
            "enter" | "return" => self.toggle_selected_web_package(cx),
            _ => {}
        }
    }
}
