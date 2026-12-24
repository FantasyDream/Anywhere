use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn narrow_web_actions(window: &Window) -> bool {
        window.viewport_size().width
            < px(metrics::MENU_WIDTH + metrics::SPACE_XL + metrics::WEB_BODY_MIN_WIDTH)
    }

    pub(in crate::launcher::view) fn render_web_tool(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.ensure_web_view(window, cx);
        let title = self.web_surface.document.as_ref().map_or_else(
            || l10n::web_tool_title(self.locale),
            |document| document.title.clone(),
        );
        let body = if let Some(error) = &self.web_surface.error {
            self.empty_page_state(
                error.clone(),
                Some(l10n::return_to_launcher_and_try_again(self.locale)),
            )
        } else {
            #[cfg(feature = "legacy-webview")]
            {
                if let Some(web_view) = &self.web_surface.view {
                    div()
                        .relative()
                        .flex_1()
                        .min_h(px(0.))
                        .child(web_view.clone())
                        .when(!self.web_surface.ready, |element| {
                            element.child(
                                div()
                                    .absolute()
                                    .right(px(metrics::SPACE_MD))
                                    .bottom(px(metrics::SPACE_MD))
                                    .px(px(metrics::SPACE_SM))
                                    .py(px(metrics::SPACE_XS))
                                    .rounded(px(metrics::CONTROL_RADIUS))
                                    .text_size(px(metrics::CAPTION_SIZE))
                                    .text_color(theme::secondary())
                                    .child(l10n::starting_web_tool(self.locale)),
                            )
                        })
                        .into_any_element()
                } else {
                    components::loading_state(l10n::starting_web_tool(self.locale))
                        .into_any_element()
                }
            }
            #[cfg(not(feature = "legacy-webview"))]
            {
                self.empty_page_state(
                    l10n::web_host_disabled_notice(self.locale),
                    Some(l10n::return_to_launcher_and_try_again(self.locale)),
                )
            }
        };
        let can_open_copy = self.can_open_tool_window();
        let reload_label = l10n::reload_tool(self.locale);
        let trailing = if can_open_copy || self.web_surface.actions_open {
            Some(
                components::page_actions_button(
                    "web-tool-actions",
                    l10n::tool_options(self.locale),
                    self.web_surface.actions_open,
                )
                .on_click(cx.listener(|this, _, window, cx| this.toggle_web_actions(window, cx)))
                .into_any_element(),
            )
        } else {
            self.web_surface.invocation_id.as_ref().map(|_| {
                Button::new("web-tool-reload")
                    .ghost()
                    .icon(IconName::RefreshCw)
                    .accessibility_label(reload_label.clone())
                    .tooltip(reload_label.clone())
                    .disabled(self.web_surface.opening || self.web_surface.resume_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.reload_web_tool(cx)))
                    .into_any_element()
            })
        };
        let actions = self.web_surface.actions_open.then(|| {
            components::action_popover_scaled(
                "web-tool-actions-panel",
                l10n::tool_options(self.locale),
                self.reading_scale(),
            )
            .debug_selector(|| "web-tool-actions-panel".into())
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if this.web_surface.actions_open {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.toggle_web_actions(window, cx);
                }
            }))
            .test_support()
            .children(
                std::iter::once((IconName::RefreshCw, reload_label))
                    .chain(can_open_copy.then(|| {
                        (
                            IconName::ExternalLink,
                            l10n::open_tool_window_copy(self.locale),
                        )
                    }))
                    .enumerate()
                    .map(|(index, (icon, label))| {
                        components::action_popover_row_scaled(
                            if index == 1 {
                                "page-open-window".to_owned()
                            } else {
                                format!("web-tool-action-{index}")
                            },
                            label,
                            icon,
                            self.web_surface.action_selected == index,
                            true,
                            None,
                            self.reading_scale(),
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.execute_web_action(index, window, cx),
                        ))
                    }),
            )
            .into_any_element()
        });
        let overlay_width = px(metrics::MENU_WIDTH + metrics::SPACE_XL);
        let narrow_actions = Self::narrow_web_actions(window);
        let replace_body = narrow_actions && actions.is_some();
        if self.web_surface.actions_replace_body != replace_body {
            self.web_surface.actions_replace_body = replace_body;
            self.sync_web_view_visibility(cx);
        }
        let body = if let Some(panel) = actions {
            if narrow_actions {
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .flex()
                    .justify_center()
                    .p(px(metrics::SPACE_MD))
                    .child(panel)
                    .into_any_element()
            } else {
                // The native child WebView occupies its own platform surface.
                // Leave a right-hand strip free so it cannot cover the GPUI menu.
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().flex_1().min_w_0().flex().child(body))
                    .child(
                        div()
                            .flex_none()
                            .w(overlay_width)
                            .max_w_1_2()
                            .p(px(metrics::SPACE_XS))
                            .child(panel),
                    )
                    .into_any_element()
            }
        } else {
            body
        };
        let page = self
            .render_page_shell_with_trailing(
                SharedString::from(title),
                SharedString::default(),
                None,
                body,
                trailing,
                cx,
            )
            .into_any_element();
        div()
            .id("web-tool-surface")
            .key_context("WebTool")
            .track_focus(&self.surface_focus_handle)
            .size_full()
            .relative()
            .child(page)
            .into_any_element()
    }
}
