use super::*;
use gpui_kit::component::input::Textarea;

impl LauncherView {
    pub(in crate::launcher::view) fn render_text_pad(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.reading_scale();
        let has_text = !self.text_pad.text(cx).is_empty();
        let clear = Button::new("text-pad-clear")
            .ghost()
            .icon(IconName::Eraser)
            .disabled(!has_text)
            .accessibility_label(l10n::clear_label(self.locale))
            .tooltip(l10n::clear_label(self.locale))
            .on_click(cx.listener(|this, _, window, cx| {
                this.text_pad.clear_draft(window, cx);
                this.text_pad.focus_editor(window, cx);
                cx.notify();
            }));

        let mut actions = div()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .child(
                Button::new("text-pad-new-tab")
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .accessibility_label(l10n::text_pad_new_draft(self.locale))
                    .tooltip(l10n::text_pad_new_draft(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.create_text_pad_draft(window, cx);
                    })),
            );
        if self.can_open_tool_window() {
            let label = l10n::open_tool_window(self.locale);
            actions = actions.child(
                Button::new("text-pad-open-window")
                    .ghost()
                    .small()
                    .icon(IconName::ExternalLink)
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_tool_window(window, cx);
                    })),
            );
        }
        actions = actions
            .child(
                Button::new("text-pad-sample")
                    .ghost()
                    .small()
                    .label(l10n::load_sample(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.insert_text_pad_sample(window, cx);
                    })),
            )
            .child(
                Button::new("text-pad-copy")
                    .ghost()
                    .small()
                    .icon(IconName::Copy)
                    .disabled(!has_text)
                    .label(l10n::copy(self.locale))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.copy_text_pad(cx);
                    })),
            );

        let status_strip = div()
            .h(px(metrics::PLUGIN_WORKSPACE_HEADER_HEIGHT))
            .flex_none()
            .px(px(metrics::SPACE_XL))
            .border_b(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_SM))
                    .child(components::tool_icon(
                        components::ToolIconKind::TextPad,
                        15.0,
                        theme::secondary(),
                    ))
                    .child(
                        div()
                            .text_size(px(metrics::LABEL_SIZE * scale))
                            .text_color(theme::secondary())
                            .child(l10n::text_pad_session_scope(self.locale)),
                    ),
            )
            .child(actions);

        let editor_el = if let Some(editor) = self.text_pad.editor() {
            Textarea::new(editor)
                .accessibility_id("text-pad-editor")
                .aria_label(l10n::text_pad_title(self.locale))
                .appearance(false)
                .bordered(false)
                .font_family(crate::platform::ui_font_family())
                .text_size(px(metrics::BODY_SIZE * scale))
                .line_height(px(metrics::BODY_SIZE * metrics::BODY_LINE_HEIGHT * scale))
                .p(px(metrics::SPACE_XL))
                .flex_1()
                .min_h_0()
                .w_full()
                .into_any_element()
        } else {
            div().flex_1().into_any_element()
        };

        let left_footer = div()
            .text_size(px(metrics::LABEL_SIZE * scale))
            .text_color(theme::secondary())
            .child(format!(
                "{} · {} · {} B",
                self.text_pad.model.chars, self.text_pad.model.lines, self.text_pad.model.bytes
            ))
            .into_any_element();
        let right_footer = div()
            .text_size(px(metrics::LABEL_SIZE * scale))
            .text_color(theme::muted())
            .child("UTF-8")
            .into_any_element();
        let footer = components::footer_bar("text-pad-footer", left_footer, right_footer);

        let mut body = div()
            .id("text-pad-body")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(status_strip);
        if let Some(tabs) = self.render_text_pad_tabs(scale, cx) {
            body = body.child(tabs);
        }
        let body = body
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .bg(theme::editor_surface())
                    .child(editor_el),
            )
            .child(footer)
            .into_any_element();

        let page = self
            .render_page_shell_with_trailing(
                SharedString::from(l10n::text_pad_title(self.locale)),
                SharedString::default(),
                None,
                body,
                Some(clear.into_any_element()),
                cx,
            )
            .into_any_element();

        let mut root = self.render_tool_surface("text-pad-surface", "TextPad", page, None, cx);
        if let Some(modal) = self.render_text_pad_modal(scale, cx) {
            root = root.child(modal);
        }
        root.into_any_element()
    }

    fn render_text_pad_tabs(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.text_pad.model.drafts.len() < 2 {
            return None;
        }
        let mut strip = div()
            .id("text-pad-tabs")
            .test_support()
            .h(px(metrics::PAGE_TOOLBAR_HEIGHT))
            .flex_none()
            .px(px(metrics::SPACE_XL))
            .border_b(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .overflow_x_hidden();
        for (index, draft) in self.text_pad.model.drafts.iter().enumerate() {
            let id = draft.id;
            let active = index == self.text_pad.model.active;
            let title = l10n::text_pad_draft_tab(self.locale, (index + 1) as i64);
            let tab_bg = if active {
                theme::selected()
            } else {
                theme::transparent()
            };
            let tab_border = if active {
                theme::selected_border()
            } else {
                theme::transparent()
            };
            let text_color = if active {
                theme::primary()
            } else {
                theme::secondary()
            };
            let close_label = format!("{} {}", l10n::close(self.locale), title);
            let mut label_row = div()
                .id(SharedString::from(format!("text-pad-tab-{id}")))
                .test_support()
                .role(gpui_kit::Role::Button)
                .h(px(metrics::FILTER_HEIGHT))
                .px(px(metrics::SPACE_SM))
                .rounded(px(metrics::CONTROL_RADIUS))
                .flex()
                .items_center()
                .gap(px(metrics::SPACE_XS))
                .cursor_pointer()
                .hover(|style| style.bg(theme::hover()))
                .child(
                    div()
                        .text_size(px(metrics::LABEL_SIZE * scale))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(text_color)
                        .child(title),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_text_pad_draft(id, window, cx);
                }));
            if draft.dirty {
                label_row = label_row.child(
                    div()
                        .size(px(metrics::DRAFT_INDICATOR_SIZE))
                        .rounded_full()
                        .bg(theme::accent()),
                );
            }
            let close_btn = Button::new(SharedString::from(format!("text-pad-close-tab-{id}")))
                .ghost()
                .small()
                .icon(IconName::X)
                .accessibility_label(close_label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.request_close_text_pad_tab(id, window, cx);
                }));
            strip = strip.child(
                div()
                    .h(px(metrics::FILTER_HEIGHT))
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .border_1()
                    .border_color(tab_border)
                    .bg(tab_bg)
                    .flex()
                    .items_center()
                    .child(label_row)
                    .child(close_btn),
            );
        }
        Some(strip.into_any_element())
    }

    fn render_text_pad_modal(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(target_id) = self.text_pad.model.confirm_close_tab {
            let tab_index = self
                .text_pad
                .model
                .drafts
                .iter()
                .position(|draft| draft.id == target_id)
                .map_or(1, |idx| idx + 1);
            let modal_body = div()
                .p(px(metrics::SPACE_LG))
                .flex()
                .flex_col()
                .gap(px(metrics::SPACE_SM))
                .child(
                    div()
                        .text_size(px(metrics::MODAL_TITLE_SIZE * scale))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::primary())
                        .child(l10n::text_pad_close_tab_title(
                            self.locale,
                            tab_index as i64,
                        )),
                )
                .child(
                    div()
                        .text_size(px(metrics::BODY_SIZE * scale))
                        .text_color(theme::secondary())
                        .child(l10n::text_pad_discard_detail(self.locale)),
                );
            let modal_actions = div()
                .px(px(metrics::SPACE_LG))
                .py(px(metrics::SPACE_MD))
                .flex()
                .items_center()
                .justify_end()
                .gap(px(metrics::SPACE_SM))
                .child(
                    Button::new("text-pad-close-tab-cancel")
                        .ghost()
                        .label(l10n::cancel(self.locale))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_close_text_pad_tab(window, cx);
                        })),
                )
                .child(
                    Button::new("text-pad-close-tab-copy")
                        .secondary()
                        .label(l10n::copy(self.locale))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.copy_and_close_text_pad_tab(window, cx);
                        })),
                )
                .child(
                    Button::new("text-pad-close-tab-confirm")
                        .primary()
                        .label(l10n::discard_label(self.locale))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_close_text_pad_tab(window, cx);
                        })),
                );
            return Some(
                components::modal_frame(
                    "text-pad-close-tab-modal",
                    400.0,
                    modal_body,
                    modal_actions,
                )
                .into_any_element(),
            );
        }
        if !self.text_pad.model.confirm_discard {
            return None;
        }
        let modal_body = div()
            .p(px(metrics::SPACE_LG))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_SM))
            .child(
                div()
                    .text_size(px(metrics::MODAL_TITLE_SIZE * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::primary())
                    .child(l10n::text_pad_discard_title(self.locale)),
            )
            .child(
                div()
                    .text_size(px(metrics::BODY_SIZE * scale))
                    .text_color(theme::secondary())
                    .child(l10n::text_pad_discard_detail(self.locale)),
            );
        let modal_actions = div()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(metrics::SPACE_SM))
            .child(
                Button::new("text-pad-discard-cancel")
                    .ghost()
                    .label(l10n::cancel(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_discard_text_pad(window, cx);
                    })),
            )
            .child(
                Button::new("text-pad-discard-copy")
                    .secondary()
                    .label(l10n::copy(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.copy_text_pad(cx);
                        this.confirm_discard_text_pad(window, cx);
                    })),
            )
            .child(
                Button::new("text-pad-discard-confirm")
                    .primary()
                    .label(l10n::discard_label(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.confirm_discard_text_pad(window, cx);
                    })),
            );
        Some(
            components::modal_frame("text-pad-discard-modal", 400.0, modal_body, modal_actions)
                .into_any_element(),
        )
    }
}
