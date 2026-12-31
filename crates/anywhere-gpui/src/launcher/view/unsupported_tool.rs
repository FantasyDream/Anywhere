use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn render_unsupported_tool(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.kind == ViewKind::ToolWindow && self.live_state.session_id.is_none() {
            return self
                .render_page_shell(
                    l10n::tool_access_changed(self.locale).into(),
                    SharedString::default(),
                    None,
                    self.empty_page_state(l10n::reopen_tool_after_access_change(self.locale), None),
                    cx,
                )
                .id("expired-tool-window")
                .test_support()
                .track_focus(&self.surface_focus_handle)
                .into_any_element();
        }
        let (id, input) = self
            .web_surface
            .unsupported_tool
            .clone()
            .unwrap_or_else(|| ("unknown".to_owned(), String::new()));
        let scale = self.reading_scale();
        let description = l10n::unsupported_tool_description(self.locale);
        let mut sections = div()
            .w_full()
            .min_w_0()
            .stack_vertical(metrics::SPACE_LG)
            .px(px(metrics::SPACE_XL))
            .py(px(metrics::SPACE_XL))
            .child(
                div()
                    .body_text_scaled(scale)
                    .text_color(theme::secondary())
                    .child(description),
            )
            .child(
                div()
                    .stack_vertical(metrics::SPACE_XS)
                    .child(
                        div()
                            .caption_text_scaled(scale)
                            .text_color(theme::muted())
                            .child(l10n::tool_id(self.locale)),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .whitespace_normal()
                            .font_family(crate::platform::mono_font_family())
                            .body_text_scaled(scale)
                            .text_color(theme::primary())
                            .child(id),
                    ),
            );
        if !input.is_empty() {
            sections = sections.child(
                div()
                    .stack_vertical(metrics::SPACE_XS)
                    .child(
                        div()
                            .caption_text_scaled(scale)
                            .text_color(theme::muted())
                            .child(l10n::input_label(self.locale)),
                    )
                    .child(
                        div()
                            .id("unsupported-tool-input-text")
                            .test_support()
                            .min_w(px(0.))
                            .whitespace_normal()
                            .font_family(crate::platform::mono_font_family())
                            .body_text_scaled(scale)
                            .text_color(theme::primary())
                            .child(input),
                    ),
            );
        }
        let content = div()
            .id("unsupported-tool-scroll")
            .test_support()
            .size_full()
            .min_h(px(0.))
            .track_scroll(&self.scrolls.unsupported_tool)
            .overflow_y_scroll()
            .child(sections)
            .vertical_scrollbar(&self.scrolls.unsupported_tool);
        self.render_page_shell(
            SharedString::from(l10n::unsupported_tool(self.locale)),
            SharedString::from(l10n::native_destination_unavailable(self.locale)),
            None,
            content.into_any_element(),
            cx,
        )
        .id("unsupported-tool-surface")
        .key_context("UnsupportedTool")
        .track_focus(&self.surface_focus_handle)
        .into_any_element()
    }
}
