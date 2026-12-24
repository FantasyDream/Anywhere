//! Launcher home quick-tools interaction, command binding resolution,
//! F2 pin editing, F3 all-tools grid, and V3 home footer.
use super::*;
use crate::launcher::home_tools::{
    default_home_tool_catalog, HomeOverlay, HomeRegion, HomeTool, ReturnAnchor, SourceChoiceKind,
    ToolIntent, ToolSourceChoice, ALL_TOOLS_SLOT_ID,
};

fn grid_step_index(current: usize, len: usize, columns: usize, key: &str) -> Option<usize> {
    if len == 0 || columns == 0 {
        return None;
    }
    let current = current.min(len - 1);
    Some(match key {
        "left" => (current + len - 1) % len,
        "right" => (current + 1) % len,
        "up" => {
            if current >= columns {
                current - columns
            } else {
                let col = current % columns;
                let last_row_start = ((len - 1) / columns) * columns;
                let candidate = last_row_start + col;
                if candidate < len {
                    candidate
                } else {
                    candidate.saturating_sub(columns)
                }
            }
        }
        "down" => {
            if current + columns < len {
                current + columns
            } else {
                current % columns
            }
        }
        _ => return None,
    })
}

impl LauncherView {
    pub(super) fn home_tools_visible(&self) -> bool {
        self.screen == Screen::Launcher
            && self.input_mode == InputMode::Search
            && self.model.query.trim().is_empty()
            && !self.root_navigation_open
            && !self.model.object_actions_active
            && self.model.menu_path().is_none()
            && !self.home_state.current.compact
    }

    pub(super) fn quick_tool_region_active(&self) -> bool {
        self.home_tools_visible() && self.home_state.region == HomeRegion::QuickTools
    }

    pub(super) fn home_tool_catalog(&self) -> Vec<HomeTool> {
        let mut catalog = default_home_tool_catalog(self.locale);
        for tool in &mut catalog {
            if tool.id == "files" && !self.preferences.file_search_enabled && self.live.is_some() {
                tool.available = false;
                tool.unavailable_reason = Some(l10n::tool_unavailable_missing(self.locale));
            }
        }
        catalog
    }

    pub(super) fn home_visible_tool_slots(&self) -> Vec<HomeTool> {
        let catalog = self.home_tool_catalog();
        self.home_state.visible_tool_slots(&catalog)
    }

    pub(super) fn capture_home_return_anchor(&mut self, tool_id: Option<String>) {
        self.home_state.return_anchor = Some(ReturnAnchor {
            query: self.model.query.clone(),
            selected_scope: self.model.selected_scope.clone(),
            selected_row_id: self.model.selection_id().map(str::to_owned),
            scroll_offset_y: self.scrolls.launcher_base().offset().y.as_f32(),
            region: self.home_state.region,
            tool_id,
        });
    }

    pub(super) fn restore_home_return_anchor(&mut self) {
        let Some(anchor) = self.home_state.return_anchor.take() else {
            return;
        };
        self.home_state.region = anchor.region;
        if let Some(tool_id) = anchor.tool_id {
            self.home_state.active_tool_id = Some(tool_id);
        }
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

    pub(super) fn focus_quick_tool_slot(&mut self, index: usize, cx: &mut Context<Self>) {
        let slots = self.home_visible_tool_slots();
        let total = slots.len() + 1;
        let index = index.min(total.saturating_sub(1));
        self.home_state.region = HomeRegion::QuickTools;
        self.home_state.active_tool_id = if index < slots.len() {
            Some(slots[index].id.clone())
        } else {
            Some(ALL_TOOLS_SLOT_ID.to_owned())
        };
        self.record_focus_transition();
        cx.notify();
    }

    pub(super) fn leave_quick_tools_to_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.home_state.region = HomeRegion::SearchInput;
        self.focus_launcher_input(window, cx);
        cx.notify();
    }

    pub(super) fn move_quick_tool_slot(&mut self, delta: isize, cx: &mut Context<Self>) {
        let slots = self.home_visible_tool_slots();
        let total = slots.len() + 1;
        if total == 0 {
            return;
        }
        let current = self.active_quick_tool_index().unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(total as isize) as usize;
        self.focus_quick_tool_slot(next, cx);
    }

    pub(super) fn reorder_active_quick_tool(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(active_id) = self.home_state.active_tool_id.clone() else {
            return;
        };
        if active_id == ALL_TOOLS_SLOT_ID {
            return;
        }
        if self.home_state.move_pin(&active_id, delta) {
            self.persist_home_preferences(cx);
            cx.notify();
        }
    }

    pub(super) fn activate_active_quick_tool(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active_id = self
            .home_state
            .active_tool_id
            .clone()
            .or_else(|| self.home_visible_tool_slots().first().map(|t| t.id.clone()))
            .unwrap_or_else(|| ALL_TOOLS_SLOT_ID.to_owned());
        self.open_home_tool(&active_id, window, cx);
    }

    pub(super) fn focus_scope_bar(&mut self, cx: &mut Context<Self>) {
        self.home_state.region = HomeRegion::ScopeBar;
        self.record_focus_transition();
        cx.notify();
    }

    pub(super) fn leave_scope_bar_to_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
            HomeOverlay::EditPins {
                origin_tool,
                selected_index,
            } => {
                let catalog = self.home_tool_catalog();
                if catalog.is_empty() {
                    self.close_home_overlay(window, cx);
                    return KeyFlow::Handled;
                }
                match input.key {
                    "escape" if !modified => {
                        self.close_home_overlay(window, cx);
                    }
                    "up" | "down" | "left" | "right" if !modified => {
                        if let Some(next) =
                            grid_step_index(selected_index, catalog.len(), 2, input.key)
                        {
                            self.home_state.overlay = HomeOverlay::EditPins {
                                origin_tool,
                                selected_index: next,
                            };
                            cx.notify();
                        }
                    }
                    "left" | "right"
                        if input.modifiers.shift
                            && !input.modifiers.command
                            && !input.modifiers.control
                            && !input.modifiers.alt =>
                    {
                        if let Some(tool) = catalog.get(selected_index) {
                            let delta = if input.key == "left" { -1 } else { 1 };
                            self.dispatch_tool_intent(
                                ToolIntent::MovePin {
                                    tool_id: tool.id.clone(),
                                    delta,
                                },
                                window,
                                cx,
                            );
                        }
                    }
                    "space" | " " | "enter" | "return" if !modified && !input.repeated => {
                        if let Some(tool) = catalog.get(selected_index) {
                            self.dispatch_tool_intent(
                                ToolIntent::TogglePin(tool.id.clone()),
                                window,
                                cx,
                            );
                        }
                    }
                    _ => {}
                }
                KeyFlow::Handled
            }
            HomeOverlay::AllTools { selected_index } => {
                let catalog = self.home_tool_catalog();
                if catalog.is_empty() {
                    self.close_home_overlay(window, cx);
                    return KeyFlow::Handled;
                }
                match input.key {
                    "escape" if !modified => {
                        self.close_home_overlay(window, cx);
                    }
                    "up" | "down" | "left" | "right" if !modified => {
                        if let Some(next) =
                            grid_step_index(selected_index, catalog.len(), 3, input.key)
                        {
                            self.home_state.overlay = HomeOverlay::AllTools {
                                selected_index: next,
                            };
                            cx.notify();
                        }
                    }
                    "enter" | "return" if !modified && !input.repeated => {
                        if let Some(tool) = catalog.get(selected_index) {
                            self.dispatch_tool_intent(
                                ToolIntent::NavigateHost(tool.id.clone()),
                                window,
                                cx,
                            );
                        }
                    }
                    _ => {}
                }
                KeyFlow::Handled
            }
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
                    "escape" if !modified => {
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

    pub(super) fn active_quick_tool_index(&self) -> Option<usize> {
        let slots = self.home_visible_tool_slots();
        let active_id = self.home_state.active_tool_id.as_deref()?;
        if active_id == ALL_TOOLS_SLOT_ID {
            Some(slots.len())
        } else {
            slots.iter().position(|tool| tool.id == active_id)
        }
    }

    pub(super) fn persist_home_preferences(&mut self, cx: &mut Context<Self>) {
        self.preferences.home = self.home_state.current.clone();
        let Some(live) = self.live.clone() else {
            return;
        };
        let Some((version, next_prefs)) = self.home_state.begin_save() else {
            return;
        };
        let request = live.set_home_preferences(next_prefs);
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .unwrap_or_else(|_| Err("home preferences request closed".to_owned()));
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(saved) => {
                        this.preferences.home = saved.clone();
                        if this.home_state.finish_save_ok(version, saved) {
                            this.persist_home_preferences(cx);
                        }
                    }
                    Err(error) => {
                        let need_retry = this
                            .home_state
                            .finish_save_err(version, format!("{error:#}"));
                        if need_retry {
                            this.persist_home_preferences(cx);
                        } else {
                            this.preferences.home = this.home_state.current.clone();
                            this.set_notice(
                                l10n::home_preferences_save_failed(this.locale),
                                components::NoticeKind::Error,
                            );
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn dispatch_tool_intent(
        &mut self,
        intent: ToolIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match intent {
            ToolIntent::OpenAllTools => {
                self.home_state.overlay = HomeOverlay::AllTools { selected_index: 0 };
                self.resize_current_window(cx);
                cx.notify();
            }
            ToolIntent::OpenEditPins { origin_tool } => {
                let selected_index = self
                    .home_tool_catalog()
                    .iter()
                    .position(|tool| tool.id == origin_tool)
                    .unwrap_or(0);
                self.home_state.overlay = HomeOverlay::EditPins {
                    origin_tool,
                    selected_index,
                };
                self.resize_current_window(cx);
                cx.notify();
            }
            ToolIntent::TogglePin(id) => {
                match self.home_state.toggle_pin(&id) {
                    Ok(_) => {
                        self.persist_home_preferences(cx);
                    }
                    Err(_) => {
                        self.set_notice(
                            l10n::pinned_tools_limit_hint(
                                self.locale,
                                crate::host::MAX_PINNED_HOME_TOOLS as i64,
                            ),
                            components::NoticeKind::Warning,
                        );
                    }
                }
                cx.notify();
            }
            ToolIntent::MovePin { tool_id, delta } => {
                if self.home_state.move_pin(&tool_id, delta) {
                    self.persist_home_preferences(cx);
                    cx.notify();
                }
            }
            ToolIntent::ResetDefaultPins => {
                self.home_state.reset_default_pins();
                self.persist_home_preferences(cx);
                cx.notify();
            }
            ToolIntent::ToggleCompact => {
                let compact = !self.home_state.current.compact;
                self.home_state.set_compact(compact);
                if compact {
                    self.home_state.region = HomeRegion::SearchInput;
                }
                self.persist_home_preferences(cx);
                self.resize_current_window(cx);
                cx.notify();
            }
            ToolIntent::NavigateHost(tool_id) => {
                if self.ensure_home_tool_available(&tool_id, cx).is_none() {
                    return;
                }
                self.home_state.overlay = HomeOverlay::None;
                self.open_home_tool(&tool_id, window, cx);
            }
            ToolIntent::ChooseSource { tool_id, source_id } => {
                let HomeOverlay::SourceChoice {
                    tool_id: active_tool,
                    kind,
                    ..
                } = &self.home_state.overlay
                else {
                    return;
                };
                if active_tool != &tool_id {
                    return;
                }
                let kind = *kind;
                self.home_state.overlay = HomeOverlay::None;
                self.resize_current_window(cx);
                match kind {
                    SourceChoiceKind::Command => {
                        self.capture_home_return_anchor(Some(tool_id.clone()));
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
                        self.capture_home_return_anchor(Some(tool_id));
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

    fn ensure_home_tool_available(&mut self, tool_id: &str, cx: &mut Context<Self>) -> Option<()> {
        if let Some(tool) = self
            .home_tool_catalog()
            .into_iter()
            .find(|tool| tool.id == tool_id)
        {
            if !tool.available {
                self.set_notice(
                    tool.unavailable_reason
                        .unwrap_or_else(|| l10n::tool_unavailable_missing(self.locale)),
                    components::NoticeKind::Warning,
                );
                cx.notify();
                return None;
            }
        }
        Some(())
    }

    pub(super) fn open_home_tool(
        &mut self,
        tool_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tool_id == ALL_TOOLS_SLOT_ID {
            self.dispatch_tool_intent(ToolIntent::OpenAllTools, window, cx);
            return;
        }
        if self.ensure_home_tool_available(tool_id, cx).is_none() {
            return;
        }
        self.capture_home_return_anchor(Some(tool_id.to_owned()));
        match tool_id {
            "files" => self.resolve_home_command(
                tool_id.to_owned(),
                anywhere_core::features::filesystem::workspace::ACTION_ID.to_owned(),
                window,
                cx,
            ),
            "clip" => self.resolve_home_command(
                tool_id.to_owned(),
                anywhere_core::features::clipboard::ACTION_ID.to_owned(),
                window,
                cx,
            ),
            "shelf" => self.resolve_home_command(
                tool_id.to_owned(),
                anywhere_core::features::clipboard::SHELF_ACTION_ID.to_owned(),
                window,
                cx,
            ),
            "json" => self.resolve_home_command(
                tool_id.to_owned(),
                "native:dev.anywhere.json-workspace:open".to_owned(),
                window,
                cx,
            ),
            "browser" => self.open_multi_source_home_tool(
                tool_id,
                "core.browser.",
                Screen::BrowserWorkbench,
                window,
                cx,
            ),
            "history" => self.open_multi_source_home_tool(
                tool_id,
                "core.application_history.",
                Screen::ApplicationHistory,
                window,
                cx,
            ),
            "transform" => self.open_multi_source_home_tool(
                tool_id,
                "native:dev.anywhere.text-transform:",
                Screen::UnsupportedTool,
                window,
                cx,
            ),
            "snips" => self.open_multi_source_home_tool(
                tool_id,
                "plugin:dev.anywhere.quick-snippets:",
                Screen::WebList,
                window,
                cx,
            ),
            "text" => self.resolve_home_command(
                tool_id.to_owned(),
                "core.text_pad.open".to_owned(),
                window,
                cx,
            ),
            "tasks" => {
                if self.live.is_some() {
                    cx.emit(LauncherEvent::OpenTasks(String::new()));
                } else {
                    self.open_screen(Screen::Tasks, window, cx);
                }
            }
            "packages" => self.open_screen(Screen::WebPackages, window, cx),
            "settings" => {
                let _ = self.open_settings(window, cx);
            }
            _ => {
                self.set_notice(
                    l10n::tool_unavailable_missing(self.locale),
                    components::NoticeKind::Warning,
                );
                cx.notify();
            }
        }
    }

    fn open_multi_source_home_tool(
        &mut self,
        tool_id: &str,
        command_prefix: &str,
        preview_screen: Screen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            self.open_screen(preview_screen, window, cx);
            return;
        };
        let tool_id = tool_id.to_owned();
        let command_prefix = command_prefix.to_owned();
        let generation = self.live_state.generation;
        let screen = self.screen;
        let query = self.model.query.clone();
        self.home_state.pending_resolve_seq = self.home_state.pending_resolve_seq.wrapping_add(1);
        let intent_seq = self.home_state.pending_resolve_seq;
        let request = live.shortcut_catalog();
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .unwrap_or_else(|_| Err("host request closed".to_owned()));
            let _ = this.update(cx, |this, cx| {
                if generation != this.live_state.generation
                    || intent_seq != this.home_state.pending_resolve_seq
                    || this.screen != screen
                    || this.model.query != query
                    || !this.presence.presented
                {
                    return;
                }
                match result {
                    Ok(actions) => {
                        let options: Vec<ToolSourceChoice> = actions
                            .into_iter()
                            .filter(|action| action.action_id.starts_with(&command_prefix))
                            .map(|action| ToolSourceChoice {
                                id: action.action_id,
                                label: action.title,
                                detail: None,
                            })
                            .collect();
                        match options.as_slice() {
                            [] => {
                                this.set_notice(
                                    l10n::tool_unavailable_missing(this.locale),
                                    components::NoticeKind::Warning,
                                );
                            }
                            [single] => {
                                let command_id = single.id.clone();
                                this.shortcuts.resolve_generation =
                                    this.shortcuts.resolve_generation.wrapping_add(1);
                                let resolve_generation = this.shortcuts.resolve_generation;
                                this.shortcuts.resolving = Some(command_id.clone());
                                this.shortcuts.resolving_screen = Some(this.screen);
                                if let Some(session_id) = this.live_state.session_id {
                                    let req = live.wait_command_binding(
                                        session_id,
                                        this.model.revision,
                                        command_id.clone(),
                                    );
                                    let captured_query = this.model.query.clone();
                                    let captured_screen = this.screen;
                                    this.poll_host_result(
                                        req,
                                        move |this, res, cx| {
                                            this.apply_home_command_resolution(
                                                resolve_generation,
                                                intent_seq,
                                                captured_screen,
                                                captured_query,
                                                tool_id,
                                                command_id,
                                                res,
                                                cx,
                                            );
                                        },
                                        cx,
                                    );
                                }
                            }
                            _ => {
                                this.home_state.overlay = HomeOverlay::SourceChoice {
                                    tool_id,
                                    options,
                                    selected: 0,
                                    kind: SourceChoiceKind::Command,
                                };
                                this.resize_current_window(cx);
                            }
                        }
                    }
                    Err(error) => {
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
                self.resize_current_window(cx);
            }
        }
    }

    pub(super) fn render_home_quick_tools(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.reading_scale();
        let slots = self.home_visible_tool_slots();
        let active_index = self.active_quick_tool_index();
        let focused = self.quick_tool_region_active();
        let mut items: Vec<components::ToolStripItem> = slots
            .iter()
            .map(|tool| components::ToolStripItem {
                id: tool.id.clone().into(),
                title: tool.title.clone().into(),
                icon: tool.icon,
                enabled: tool.available,
                muted_icon: false,
                disabled_reason: tool.unavailable_reason.clone().map(Into::into),
            })
            .collect();
        items.push(components::ToolStripItem {
            id: ALL_TOOLS_SLOT_ID.into(),
            title: l10n::all_tools_title(self.locale).into(),
            icon: components::ToolIconKind::AllTools,
            enabled: true,
            muted_icon: true,
            disabled_reason: None,
        });

        let rendered_slots: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let is_active = focused && active_index == Some(index);
                let tool_id = item.id.to_string();
                let enabled = item.enabled;
                components::render_tool_strip_item(
                    index,
                    item,
                    is_active,
                    focused && is_active,
                    scale,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if enabled {
                        this.home_state.region = HomeRegion::QuickTools;
                        this.home_state.active_tool_id = Some(tool_id.clone());
                    }
                    this.open_home_tool(&tool_id, window, cx);
                }))
                .into_any_element()
            })
            .collect();

        let header = div()
            .h(px(metrics::QUICK_TOOL_HEADER_HEIGHT * scale))
            .w_full()
            .px(px(metrics::ROW_PADDING_X + metrics::LIST_PADDING_X))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_SM))
                    .child(
                        div()
                            .text_size(px(metrics::LABEL_SIZE * scale))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::secondary())
                            .child(l10n::quick_tools_title(self.locale)),
                    )
                    .child(components::keycap_scaled(
                        if focused { "← →" } else { "Tab" },
                        scale,
                    )),
            )
            .child(
                div()
                    .id("home-edit-pins")
                    .test_support()
                    .role(gpui_kit::Role::Button)
                    .aria_label(l10n::edit_quick_tools(self.locale))
                    .tab_index(0)
                    .px(px(metrics::SPACE_XS))
                    .py(px(metrics::ROW_INSET_Y_REGULAR))
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .border(px(metrics::FOCUS_BORDER_WIDTH))
                    .border_color(theme::transparent())
                    .focus_visible(|style| style.border_color(theme::focus_ring()))
                    .text_size(px(metrics::LABEL_SIZE * scale))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::accent())
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::hover()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let origin = this
                            .home_state
                            .active_tool_id
                            .clone()
                            .unwrap_or_else(|| "files".to_owned());
                        this.dispatch_tool_intent(
                            ToolIntent::OpenEditPins {
                                origin_tool: origin,
                            },
                            window,
                            cx,
                        );
                    }))
                    .child(l10n::edit_short(self.locale)),
            );

        div()
            .id("home-quick-tools")
            .test_support()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .child(header)
            .child(components::render_tool_strip_grid(
                components::ToolStripProps {
                    items: &items,
                    active_index: focused.then_some(active_index).flatten(),
                    keyboard_focused: focused,
                    scale,
                },
                rendered_slots,
            ))
            .into_any_element()
    }

    pub(super) fn render_home_footer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.reading_scale();
        let quick_focused = self.quick_tool_region_active();
        if quick_focused {
            let active_id = self
                .home_state
                .active_tool_id
                .clone()
                .unwrap_or_else(|| ALL_TOOLS_SLOT_ID.to_owned());
            let is_pinned = active_id != ALL_TOOLS_SLOT_ID;
            let left = if is_pinned {
                div()
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_XS))
                    .text_size(px(metrics::LABEL_SIZE * scale))
                    .text_color(theme::secondary())
                    .child(l10n::move_left(self.locale))
                    .child(components::keycap_scaled("Shift", scale))
                    .child(components::keycap_scaled("← →", scale))
                    .into_any_element()
            } else {
                div().into_any_element()
            };
            let edit_desc = components::ActionDescriptor::new(
                "home-footer-edit",
                l10n::edit_short(self.locale),
            )
            .shortcut("F2");
            let open_desc =
                components::ActionDescriptor::new("home-footer-open", l10n::open(self.locale))
                    .shortcut("↵");
            let opts_desc = components::ActionDescriptor::new(
                "home-footer-actions",
                l10n::actions(self.locale),
            )
            .shortcut(crate::platform::primary_shortcut_label("K"));
            let open_id = active_id.clone();
            let edit_id = active_id.clone();
            let right = div()
                .flex()
                .items_center()
                .gap(px(metrics::SPACE_XS))
                .child(
                    components::footer_action_button(&edit_desc, false, false, scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.dispatch_tool_intent(
                                ToolIntent::OpenEditPins {
                                    origin_tool: edit_id.clone(),
                                },
                                window,
                                cx,
                            );
                        }),
                    ),
                )
                .child(components::footer_divider())
                .child(
                    components::footer_action_button(&open_desc, true, false, scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.open_home_tool(&open_id, window, cx);
                        }),
                    ),
                )
                .child(
                    components::footer_action_button(&opts_desc, false, false, scale).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.dispatch_tool_intent(ToolIntent::OpenAllTools, window, cx);
                        }),
                    ),
                );
            return components::footer_bar("home-footer", left, right).into_any_element();
        }

        let more_desc = components::ActionDescriptor::new(
            "home-footer-more",
            format!("••• {}", l10n::more_label(self.locale)),
        );
        let left = components::footer_action_button(&more_desc, false, false, scale).on_click(
            cx.listener(|this, _, window, cx| {
                if this.input_mode == InputMode::Search && this.model.query.trim().is_empty() {
                    this.dispatch_tool_intent(ToolIntent::ToggleCompact, window, cx);
                } else {
                    this.toggle_root_navigation(cx);
                }
            }),
        );
        let selected_row = self.model.selected_row();
        let can_open = selected_row.as_ref().is_some_and(|row| row.enabled);
        let primary_label = if self.input_mode == InputMode::Environment {
            l10n::run(self.locale)
        } else {
            l10n::open(self.locale)
        };
        let open_desc = components::ActionDescriptor::new("home-footer-primary", primary_label)
            .shortcut("↵")
            .enabled(can_open);
        let actions_desc =
            components::ActionDescriptor::new("home-footer-actions", l10n::actions(self.locale))
                .shortcut(crate::platform::primary_shortcut_label("K"))
                .enabled(can_open);
        let right = div()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .child(
                components::footer_action_button(&open_desc, true, false, scale).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.activate_selection(cx);
                    }),
                ),
            )
            .child(components::footer_divider())
            .child(
                components::footer_action_button(&actions_desc, false, false, scale).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.show_object_actions(window, cx);
                    }),
                ),
            );
        components::footer_bar("home-footer", left, right).into_any_element()
    }

    pub(super) fn render_home_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let scale = self.reading_scale();
        match self.home_state.overlay.clone() {
            HomeOverlay::None => None,
            HomeOverlay::EditPins { selected_index, .. } => {
                Some(self.render_edit_pins_overlay(selected_index, scale, cx))
            }
            HomeOverlay::AllTools { selected_index } => {
                Some(self.render_all_tools_overlay(selected_index, scale, cx))
            }
            HomeOverlay::SourceChoice {
                tool_id,
                options,
                selected,
                ..
            } => Some(self.render_source_choice_overlay(tool_id, options, selected, scale, cx)),
        }
    }

    fn render_edit_pins_overlay(
        &mut self,
        selected_index: usize,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const EDIT_PIN_CARD_WIDTH: f32 = 250.0;
        const EDIT_PIN_CARD_HEIGHT: f32 = 38.0;
        let catalog = self.home_tool_catalog();
        let selected_index = selected_index.min(catalog.len().saturating_sub(1));
        let pinned = self.home_state.current.tool_ids.clone();
        let body = div()
            .p(px(metrics::SPACE_LG))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_MD))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(metrics::MODAL_TITLE_SIZE * scale))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                            .child(l10n::edit_quick_tools(self.locale)),
                    )
                    .child(
                        div()
                            .text_size(px(metrics::LABEL_SIZE * scale))
                            .text_color(theme::secondary())
                            .child(l10n::pinned_tools_count(self.locale, pinned.len() as i64)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(metrics::EDIT_SPLIT_GAP))
                    .children(catalog.into_iter().enumerate().map(|(idx, tool)| {
                        let slot_num = pinned.iter().position(|id| id == &tool.id);
                        let is_pinned = slot_num.is_some();
                        let is_selected = idx == selected_index;
                        let tool_id = tool.id.clone();
                        div()
                            .id(SharedString::from(format!("edit-pin-{}", tool.id)))
                            .test_support()
                            .aria_selected(is_selected)
                            .w(px(EDIT_PIN_CARD_WIDTH))
                            .h(px(EDIT_PIN_CARD_HEIGHT))
                            .px(px(metrics::SPACE_SM))
                            .flex()
                            .items_center()
                            .gap(px(metrics::SPACE_SM))
                            .rounded(px(metrics::CONTROL_RADIUS))
                            .border(px(if is_selected {
                                metrics::FOCUS_BORDER_WIDTH
                            } else {
                                metrics::CONTROL_BORDER_WIDTH
                            }))
                            .border_color(if is_selected {
                                theme::focus_ring()
                            } else if is_pinned {
                                theme::accent()
                            } else {
                                theme::control_border()
                            })
                            .bg(if is_selected {
                                theme::selection_fill()
                            } else if is_pinned {
                                theme::interactive_hover()
                            } else {
                                theme::transparent()
                            })
                            .when(!tool.available, |el| el.opacity(metrics::DISABLED_OPACITY))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.dispatch_tool_intent(
                                    ToolIntent::TogglePin(tool_id.clone()),
                                    window,
                                    cx,
                                );
                            }))
                            .child(components::tool_icon(
                                tool.icon,
                                metrics::ICON_SIZE,
                                if is_selected {
                                    theme::selection_ink()
                                } else {
                                    theme::accent()
                                },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(metrics::BODY_SIZE * scale))
                                    .text_color(if is_selected {
                                        theme::selection_ink()
                                    } else {
                                        theme::primary()
                                    })
                                    .child(tool.title),
                            )
                            .when_some(slot_num, |el, idx| {
                                el.child(
                                    div()
                                        .text_size(px(metrics::CAPTION_SIZE * scale))
                                        .text_color(if is_selected {
                                            theme::selection_ink()
                                        } else {
                                            theme::accent()
                                        })
                                        .child(format!("{}", idx + 1)),
                                )
                            })
                    })),
            );
        let actions = div()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .flex()
            .items_center()
            .justify_between()
            .child(
                Button::new("home-edit-reset")
                    .ghost()
                    .label(l10n::reset_default(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch_tool_intent(ToolIntent::ResetDefaultPins, window, cx);
                    })),
            )
            .child(
                Button::new("home-edit-done")
                    .primary()
                    .label(l10n::done_label(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_home_overlay(window, cx);
                    })),
            );
        components::modal_frame("home-edit-pins-modal", 560.0, body, actions).into_any_element()
    }

    fn render_all_tools_overlay(
        &mut self,
        selected_index: usize,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const ALL_TOOLS_CARD_WIDTH: f32 = 164.0;
        const ALL_TOOLS_CARD_HEIGHT: f32 = 40.0;
        let catalog = self.home_tool_catalog();
        let selected_index = selected_index.min(catalog.len().saturating_sub(1));
        let body = div()
            .p(px(metrics::SPACE_LG))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_MD))
            .child(
                div()
                    .text_size(px(metrics::MODAL_TITLE_SIZE * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::primary())
                    .child(l10n::all_tools_title(self.locale)),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(metrics::SPACE_SM))
                    .children(catalog.into_iter().enumerate().map(|(idx, tool)| {
                        let tool_id = tool.id.clone();
                        let is_selected = idx == selected_index;
                        let icon_color = if !tool.available {
                            theme::muted()
                        } else if is_selected {
                            theme::selection_ink()
                        } else {
                            theme::accent()
                        };
                        let label_color = if !tool.available {
                            theme::muted()
                        } else if is_selected {
                            theme::selection_ink()
                        } else {
                            theme::primary()
                        };
                        div()
                            .id(SharedString::from(format!("all-tools-{}", tool.id)))
                            .test_support()
                            .aria_selected(is_selected)
                            .w(px(ALL_TOOLS_CARD_WIDTH))
                            .h(px(ALL_TOOLS_CARD_HEIGHT))
                            .px(px(metrics::SPACE_SM))
                            .flex()
                            .items_center()
                            .gap(px(metrics::SPACE_SM))
                            .rounded(px(metrics::CONTROL_RADIUS))
                            .border(px(metrics::FOCUS_BORDER_WIDTH))
                            .border_color(if is_selected {
                                theme::selection_ink()
                            } else {
                                theme::transparent()
                            })
                            .bg(if is_selected && tool.available {
                                theme::selection_fill()
                            } else if is_selected {
                                theme::interactive_hover()
                            } else {
                                theme::transparent()
                            })
                            .when(tool.available, |el| {
                                el.cursor_pointer()
                                    .when(!is_selected, |el| el.hover(|s| s.bg(theme::hover())))
                            })
                            .when(!tool.available, |el| {
                                el.opacity(metrics::DISABLED_OPACITY).cursor_not_allowed()
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.dispatch_tool_intent(
                                    ToolIntent::NavigateHost(tool_id.clone()),
                                    window,
                                    cx,
                                );
                            }))
                            .child(components::tool_icon(
                                tool.icon,
                                metrics::ICON_SIZE,
                                icon_color,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(metrics::BODY_SIZE * scale))
                                    .text_color(label_color)
                                    .child(tool.title),
                            )
                    })),
            );
        let actions = div()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .flex()
            .justify_end()
            .child(
                Button::new("home-all-tools-close")
                    .ghost()
                    .label(l10n::close(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_home_overlay(window, cx);
                    })),
            );
        components::modal_frame("home-all-tools-modal", 560.0, body, actions).into_any_element()
    }

    fn render_source_choice_overlay(
        &mut self,
        tool_id: String,
        options: Vec<crate::launcher::home_tools::ToolSourceChoice>,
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
                                        theme::selection_ink()
                                    } else {
                                        theme::secondary()
                                    })
                                    .child(detail),
                            )
                        },
                    )
            }));
        let actions = div()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .flex()
            .justify_end()
            .child(
                Button::new("home-source-choice-cancel")
                    .ghost()
                    .label(l10n::cancel(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_home_overlay(window, cx);
                    })),
            );
        components::modal_frame("home-source-choice-modal", 420.0, body, actions).into_any_element()
    }

    pub(super) fn close_home_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let HomeOverlay::EditPins { origin_tool, .. } = &self.home_state.overlay {
            if self.home_state.current.tool_ids.contains(origin_tool) {
                self.home_state.active_tool_id = Some(origin_tool.clone());
            }
        }
        self.home_state.overlay = HomeOverlay::None;
        if self.home_state.region != HomeRegion::QuickTools {
            self.focus_launcher_input(window, cx);
        }
        self.resize_current_window(cx);
        cx.notify();
    }
}
