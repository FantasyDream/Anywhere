//! Launcher home state helpers, scope-bar focus, and source-choice overlay.
use super::*;
use crate::launcher::home_tools::{
    HomeOverlay, HomeRegion, ReturnAnchor, SourceChoiceKind, ToolIntent, ToolSourceChoice,
};

impl LauncherView {
    pub(super) fn compact_home(&self) -> bool {
        !self.home_state.expanded
            && self.home_root()
            && self.notice.is_none()
            && matches!(self.home_state.overlay, HomeOverlay::None)
    }

    pub(super) fn expand_home(&mut self, cx: &mut Context<Self>) {
        self.home_state.expanded = true;
        self.resize_current_window(cx);
        cx.notify();
    }

    pub(super) fn home_root(&self) -> bool {
        self.screen == Screen::Launcher
            && self.input_mode == InputMode::Search
            && self.model.query.trim().is_empty()
            && !self.root_navigation_open
            && !self.model.object_actions_active
            && self.model.menu_path().is_none()
            && self.model.selected_scope.is_none()
    }

    pub(super) fn capture_home_return_anchor(&mut self) {
        self.home_state.return_anchor = Some(ReturnAnchor {
            query: self.model.query.clone(),
            selected_scope: self.model.selected_scope.clone(),
            selected_row_id: self.model.selection_id().map(str::to_owned),
            scroll_offset_y: self.scrolls.launcher_base().offset().y.as_f32(),
            region: self.home_state.region,
        });
    }

    pub(super) fn restore_home_return_anchor(&mut self) {
        let Some(anchor) = self.home_state.return_anchor.take() else {
            return;
        };
        self.home_state.region = anchor.region;
        if let Some(selected_id) = anchor.selected_row_id {
            if !self.model.select_enabled_row_by_id(&selected_id) && !self.model.rows.is_empty() {
                let clamped = self.model.selected.min(self.model.rows.len() - 1);
                self.model.select_row(clamped);
            }
        }
        let mut offset = self.scrolls.launcher_base().offset();
        offset.y = px(anchor.scroll_offset_y);
        self.scrolls.launcher_base().set_offset(offset);
    }

    pub(super) fn return_to_search_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.home_state.region = HomeRegion::SearchInput;
        self.focus_launcher_input(window, cx);
        cx.notify();
    }

    pub(super) fn cycle_scope_bar_step(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.mark_scope_user_controlled();
        if delta < 0 {
            self.model.cycle_scope_previous();
        } else {
            self.model.cycle_scope();
        }
        self.reveal_selected_scope();
        self.request_live_update(cx);
        self.notice = None;
        self.resize_current_window(cx);
        cx.notify();
    }

    pub(super) fn handle_home_overlay_key(
        &mut self,
        input: &input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> input::KeyFlow {
        use input::KeyFlow;
        if self.screen != Screen::Launcher || matches!(self.home_state.overlay, HomeOverlay::None) {
            return KeyFlow::Continue;
        }
        let modified = input.modifiers.modified;
        let overlay = self.home_state.overlay.clone();
        match overlay {
            HomeOverlay::None => KeyFlow::Continue,
            HomeOverlay::SourceChoice {
                tool_id,
                options,
                selected,
                kind,
            } => {
                if options.is_empty() {
                    self.close_home_overlay(window, cx);
                    return KeyFlow::Handled;
                }
                match input.key {
                    "escape" if !modified && !input.repeated => {
                        self.close_home_overlay(window, cx);
                    }
                    "up" | "left" if !modified => {
                        let next = if selected == 0 {
                            options.len() - 1
                        } else {
                            selected - 1
                        };
                        self.home_state.overlay = HomeOverlay::SourceChoice {
                            tool_id,
                            options,
                            selected: next,
                            kind,
                        };
                        cx.notify();
                    }
                    "down" | "right" if !modified => {
                        let next = (selected + 1) % options.len();
                        self.home_state.overlay = HomeOverlay::SourceChoice {
                            tool_id,
                            options,
                            selected: next,
                            kind,
                        };
                        cx.notify();
                    }
                    "enter" | "return" if !modified && !input.repeated => {
                        if let Some(choice) = options.get(selected) {
                            self.dispatch_tool_intent(
                                ToolIntent::ChooseSource {
                                    tool_id,
                                    source_id: choice.id.clone(),
                                },
                                window,
                                cx,
                            );
                        }
                    }
                    _ => {}
                }
                KeyFlow::Handled
            }
        }
    }

    pub(super) fn dispatch_tool_intent(
        &mut self,
        intent: ToolIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match intent {
            ToolIntent::ChooseSource { tool_id, source_id } => {
                let HomeOverlay::SourceChoice {
                    tool_id: active_tool,
                    options,
                    kind,
                    ..
                } = &self.home_state.overlay
                else {
                    return;
                };
                if active_tool != &tool_id || !options.iter().any(|choice| choice.id == source_id) {
                    return;
                }
                let kind = *kind;
                self.home_state.overlay = HomeOverlay::None;
                self.focus_launcher_input(window, cx);
                self.resize_current_window(cx);
                match kind {
                    SourceChoiceKind::Command => {
                        self.capture_home_return_anchor();
                        self.resolve_home_command(tool_id, source_id, window, cx);
                    }
                    SourceChoiceKind::Candidate {
                        session_id,
                        revision,
                    } => {
                        if self.live.is_some()
                            && (self.live_state.session_id != Some(session_id)
                                || !self.presence.presented
                                || self.screen != Screen::Launcher)
                        {
                            cx.notify();
                            return;
                        }
                        self.capture_home_return_anchor();
                        if let Some(live) = self.live.clone() {
                            let request = live.execute(revision, source_id);
                            self.poll_action_result(request, cx);
                        }
                        cx.notify();
                    }
                }
            }
        }
    }

    pub(super) fn resolve_home_command(
        &mut self,
        tool_id: String,
        command_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            let preview_screen = match tool_id.as_str() {
                "files" => Screen::FileSearch,
                "clip" => Screen::Clipboard,
                "shelf" => Screen::ClipboardShelf,
                "browser" => Screen::BrowserWorkbench,
                "history" => Screen::ApplicationHistory,
                "json" => Screen::PluginWorkspace,
                "snips" => Screen::WebList,
                "tasks" => Screen::Tasks,
                "text" => Screen::TextPad,
                "packages" => Screen::WebPackages,
                _ => Screen::UnsupportedTool,
            };
            self.open_screen(preview_screen, window, cx);
            return;
        };
        let Some(session_id) = self.live_state.session_id else {
            self.set_notice(
                l10n::tool_unavailable_missing(self.locale),
                components::NoticeKind::Warning,
            );
            cx.notify();
            return;
        };
        self.home_state.pending_resolve_seq = self.home_state.pending_resolve_seq.wrapping_add(1);
        let intent_seq = self.home_state.pending_resolve_seq;
        self.shortcuts.resolve_generation = self.shortcuts.resolve_generation.wrapping_add(1);
        let resolve_generation = self.shortcuts.resolve_generation;
        self.shortcuts.resolving = Some(command_id.clone());
        self.shortcuts.resolving_screen = Some(self.screen);
        let captured_screen = self.screen;
        let captured_query = self.model.query.clone();
        let request =
            live.wait_command_binding(session_id, self.model.revision, command_id.clone());
        self.poll_host_result(
            request,
            move |this, result, cx| {
                this.apply_home_command_resolution(
                    resolve_generation,
                    intent_seq,
                    captured_screen,
                    captured_query,
                    tool_id,
                    command_id,
                    result,
                    cx,
                );
            },
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_home_command_resolution(
        &mut self,
        resolve_generation: u64,
        intent_seq: u64,
        captured_screen: Screen,
        captured_query: String,
        anchor_tool_id: String,
        command_id: String,
        result: Result<anywhere_core::application::BindingResolution, String>,
        cx: &mut Context<Self>,
    ) {
        if resolve_generation != self.shortcuts.resolve_generation
            || intent_seq != self.home_state.pending_resolve_seq
            || self.shortcuts.resolving.as_deref() != Some(command_id.as_str())
        {
            return;
        }
        self.shortcuts.resolving = None;
        let resolving_screen = self.shortcuts.resolving_screen.take();
        if self.is_settings_surface()
            || resolving_screen.is_some_and(|screen| screen != self.screen)
            || self.screen != captured_screen
            || self.model.query != captured_query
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
                if let Some(live) = self.live.clone() {
                    let request = live.execute(resolution.state.revision, candidate.id.clone());
                    self.poll_action_result(request, cx);
                }
            }
            [] => {
                self.set_notice(
                    l10n::tool_unavailable_missing(self.locale),
                    components::NoticeKind::Warning,
                );
            }
            _ => {
                let options = resolution
                    .candidates
                    .iter()
                    .map(|c| ToolSourceChoice {
                        id: c.id.clone(),
                        label: c.title.clone(),
                        detail: c.subtitle.clone(),
                    })
                    .collect();
                self.home_state.overlay = HomeOverlay::SourceChoice {
                    tool_id: anchor_tool_id,
                    options,
                    selected: 0,
                    kind: SourceChoiceKind::Candidate {
                        session_id: resolution.state.session_id,
                        revision: resolution.state.revision,
                    },
                };
                self.focus_home_overlay(cx);
                self.resize_current_window(cx);
            }
        }
    }

    fn focus_home_overlay(&self, cx: &mut Context<Self>) {
        self.defer_on_window(cx, |this, window, cx| {
            if this.screen == Screen::Launcher
                && !matches!(this.home_state.overlay, HomeOverlay::None)
            {
                this.surface_focus_handle.focus(window, cx);
            }
        });
    }

    pub(super) fn render_home_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let scale = self.reading_scale();
        match self.home_state.overlay.clone() {
            HomeOverlay::None => None,
            HomeOverlay::SourceChoice {
                tool_id,
                options,
                selected,
                ..
            } => Some(self.render_source_choice_overlay(tool_id, options, selected, scale, cx)),
        }
    }

    fn render_source_choice_overlay(
        &mut self,
        tool_id: String,
        options: Vec<ToolSourceChoice>,
        selected: usize,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = div()
            .p(px(metrics::SPACE_LG))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_SM))
            .child(
                div()
                    .text_size(px(metrics::MODAL_TITLE_SIZE * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::primary())
                    .child(l10n::choose_another_action(self.locale)),
            )
            .children(options.into_iter().enumerate().map(|(idx, choice)| {
                let tool_id = tool_id.clone();
                let source_id = choice.id.clone();
                let is_selected = idx == selected;
                div()
                    .id(SharedString::from(format!("home-source-choice-{idx}")))
                    .test_support()
                    .role(gpui_kit::Role::ListBoxOption)
                    .aria_label(choice.label.clone())
                    .aria_selected(is_selected)
                    .px(px(metrics::SPACE_SM))
                    .py(px(metrics::SPACE_SM))
                    .flex()
                    .flex_col()
                    .gap(px(metrics::ROW_INSET_Y_COMPACT))
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .bg(if is_selected {
                        theme::selection_fill()
                    } else {
                        theme::transparent()
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.dispatch_tool_intent(
                            ToolIntent::ChooseSource {
                                tool_id: tool_id.clone(),
                                source_id: source_id.clone(),
                            },
                            window,
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .text_size(px(metrics::BODY_SIZE * scale))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if is_selected {
                                theme::selection_ink()
                            } else {
                                theme::primary()
                            })
                            .child(choice.label),
                    )
                    .when_some(
                        choice.detail.filter(|detail| !detail.trim().is_empty()),
                        |el, detail| {
                            el.child(
                                div()
                                    .id(SharedString::from(format!(
                                        "home-source-choice-{idx}-detail"
                                    )))
                                    .test_support()
                                    .text_size(px(metrics::CAPTION_SIZE * scale))
                                    .text_color(if is_selected {
                                        theme::selection_secondary()
                                    } else {
                                        theme::secondary()
                                    })
                                    .child(detail),
                            )
                        },
                    )
            }));
        let hints = div()
            .flex()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap(px(metrics::SPACE_MD))
            .child(self.modal_key_hint(
                "home-source-choice-hint-nav",
                "← ↑ ↓ →",
                l10n::select_hint(self.locale),
                scale,
            ))
            .child(self.modal_key_hint(
                "home-source-choice-hint-confirm",
                "↵",
                l10n::confirm_hint(self.locale),
                scale,
            ));
        let actions = div()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(metrics::SPACE_SM))
            .child(hints)
            .child(self.modal_close_button("home-source-choice-cancel", scale, cx));
        components::modal_frame("home-source-choice-modal", 420.0, body, actions).into_any_element()
    }

    fn modal_key_hint(
        &self,
        id: &'static str,
        keys: impl Into<SharedString>,
        label: impl Into<SharedString>,
        scale: f32,
    ) -> impl IntoElement {
        let keys = keys.into();
        let label = label.into();
        div()
            .id(id)
            .test_support()
            .aria_label(format!("{} {}", keys.as_ref(), label.as_ref()))
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .text_size(px(metrics::LABEL_SIZE * scale))
            .text_color(theme::secondary())
            .child(components::keycap_scaled(keys, scale))
            .child(label)
    }

    fn modal_close_button(&self, id: &'static str, scale: f32, cx: &mut Context<Self>) -> Button {
        let label = l10n::close(self.locale);
        let accessible = l10n::shortcut_hint(self.locale, &label, "Esc");
        Button::new(id)
            .ghost()
            .accessibility_label(accessible)
            .label(label)
            .child(components::keycap_scaled("Esc", scale))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_home_overlay(window, cx);
            }))
    }

    pub(super) fn close_home_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.home_state.overlay = HomeOverlay::None;
        self.focus_launcher_input(window, cx);
        self.resize_current_window(cx);
        cx.notify();
    }
}
