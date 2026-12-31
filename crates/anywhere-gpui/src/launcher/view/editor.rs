//! Search editor selection, focus, and placeholders.
use super::*;

impl LauncherView {
    pub(super) fn refresh_editor_placeholders(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        self.input_placeholder = self.desired_search_placeholder();
        let search_placeholder = self.input_placeholder.clone();
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| {
                input.set_placeholder(search_placeholder, window, cx)
            });
        }
        if let Some(content) = &self.content_input {
            content.update(cx, |input, cx| {
                input.set_placeholder(l10n::edit_captured_content(locale), window, cx)
            });
        }
        let clipboard_placeholder = if self.kind == ViewKind::ClipboardShelf {
            l10n::search_clipboard(locale)
        } else {
            l10n::search_history(locale)
        };
        self.clipboard
            .set_placeholder(clipboard_placeholder, window, cx);
        self.app_history
            .set_placeholder(l10n::app_history_search(locale), window, cx);
        self.web_list
            .set_placeholder(l10n::web_list_search_placeholder(locale), window, cx);
        self.browser
            .set_placeholder(self.browser_search_placeholder(), window, cx);
        self.tasks
            .set_placeholder(l10n::find_atask(locale), window, cx);
        if let Some(controls) = &self.settings_editor.controls {
            controls.history_filter_input.update(cx, |input, cx| {
                input.set_placeholder(l10n::app_history_filter_sources(locale), window, cx)
            });
        }
        if let Some(controls) = &self.shortcuts.controls {
            controls.action_input.update(cx, |input, cx| {
                input.set_placeholder(l10n::find_an_action(locale), window, cx)
            });
            controls.context_name_input.update(cx, |input, cx| {
                input.set_placeholder(l10n::e_gopen_terminal(locale), window, cx)
            });
        }
        self.text_pad.refresh_placeholders(locale, window, cx);
        self.refresh_plugin_workspace_placeholders(window, cx);
    }

    pub(super) fn search_input(&self) -> &Entity<InputState> {
        self.input
            .as_ref()
            .expect("launcher search editor requires the main window")
    }

    pub(super) fn search_input_is_composing(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.input.as_ref().is_some_and(|input| {
            input.update(cx, |input, cx| {
                gpui_kit::EntityInputHandler::marked_text_range(input, window, cx).is_some()
            })
        })
    }

    fn entity_is_composing<E>(
        entity: &Entity<E>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool
    where
        E: gpui_kit::EntityInputHandler + gpui_kit::Focusable + 'static,
    {
        if !entity.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        let entity = entity.clone();
        entity.update(cx, |input, cx| {
            gpui_kit::EntityInputHandler::marked_text_range(input, window, cx).is_some()
        })
    }

    /// True when whichever text editor currently holds focus has active IME marked text.
    pub(super) fn focused_editor_is_composing(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(panel) = self.object_panel.as_ref() {
            if Self::entity_is_composing(&panel.input, window, cx) {
                return true;
            }
        }
        if let Some(input) = self.input.as_ref() {
            if Self::entity_is_composing(input, window, cx) {
                return true;
            }
        }
        if let Some(content) = self.content_input.as_ref() {
            if Self::entity_is_composing(content, window, cx) {
                return true;
            }
        }
        if let Some(controls) = self.plugin_workspace_controls() {
            if controls.source.read(cx).focus_handle(cx).is_focused(window)
                || controls
                    .formula
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
            {
                return self.plugin_workspace_is_composing(window, cx);
            }
        }
        for input in [
            self.clipboard.editor(),
            self.app_history.editor(),
            self.browser.editor(),
            self.web_list.editor(),
            self.tasks.editor(),
        ]
        .into_iter()
        .flatten()
        {
            if Self::entity_is_composing(input, window, cx) {
                return true;
            }
        }
        if let Some(editor) = self.text_pad.editor() {
            if Self::entity_is_composing(editor, window, cx) {
                return true;
            }
        }
        if let Some(controls) = self.settings_editor.controls.as_ref() {
            for input in [
                &controls.history_path_input,
                &controls.history_filter_input,
                &controls.quick_add_inputs[0],
                &controls.quick_add_inputs[1],
                &controls.quick_add_inputs[2],
            ] {
                if Self::entity_is_composing(input, window, cx) {
                    return true;
                }
            }
            for textarea in [
                &controls.excluded_apps_input,
                &controls.file_roots_input,
                &controls.file_exclusions_input,
            ] {
                if Self::entity_is_composing(textarea, window, cx) {
                    return true;
                }
            }
        }
        if let Some(controls) = self.shortcuts.controls.as_ref() {
            for input in [
                &controls.action_input,
                &controls.context_name_input,
                &controls.current_input,
                &controls.universal_input,
            ] {
                if Self::entity_is_composing(input, window, cx) {
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn content_input(&self) -> &Entity<TextareaState> {
        self.content_input
            .as_ref()
            .expect("captured content editor requires the main window")
    }

    pub(super) fn focus_launcher_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.record_focus_transition();
        if self.input_mode == InputMode::Content {
            self.content_input()
                .update(cx, |input, cx| input.focus(window, cx));
        } else if let Some(input) = &self.input {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    pub fn refocus_active_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_active_editor(window, cx);
        tracing::debug!(
            focused = self.active_editor_focused(window, cx),
            "launcher_active_editor_refocused"
        );
    }
}

impl LauncherView {
    pub(super) fn any_editor_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.object_panel
            .as_ref()
            .is_some_and(|panel| panel.input.read(cx).focus_handle(cx).is_focused(window))
            || self
                .input
                .as_ref()
                .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
            || self
                .content_input
                .as_ref()
                .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
            || self.clipboard.has_focus(window, cx)
            || self.app_history.has_focus(window, cx)
            || self.browser.has_focus(window, cx)
            || self.web_list.has_focus(window, cx)
            || self.tasks.has_focus(window, cx)
            || self.text_pad.has_focus(window, cx)
            || self.plugin_workspace_controls().is_some_and(|controls| {
                controls.source.read(cx).focus_handle(cx).is_focused(window)
                    || controls.output.read(cx).focus_handle(cx).is_focused(window)
                    || controls
                        .formula
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
            })
    }

    pub(super) fn active_editor_input(&self) -> Option<&Entity<InputState>> {
        if let Some(panel) = self
            .object_panel
            .as_ref()
            .filter(|_| self.model.object_actions_active)
        {
            return Some(&panel.input);
        }
        match self.screen {
            Screen::FileSearch | Screen::Launcher => self.input.as_ref(),
            Screen::Clipboard | Screen::ClipboardShelf => self.clipboard.editor(),
            Screen::ApplicationHistory => self.app_history.editor(),
            Screen::BrowserWorkbench => self.browser.editor(),
            Screen::WebList => self.web_list.editor(),
            Screen::PluginWorkspace => self
                .plugin_workspace_controls()
                .map(|controls| &controls.formula),
            _ => None,
        }
    }

    pub(super) fn has_page_editor(&self) -> bool {
        self.active_editor_input().is_some()
            || (self.screen == Screen::Tasks && self.tasks.editor().is_some())
    }

    pub(super) fn focus_page_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.record_focus_transition();
        if self.screen == Screen::PluginWorkspace {
            // Focus follows the workspace's current pane, including read-only
            // result selection, instead of always targeting the search editor.
            let pane = self.plugin_workspace.model.pane;
            if let Some(controls) = self.plugin_workspace_controls() {
                match pane {
                    PluginWorkspacePane::Formula => {
                        controls
                            .formula
                            .update(cx, |input, cx| input.focus(window, cx));
                    }
                    PluginWorkspacePane::Input | PluginWorkspacePane::Output => {
                        controls
                            .source
                            .update(cx, |input, cx| input.focus(window, cx));
                    }
                }
            }
        } else if self.screen == Screen::Tasks {
            self.tasks.focus_input(window, cx);
        } else {
            self.focus_active_editor(window, cx);
        }
    }

    pub(super) fn focus_active_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.record_focus_transition();
        if self.screen == Screen::Launcher {
            self.focus_launcher_input(window, cx);
            return;
        }
        if self.screen == Screen::PluginWorkspace {
            self.focus_plugin_workspace_default_pane(window, cx);
            return;
        }
        if self.screen == Screen::TextPad {
            self.text_pad.focus_editor(window, cx);
            return;
        }
        if let Some(input) = self.active_editor_input().cloned() {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
    }
}
