//! Window-level composition of the active launcher page.
use super::*;

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let modifiers = window.modifiers();
        self.show_quick_indices =
            crate::platform::primary_modifier_only(modifiers.platform, modifiers.control)
                && !modifiers.alt
                && !modifiers.shift;
        self.sync_search_placeholder(window, cx);
        self.search_header_layout = self.resolve_search_header_layout(window.viewport_size().width);
        self.measure_launcher_notice(window);
        self.sync_launcher_window_after_render(window, cx);
        let opaque_canvas = self.uses_opaque_canvas(window);
        // Light glass over a dark desktop needs a stronger white tint for dark text.
        let mut background = theme::window_background(opaque_canvas);
        if !opaque_canvas
            && self.presence.last_window_background
                == Some(gpui_kit::WindowBackgroundAppearance::Transparent)
        {
            background.a = if theme::surface_is_light() {
                metrics::NATIVE_GLASS_LIGHT_TINT_OPACITY
            } else {
                metrics::NATIVE_GLASS_TINT_OPACITY
            };
        }
        if matches!(
            self.screen,
            Screen::Clipboard
                | Screen::ApplicationHistory
                | Screen::BrowserWorkbench
                | Screen::WebList
        ) && self.page_actions_visible()
            && self.active_editor_focused(window, cx)
        {
            cx.defer_in(window, |this, window, cx| {
                if matches!(
                    this.screen,
                    Screen::Clipboard
                        | Screen::ApplicationHistory
                        | Screen::BrowserWorkbench
                        | Screen::WebList
                ) && this.page_actions_visible()
                {
                    this.surface_focus_handle.focus(window, cx);
                }
            });
        }
        let shelf_confirmation =
            self.screen == Screen::ClipboardShelf && self.clipboard.model.delete_pending.is_some();
        if !self.presence.presented || (self.screen != Screen::Clipboard && !shelf_confirmation) {
            self.clipboard.controls.inspector = None;
        }
        if self.screen != Screen::WebPackages {
            self.web_surface.uninstall_target = None;
            self.web_surface.native.uninstall_target = None;
        }
        if !self.model.object_actions_active && self.object_panel.is_some() {
            cx.defer_in(window, |this, window, cx| {
                this.restore_object_panel_state(window, cx);
            });
        }
        let content = if let Some(panel) = self.render_object_panel(window, cx) {
            panel
        } else {
            match self.screen {
                Screen::Launcher => self.render_launcher(cx),
                Screen::FileSearch => self.render_file_search(window, cx),
                Screen::Clipboard => self.render_clipboard(window, cx),
                Screen::ClipboardShelf => self.render_clipboard_shelf(window, cx),
                Screen::ApplicationHistory => self.render_app_history(cx),
                Screen::BrowserWorkbench => self.render_browser_workbench(cx),
                Screen::Tasks => self.render_tasks(window, cx),
                Screen::WebPackages => self.render_web_packages(cx),
                Screen::WebList => self.render_web_list(cx),
                Screen::PluginWorkspace => self.render_plugin_workspace(window, cx),
                Screen::TextPad => self.render_text_pad(window, cx),
                Screen::UnsupportedTool => self.render_unsupported_tool(cx),
                Screen::Settings => self.render_settings(window, cx),
            }
        };
        self.clipboard.controls.sync_thumbnail_atlas(window);
        div()
            .id("launcher-root")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .key_context("Anywhere")
            .when(
                matches!(self.screen, Screen::Launcher | Screen::ClipboardShelf),
                |root| root.on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify())),
            )
            .on_action(cx.listener(Self::on_action_open_settings))
            .on_action(cx.listener(Self::on_action_quit_app))
            .when(!crate::platform::is_window_maximized(window), |root| {
                root.rounded(crate::platform::window_content_corner_radius())
            })
            .overflow_hidden()
            .bg(background)
            .text_color(theme::primary())
            .font_family(crate::platform::ui_font_family())
            .font_weight(FontWeight::NORMAL)
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if this.suppress_composing_keydown.replace(false)
                        || this.focused_editor_is_composing(window, cx)
                    {
                        return;
                    }
                    if this.shortcuts.recording.is_some()
                        || (this.screen == Screen::Settings
                            && !this.preview.open
                            && event.keystroke.key.eq_ignore_ascii_case("escape"))
                        || (this.screen == Screen::Settings
                            && event.keystroke.key.eq_ignore_ascii_case("tab"))
                        || (this.preview.open && event.keystroke.key.eq_ignore_ascii_case("escape"))
                    {
                        return;
                    }
                    if event.prefer_character_input && this.shortcuts.recording.is_none() {
                        return;
                    }
                    if is_scope_tab_shortcut(event.keystroke.key.as_str(), key_modifiers(event)) {
                        return;
                    }
                    this.handle_key_with_repeat(
                        event.keystroke.key.as_str(),
                        key_modifiers(event),
                        event.is_held,
                        window,
                        cx,
                    );
                }),
            )
            .child(content)
            .when(
                self.is_settings_surface() && !self.settings_modal_active(),
                |root| {
                    root.on_drop(cx.listener(
                        |this, paths: &gpui_kit::ExternalPaths, window, cx| {
                            if let [path] = paths.paths() {
                                if crate::plugin_open::is_local_package(path) {
                                    this.open_package_review(path.clone(), window, cx);
                                }
                            }
                        },
                    ))
                },
            )
            .children(self.render_home_overlay(cx))
            .children(self.render_preview_overlay(cx))
            .children(self.render_web_host_interaction(cx))
            .when(
                self.is_settings_surface() && self.settings_editor.close_pending,
                |root| root.child(self.render_settings_close_prompt(cx)),
            )
            .when_some(self.hud_toast.message.clone(), |element, message| {
                let icon = self.hud_toast.icon.unwrap_or(IconName::Check);
                let tint = match self.hud_toast.kind {
                    components::NoticeKind::Success => theme::success(),
                    components::NoticeKind::Warning => theme::warning(),
                    components::NoticeKind::Error => theme::danger(),
                    components::NoticeKind::Info | components::NoticeKind::Progress => {
                        theme::accent()
                    }
                };
                let bottom_offset = if self.screen == Screen::Launcher && self.notice.is_some() {
                    self.launcher_notice_height() + metrics::SPACE_MD
                } else {
                    metrics::SPACE_XL
                };
                element.child(
                    div()
                        .absolute()
                        .bottom(px(bottom_offset))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(components::hud_toast(message, icon, tint)),
                )
            })
            // The native material owns the window rim and shadow. The GPUI
            // canvas supplies content only; no window-wide stroke or veil.
            .when(self.screen == Screen::Launcher, |element| {
                element.max_h(px(520.))
            })
            .when(
                matches!(
                    self.screen,
                    Screen::FileSearch
                        | Screen::Clipboard
                        | Screen::ClipboardShelf
                        | Screen::ApplicationHistory
                        | Screen::BrowserWorkbench
                        | Screen::Tasks
                        | Screen::WebPackages
                        | Screen::WebList
                        | Screen::PluginWorkspace
                        | Screen::TextPad
                        | Screen::UnsupportedTool
                ),
                |element| element.h_full(),
            )
    }
}
