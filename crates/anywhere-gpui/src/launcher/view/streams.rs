use super::*;
use crate::host::HostRequest;
use anywhere_protocol::LauncherState;

impl LauncherView {
    pub(super) fn poll_host_result<Reply: 'static>(
        &mut self,
        request: HostRequest<Reply>,
        apply: impl FnOnce(&mut Self, Result<Reply, String>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let generation = self.live_state.generation;
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .unwrap_or_else(|_| Err("host request closed".to_owned()));
            let _ = this.update(cx, |this, cx| {
                if generation == this.live_state.generation {
                    apply(this, result, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn poll_screen_host<Reply: 'static>(
        &mut self,
        request: HostRequest<Reply>,
        screen_matches: impl Fn(&Self) -> bool + 'static,
        apply: impl FnOnce(&mut Self, Reply, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.poll_host_result(
            request,
            move |this, result, cx| {
                if !screen_matches(this) {
                    return;
                }
                match result {
                    Ok(reply) => apply(this, reply, cx),
                    Err(error) => this.set_notice(error, components::NoticeKind::Error),
                }
            },
            cx,
        );
    }

    pub(super) fn begin_stream(
        &mut self,
        request: HostRequest<Option<Arc<LauncherState>>>,
        cx: &mut Context<Self>,
    ) {
        self.shortcuts.cancel_resolving();
        let (generation, cancelled) = self.live_state.begin_stream();
        self.poll_launcher_snapshot(request, generation, Some(cancelled), cx);
    }

    pub(super) fn cancel_stream(&mut self) {
        self.shortcuts.cancel_resolving();
        self.live_state.cancel_stream();
    }

    pub(super) fn poll_launcher_snapshot(
        &mut self,
        mut request: HostRequest<Option<Arc<LauncherState>>>,
        generation: u64,
        mut cancelled: Option<oneshot::Receiver<()>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = if let Some(cancel) = cancelled.as_mut() {
                tokio::select! {
                    _ = cancel => return,
                    result = &mut request => result,
                }
            } else {
                request.await
            };
            let follow = this
                .update(cx, |this, cx| {
                    if generation != this.live_state.generation {
                        return None;
                    }
                    match result {
                        Ok(Ok(Some(state))) => {
                            if !this.accept_launcher_snapshot(state, true, cx) {
                                return None;
                            }
                            this.live.clone().map(|live| {
                                let cursor = this
                                    .live_state
                                    .snapshot_gate
                                    .as_ref()
                                    .map_or(0, SnapshotGate::cursor);
                                (live, cursor)
                            })
                        }
                        Ok(Err(error)) => {
                            this.live_state.awaiting_query_layout = false;
                            this.model.loading = false;
                            this.set_notice(error, components::NoticeKind::Error);
                            cx.notify();
                            None
                        }
                        Ok(Ok(None)) | Err(_) => {
                            this.finish_query_layout(cx);
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            if let Some((live, cursor)) = follow {
                Self::follow_watch_snapshots(this, live, cursor, generation, cancelled, cx).await;
            }
        })
        .detach();
    }

    fn finish_query_layout(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.live_state.awaiting_query_layout) {
            self.resize_current_window(cx);
        }
    }

    fn accept_launcher_snapshot(
        &mut self,
        state: Arc<LauncherState>,
        request_reply: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.live_state.session_id != Some(state.session_id) {
            return false;
        }
        let accepted = self
            .live_state
            .snapshot_gate
            .as_mut()
            .is_some_and(|gate| gate.accept(&state));
        if accepted {
            let query_layout_ready = std::mem::take(&mut self.live_state.awaiting_query_layout);
            let applied = self.apply_shared_state(state, cx);
            self.request_application_icons(cx);
            if query_layout_ready || applied.rows_changed || applied.scopes_changed {
                self.resize_current_window(cx);
            }
            cx.notify();
        } else if request_reply {
            self.finish_query_layout(cx);
        }
        accepted
    }

    #[cfg(test)]
    pub(super) fn poll_follow(
        &mut self,
        request: HostRequest<Arc<LauncherState>>,
        cx: &mut Context<Self>,
    ) {
        self.poll_host_result(
            request,
            |this, result, cx| {
                if let Ok(state) = result {
                    this.accept_launcher_snapshot(state, false, cx);
                }
            },
            cx,
        );
    }

    pub(super) fn poll_action_result(
        &mut self,
        request: HostRequest<anywhere_protocol::ActionResult>,
        cx: &mut Context<Self>,
    ) {
        let generation = self.live_state.generation;
        let window_handle = self.window_handle;
        let live = self.live.clone();
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .unwrap_or_else(|_| Err("host request closed".to_owned()));
            let result = match result {
                Ok(result) => result,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        if generation == this.live_state.generation {
                            this.live_state.awaiting_query_layout = false;
                            this.model.loading = false;
                            this.set_notice(error, components::NoticeKind::Error);
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            let result_session_id = result.session_id;
            let destination = result.view.clone();
            let mut pending_workspace = match (&live, &destination) {
                (Some(live), Some(anywhere_protocol::HostView::NativeTool { id, input }))
                    if id == "plugin.workspace" =>
                {
                    Some(plugin_workspace::PendingWorkspace::new(
                        live.clone(),
                        input.clone(),
                        generation,
                        Some(result_session_id),
                        window_handle,
                    ))
                }
                _ => None,
            };
            let dismiss = this
                .update(cx, |this, cx| {
                    if generation != this.live_state.generation
                        || this.live_state.session_id != Some(result_session_id)
                    {
                        return None;
                    }
                    Some(this.finish_action_result(&result, destination.is_some(), cx))
                })
                .ok()
                .flatten();
            let Some(dismiss) = dismiss else { return };
            if dismiss {
                crate::platform::hide_main_window();
            }
            if let Some(mut destination) = destination {
                let _ = cx.update_window(window_handle, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if generation == this.live_state.generation
                            && this.live_state.session_id == Some(result_session_id)
                        {
                            if let Some(pending) = pending_workspace.as_mut() {
                                let Some(adopted_id) = pending.adopt_for(this) else {
                                    return;
                                };
                                destination = anywhere_protocol::HostView::NativeTool {
                                    id: "plugin.workspace".into(),
                                    input: adopted_id,
                                };
                            }
                            this.open_action_destination(destination, window, cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    async fn follow_watch_snapshots(
        this: gpui_kit::WeakEntity<Self>,
        live: Arc<LiveLauncher>,
        mut cursor: u64,
        generation: u64,
        mut cancelled: Option<oneshot::Receiver<()>>,
        cx: &mut gpui_kit::AsyncApp,
    ) {
        let (session_id, mut updates) = live.subscribe_snapshots();
        loop {
            let next = {
                let current = updates.borrow_and_update();
                current.as_ref().and_then(|state| {
                    let state_cursor = state.cursor();
                    (state.session_id == session_id && state_cursor > cursor)
                        .then(|| (state_cursor, state.clone()))
                })
            };
            if let Some((state_cursor, state)) = next {
                cursor = state_cursor;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if generation != this.live_state.generation
                            || this.live_state.session_id != Some(state.session_id)
                        {
                            return false;
                        }
                        this.accept_launcher_snapshot(state, false, cx);
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
            if !live.is_session_active(session_id) {
                let _ = this.update(cx, |this, cx| {
                    if generation == this.live_state.generation {
                        this.finish_query_layout(cx);
                    }
                });
                break;
            }
            let changed = if let Some(cancel) = cancelled.as_mut() {
                tokio::select! {
                    _ = cancel => break,
                    changed = updates.changed() => changed,
                }
            } else {
                updates.changed().await
            };
            if changed.is_err() {
                break;
            }
        }
    }

    pub(super) fn apply_shortcut_resolution(
        &mut self,
        resolve_generation: u64,
        action_id: String,
        result: Result<anywhere_core::application::BindingResolution, String>,
        cx: &mut Context<Self>,
    ) {
        if resolve_generation != self.shortcuts.resolve_generation
            || self.shortcuts.resolving.as_deref() != Some(action_id.as_str())
        {
            return;
        }
        self.shortcuts.resolving = None;
        let resolving_screen = self.shortcuts.resolving_screen.take();
        if self.is_settings_surface()
            || resolving_screen.is_some_and(|screen| screen != self.screen)
            || (self.live.is_some() && !self.presence.presented)
        {
            return;
        }
        let resolution = match result {
            Ok(resolution) => resolution,
            Err(message) => {
                self.set_notice(
                    l10n::action_failed_with(self.locale, &message),
                    components::NoticeKind::Error,
                );
                return;
            }
        };
        if self.live.is_some() && self.live_state.session_id != Some(resolution.state.session_id) {
            return;
        }
        match resolution.candidates.as_slice() {
            [candidate] if !resolution.requires_choice => {
                self.set_notice(
                    l10n::running_action(self.locale, &candidate.title),
                    components::NoticeKind::Progress,
                );
                if let Some(live) = self.live.clone() {
                    let request = live.execute(resolution.state.revision, candidate.id.clone());
                    self.poll_action_result(request, cx);
                }
            }
            [] => self.set_notice(
                l10n::no_matching_actions(self.locale),
                components::NoticeKind::Warning,
            ),
            _ => {
                self.model
                    .show_shortcut_choices(resolution.state, resolution.candidates);
                self.reveal_result_row(self.model.selected);
                self.set_notice(
                    l10n::choose_another_action(self.locale),
                    components::NoticeKind::Info,
                );
                self.resize_current_window(cx);
            }
        }
    }

    pub(super) fn poll_auxiliary_state(
        &mut self,
        request: HostRequest<Arc<LauncherState>>,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        self.object_action_generation = self.object_action_generation.wrapping_add(1);
        let request_id = self.object_action_generation;
        let screen = self.screen;
        let revision = self.model.revision;
        let parent = self.model.object_action_parent().map(str::to_owned);
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .unwrap_or_else(|_| Err("host request closed".to_owned()));
            this.update(cx, |this, cx| {
                if generation != this.live_state.generation
                    || request_id != this.object_action_generation
                    || !this.presence.presented
                    || this.screen != screen
                    || this.model.revision != revision
                    || !this.model.object_actions_active
                    || this.model.object_action_parent() != parent.as_deref()
                {
                    return;
                }
                match result {
                    Ok(state) => {
                        if !this
                            .live_state
                            .snapshot_gate
                            .as_mut()
                            .is_some_and(|gate| gate.accept(&state))
                        {
                            return;
                        }
                        let applied = this.apply_shared_state(state, cx);
                        if let Some(panel) = &mut this.object_panel {
                            panel.ready = true;
                        }
                        this.sync_object_panel_selection();
                        this.request_application_icons(cx);
                        if applied.rows_changed || applied.scopes_changed {
                            this.resize_current_window(cx);
                        }
                    }
                    Err(error) => {
                        this.model.hide_object_actions();
                        this.object_panel = None;
                        this.set_notice(error, components::NoticeKind::Error);
                        this.resize_current_window(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
