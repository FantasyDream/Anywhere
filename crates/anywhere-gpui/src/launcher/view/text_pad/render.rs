use super::*;
use gpui_kit::component::input::Textarea;

impl LauncherView {
    pub(in crate::launcher::view) fn render_text_pad(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.reading_scale();
        let has_text = self.text_pad.model.bytes != 0;
        let _ = self.text_pad.ensure_active_editor(window, cx);
        let scope_label = if self.kind == ViewKind::ToolWindow {
            l10n::text_pad_window_copy_scope(self.locale)
        } else {
            l10n::text_pad_session_scope(self.locale)
        };
        let clear = Button::new("text-pad-clear")
            .ghost()
            .small()
            .icon(IconName::Eraser)
            .disabled(!has_text)
            .accessibility_label(l10n::clear_label(self.locale))
            .tooltip(l10n::clear_label(self.locale))
            .on_click(cx.listener(|this, _, window, cx| {
                this.text_pad.clear_draft(window, cx);
                this.text_pad.focus_editor(window, cx);
                cx.notify();
            }));
        let trailing = div()
            .row_centered(metrics::SPACE_XS)
            .child(clear)
            .child(self.render_text_pad_actions(has_text, cx))
            .into_any_element();

        let editor_container = self.render_text_pad_editor_container(scale, cx);
        let stats = if self.locale == Locale::Zh {
            format!(
                "{} 字符 · {} 行 · {} B",
                self.text_pad.model.chars, self.text_pad.model.lines, self.text_pad.model.bytes
            )
        } else {
            format!(
                "{} chars · {} lines · {} B",
                self.text_pad.model.chars, self.text_pad.model.lines, self.text_pad.model.bytes
            )
        };
        let left_footer = div()
            .text_size(px(metrics::LABEL_SIZE * scale))
            .text_color(theme::secondary())
            .child(stats)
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
            .flex_col();
        if let Some(tabs) = self.render_text_pad_tabs(scale, window, cx) {
            body = body.child(tabs);
        }
        let body = body
            .child(editor_container)
            .child(footer)
            .into_any_element();

        let page = self
            .render_page_shell_with_trailing(
                SharedString::from(l10n::text_pad_title(self.locale)),
                SharedString::from(scope_label),
                None,
                body,
                Some(trailing),
                cx,
            )
            .into_any_element();

        let mut root = self.render_tool_surface("text-pad-surface", "TextPad", page, None, cx);
        if let Some(modal) = self.render_text_pad_modal(scale, cx) {
            root = root.child(modal);
        }
        root.into_any_element()
    }

    fn render_text_pad_actions(&self, has_text: bool, cx: &mut Context<Self>) -> Div {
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
        actions
            .child(
                components::flat_pill_button("text-pad-sample")
                    .small()
                    .label(l10n::load_sample(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.insert_text_pad_sample(window, cx);
                    })),
            )
            .child(
                components::flat_primary_pill_button("text-pad-copy")
                    .small()
                    .icon(IconName::Copy)
                    .disabled(!has_text)
                    .label(l10n::copy(self.locale))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.copy_text_pad(cx);
                    })),
            )
    }

    fn render_text_pad_editor_container(&self, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = self.text_pad.editor() else {
            return div()
                .flex_1()
                .min_h_0()
                .bg(theme::content_surface())
                .into_any_element();
        };
        let editor_for_paste = editor.clone();
        let weak_for_paste = cx.weak_entity();
        let editor_for_key = editor.clone();
        let weak_for_key = cx.weak_entity();
        let textarea = Textarea::new(editor)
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
            .on_paste(move |item, _, cx| {
                let Some(inserted) = item.text() else {
                    return false;
                };
                let exceeds = editor_for_paste.read_with(cx, |state, _| {
                    super::editor_would_exceed_limit(state, inserted.len())
                });
                if exceeds {
                    let _ = weak_for_paste.update(cx, |this, cx| {
                        this.notify_text_pad_limit_exceeded(cx);
                    });
                    return true;
                }
                false
            });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme::content_surface())
            .capture_key_down(move |event, _, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.platform || modifiers.control || modifiers.alt {
                    return;
                }
                let key = event.keystroke.key.as_str();
                let inserted_bytes = if matches!(key, "enter" | "return" | "tab") {
                    Some(1usize)
                } else if event.prefer_character_input {
                    Some(
                        event
                            .keystroke
                            .key_char
                            .as_deref()
                            .map_or(key.len(), str::len),
                    )
                } else {
                    None
                };
                let Some(inserted_bytes) = inserted_bytes else {
                    return;
                };
                let exceeds = editor_for_key.read_with(cx, |state, _| {
                    !state.is_composing() && super::editor_would_exceed_limit(state, inserted_bytes)
                });
                if exceeds {
                    cx.stop_propagation();
                    let _ = weak_for_key.update(cx, |this, cx| {
                        this.notify_text_pad_limit_exceeded(cx);
                    });
                }
            })
            .child(textarea)
            .into_any_element()
    }

    fn render_text_pad_tabs(
        &mut self,
        scale: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.text_pad.model.drafts.len() < 2 {
            return None;
        }
        let tabs_focus = self.text_pad.ensure_tabs_focus(cx);
        let tabs_focused = tabs_focus.is_focused(window);
        let mut strip = div()
            .id("text-pad-tabs")
            .test_support()
            .track_focus(&tabs_focus)
            .h(px(metrics::PAGE_TOOLBAR_HEIGHT))
            .flex_none()
            .px(px(metrics::SPACE_XL))
            .pt(px(metrics::SPACE_SM))
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .overflow_x_scroll()
            .track_scroll(&self.text_pad.tab_scroll);
        for (index, draft) in self.text_pad.model.drafts.iter().enumerate() {
            let id = draft.id;
            let active = index == self.text_pad.model.active;
            let title = l10n::text_pad_draft_tab(self.locale, (index + 1) as i64);
            let tab_bg = if active {
                theme::selected()
            } else {
                theme::transparent()
            };
            let tab_border = if active && tabs_focused {
                theme::focus_ring()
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
                .flex_none()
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
                    this.select_text_pad_draft(id, true, window, cx);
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
                    .flex_none()
                    .rounded(px(metrics::PILL_RADIUS))
                    .border(px(metrics::FOCUS_BORDER_WIDTH))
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

    fn render_text_pad_modal(&mut self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(target_id) = self.text_pad.model.confirm_close_tab {
            let tab_index = self
                .text_pad
                .model
                .drafts
                .iter()
                .position(|draft| draft.id == target_id)
                .map_or(1, |idx| idx + 1);
            let focus = self.text_pad.ensure_modal_focus(cx);
            let (cancel_focus, copy_focus, discard_focus) = (
                focus.cancel.clone(),
                focus.copy.clone(),
                focus.discard.clone(),
            );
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
                .items_center()
                .child(components::dialog_navigation_hint(
                    self.locale,
                    self.reading_scale(),
                ))
                .child(
                    Button::new("text-pad-close-tab-cancel")
                        .ghost()
                        .track_focus(&cancel_focus)
                        .accessibility_label(l10n::cancel(self.locale))
                        .label(l10n::cancel(self.locale))
                        .child(components::keycap_scaled("Esc", self.reading_scale()))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_close_text_pad_tab(window, cx);
                        })),
                )
                .child(
                    Button::new("text-pad-close-tab-copy")
                        .secondary()
                        .track_focus(&copy_focus)
                        .label(l10n::copy(self.locale))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.copy_and_close_text_pad_tab(window, cx);
                        })),
                )
                .child(
                    Button::new("text-pad-close-tab-confirm")
                        .danger()
                        .rounded(px(metrics::PILL_RADIUS))
                        .border(px(metrics::CONTROL_BORDER_WIDTH))
                        .border_color(theme::danger())
                        .track_focus(&discard_focus)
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
        let pending = self.text_pad.model.pending_leave;
        let pending_count = pending.map_or(1, |state| state.pending_count);
        let target_id =
            pending.map_or_else(|| self.text_pad.active_draft_id(), |state| state.target_id);
        let tab_index = self
            .text_pad
            .model
            .drafts
            .iter()
            .position(|draft| draft.id == target_id)
            .map_or(1, |idx| idx + 1);
        let title = if pending_count >= 2 {
            l10n::text_pad_discard_pending_title(
                self.locale,
                pending_count as i64,
                tab_index as i64,
            )
        } else {
            l10n::text_pad_discard_title(self.locale)
        };
        let focus = self.text_pad.ensure_modal_focus(cx);
        let (cancel_focus, copy_focus, discard_focus) = (
            focus.cancel.clone(),
            focus.copy.clone(),
            focus.discard.clone(),
        );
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
                    .child(title),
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
            .items_center()
            .child(components::dialog_navigation_hint(
                self.locale,
                self.reading_scale(),
            ))
            .child(
                Button::new("text-pad-discard-cancel")
                    .ghost()
                    .track_focus(&cancel_focus)
                    .accessibility_label(l10n::cancel(self.locale))
                    .label(l10n::cancel(self.locale))
                    .child(components::keycap_scaled("Esc", self.reading_scale()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_discard_text_pad(window, cx);
                    })),
            )
            .child(
                Button::new("text-pad-discard-copy")
                    .secondary()
                    .track_focus(&copy_focus)
                    .label(l10n::copy(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.copy_and_advance_text_pad_discard(window, cx);
                    })),
            )
            .child(
                Button::new("text-pad-discard-confirm")
                    .danger()
                    .rounded(px(metrics::PILL_RADIUS))
                    .border(px(metrics::CONTROL_BORDER_WIDTH))
                    .border_color(theme::danger())
                    .track_focus(&discard_focus)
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
