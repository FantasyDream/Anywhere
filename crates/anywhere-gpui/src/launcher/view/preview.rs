use super::*;
use crate::host::{HostRequest, PreviewFile};

impl LauncherView {
    pub(super) fn schedule_selected_preview(&mut self, cx: &mut Context<Self>) {
        let generation = self.live_state.generation;
        let screen = self.screen;
        self.preview.selection_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(
                    anywhere_protocol::policy::PREVIEW_SELECTION_DEBOUNCE_MS,
                ))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.preview.open
                    && this.live_state.generation == generation
                    && this.screen == screen
                {
                    this.request_preview(cx);
                }
            });
        }));
    }

    pub(super) fn can_toggle_preview_shortcut(&self) -> bool {
        if self.compact_home() {
            return false;
        }
        let file_preview = matches!(self.screen, Screen::Launcher | Screen::FileSearch)
            && (self.preview.open || self.can_preview_selected_file());
        let clipboard_preview = matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf)
            && (self.preview.open || self.clipboard_selection_active());
        file_preview || clipboard_preview
    }

    pub(super) fn toggle_preview_shortcut(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_toggle_preview_shortcut() {
            return false;
        }
        let file_preview = matches!(self.screen, Screen::Launcher | Screen::FileSearch);
        if self.close_preview(cx) {
            self.focus_active_editor(window, cx);
        } else if file_preview {
            self.request_preview(cx);
        } else {
            self.preview_selected_clipboard(cx);
        }
        true
    }

    pub(super) fn request_preview(&mut self, cx: &mut Context<Self>) {
        if self.screen == Screen::Launcher || self.screen == Screen::FileSearch {
            if let (Some(live), Some(row)) = (self.live.clone(), self.selected_row_for_action()) {
                if row.kind == anywhere_protocol::CandidateKind::File {
                    let receiver = live.preview_file(self.model.revision, row.id.to_string());
                    self.poll_preview(receiver, cx);
                }
            }
        }
    }

    pub(super) fn current_preview_target(&self) -> Option<PreviewTarget> {
        match self.screen {
            Screen::Launcher | Screen::FileSearch => self
                .selected_row_for_action()
                .filter(|row| row.kind == CandidateKind::File)
                .map(|row| PreviewTarget::File {
                    candidate_id: row.id.to_string(),
                    revision: self.model.revision,
                }),
            Screen::Clipboard | Screen::ClipboardShelf => self
                .clipboard
                .model
                .selected_id()
                .map(PreviewTarget::Clipboard),
            _ => None,
        }
    }

    pub(super) fn preview_request_is_current(&self, request: &PreviewRequest) -> bool {
        request.generation == self.preview.request_generation
            && request.session_generation == self.live_state.generation
            && request.screen == self.screen
            && self.current_preview_target().as_ref() == Some(&request.target)
    }

    fn next_preview_request(&mut self, target: PreviewTarget) -> PreviewRequest {
        self.preview.request_generation = self.preview.request_generation.wrapping_add(1);
        PreviewRequest {
            generation: self.preview.request_generation,
            session_generation: self.live_state.generation,
            screen: self.screen,
            target,
        }
    }

    pub(super) fn poll_preview(
        &mut self,
        receiver: HostRequest<PreviewFile>,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.current_preview_target() else {
            return;
        };
        let request = self.next_preview_request(target);
        let live = self.live.clone();
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("preview request closed".to_owned()));
            let mut result = Some(result);
            let _ = this.update(cx, |this, cx| {
                if !this.preview_request_is_current(&request) {
                    return;
                }
                match result.take() {
                    Some(Ok(preview)) => this.show_preview(preview, request, cx),
                    Some(Err(error)) => {
                        this.set_notice(error, components::NoticeKind::Error);
                        cx.notify();
                    }
                    None => {}
                }
            });
            if let (Some(live), Some(Ok(preview))) = (live, result) {
                live.release_preview(preview.id);
            }
        })
        .detach();
    }

    pub(super) fn show_preview(
        &mut self,
        preview: crate::host::PreviewFile,
        request: PreviewRequest,
        cx: &mut Context<Self>,
    ) {
        if !self.preview_request_is_current(&request) {
            release_preview_request(self.live.as_deref(), &preview.id);
            return;
        }
        self.notice = None;
        self.preview.busy = true;
        self.preview.generation = self.preview.generation.wrapping_add(1);
        let generation = self.preview.generation;
        let live = self.live.clone();
        let preview_for_load = preview.clone();
        let task = cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move { preview_content::load_builtin_preview(&preview_for_load) })
                .await;
            let mut loaded = Some(loaded);
            let applied = this
                .update(cx, |this, cx| {
                    if generation != this.preview.generation
                        || !this.preview_request_is_current(&request)
                    {
                        return false;
                    }
                    this.preview.busy = false;
                    this.preview.load_task = None;
                    match loaded.take() {
                        Some(Ok(content)) => {
                            if let Some(previous) =
                                this.preview.active_resource_id.replace(preview.id.clone())
                            {
                                if previous != preview.id {
                                    release_preview_request(this.live.as_deref(), &previous);
                                }
                            }
                            if let Some(live) = this.live.as_ref() {
                                live.retain_preview(preview.id.clone());
                            }
                            this.preview.scroll = ScrollHandle::new();
                            this.preview.content = Some(content);
                            this.preview.open = true;
                            this.resize_current_window(cx);
                            cx.notify();
                            true
                        }
                        Some(Err(error)) => {
                            this.set_notice(
                                l10n::preview_unavailable_with(this.locale, &format!("{error:#}")),
                                components::NoticeKind::Error,
                            );
                            cx.notify();
                            false
                        }
                        None => false,
                    }
                })
                .unwrap_or(false);
            if !applied {
                release_preview_request(live.as_deref(), &preview.id);
            }
        });
        self.preview.load_task = Some(task);
        cx.notify();
    }

    pub(super) fn close_preview(&mut self, cx: &mut Context<Self>) -> bool {
        self.preview.request_generation = self.preview.request_generation.wrapping_add(1);
        let was_open = self.preview.open;
        let was_busy = self.preview.busy;
        self.preview.generation = self.preview.generation.wrapping_add(1);
        self.preview.open = false;
        self.preview.busy = false;
        self.preview.load_task = None;
        self.preview.selection_task = None;
        self.preview.content = None;
        if let Some(resource_id) = self.preview.active_resource_id.take() {
            release_preview_request(self.live.as_deref(), &resource_id);
        }
        if was_open || was_busy {
            self.notice = None;
            self.resize_current_window(cx);
            cx.notify();
        }
        was_open
    }

    pub(super) fn handle_preview_keystroke(
        &mut self,
        key: &str,
        modified: bool,
        prefer_character_input: bool,
        repeated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.preview.open && key == "escape" {
            self.close_preview(cx);
            self.focus_active_editor(window, cx);
            return true;
        }
        if key != "space"
            || prefer_character_input
            || modified
            || !self.active_editor_focused(window, cx)
            || (!self.preview.open && !self.file_search_selection_active())
        {
            return false;
        }
        if repeated {
            return true;
        }
        if self.close_preview(cx) {
            self.focus_active_editor(window, cx);
        } else {
            self.request_preview(cx);
        }
        true
    }

    pub(super) fn can_preview_selected_file(&self) -> bool {
        matches!(self.screen, Screen::Launcher | Screen::FileSearch)
            && self
                .selected_row_for_action()
                .is_some_and(|row| row.kind == anywhere_protocol::CandidateKind::File)
    }

    pub(in crate::launcher::view) fn handle_preview_key_overlay(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if !self.preview.open {
            return KeyFlow::Continue;
        }
        if matches!(input.key, "enter" | "return")
            && (self.active_editor_focused(window, cx)
                || self.surface_focus_handle.is_focused(window))
        {
            return KeyFlow::Handled;
        }
        if input.key == "escape"
            || (input.modifiers.primary_only() && input.key.eq_ignore_ascii_case("l"))
        {
            self.close_preview(cx);
            self.focus_active_editor(window, cx);
            return KeyFlow::Handled;
        }
        if (!input.modifiers.modified
            && matches!(
                input.key,
                "left" | "right" | "home" | "end" | "backspace" | "delete"
            ))
            || (input.modifiers.primary_only() && input.key.eq_ignore_ascii_case("a"))
        {
            if matches!(self.screen, Screen::Launcher | Screen::FileSearch) {
                self.file_search.browsing = false;
            }
            if matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf) {
                self.clipboard.model.browsing = false;
            }
            self.close_preview(cx);
        }
        KeyFlow::Continue
    }
}

fn release_preview_request(live: Option<&LiveLauncher>, preview_id: &str) {
    if let Some(live) = live {
        live.release_preview(preview_id.to_owned());
    }
}
