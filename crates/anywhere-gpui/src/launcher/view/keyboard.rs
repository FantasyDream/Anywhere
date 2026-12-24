//! Keyboard routing, focus traversal, and modal input.
use super::*;

fn build_key_input<'a>(
    event: &'a gpui_kit::KeystrokeEvent,
    modifiers: KeyModifiers,
    repeated: bool,
) -> input::KeyInput<'a> {
    let key = event.keystroke.key.as_str();
    input::KeyInput {
        key,
        modifiers,
        shortcut: normalized_shortcut(
            key,
            modifiers.command,
            modifiers.control,
            modifiers.alt,
            modifiers.shift,
        ),
        repeated,
    }
}

fn consume_keystroke(window: &mut Window, cx: &mut Context<LauncherView>) {
    window.prevent_default();
    cx.stop_propagation();
}

impl LauncherView {
    fn dispatch_key_and_consume(
        &mut self,
        event: &gpui_kit::KeystrokeEvent,
        modifiers: KeyModifiers,
        repeated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_key_with_repeat(
            event.keystroke.key.as_str(),
            modifiers,
            repeated,
            window,
            cx,
        );
        consume_keystroke(window, cx);
    }
    pub(super) fn build_key_interceptor(cx: &mut Context<Self>) -> Subscription {
        let this = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            let modifiers = KeyModifiers {
                command: event.keystroke.modifiers.platform,
                control: event.keystroke.modifiers.control,
                shift: event.keystroke.modifiers.shift,
                alt: event.keystroke.modifiers.alt,
                modified: event.keystroke.modifiers.modified(),
            };
            let repeated = crate::platform::current_key_event_is_repeat();
            if modifiers.command {
                tracing::debug!(
                    key = %event.keystroke.key,
                    control = modifiers.control,
                    shift = modifiers.shift,
                    alt = modifiers.alt,
                    "launcher_command_key_observed"
                );
            }
            let _ = this.update(cx, |this, cx| {
                this.intercept_window_keystroke(event, modifiers, repeated, window, cx);
            });
        })
    }

    pub(super) fn settings_show_sidebar(&self, window: &Window) -> bool {
        let scale = self.reading_scale().min(1.25);
        window.viewport_size().width
            >= px(metrics::SETTINGS_SIDEBAR_WIDTH * scale
                + metrics::SETTINGS_FORM_MIN_WIDTH
                + 2. * metrics::SPACE_XL)
    }

    pub(super) fn move_focus_between_editor_and_controls(
        &mut self,
        key: &str,
        modifiers: KeyModifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !key.eq_ignore_ascii_case("f6")
            || modifiers.command
            || modifiers.alt
            || modifiers.control
            || self.page_actions_visible()
            || self.settings_modal_active()
        {
            return false;
        }
        if self.screen == Screen::Settings {
            if self
                .settings_editor
                .controls()
                .sidebar_focus
                .is_focused(window)
                || !self.settings_show_sidebar(window)
            {
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            } else {
                self.settings_editor
                    .controls()
                    .sidebar_focus
                    .focus(window, cx);
            }
            return true;
        }
        if self.screen == Screen::TextPad {
            if self.text_pad.model.drafts.len() >= 2 {
                if self.text_pad.has_tabs_focus(window) {
                    self.text_pad.focus_editor(window, cx);
                } else {
                    self.text_pad.focus_tabs(window, cx);
                }
                cx.notify();
            } else {
                self.text_pad.focus_editor(window, cx);
            }
            return true;
        }
        if matches!(
            self.screen,
            Screen::Launcher
                | Screen::FileSearch
                | Screen::Clipboard
                | Screen::ClipboardShelf
                | Screen::ApplicationHistory
                | Screen::WebList
                | Screen::BrowserWorkbench
                | Screen::Tasks
                | Screen::PluginWorkspace
                | Screen::TextPad
        ) {
            if window.focused(cx).is_none() {
                self.focus_page_editor(window, cx);
                return true;
            }
            let before = window.focused(cx);
            if modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            if window.focused(cx) == before && !self.active_editor_focused(window, cx) {
                self.focus_page_editor(window, cx);
            }
            return true;
        }
        false
    }

    pub(super) fn intercept_clipboard_delete_keystroke(
        &mut self,
        event: &gpui_kit::KeystrokeEvent,
        modifiers: KeyModifiers,
        repeated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf)
            || self.clipboard.model.delete_pending.is_none()
        {
            return false;
        }
        let input = build_key_input(event, modifiers, repeated);
        self.handle_clipboard_overlay_keys(&input, window, cx);
        consume_keystroke(window, cx);
        true
    }

    fn apply_routed_key_decision(
        &mut self,
        decision: key_router::KeyDecision,
        key: &str,
        modifiers: KeyModifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match decision {
            key_router::KeyDecision::PassToEditor | key_router::KeyDecision::PassToWidget => true,
            key_router::KeyDecision::ConsumeRepeat => {
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::SwitchLauncherRootMode) => {
                self.switch_launcher_root_mode(window, cx);
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::SearchFiles) => {
                if self.search_files_from_launcher(window, cx) {
                    consume_keystroke(window, cx);
                    return true;
                }
                false
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::OpenEditPins) => {
                let origin_tool = self
                    .home_state
                    .active_tool_id
                    .clone()
                    .unwrap_or_else(|| "files".to_owned());
                self.dispatch_tool_intent(
                    crate::launcher::home_tools::ToolIntent::OpenEditPins { origin_tool },
                    window,
                    cx,
                );
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::OpenAllTools) => {
                self.dispatch_tool_intent(
                    crate::launcher::home_tools::ToolIntent::OpenAllTools,
                    window,
                    cx,
                );
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::ToggleQuickToolsFocus) => {
                if self.quick_tool_region_active() {
                    self.leave_quick_tools_to_editor(window, cx);
                } else {
                    let index = self.active_quick_tool_index().unwrap_or(0);
                    self.focus_quick_tool_slot(index, cx);
                    self.surface_focus_handle.focus(window, cx);
                }
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::MoveQuickTool(delta)) => {
                self.move_quick_tool_slot(delta, cx);
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::ReorderQuickTool(delta)) => {
                self.reorder_active_quick_tool(delta, cx);
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::OpenActiveQuickTool) => {
                self.activate_active_quick_tool(window, cx);
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::ReturnQuickToolsToEditor) => {
                self.leave_quick_tools_to_editor(window, cx);
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(
                key_router::KeyIntent::ReturnQuickToolsToEditorForTyping,
            ) => {
                self.leave_quick_tools_to_editor(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::FocusScopeBar) => {
                self.focus_scope_bar(cx);
                self.surface_focus_handle.focus(window, cx);
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::CycleScopeBar(delta)) => {
                self.cycle_scope_bar_step(delta, cx);
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::ReturnScopeBarToEditor) => {
                self.leave_scope_bar_to_editor(window, cx);
                consume_keystroke(window, cx);
                true
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::FocusPaneCycle(_)) => {
                if self.move_focus_between_editor_and_controls(key, modifiers, window, cx) {
                    consume_keystroke(window, cx);
                    return true;
                }
                false
            }
            key_router::KeyDecision::Handle(key_router::KeyIntent::DelegateToScreen) => false,
        }
    }

    pub(super) fn intercept_window_keystroke(
        &mut self,
        event: &gpui_kit::KeystrokeEvent,
        modifiers: KeyModifiers,
        repeated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.window_handle != window.window_handle() {
            return;
        }
        self.suppress_composing_keydown.set(false);
        if self.web_surface.interaction.is_some() {
            self.intercept_web_interaction_keystroke(event, modifiers, repeated, window, cx);
            return;
        }
        if self.settings_modal_active() {
            if self.focused_editor_is_composing(window, cx) {
                self.suppress_composing_keydown.set(true);
                return;
            }
            self.intercept_settings_modal_keystroke(event, modifiers, repeated, window, cx);
            return;
        }
        if self.intercept_clipboard_delete_keystroke(event, modifiers, repeated, window, cx) {
            return;
        }
        if self.shortcuts.recording.is_some() {
            self.dispatch_key_and_consume(event, modifiers, repeated, window, cx);
            return;
        }
        if self.focused_editor_is_composing(window, cx) {
            self.suppress_composing_keydown.set(true);
            return;
        }
        let popup_menu_open = event
            .context_stack
            .iter()
            .any(|context| context.contains("PopupMenu"));
        let active_pinned = self
            .home_state
            .active_tool_id
            .as_deref()
            .is_some_and(|id| id != crate::launcher::home_tools::ALL_TOOLS_SLOT_ID);
        let is_control_or_nav = matches!(
            event.keystroke.key.as_str(),
            "enter"
                | "return"
                | "escape"
                | "tab"
                | "backspace"
                | "delete"
                | "up"
                | "down"
                | "left"
                | "right"
        );
        let character_input = !is_control_or_nav
            && matches!(
                event.input_preference,
                gpui_kit::InputPreference::CharacterInput
            );
        let printable_typing = character_input
            || (!is_control_or_nav
                && !modifiers.command
                && !modifiers.control
                && !modifiers.alt
                && (event.keystroke.key_char.is_some()
                    || event.keystroke.key.chars().count() == 1));
        let decision = key_router::route_key(
            key_router::KeyRoutingContext {
                screen: self.screen,
                input_mode: self.input_mode,
                home_tools_visible: self.home_tools_visible(),
                home_region: self.home_state.region,
                home_overlay: (&self.home_state.overlay).into(),
                root_navigation_open: self.root_navigation_open,
                object_actions_active: self.model.object_actions_active,
                preview_open: self.preview.open,
                settings_modal_active: false,
                recording_shortcut: false,
                popup_menu_open,
                editor_focused: self.active_editor_focused(window, cx),
                editor_composing: false,
                has_scope_bar: self.has_scope_bar(),
                has_pinned_tool_active: active_pinned,
                empty_action: self.launcher_empty_action(),
                has_search_files_shortcut: self.can_search_launcher_query_in_files(),
            },
            key_router::RoutedKeyEvent {
                key: event.keystroke.key.as_str(),
                modifiers,
                repeated,
                character_input: printable_typing,
            },
        );
        if self.apply_routed_key_decision(
            decision,
            event.keystroke.key.as_str(),
            modifiers,
            window,
            cx,
        ) {
            return;
        }
        // Dropdown menus own navigation, confirmation and dismissal while focused.
        if popup_menu_open {
            return;
        }
        if self.screen == Screen::PluginWorkspace {
            if self.handle_plugin_workspace_shortcut(
                event.keystroke.key.as_str(),
                modifiers,
                repeated,
                window,
                cx,
            ) {
                consume_keystroke(window, cx);
            }
            return;
        }
        if self.screen == Screen::Launcher
            && !self.model.object_actions_active
            && self.input_mode == InputMode::Content
            && !modifiers.modified
            && matches!(
                event.keystroke.key.as_str(),
                "up" | "down" | "enter" | "return"
            )
            && self.active_editor_focused(window, cx)
        {
            self.dispatch_key_and_consume(event, modifiers, repeated, window, cx);
            return;
        }
        if character_input {
            return;
        }
        let input = build_key_input(event, modifiers, repeated);
        if self.filter_repeated_key(&input) == input::KeyFlow::Handled
            || self.handle_home_overlay_key(&input, window, cx) == input::KeyFlow::Handled
            || self.handle_overlay_keys(&input, window, cx) == input::KeyFlow::Handled
            || self.handle_user_shortcut_key(&input, cx) == input::KeyFlow::Handled
        {
            consume_keystroke(window, cx);
            return;
        }
        if self.screen == Screen::Settings
            && !self.preview.open
            && event.keystroke.key.eq_ignore_ascii_case("escape")
        {
            self.dispatch_key_and_consume(event, modifiers, repeated, window, cx);
            return;
        }
        if matches!(
            self.screen,
            Screen::Settings
                | Screen::FileSearch
                | Screen::Clipboard
                | Screen::ClipboardShelf
                | Screen::ApplicationHistory
                | Screen::BrowserWorkbench
                | Screen::WebList
                | Screen::Tasks
        ) && !self.model.object_actions_active
            && !self.page_actions_visible()
            && !modifiers.command
            && !modifiers.control
            && !modifiers.alt
            && event.keystroke.key.eq_ignore_ascii_case("tab")
        {
            let backwards = event.keystroke.modifiers.shift;
            cx.defer_in(window, move |_, window, cx| {
                if backwards {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            });
            consume_keystroke(window, cx);
            return;
        }
        if self.handle_preview_key_overlay(&input, window, cx) == input::KeyFlow::Handled
            || (input.modifiers.primary_only()
                && input.key.eq_ignore_ascii_case("y")
                && !self.root_navigation_open
                && self.toggle_preview_shortcut(window, cx))
        {
            consume_keystroke(window, cx);
            return;
        }
        if self.handle_preview_keystroke(
            event.keystroke.key.as_str(),
            modifiers.modified,
            character_input,
            repeated,
            window,
            cx,
        ) {
            consume_keystroke(window, cx);
            return;
        }
        if !is_scope_tab_shortcut(event.keystroke.key.as_str(), modifiers)
            || !self.active_editor_focused(window, cx)
            || !(self.screen == Screen::Launcher
                && self.launcher_empty_action() == Some(LauncherEmptyAction::SearchAllScopes))
        {
            return;
        }
        self.dispatch_key_and_consume(event, modifiers, repeated, window, cx);
    }

    pub(super) fn intercept_settings_modal_keystroke(
        &mut self,
        event: &gpui_kit::KeystrokeEvent,
        modifiers: KeyModifiers,
        repeated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_scope_tab_shortcut(event.keystroke.key.as_str(), modifiers) {
            self.cycle_settings_modal_focus(event.keystroke.modifiers.shift, window, cx);
            consume_keystroke(window, cx);
            return;
        }
        if !modifiers.modified && event.keystroke.key.eq_ignore_ascii_case("escape") {
            self.handle_settings_modal_escape(window, cx);
            consume_keystroke(window, cx);
            return;
        }
        if self.settings_editor.action_picker_open {
            if self.shortcuts.recording.is_some() {
                self.dispatch_key_and_consume(event, modifiers, repeated, window, cx);
            }
            return;
        }
        let focused_modal_control = window.focused(cx).is_some_and(|focused| {
            [
                &self.settings_editor.controls().keep_editing_focus,
                &self.settings_editor.controls().discard_focus,
                &self.settings_editor.controls().save_focus,
                &self.settings_editor.controls().confirm_cancel_focus,
                &self.settings_editor.controls().confirm_accept_focus,
            ]
            .into_iter()
            .any(|handle| handle == &focused)
        });
        let activates_focused_control = !modifiers.modified
            && matches!(event.keystroke.key.as_str(), "enter" | "space" | "return")
            && focused_modal_control;
        if !activates_focused_control {
            window.prevent_default();
            cx.stop_propagation();
        }
    }
}
