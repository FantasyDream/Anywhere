//! Keyboard routing, focus traversal, and modal input.
use super::*;

impl LauncherView {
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
        &self,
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
        let input = input::KeyInput {
            key: event.keystroke.key.as_str(),
            modifiers,
            shortcut: normalized_shortcut(
                event.keystroke.key.as_str(),
                modifiers.command,
                modifiers.control,
                modifiers.alt,
                modifiers.shift,
            ),
            repeated,
        };
        self.handle_clipboard_overlay_keys(&input, window, cx);
        window.prevent_default();
        cx.stop_propagation();
        true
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
        if self.web_surface.interaction.is_some() {
            self.intercept_web_interaction_keystroke(event, modifiers, repeated, window, cx);
            return;
        }
        if self.settings_modal_active() {
            self.intercept_settings_modal_keystroke(event, modifiers, repeated, window, cx);
            return;
        }
        if self.intercept_clipboard_delete_keystroke(event, modifiers, repeated, window, cx) {
            return;
        }
        if self.shortcuts.recording.is_some() {
            self.handle_key_with_repeat(
                event.keystroke.key.as_str(),
                modifiers,
                repeated,
                window,
                cx,
            );
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        // Dropdown menus own navigation, confirmation and dismissal while focused.
        if event
            .context_stack
            .iter()
            .any(|context| context.contains("PopupMenu"))
        {
            return;
        }
        if self.move_focus_between_editor_and_controls(&event.keystroke.key, modifiers, window, cx)
        {
            window.prevent_default();
            cx.stop_propagation();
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
            self.handle_key_with_repeat(
                event.keystroke.key.as_str(),
                modifiers,
                repeated,
                window,
                cx,
            );
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if matches!(
            event.input_preference,
            gpui_kit::InputPreference::CharacterInput
        ) {
            return;
        }
        let input = input::KeyInput {
            key: event.keystroke.key.as_str(),
            modifiers,
            shortcut: normalized_shortcut(
                event.keystroke.key.as_str(),
                modifiers.command,
                modifiers.control,
                modifiers.alt,
                modifiers.shift,
            ),
            repeated,
        };
        if self.filter_repeated_key(&input) == input::KeyFlow::Handled
            || self.handle_overlay_keys(&input, window, cx) == input::KeyFlow::Handled
            || self.handle_user_shortcut_key(&input, cx) == input::KeyFlow::Handled
        {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.screen == Screen::Settings
            && !self.preview.open
            && event.keystroke.key.eq_ignore_ascii_case("escape")
        {
            self.handle_key_with_repeat(
                event.keystroke.key.as_str(),
                modifiers,
                repeated,
                window,
                cx,
            );
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.screen == Screen::Settings
            && is_scope_tab_shortcut(event.keystroke.key.as_str(), modifiers)
        {
            let backwards = event.keystroke.modifiers.shift;
            cx.defer_in(window, move |_, window, cx| {
                if backwards {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            });
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if is_tool_page_tab_shortcut(self.screen, event.keystroke.key.as_str(), modifiers) {
            if self.screen == Screen::BrowserWorkbench {
                self.cycle_browser_mode(event.keystroke.modifiers.shift, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.handle_preview_key_overlay(&input, window, cx) == input::KeyFlow::Handled
            || (input.modifiers.primary_only()
                && input.key.eq_ignore_ascii_case("y")
                && !self.root_navigation_open
                && self.toggle_preview_shortcut(window, cx))
        {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.handle_preview_keystroke(
            event.keystroke.key.as_str(),
            modifiers.modified,
            matches!(
                event.input_preference,
                gpui_kit::InputPreference::CharacterInput
            ),
            repeated,
            window,
            cx,
        ) {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if matches!(input.key, "enter" | "return")
            && modifiers.shift
            && !modifiers.command
            && !modifiers.control
            && !modifiers.alt
            && self.active_editor_focused(window, cx)
            && self.search_files_from_launcher(window, cx)
        {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if matches!(
            event.input_preference,
            gpui_kit::InputPreference::CharacterInput
        ) || !is_scope_tab_shortcut(event.keystroke.key.as_str(), modifiers)
            || !self.active_editor_focused(window, cx)
            || !((self.screen == Screen::FileSearch && !self.model.object_actions_active)
                || (self.screen == Screen::Launcher
                    && self.has_scope_bar()
                    && !self.model.object_actions_active
                    && self.model.menu_path().is_none()))
        {
            return;
        }
        self.handle_key_with_repeat(
            event.keystroke.key.as_str(),
            modifiers,
            repeated,
            window,
            cx,
        );
        window.prevent_default();
        cx.stop_propagation();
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
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if !modifiers.modified && event.keystroke.key.eq_ignore_ascii_case("escape") {
            self.handle_settings_modal_escape(window, cx);
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.settings_editor.action_picker_open {
            if self.shortcuts.recording.is_some() {
                self.handle_key_with_repeat(
                    event.keystroke.key.as_str(),
                    modifiers,
                    repeated,
                    window,
                    cx,
                );
                window.prevent_default();
                cx.stop_propagation();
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
