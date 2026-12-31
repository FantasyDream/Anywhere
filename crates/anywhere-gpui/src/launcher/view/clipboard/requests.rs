//! Clipboard reads, commands, and async result publication.
use super::*;
use crate::host::{ClipboardDetail, ClipboardSnapshot, HostRequest};

impl LauncherView {
    pub(in crate::launcher::view) fn schedule_clipboard_search(&mut self, cx: &mut Context<Self>) {
        self.clipboard.model.query_generation =
            self.clipboard.model.query_generation.wrapping_add(1);
        self.clipboard.model.loading = true;
        let query_generation = self.clipboard.model.query_generation;
        let generation = self.live_state.generation;
        let screen = self.screen;
        self.clipboard.pending.schedule(
            Duration::from_millis(80),
            cx,
            move |this, pending_rev, cx| {
                if this.clipboard.pending.take_if_current(pending_rev)
                    && query_generation == this.clipboard.model.query_generation
                    && generation == this.live_state.generation
                    && screen == this.screen
                {
                    this.request_clipboard_search(cx);
                }
            },
        );
    }

    pub(in crate::launcher::view) fn sync_clipboard_inspector(&mut self, cx: &mut Context<Self>) {
        let target = self
            .clipboard
            .model
            .selected_item()
            .filter(|item| matches!(item.kind.as_str(), "text" | "rich_text" | "link" | "image"))
            .filter(|_| self.presence.presented && !self.clipboard.model.loading)
            .map(|item| item.id);
        let (Some(item_id), Some(live)) = (target, self.live.as_ref()) else {
            if !self.clipboard.model.loading || !self.presence.presented {
                self.clipboard.controls.inspector = None;
            }
            return;
        };
        let revision = self.clipboard_inspector_revision();
        if self
            .clipboard
            .controls
            .inspector
            .as_ref()
            .is_some_and(|state| state.item_id == item_id && state.revision == revision)
        {
            return;
        }
        let screen = self.screen;
        let receiver = live.clipboard_inspector(item_id);
        self.clipboard
            .controls
            .inspector_scroll
            .set_offset(gpui_kit::Point::default());
        self.clipboard.controls.inspector = Some(state::ClipboardInspector {
            item_id,
            revision,
            thumbnail: None,
            loading: true,
            text: None,
            pages: Vec::new(),
            selected_page: 0,
        });
        cx.spawn(async move |this, cx| {
            let detail = receiver.await.ok().and_then(Result::ok).flatten();
            let _ = this.update(cx, |this, cx| {
                if this.screen != screen
                    || !this.presence.presented
                    || this.clipboard.model.selected_id() != Some(item_id)
                    || this.clipboard_inspector_revision() != revision
                {
                    return;
                }
                let Some(state) = this
                    .clipboard
                    .controls
                    .inspector
                    .as_mut()
                    .filter(|state| state.item_id == item_id && state.revision == revision)
                else {
                    return;
                };
                state.loading = false;
                match detail {
                    Some(ClipboardDetail::Text(text)) => state.set_text(Some(text)),
                    Some(ClipboardDetail::Image {
                        thumbnail,
                        width,
                        height,
                    }) => {
                        let frame = image::Frame::new(thumbnail);
                        state.thumbnail = Some(state::ClipboardThumbnail {
                            image: Arc::new(gpui_kit::RenderImage::new(smallvec::smallvec![frame])),
                            dimensions: format!("{width} × {height}"),
                        });
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clipboard_inspector_revision(&self) -> (u64, u64, u64) {
        (
            self.live_state.generation,
            self.clipboard.model.query_generation,
            self.clipboard.model.operation_generation,
        )
    }

    pub(in crate::launcher::view) fn request_clipboard_search(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.live.as_ref() {
            let receiver = live.clipboard_snapshot(self.clipboard.model.query.clone());
            self.begin_clipboard_read(receiver, cx);
        }
    }

    pub(in crate::launcher::view) fn request_clipboard_settings_status(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = self.live.as_ref() {
            let receiver = live.clipboard_settings_snapshot();
            self.begin_clipboard_read(receiver, cx);
            cx.notify();
        }
    }

    pub(in crate::launcher::view) fn begin_clipboard_read(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        cx: &mut Context<Self>,
    ) {
        self.clipboard.pending.cancel();
        self.clipboard.pending.record_dispatched();
        self.clipboard.model.query_generation =
            self.clipboard.model.query_generation.wrapping_add(1);
        self.clipboard.model.loading();
        self.poll_clipboard_search(receiver, self.clipboard.model.query_generation, cx);
    }

    pub(in crate::launcher::view) fn poll_clipboard_search(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        request_id: u64,
        cx: &mut Context<Self>,
    ) {
        let screen = self.screen;
        let generation = self.live_state.generation;
        self.poll_tool_request(
            receiver,
            move |this| {
                request_id == this.clipboard.model.query_generation
                    && screen == this.screen
                    && generation == this.live_state.generation
            },
            move |this, event, _| {
                this.clipboard.pending.record_accepted();
                match event {
                    Ok(snapshot) => {
                        this.clipboard.model.apply(snapshot);
                        if let Some(origin) = this.clipboard.controls.pending_return_restore.take()
                        {
                            if origin.screen == this.screen
                                && origin.query == this.clipboard.model.query
                            {
                                this.clipboard.model.set_kind_filter(origin.kind_filter);
                                this.clipboard
                                    .model
                                    .restore_origin_selection(origin.item_id, origin.browsing);
                                this.restore_clipboard_scroll_offset(&origin);
                            }
                        }
                        this.ensure_clipboard_shelf_selection();
                    }
                    Err(Some(error)) => {
                        this.clipboard.model.loading = false;
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                    Err(None) => {
                        this.clipboard.model.loading = false;
                        let message = if screen == Screen::Settings {
                            l10n::clipboard_settings_failed(this.locale)
                        } else {
                            l10n::history_operation_failed(this.locale)
                        };
                        this.set_notice(message, components::NoticeKind::Error);
                    }
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn poll_clipboard_operation(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        operation_id: u64,
        copied_item: Option<i64>,
        return_to_application: bool,
        failure: ClipboardOperationFailure,
        cx: &mut Context<Self>,
    ) {
        let screen = self.screen;
        let generation = self.live_state.generation;
        let query_generation = self.clipboard.model.query_generation;
        cx.spawn(async move |this, cx| {
            let event = receiver.await.ok();
            let _ = this.update(cx, |this, cx| {
                if operation_id != this.clipboard.model.operation_generation
                    || screen != this.screen
                    || generation != this.live_state.generation
                {
                    return;
                }
                let same_query = query_generation == this.clipboard.model.query_generation;
                match event {
                    Some(Ok(snapshot)) if same_query => {
                        this.clipboard.model.apply(snapshot);
                        this.ensure_clipboard_shelf_selection();
                        // Any earlier in-flight search was read before this operation.
                        this.clipboard.model.query_generation =
                            this.clipboard.model.query_generation.wrapping_add(1);
                        if copied_item.is_none()
                            || copied_item == this.clipboard.model.selected_id()
                        {
                            this.clipboard.model.copied_item = copied_item;
                            this.clear_notice();
                            let feedback = if copied_item.is_some() {
                                Some(l10n::copied(this.locale))
                            } else if matches!(failure, ClipboardOperationFailure::Delete) {
                                Some(l10n::clipboard_entry_deleted(this.locale))
                            } else {
                                None
                            };
                            if let Some(feedback) = feedback {
                                this.show_hud_toast(
                                    feedback,
                                    IconName::Check,
                                    components::NoticeKind::Success,
                                    cx,
                                );
                            }
                            if return_to_application {
                                this.return_after_clipboard_copy();
                            }
                        }
                    }
                    Some(Ok(_)) => {
                        // The command has already run. Read the current query
                        // again so an earlier read cannot resurrect a deleted row.
                        if screen == Screen::Settings {
                            this.request_clipboard_settings_status(cx);
                        } else {
                            this.request_clipboard_search(cx);
                        }
                    }
                    Some(Err(error)) if same_query => {
                        this.clipboard.model.loading = false;
                        let message = this.clipboard_operation_failure(failure);
                        this.set_notice(
                            format!("{message} {error}"),
                            components::NoticeKind::Error,
                        );
                    }
                    None if same_query => {
                        this.clipboard.model.loading = false;
                        let message = this.clipboard_operation_failure(failure);
                        this.set_notice(message, components::NoticeKind::Error);
                    }
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clipboard_operation_failure(&self, failure: ClipboardOperationFailure) -> String {
        match failure {
            ClipboardOperationFailure::Copy => l10n::copy_failed(self.locale),
            ClipboardOperationFailure::Delete => l10n::history_operation_failed(self.locale),
            ClipboardOperationFailure::Settings => l10n::clipboard_settings_failed(self.locale),
        }
    }

    fn return_after_clipboard_copy(&mut self) {
        if !crate::platform::clipboard_shelf_is_key_window() {
            return;
        }
        match crate::platform::return_to_previous_application() {
            crate::platform::ApplicationReturnResult::Returned => {}
            crate::platform::ApplicationReturnResult::Unavailable => self.set_notice(
                l10n::shelf_return_unavailable(self.locale),
                components::NoticeKind::Warning,
            ),
            crate::platform::ApplicationReturnResult::Failed => self.set_notice(
                l10n::shelf_return_failed(self.locale),
                components::NoticeKind::Warning,
            ),
        }
    }

    pub(in crate::launcher::view) fn copy_selected_clipboard(&mut self, cx: &mut Context<Self>) {
        self.copy_selected_clipboard_with_destination(false, cx);
    }

    pub(in crate::launcher::view) fn copy_selected_clipboard_and_return(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_clipboard_with_destination(true, cx);
    }

    fn begin_clipboard_operation(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        copied_item: Option<i64>,
        return_to_application: bool,
        failure: ClipboardOperationFailure,
        cx: &mut Context<Self>,
    ) {
        self.clipboard.model.operation_generation =
            self.clipboard.model.operation_generation.wrapping_add(1);
        let operation_id = self.clipboard.model.operation_generation;
        self.poll_clipboard_operation(
            receiver,
            operation_id,
            copied_item,
            return_to_application,
            failure,
            cx,
        );
        self.clipboard.model.loading();
        cx.notify();
    }

    pub(in crate::launcher::view) fn copy_selected_clipboard_with_destination(
        &mut self,
        return_to_application: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let Some(item_id) = self.clipboard.model.selected_item().map(|item| item.id) else {
            return;
        };
        let receiver = live.copy_clipboard(item_id, self.clipboard.model.query.clone());
        self.begin_clipboard_operation(
            receiver,
            Some(item_id),
            return_to_application,
            ClipboardOperationFailure::Copy,
            cx,
        );
    }

    pub(in crate::launcher::view) fn preview_selected_clipboard(&mut self, cx: &mut Context<Self>) {
        if let (Some(live), Some(item)) = (self.live.clone(), self.clipboard.model.selected_item())
        {
            let receiver = live.preview_clipboard(item.id);
            self.poll_preview(receiver, cx);
        }
    }

    pub(in crate::launcher::view) fn delete_selected_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let Some(item_id) = self.clipboard.model.selected_item().map(|item| item.id) else {
            return;
        };
        let receiver = live.delete_clipboard(item_id, self.clipboard.model.query.clone());
        self.begin_clipboard_operation(
            receiver,
            None,
            false,
            ClipboardOperationFailure::Delete,
            cx,
        );
    }

    pub(in crate::launcher::view) fn restore_clipboard_scroll_offset(
        &self,
        origin: &clipboard::WorkspaceReturnOrigin,
    ) {
        let clamped_y = px(origin.scroll_offset_y.min(0.0));
        let offset = gpui_kit::Point::new(gpui_kit::Pixels::ZERO, clamped_y);
        if origin.screen == Screen::ClipboardShelf {
            ScrollHandles::base(&self.clipboard.controls.shelf_scroll).set_offset(offset);
        } else {
            self.clipboard.scroll_base().set_offset(offset);
        }
    }

    pub(in crate::launcher::view) fn open_clipboard_item_in_json_workspace(
        &mut self,
        item_id: i64,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let Some(item) = self
            .clipboard
            .model
            .visible_item(self.clipboard.model.selected)
            .filter(|item| item.id == item_id && item_supports_json_workspace(item))
            .cloned()
        else {
            return;
        };
        let _ = item;
        self.clipboard.model.operation_generation =
            self.clipboard.model.operation_generation.wrapping_add(1);
        let operation_id = self.clipboard.model.operation_generation;
        let scroll_offset_y = if self.screen == Screen::ClipboardShelf {
            f32::from(
                ScrollHandles::base(&self.clipboard.controls.shelf_scroll)
                    .offset()
                    .y,
            )
        } else {
            f32::from(self.clipboard.scroll_base().offset().y)
        };
        let origin = clipboard::WorkspaceReturnOrigin {
            screen: self.screen,
            query: self.clipboard.model.query.clone(),
            kind_filter: self.clipboard.model.kind_filter,
            item_id: Some(item_id),
            browsing: self.clipboard.model.browsing,
            scroll_offset_y,
        };
        let generation = self.live_state.generation;
        let window_handle = self.window_handle;
        let session_id = self.live_state.session_id;
        let request = live.open_clipboard_in_json_workspace(item_id, session_id);
        cx.spawn(async move |this, cx| {
            let reply = request.await;
            let mut pending_workspace = match &reply {
                Ok(Ok(Some(result))) => match &result.view {
                    Some(anywhere_protocol::HostView::NativeTool { id, input })
                        if id == "plugin.workspace" =>
                    {
                        Some(plugin_workspace::PendingWorkspace::new(
                            live.clone(),
                            input.clone(),
                            generation,
                            session_id,
                            window_handle,
                        ))
                    }
                    _ => None,
                },
                _ => None,
            };
            let _ = cx.update_window(window_handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if operation_id != this.clipboard.model.operation_generation
                        || origin.screen != this.screen
                        || generation != this.live_state.generation
                        || !this.presence.presented
                    {
                        return;
                    }
                    match reply {
                        Ok(Ok(Some(result))) => {
                            let target_valid = this.clipboard.model.items().iter().any(|item| {
                                item.id == item_id && item_supports_json_workspace(item)
                            });
                            if !target_valid {
                                this.set_notice(
                                    l10n::tool_unavailable_missing(this.locale),
                                    components::NoticeKind::Warning,
                                );
                                cx.notify();
                                return;
                            }
                            if let Some(mut destination) = result.view {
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
                                if this.screen == Screen::PluginWorkspace {
                                    this.tool_return_origin = Some(origin);
                                }
                            }
                        }
                        Ok(Ok(None)) => {
                            this.set_notice(
                                l10n::tool_unavailable_missing(this.locale),
                                components::NoticeKind::Warning,
                            );
                        }
                        Ok(Err(error)) => {
                            this.set_notice(
                                l10n::action_failed_with(this.locale, &error),
                                components::NoticeKind::Error,
                            );
                        }
                        Err(_) => {
                            this.set_notice(
                                l10n::tool_unavailable_missing(this.locale),
                                components::NoticeKind::Error,
                            );
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn run_clipboard_command(
        &mut self,
        receiver: HostRequest<ClipboardSnapshot>,
        cx: &mut Context<Self>,
    ) {
        self.begin_clipboard_operation(
            receiver,
            None,
            false,
            ClipboardOperationFailure::Settings,
            cx,
        );
    }
}
