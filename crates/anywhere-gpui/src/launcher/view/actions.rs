use super::*;

gpui_kit::actions!(
    anywhere,
    [
        OpenSettings,
        TogglePreview,
        ClosePreviewToEditor,
        ToggleObjectActions,
        RefreshPage,
        FocusSearch,
        SaveSettings,
        QuitApp,
        SwitchRootMode,
        CopyAndReturn,
        RestoreLauncher,
        StopSelectedTask,
        DeleteShelfItem,
        SelectNextTaskFromDetail,
        SelectPreviousTaskFromDetail,
    ]
);

#[derive(Default)]
struct LauncherKeyBindingsInstalled;

impl gpui_kit::Global for LauncherKeyBindingsInstalled {}

pub(crate) fn bind_keys(cx: &mut gpui_kit::App) {
    if cx.has_global::<LauncherKeyBindingsInstalled>() {
        return;
    }
    cx.set_global(LauncherKeyBindingsInstalled);

    macro_rules! binding {
        ($key:literal, $action:expr, $context:expr) => {
            crate::platform::primary_key_binding(concat!("secondary-", $key), $action, $context, cx)
        };
    }
    let mut bindings = vec![
        binding!(",", OpenSettings, "Anywhere"),
        binding!("q", QuitApp, "Anywhere"),
        binding!("s", SaveSettings, "Settings"),
        binding!("enter", SwitchRootMode, "Launcher"),
        binding!("enter", CopyAndReturn, "ClipboardShelf"),
        binding!("shift-backspace", DeleteShelfItem, "ClipboardShelf"),
        binding!("l", RestoreLauncher, "Tasks"),
        binding!(".", StopSelectedTask, "Tasks"),
        binding!("alt-down", SelectNextTaskFromDetail, "Tasks"),
        binding!("alt-up", SelectPreviousTaskFromDetail, "Tasks"),
    ];
    for ctx in ["Launcher", "FileSearch", "Clipboard", "ClipboardShelf"] {
        bindings.push(binding!("y", TogglePreview, ctx));
        bindings.push(binding!("l", ClosePreviewToEditor, ctx));
    }
    for ctx in [
        "Launcher",
        "FileSearch",
        "Clipboard",
        "ClipboardShelf",
        "ApplicationHistory",
        "BrowserWorkbench",
        "WebList",
        "Tasks",
        "PluginWorkspace",
    ] {
        bindings.push(binding!("k", ToggleObjectActions, ctx));
    }
    for ctx in [
        "Tasks",
        "Clipboard",
        "ClipboardShelf",
        "ApplicationHistory",
        "BrowserWorkbench",
        "WebList",
        "PluginWorkspace",
    ] {
        bindings.push(binding!("r", RefreshPage, ctx));
        bindings.push(binding!("f", FocusSearch, ctx));
    }
    cx.bind_keys(bindings);
}

impl LauncherView {
    fn run_on_screen(
        &mut self,
        screen: Screen,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        if self.screen == screen {
            action(self, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn on_action_open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::Settings
            || self.kind == ViewKind::ClipboardShelf
            || self.kind == ViewKind::Tasks
            || self.kind == ViewKind::ToolWindow
            || self.preview.open
        {
            cx.propagate();
            return;
        }
        self.open_settings(window, cx);
    }

    pub(super) fn on_action_quit_app(
        &mut self,
        _: &QuitApp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::Settings {
            self.request_settings_exit(SettingsExitIntent::Quit, window, cx);
        } else if self.screen == Screen::TextPad && self.text_pad.has_non_whitespace_draft(cx) {
            let _ = self.request_text_pad_exit(TextPadLeaveIntent::Quit, window, cx);
        } else {
            cx.emit(LauncherEvent::QuitRequested);
        }
    }

    pub(super) fn on_action_toggle_preview(
        &mut self,
        _: &TogglePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.root_navigation_open || !self.toggle_preview_shortcut(window, cx) {
            cx.propagate();
        }
    }

    pub(super) fn on_action_close_preview_to_editor(
        &mut self,
        _: &ClosePreviewToEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.preview.open {
            cx.propagate();
            return;
        }
        self.close_preview(cx);
        self.focus_active_editor(window, cx);
    }

    pub(super) fn on_action_toggle_object_actions(
        &mut self,
        _: &ToggleObjectActions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.root_navigation_open {
            cx.propagate();
            return;
        }
        if self.compact_home() {
            self.expand_home(cx);
            return;
        }
        match self.screen {
            Screen::Tasks => {
                if self.tasks.model.detail.is_some() {
                    self.open_task_actions(window, cx);
                } else {
                    self.open_tool_options(window, cx);
                }
            }
            Screen::Clipboard | Screen::ClipboardShelf => {
                if self.clipboard.model.actions_open {
                    self.close_clipboard_actions(cx);
                } else if let Some(item_id) =
                    self.clipboard.model.selected_item().map(|item| item.id)
                {
                    self.open_clipboard_actions(item_id, cx);
                } else {
                    self.open_empty_clipboard_actions(cx);
                }
            }
            Screen::ApplicationHistory => {
                if self.app_history.model.object_actions_active {
                    self.app_history.model.close_object_actions();
                    cx.notify();
                } else if self.app_history.model.fallback_actions_open {
                    self.app_history.model.fallback_actions_open = false;
                    cx.notify();
                } else if let Some(item) = self.app_history.model.selected_item() {
                    if item.can_open {
                        self.request_app_history_object_actions(cx);
                    } else {
                        self.toggle_fallback_app_history_actions(cx);
                    }
                } else {
                    self.toggle_app_history_page_actions(cx);
                }
            }
            Screen::WebList => self.toggle_web_list_actions(cx),
            Screen::BrowserWorkbench => self.toggle_browser_actions(cx),
            Screen::PluginWorkspace => self.toggle_plugin_workspace_actions(window, cx),
            Screen::Launcher | Screen::FileSearch => {
                if self.model.object_actions_active {
                    self.close_object_panel(window, cx);
                    return;
                }
                self.show_object_actions(window, cx);
                if self.screen == Screen::Launcher
                    && self.model.query.is_empty()
                    && !self.model.object_actions_active
                {
                    self.browse_selected_menu(cx);
                }
            }
            _ => cx.propagate(),
        }
    }

    pub(super) fn on_action_refresh_page(
        &mut self,
        _: &RefreshPage,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.screen {
            Screen::Tasks => self.start_tasks_refresh(cx),
            Screen::Clipboard | Screen::ClipboardShelf => self.request_clipboard_search(cx),
            Screen::ApplicationHistory => self.refresh_app_history_from_page_menu(cx),
            Screen::WebList => self.request_web_list_query(cx),
            Screen::BrowserWorkbench => self.request_browser_query(cx),
            Screen::PluginWorkspace => self.plugin_workspace_reload(cx),
            _ => cx.propagate(),
        }
    }

    pub(super) fn on_action_focus_search(
        &mut self,
        _: &FocusSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.screen {
            Screen::Tasks if !self.tasks.model.rows.is_empty() => {
                self.tasks.focus_and_select_all(window, cx);
            }
            Screen::Clipboard | Screen::ClipboardShelf => {
                self.clipboard.focus_and_select_all(window, cx);
            }
            Screen::ApplicationHistory => self.app_history.focus_and_select_all(window, cx),
            Screen::WebList => self.web_list.focus_and_select_all(window, cx),
            Screen::BrowserWorkbench => self.browser.focus_and_select_all(window, cx),
            Screen::PluginWorkspace => {
                self.focus_plugin_workspace_formula(window, cx);
                self.plugin_workspace.model.pane = PluginWorkspacePane::Formula;
                cx.notify();
            }
            _ => cx.propagate(),
        }
    }

    pub(super) fn on_action_save_settings(
        &mut self,
        _: &SaveSettings,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_on_screen(Screen::Settings, cx, |this, cx| this.save_settings(cx));
    }

    pub(super) fn on_action_switch_root_mode(
        &mut self,
        _: &SwitchRootMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::Launcher {
            self.switch_launcher_root_mode(window, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn on_action_copy_and_return(
        &mut self,
        _: &CopyAndReturn,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_on_screen(Screen::ClipboardShelf, cx, |this, cx| {
            this.copy_selected_clipboard_and_return(cx);
        });
    }

    pub(super) fn on_action_restore_launcher(
        &mut self,
        _: &RestoreLauncher,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_on_screen(Screen::Tasks, cx, |_, cx| {
            cx.emit(LauncherEvent::RestoreLauncher);
        });
    }

    pub(super) fn on_action_stop_selected_task(
        &mut self,
        _: &StopSelectedTask,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_on_screen(Screen::Tasks, cx, |this, cx| {
            this.stop_selected_execution(cx);
        });
    }

    pub(super) fn on_action_delete_shelf_item(
        &mut self,
        _: &DeleteShelfItem,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_on_screen(Screen::ClipboardShelf, cx, |this, cx| {
            if let Some(item_id) = this.clipboard.model.selected_item().map(|item| item.id) {
                this.request_delete_clipboard_item(item_id, cx);
            }
        });
    }

    pub(super) fn on_action_select_next_task_from_detail(
        &mut self,
        _: &SelectNextTaskFromDetail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::Tasks {
            self.handle_tasks_key("down", window, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn on_action_select_previous_task_from_detail(
        &mut self,
        _: &SelectPreviousTaskFromDetail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::Tasks {
            self.handle_tasks_key("up", window, cx);
        } else {
            cx.propagate();
        }
    }
}
