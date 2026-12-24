//! Appearance and native window updates.
use super::*;

impl LauncherView {
    pub(crate) fn update_tool_presentation(
        &mut self,
        locale: Locale,
        text_scale: UiTextScale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preferences.ui_text_scale = text_scale;
        self.locale = locale;
        self.model.set_locale(locale);
        self.refresh_editor_placeholders(window, cx);
        cx.notify();
    }

    pub(crate) fn window_handle(&self) -> gpui_kit::AnyWindowHandle {
        self.window_handle
    }

    #[cfg(feature = "legacy-webview")]
    pub(super) fn web_window_palette(&self) -> crate::ui::design_tokens::Palette {
        theme::window_palette(self.web_surface.opaque_canvas)
    }

    pub fn platform_appearance_changed(&self, cx: &mut Context<Self>) {
        #[cfg(feature = "legacy-webview")]
        {
            let Some(handle) = self
                .web_surface
                .document
                .as_ref()
                .map(|document| document.handle.clone())
            else {
                cx.notify();
                return;
            };
            if let Some(web_view) = self.web_surface.view.as_ref() {
                let web_theme = if theme::surface_is_light() {
                    wry::Theme::Light
                } else {
                    wry::Theme::Dark
                };
                if let Err(error) = web_view.read(cx).set_theme(web_theme) {
                    tracing::warn!(%error, "web_theme_update_failed");
                }
            }
            if event_handle_matches(self, &handle) {
                let _ =
                    self.evaluate_web_script(&canvas_script(!self.web_surface.opaque_canvas), cx);
                let _ = self.evaluate_web_script(
                    &web_theme_script(
                        &self.web_window_palette(),
                        theme::fixed(),
                        theme::surface_is_light(),
                        self.reading_scale(),
                    ),
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub(crate) fn sync_window_background_appearance(&mut self, window: &mut Window) -> bool {
        let desired = crate::platform::product_window_background();
        if self.presence.last_window_background == Some(desired) {
            return false;
        }
        window.set_background_appearance(desired);
        self.presence.last_window_background = Some(desired);
        self.presence.background_updates = self.presence.background_updates.wrapping_add(1);
        true
    }

    #[cfg(test)]
    pub(crate) fn background_update_count(&self) -> u64 {
        self.presence.background_updates
    }

    pub(super) fn window_appearance_changed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.kind == ViewKind::ToolWindow {
            crate::host::defer_native_window_update(
                cx.weak_entity(),
                window.window_handle(),
                cx,
                crate::platform::refresh_tool_window_materials,
                |this, window, cx, refreshed| {
                    if refreshed {
                        crate::ui::component_theme::install_component_theme(cx);
                    }
                    cx.set_reduce_motion(crate::platform::uses_reduce_motion());
                    this.sync_window_background_appearance(window);
                    this.platform_appearance_changed(cx);
                    window.refresh();
                },
            );
            return;
        }
        let title = if self.kind == ViewKind::ClipboardShelf {
            crate::CLIPBOARD_SHELF_TITLE
        } else if self.kind == ViewKind::Tasks {
            crate::TASKS_WINDOW_TITLE
        } else {
            crate::PRODUCT_NAME
        };
        crate::host::defer_native_window_update(
            cx.weak_entity(),
            window.window_handle(),
            cx,
            move || crate::platform::refresh_window_material(title),
            |this, window, cx, refreshed| {
                if refreshed {
                    crate::ui::component_theme::install_component_theme(cx);
                }
                cx.set_reduce_motion(crate::platform::uses_reduce_motion());
                this.sync_window_background_appearance(window);
                this.platform_appearance_changed(cx);
                this.resize_current_window(cx);
                window.refresh();
            },
        );
    }

    pub(super) fn active_editor_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        if let Some(panel) = self
            .object_panel
            .as_ref()
            .filter(|_| self.model.object_actions_active)
        {
            return panel.input.read(cx).focus_handle(cx).is_focused(window);
        }
        match self.screen {
            Screen::Clipboard | Screen::ClipboardShelf => self.clipboard.has_focus(window, cx),
            Screen::ApplicationHistory => self.app_history.has_focus(window, cx),
            Screen::BrowserWorkbench => self.browser.has_focus(window, cx),
            Screen::WebList => self.web_list.has_focus(window, cx),
            Screen::Tasks => self.tasks.has_focus(window, cx),
            Screen::PluginWorkspace => self.any_editor_focused(window, cx),
            Screen::Launcher if self.input_mode == InputMode::Content => self
                .content_input()
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
            Screen::Launcher | Screen::FileSearch => self
                .input
                .as_ref()
                .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window)),
            _ => false,
        }
    }

    pub(super) fn should_sync_launcher_size(&self) -> bool {
        let waiting_for_results = self.screen == Screen::Launcher
            && self.live_state.awaiting_query_layout
            && !self.root_navigation_open
            && !self.model.object_actions_active
            && self.model.menu_path().is_none();
        (self.presence.presented || self.runtime_state == RuntimeState::Preview)
            && matches!(self.screen, Screen::Launcher | Screen::FileSearch)
            && self.kind == ViewKind::Main
            && !waiting_for_results
    }

    pub(super) fn resize_current_window(&mut self, cx: &mut Context<Self>) {
        if self.presence.resize_pending || !self.should_sync_launcher_size() {
            return;
        }
        self.presence.resize_pending = true;
        // Coalesce changes before the window borrow ends and use the latest layout.
        self.defer_on_window(cx, |this, window, cx| {
            this.presence.resize_pending = false;
            if this.should_sync_launcher_size() {
                this.resize_window_for_screen(window, cx);
            }
        });
    }

    pub(super) fn resize_window_for_screen(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind == ViewKind::ToolWindow {
            return;
        }
        let size = self.effective_window_size(window, cx);
        if window_size_changed(window.bounds().size, size)
            && !crate::platform::resize_main_window_preserving_top(
                size.width.as_f32(),
                size.height.as_f32(),
            )
        {
            window.resize(size);
            self.position_launcher_after_resize();
        }
    }

    pub(super) fn position_launcher_after_resize(&self) {
        if !self.kind.is_auxiliary() && self.screen != Screen::Settings {
            crate::platform::position_main_window_after_update();
        }
    }

    pub(super) fn refresh_current_window(&self, cx: &mut Context<Self>) {
        let entity_id = cx.entity_id();
        let _ = cx.update_window(self.window_handle, move |_, window, _| {
            window.on_next_frame(move |_, cx| cx.notify(entity_id));
            window.refresh();
        });
    }
}

impl LauncherView {
    pub(super) fn uses_opaque_canvas(&self, window: &Window) -> bool {
        crate::platform::window_uses_opaque_background(window)
    }
}
