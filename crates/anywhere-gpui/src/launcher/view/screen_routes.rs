use super::*;

impl LauncherView {
    pub(super) fn retire_active_tool_screen(
        &mut self,
        next_screen: Screen,
        cx: &mut Context<Self>,
    ) {
        if next_screen != Screen::Tasks {
            self.cancel_tasks_refresh();
            self.tasks.model.refresh_generation =
                self.tasks.model.refresh_generation.wrapping_add(1);
        }
        match self.screen {
            Screen::WebPackages if next_screen != Screen::WebPackages => {
                self.retire_package_review();
            }
            Screen::ApplicationHistory if next_screen != Screen::ApplicationHistory => {
                self.app_history.model.close_object_actions();
                self.app_history.model.page_actions_open = false;
                self.app_history.model.fallback_actions_open = false;
                self.release_app_history_session();
            }
            Screen::WebList if next_screen != Screen::WebList => {
                self.close_web_list(cx);
            }
            Screen::BrowserWorkbench if next_screen != Screen::BrowserWorkbench => {
                self.close_browser_workbench(cx);
            }
            Screen::PluginWorkspace if next_screen != Screen::PluginWorkspace => {
                self.close_plugin_workspace(cx);
            }
            Screen::TextPad if next_screen != Screen::TextPad => {
                self.text_pad.model.clear();
            }
            _ => {}
        }
    }

    pub(super) fn open_screen(
        &mut self,
        screen: Screen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_activation_prefill();
        tracing::debug!(
            ?screen,
            current_screen = ?self.screen,
            has_live = self.live.is_some(),
            "application_history_open_screen"
        );
        if self.screen == screen {
            return;
        }
        self.cancel_pending_shortcut_execution();
        self.retire_active_tool_screen(screen, cx);
        self.capture_parent_workspace(cx);
        if self.screen == Screen::FileSearch {
            self.reset_file_search_browsing(cx);
        }
        self.screen = screen;
        self.tool_return_origin = None;
        self.clipboard.controls.pending_return_restore = None;
        self.notice = None;
        self.model.hide_object_actions();
        if screen == Screen::ApplicationHistory {
            if self.app_history.model.session_id.is_some() {
                self.release_app_history_session();
            }
            self.app_history.model.begin_open();
            self.app_history.clear_input(window, cx);
            self.start_app_history_session(cx);
        }
        if matches!(screen, Screen::Clipboard | Screen::ClipboardShelf) {
            self.request_clipboard_search(cx);
        }
        if screen == Screen::WebPackages {
            if let Some(live) = self.live.clone() {
                self.poll_web_packages(live.web_packages(), cx);
                self.poll_native_packages(live.native_packages(), cx);
            }
        }
        if screen == Screen::Tasks {
            self.start_tasks_refresh(cx);
        }
        if screen == Screen::FileSearch {
            self.file_search.browsing = false;
            self.model.selected = 0;
            if self.live.is_some() {
                self.model.loading = true;
                self.model.clear_rows_until_snapshot();
            }
            self.focus_launcher_input(window, cx);
            self.request_live_update(cx);
        } else if matches!(screen, Screen::Clipboard | Screen::ClipboardShelf) {
            self.reset_clipboard_browsing(cx);
            self.clipboard.focus_input(window, cx);
        } else if screen == Screen::ApplicationHistory {
            self.app_history.focus_input(window, cx);
        } else if screen == Screen::WebList {
            self.web_list.focus_input(window, cx);
        } else if screen == Screen::BrowserWorkbench {
            self.browser.focus_input(window, cx);
        } else if screen == Screen::PluginWorkspace {
            self.ensure_plugin_workspace_controls(window, cx);
            self.focus_plugin_workspace_default_pane(window, cx);
        } else if screen == Screen::TextPad {
            self.text_pad.focus_editor(window, cx);
        } else if matches!(
            screen,
            Screen::Tasks | Screen::WebPackages | Screen::UnsupportedTool
        ) {
            self.surface_focus_handle.focus(window, cx);
        }
        self.resize_window_for_screen(window, cx);
        cx.notify();
    }

    pub(super) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind == ViewKind::ToolWindow
            || (self.kind == ViewKind::Tasks && self.screen == Screen::Tasks)
            || (self.kind == ViewKind::ClipboardShelf && self.screen == Screen::ClipboardShelf)
        {
            self.prepare_hide(cx);
            window.remove_window();
            return;
        }
        self.cancel_tasks_refresh();
        self.tasks.model.refresh_generation = self.tasks.model.refresh_generation.wrapping_add(1);
        if self.screen == Screen::WebPackages {
            if self.cancel_web_package_review(window, cx) {
                return;
            }
            self.ensure_settings_initialized(window, cx);
            self.screen = Screen::Settings;
            self.notice = None;
            self.resize_window_for_screen(window, cx);
            crate::platform::configure_settings_window_after_update(PRODUCT_NAME);
            self.settings_editor
                .controls()
                .focus_handle
                .focus(window, cx);
            cx.notify();
            return;
        }
        if self.screen == Screen::ApplicationHistory {
            self.app_history.model.close_object_actions();
            self.app_history.model.page_actions_open = false;
            self.app_history.model.fallback_actions_open = false;
            self.release_app_history_session();
        }
        if self.screen == Screen::Launcher {
            if self.model.object_actions_active {
                self.close_object_panel(window, cx);
            } else if self.model.menu_path().is_some() {
                self.model.back_menu();
                self.reveal_result_row(self.model.selected);
                cx.notify();
            } else if !self.model.query.is_empty() {
                self.clear_launcher_query(window, cx);
            } else {
                self.prepare_hide(cx);
                crate::platform::hide_main_window();
            }
            return;
        }
        let from_file_search = self.screen == Screen::FileSearch;
        if from_file_search {
            self.reset_file_search_browsing(cx);
        } else if matches!(self.screen, Screen::Clipboard | Screen::ClipboardShelf) {
            self.reset_clipboard_browsing(cx);
        }
        if self.screen == Screen::WebList {
            self.close_web_list(cx);
        }
        if self.screen == Screen::BrowserWorkbench {
            self.close_browser_workbench(cx);
        }
        if self.screen == Screen::PluginWorkspace {
            self.close_plugin_workspace(cx);
            if let Some(origin) = self.tool_return_origin.take() {
                if matches!(origin.screen, Screen::Clipboard | Screen::ClipboardShelf) {
                    self.restore_clipboard_return_origin(origin, window, cx);
                    return;
                }
            } else if self.kind == ViewKind::ClipboardShelf {
                self.restore_clipboard_return_origin(
                    clipboard::WorkspaceReturnOrigin {
                        screen: Screen::ClipboardShelf,
                        query: self.clipboard.model.query.clone(),
                        kind_filter: self.clipboard.model.kind_filter,
                        item_id: self.clipboard.model.selected_id(),
                        browsing: self.clipboard.model.browsing,
                        scroll_offset_y: 0.0,
                    },
                    window,
                    cx,
                );
                return;
            }
        }
        if self.screen == Screen::TextPad {
            self.text_pad.reset_all_drafts(window, cx);
        }
        self.web_surface.unsupported_tool = None;
        self.screen = Screen::Launcher;
        let selection = if from_file_search {
            self.parent_workspace
                .as_ref()
                .and_then(|workspace| workspace.launcher.selection_id.clone())
        } else {
            None
        };
        self.restore_parent_workspace(window, cx);
        self.restore_home_return_anchor();
        if from_file_search && self.live.is_some() {
            self.model.loading = true;
            self.model.clear_rows_until_snapshot();
            self.request_live_update(cx);
            self.live_state.selection_to_restore = selection;
        }
        self.request_application_icons(cx);
        self.notice = None;
        self.focus_launcher_input(window, cx);
        self.resize_window_for_screen(window, cx);
        cx.notify();
    }

    fn restore_clipboard_return_origin(
        &mut self,
        origin: clipboard::WorkspaceReturnOrigin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screen = origin.screen;
        self.notice = None;
        self.clipboard.model.query = origin.query.clone();
        if self
            .clipboard
            .editor()
            .is_some_and(|input| input.read(cx).value().as_str() != origin.query.as_str())
        {
            self.clipboard.controls.suppress_next_input_change = true;
            self.clipboard.set_input_value(&origin.query, window, cx);
        }
        self.clipboard.model.set_kind_filter(origin.kind_filter);
        self.clipboard
            .model
            .restore_origin_selection(origin.item_id, origin.browsing);
        self.restore_clipboard_scroll_offset(&origin);
        self.clipboard.controls.pending_return_restore = Some(origin);
        self.request_clipboard_search(cx);
        self.clipboard.focus_input(window, cx);
        self.resize_window_for_screen(window, cx);
        cx.notify();
    }

    pub(super) fn finish_native_list(&mut self, screen: Screen, cx: &mut Context<Self>) {
        let revision = match screen {
            Screen::BrowserWorkbench => self.browser.model.revision,
            Screen::WebList => self.web_list.model.revision,
            _ => return,
        };
        self.defer_on_window(cx, move |this, window, cx| {
            if !this.presence.presented || this.screen != screen {
                return;
            }
            let current = match screen {
                Screen::BrowserWorkbench => this.browser.model.revision,
                Screen::WebList => this.web_list.model.revision,
                _ => return,
            };
            if current != revision {
                return;
            }
            this.go_back(window, cx);
            if this.kind != ViewKind::ToolWindow {
                this.prepare_hide(cx);
                crate::platform::hide_main_window();
            }
        });
    }

    pub(super) fn capture_parent_workspace(&mut self, cx: &Context<Self>) {
        if self.kind != ViewKind::Main
            || self.input.is_none()
            || self.screen != Screen::Launcher
            || self.parent_workspace.is_some()
        {
            return;
        }
        self.parent_workspace = Some(ParentWorkspace {
            input_mode: self.input_mode,
            input_value: self.search_input().read(cx).value().to_string(),
            content_value: self.content_input().read(cx).value().to_string(),
            launcher: self.model.workspace(),
        });
    }

    pub(super) fn restore_parent_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.parent_workspace.take() else {
            return;
        };
        let previous_mode = self.input_mode;
        self.input_mode = workspace.input_mode;
        self.root_navigation_mode = workspace.input_mode;
        self.model.restore_workspace(workspace.launcher);
        set_input_value(self.search_input(), workspace.input_value, window, cx);
        set_textarea_value(self.content_input(), workspace.content_value, window, cx);
        if previous_mode != self.input_mode {
            self.sync_search_placeholder(window, cx);
        }
        self.reveal_selected_scope();
        self.reveal_result_row(self.model.selected);
    }

    pub(super) fn switch_launcher_root_mode(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_activation_prefill();
        if self.screen != Screen::Launcher
            || self.root_navigation_open
            || self.model.object_actions_active
            || self.input_mode == InputMode::Content
        {
            return;
        }
        let next = match self.input_mode {
            InputMode::Search => InputMode::Environment,
            _ => InputMode::Search,
        };
        self.select_root_mode(next, cx);
        self.sync_search_placeholder(window, cx);
        self.focus_launcher_input(window, cx);
    }

    pub(super) fn toggle_root_navigation(&mut self, cx: &mut Context<Self>) {
        self.cancel_activation_prefill();
        if self.screen != Screen::Launcher
            || self.model.object_actions_active
            || self.input_mode == InputMode::Content
        {
            return;
        }
        self.root_navigation_open = !self.root_navigation_open;
        if self.root_navigation_open {
            self.root_navigation_mode = self.input_mode;
            self.notice = None;
        }
        self.resize_current_window(cx);
        cx.notify();
    }

    pub(super) fn escape_launcher_root(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.object_actions_active {
            self.go_back(window, cx);
            return;
        }
        if self.input_mode == InputMode::Content {
            self.return_to_current_app(window, cx);
            return;
        }
        if !self.model.query.is_empty() {
            self.clear_launcher_query(window, cx);
            return;
        }
        if self.model.menu_path().is_some() {
            self.model.back_menu();
            self.resize_current_window(cx);
            cx.notify();
            return;
        }
        if self.input_mode == InputMode::Environment {
            self.select_root_mode(InputMode::Search, cx);
            self.focus_launcher_input(window, cx);
            return;
        }
        if self.home_state.expanded && self.home_root() {
            self.home_state.expanded = false;
            self.home_state.region = crate::launcher::home_tools::HomeRegion::SearchInput;
            self.focus_launcher_input(window, cx);
            self.resize_current_window(cx);
            cx.notify();
            return;
        }
        self.prepare_hide(cx);
        crate::platform::hide_main_window();
    }

    fn reset_launcher_editors(
        &mut self,
        clear_both: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._editor_sync_guard.set(true);
        if clear_both || self.input_mode != InputMode::Content {
            set_input_value(self.search_input(), "", window, cx);
        }
        if clear_both || self.input_mode == InputMode::Content {
            set_textarea_value(self.content_input(), "", window, cx);
        }
        let editor_sync_guard = self._editor_sync_guard.clone();
        cx.defer(move |_| editor_sync_guard.set(false));
        self.model.set_query(String::new());
    }

    pub(super) fn return_to_current_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input_mode = InputMode::Environment;
        self.root_navigation_mode = InputMode::Environment;
        self.root_navigation_open = false;
        self.reset_launcher_editors(true, window, cx);
        self.model.select_scope(None);
        self.begin_navigation_scope_selection(InputMode::Environment);
        self.notice = None;
        self.sync_search_placeholder(window, cx);
        self.focus_launcher_input(window, cx);
        self.request_live_update(cx);
        self.resize_current_window(cx);
        cx.notify();
    }

    pub(super) fn clear_launcher_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_launcher_editors(false, window, cx);
        self.notice = None;
        self.focus_launcher_input(window, cx);
        self.request_live_update(cx);
        self.resize_current_window(cx);
        cx.notify();
    }

    pub(super) fn move_root_navigation(&mut self, _direction: i8, cx: &mut Context<Self>) {
        if !self.root_navigation_open {
            return;
        }
        self.root_navigation_mode = match self.root_navigation_mode {
            InputMode::Search => InputMode::Environment,
            _ => InputMode::Search,
        };
        cx.notify();
    }

    pub(super) fn choose_root_navigation(&mut self, cx: &mut Context<Self>) {
        if !self.root_navigation_open {
            return;
        }
        self.select_root_mode(self.root_navigation_mode, cx);
    }

    pub(super) fn select_root_mode(&mut self, input_mode: InputMode, cx: &mut Context<Self>) {
        self.cancel_activation_prefill();
        if self.input_mode == InputMode::Content {
            return;
        }
        self.input_mode = input_mode;
        self.root_navigation_mode = input_mode;
        self.home_state.expanded = false;
        self.root_navigation_open = false;
        self.home_state.region = crate::launcher::home_tools::HomeRegion::SearchInput;
        self.model.select_scope(None);
        self.begin_navigation_scope_selection(input_mode);
        self.request_live_update(cx);
        self.notice = None;
        self.resize_current_window(cx);
        cx.notify();
    }

    pub(super) fn root_navigation_height(&self) -> f32 {
        2. * components::RowDensity::Regular.height_at(self.reading_scale())
            + 2. * metrics::LIST_PADDING_Y
    }

    pub(super) fn render_root_navigation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("launcher-mode-chooser")
            .role(gpui_kit::Role::ListBox)
            .test_support()
            .h(px(self.root_navigation_height()))
            .flex_shrink_0()
            .px(px(metrics::LIST_PADDING_X))
            .py(px(metrics::LIST_PADDING_Y))
            .flex()
            .flex_col()
            .child(self.root_navigation_row(InputMode::Search, cx))
            .child(self.root_navigation_row(InputMode::Environment, cx))
    }

    pub(super) fn root_navigation_row(
        &self,
        mode: InputMode,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = self.root_navigation_mode == mode;
        let active = self.input_mode == mode;
        let (label, detail, icon) = match mode {
            InputMode::Search => (
                l10n::global_search(self.locale),
                l10n::find_apps_and_actions(self.locale),
                IconName::Search,
            ),
            _ => (
                l10n::current_app(self.locale),
                l10n::actions_for_your_current_environment(self.locale),
                IconName::AppWindow,
            ),
        };
        let id = match mode {
            InputMode::Search => "launcher-navigation-search",
            _ => "launcher-navigation-environment",
        };
        let mut row = components::ListRow::new(id)
            .density(components::RowDensity::Regular)
            .text_scale(self.reading_scale())
            .selected(selected)
            .title(label)
            .subtitle(detail)
            .subtitle_id(format!("{id}-detail"))
            .leading(components::row_leading_icon(icon, selected));
        let hotkey = if mode == InputMode::Search {
            &self.preferences.universal_shortcut
        } else {
            &self.preferences.current_app_shortcut
        };
        if let Some(label) = crate::platform::shortcut_label(hotkey) {
            row = row.trailing(components::keycap(label));
        }
        if active {
            row = row.trailing(
                Icon::new(IconName::Check)
                    .size(px(metrics::ICON_SIZE))
                    .text_color(theme::result_detail_ink(selected)),
            );
        }
        row.build()
            .test_support()
            .on_click(cx.listener(move |this, _, _, cx| this.select_root_mode(mode, cx)))
    }

    pub(in crate::launcher::view) fn handle_root_navigation_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if self.screen != Screen::Launcher || !self.root_navigation_open {
            return KeyFlow::Continue;
        }
        if input.modifiers.modified {
            return KeyFlow::Handled;
        }
        match input.key {
            "escape" => self.toggle_root_navigation(cx),
            "down" => self.move_root_navigation(1, cx),
            "up" => self.move_root_navigation(-1, cx),
            "enter" | "return" => self.choose_root_navigation(cx),
            _ => {}
        }
        KeyFlow::Handled
    }
}

impl LauncherView {
    pub(super) fn close_settings_to_background(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_hide(cx);
        crate::platform::hide_main_window();
        self.screen = Screen::Launcher;
        self.notice = None;
        self.settings_editor.dismiss_on_done = false;
        self.unload_settings_if_idle();
        self.resize_window_for_screen(window, cx);
        crate::platform::configure_main_window_after_update_then(PRODUCT_NAME, || {});
        cx.notify();
    }

    pub(super) fn toggle_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen == Screen::WebPackages {
            self.retire_package_review();
        }
        self.cancel_pending_shortcut_execution();
        let leaving_settings = self.is_settings_surface();
        self.screen = if self.screen == Screen::Launcher {
            self.ensure_settings_initialized(window, cx);
            Screen::Settings
        } else {
            Screen::Launcher
        };
        if leaving_settings {
            self.unload_settings_if_idle();
        }
        self.notice = None;
        self.resize_window_for_screen(window, cx);
        if self.screen == Screen::Settings {
            crate::platform::configure_settings_window_after_update(PRODUCT_NAME);
        } else {
            if leaving_settings {
                self.recover_launcher_session_after_settings(window, cx);
            }
            self.focus_launcher_input(window, cx);
            let (configured, wait_for_configuration) = oneshot::channel();
            crate::platform::configure_main_window_after_update_then(PRODUCT_NAME, move || {
                let _ = configured.send(());
            });
            let window_handle = self.window_handle;
            cx.spawn(async move |this, cx| {
                if wait_for_configuration.await.is_err() {
                    return;
                }
                let _ = window_handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.screen == Screen::Launcher {
                            this.focus_launcher_input(window, cx);
                            cx.notify();
                        }
                    });
                });
            })
            .detach();
        }
        cx.notify();
    }
}
