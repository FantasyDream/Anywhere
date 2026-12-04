use super::*;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

fn clipboard_color_strings(color: gpui_kit::Hsla) -> [String; 2] {
    let ink = gpui_kit::Rgba::from(color);
    let [red, green, blue] = [ink.r, ink.g, ink.b].map(|value| (value * 255.).round() as u8);
    let alpha = (ink.a * 255.).round() as u8;
    let hex = if alpha == 255 {
        format!("#{red:02X}{green:02X}{blue:02X}")
    } else {
        format!("#{red:02X}{green:02X}{blue:02X}{alpha:02X}")
    };
    let rgb = if alpha == 255 {
        format!("rgb({red}, {green}, {blue})")
    } else {
        format!("rgba({red}, {green}, {blue}, {:.3})", ink.a)
    };
    [hex, rgb]
}

impl LauncherView {
    pub(in crate::launcher::view) fn render_clipboard(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let show_inspector = window.viewport_size().width >= px(metrics::INSPECTOR_MIN_WIDTH / 0.4);
        self.clipboard.controls.narrow_layout = !show_inspector;
        if show_inspector || self.clipboard.controls.detail_overlay_open {
            self.sync_clipboard_inspector(cx);
        }
        let body = self.render_clipboard_results(show_inspector, cx);
        let detail_overlay = (!show_inspector && self.clipboard.controls.detail_overlay_open)
            .then(|| self.clipboard.model.selected_item().cloned())
            .flatten()
            .map(|item| self.render_clipboard_detail_modal(item, cx));
        let panel = self
            .clipboard
            .model
            .actions_open
            .then(|| self.render_clipboard_actions_panel(show_inspector, cx));
        let actions = if self.clipboard.model.actions_open
            || self.clipboard.model.selected_item().is_some()
        {
            components::page_actions_button(
                "clipboard-page-actions",
                l10n::actions(self.locale),
                self.clipboard.model.actions_open,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if this.clipboard.model.actions_open {
                    this.close_clipboard_actions(cx);
                } else if let Some(id) = this.clipboard.model.selected_item().map(|item| item.id) {
                    this.open_clipboard_actions(id, cx);
                }
            }))
        } else {
            components::page_refresh_button("clipboard-refresh", self.locale)
                .disabled(self.clipboard.model.loading)
                .on_click(cx.listener(|this, _, _, cx| this.request_clipboard_search(cx)))
        };
        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .child(self.clipboard_filter_menu(cx))
            .child(actions);
        let page = self
            .render_page_shell_with_trailing(
                SharedString::from(l10n::clipboard_history(self.locale)),
                SharedString::default(),
                self.clipboard
                    .editor()
                    .map(|input| (input, "clipboard-search", l10n::search_history(self.locale))),
                body,
                Some(toolbar.into_any_element()),
                cx,
            )
            .into_any_element();
        div()
            .id("clipboard-surface")
            .key_context("Clipboard")
            .track_focus(&self.surface_focus_handle)
            .on_action(cx.listener(Self::on_action_toggle_preview))
            .on_action(cx.listener(Self::on_action_close_preview_to_editor))
            .on_action(cx.listener(Self::on_action_toggle_object_actions))
            .on_action(cx.listener(Self::on_action_refresh_page))
            .on_action(cx.listener(Self::on_action_focus_search))
            .size_full()
            .relative()
            .child(page)
            .when_some(detail_overlay, |page, detail| page.child(detail))
            .when_some(panel, |page, panel| {
                page.child(self.render_action_overlay(panel, cx))
            })
            .when_some(self.clipboard.model.delete_pending, |page, id| {
                page.child(self.render_clipboard_delete_confirmation(id, window, cx))
            })
            .into_any_element()
    }

    fn render_clipboard_results(&self, show_inspector: bool, cx: &mut Context<Self>) -> AnyElement {
        let visible_len = self.clipboard.model.visible_len();
        if visible_len == 0 {
            let title = if self.clipboard.model.loading {
                l10n::loading(self.locale)
            } else if self.clipboard.model.query.trim().is_empty()
                && self.clipboard.model.kind_filter == ClipboardKindFilter::All
            {
                l10n::no_saved_entries(self.locale)
            } else {
                l10n::no_matching_entries(self.locale)
            };
            let detail = (!self.clipboard.model.loading
                && self.clipboard.model.query.trim().is_empty()
                && self.clipboard.model.kind_filter == ClipboardKindFilter::All)
                .then(|| {
                    if self
                        .clipboard
                        .model
                        .status
                        .as_ref()
                        .is_some_and(|status| status.recording)
                    {
                        l10n::newly_copied_items_will_appear_here_refresh(self.locale)
                    } else {
                        l10n::manage_recording_in_settings_clipboard(self.locale)
                    }
                });
            if self.clipboard.model.loading {
                components::loading_state(title).into_any_element()
            } else {
                components::empty_state(IconName::Clock3, title, detail).into_any_element()
            }
        } else {
            let list = div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .relative()
                .child(
                    gpui_kit::uniform_list(
                        "clipboard-history-list",
                        visible_len,
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|index| this.render_clipboard_list_row(index, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .size_full()
                    .px(px(metrics::LIST_PADDING_X))
                    .track_scroll(&self.clipboard.scroll),
                )
                .vertical_scrollbar(&self.clipboard.scroll_base());
            let inspector = self
                .clipboard
                .model
                .selected_item()
                .filter(|_| show_inspector)
                .cloned()
                .map(|item| self.render_clipboard_inspector(item, false, cx));
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(list)
                .when_some(inspector, |container, inspector| {
                    container
                        .child(
                            div()
                                .w(px(metrics::DIVIDER_WIDTH))
                                .h_full()
                                .bg(theme::divider()),
                        )
                        .child(inspector)
                })
                .into_any_element()
        }
    }

    fn clipboard_filter_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let locale = self.locale;
        let selected = self.clipboard.model.kind_filter;
        let owner = cx.weak_entity();
        let label = |filter| match filter {
            ClipboardKindFilter::All => l10n::all_types(locale),
            ClipboardKindFilter::Text => l10n::text(locale),
            ClipboardKindFilter::Image => l10n::images(locale),
            ClipboardKindFilter::File => l10n::files(locale),
        };
        let filters = [
            ClipboardKindFilter::All,
            ClipboardKindFilter::Text,
            ClipboardKindFilter::Image,
            ClipboardKindFilter::File,
        ]
        .map(|filter| (filter, label(filter)));
        Button::new("clipboard-kind-filters")
            .secondary()
            .label(label(selected))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (filter, label) in &filters {
                    let filter = *filter;
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(filter == selected)
                            .on_click(move |_, window, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    this.clipboard.model.set_kind_filter(filter);
                                    this.clipboard.focus_input(window, cx);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn render_clipboard_inspector(
        &self,
        item: crate::host::ClipboardItem,
        full_width: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let swatch = detect_color_swatch(&item.summary);
        let kind_label = components::clipboard_kind_label(self.locale, &item.kind);
        let relative = format_relative_time(item.copied_at_ms, current_unix_ms(), self.locale);
        let size = format_byte_count(item.byte_count);
        let item_id = item.id;
        let scroll = &self.clipboard.controls.inspector_scroll;
        let inspector = self
            .clipboard
            .controls
            .inspector
            .as_ref()
            .filter(|inspector| inspector.item_id == item_id);
        let body = inspector
            .and_then(state::ClipboardInspector::body)
            .unwrap_or(item.summary.as_str());
        let code = body.lines().nth(1).is_some()
            && (body.trim_start().starts_with(['{', '[', '$', '>'])
                || body
                    .lines()
                    .take(40)
                    .any(|line| line.starts_with("    ") || line.starts_with('\t')));
        let color_values = swatch.map(clipboard_color_strings);
        div()
            .id("clipboard-preview-inspector")
            .when(!full_width, |panel| panel.w_2_5().h_full().flex_none())
            .when(full_width, |panel| {
                panel
                    .w_full()
                    .max_h(px(380. * self.reading_scale()))
                    .rounded(px(metrics::CONTROL_RADIUS))
            })
            .min_w_0()
            .flex()
            .flex_col()
            .p(px(metrics::SPACE_MD))
            .gap(px(metrics::SPACE_SM))
            .when_some(swatch, |panel, color| {
                panel.child(
                    div()
                        .h(px(metrics::ROW_HEIGHT_COMFORTABLE))
                        .w_full()
                        .rounded(px(metrics::CONTROL_RADIUS))
                        .bg(color)
                        .border(px(metrics::DIVIDER_WIDTH))
                        .border_color(theme::control_border()),
                )
            })
            .when_some(color_values, |panel, values| {
                panel.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(metrics::SPACE_XS))
                        .children(values.into_iter().enumerate().map(|(index, value)| {
                            Button::new(SharedString::from(format!("clipboard-copy-color-{index}")))
                                .secondary()
                                .icon(IconName::Copy)
                                .label(value.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.copy_text_with_feedback(value.clone(), cx);
                                }))
                        })),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .bg(theme::editor_surface())
                    .border(px(metrics::DIVIDER_WIDTH))
                    .border_color(theme::border())
                    .child(
                        div()
                            .id("clipboard-inspector-scroll")
                            .test_support()
                            .size_full()
                            .track_scroll(scroll)
                            .overflow_y_scroll()
                            .p(px(metrics::SPACE_SM))
                            .whitespace_normal()
                            .text_size(px(metrics::LABEL_SIZE))
                            .line_height(px(metrics::LABEL_SIZE * metrics::BODY_LINE_HEIGHT))
                            .when(code, |text| text.font_family(fonts::FONT_MONO))
                            .text_color(theme::primary())
                            .children(body.split('\n').map(|line| {
                                // Keep explicit line boundaries while wrapping each line to the inspector.
                                div().child(SharedString::from(if line.is_empty() {
                                    " "
                                } else {
                                    line
                                }))
                            })),
                    )
                    .vertical_scrollbar(scroll),
            )
            .when_some(
                inspector.filter(|state| state.pages.len() > 1),
                |panel, state| {
                    panel.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(metrics::SPACE_XS))
                            .children(
                                [(-1, IconName::ChevronLeft), (1, IconName::ChevronRight)]
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (step, icon))| {
                                        let page = state.selected_page.saturating_add_signed(step);
                                        let label = l10n::clipboard_preview_page(
                                            self.locale,
                                            (page + 1) as i64,
                                        );
                                        Button::new(SharedString::from(format!(
                                            "clipboard-inspector-page-{index}"
                                        )))
                                        .ghost()
                                        .icon(icon)
                                        .accessibility_label(label.clone())
                                        .tooltip(label)
                                        .disabled(
                                            page == state.selected_page
                                                || page >= state.pages.len(),
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(state) =
                                                    this.clipboard.controls.inspector.as_mut()
                                                {
                                                    if state.item_id == item_id
                                                        && page < state.pages.len()
                                                    {
                                                        state.selected_page = page;
                                                        this.clipboard
                                                            .controls
                                                            .inspector_scroll
                                                            .set_offset(gpui_kit::point(
                                                                px(0.),
                                                                px(0.),
                                                            ));
                                                        cx.notify();
                                                    }
                                                }
                                            }),
                                        )
                                    }),
                            ),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(metrics::SPACE_SM))
                    .caption_text()
                    .text_color(theme::muted())
                    .child(kind_label)
                    .when(!size.is_empty(), |meta| meta.child(format!("· {size}")))
                    .when(!relative.is_empty(), |meta| {
                        meta.child(format!("· {relative}"))
                    }),
            )
            .when(full_width, |panel| {
                panel.child(
                    Button::new(format!("clipboard-inspector-preview-{item_id}"))
                        .secondary()
                        .label(l10n::preview(self.locale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.select_clipboard_item(item_id) {
                                this.preview_selected_clipboard(cx);
                            }
                        })),
                )
            })
    }

    fn render_clipboard_detail_modal(
        &self,
        item: crate::host::ClipboardItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.reading_scale();
        let close = Button::new("clipboard-detail-close")
            .primary()
            .label(l10n::close(self.locale))
            .on_click(cx.listener(|this, _, _, cx| {
                this.clipboard.controls.detail_overlay_open = false;
                cx.notify();
            }));
        let inspector = self.render_clipboard_inspector(item, true, cx);
        let actions = div().flex().justify_end().child(close);
        components::modal_frame(
            "clipboard-detail-modal",
            metrics::MODAL_WIDTH_PICKER * scale.max(1.0),
            div().p(px(metrics::SPACE_MD)).child(inspector),
            actions,
        )
        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            this.clipboard.controls.detail_overlay_open = false;
            cx.notify();
        }))
        .into_any_element()
    }

    fn render_clipboard_actions_panel(
        &self,
        show_inspector: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.reading_scale();
        let target = self.clipboard.model.action_target.and_then(|id| {
            self.clipboard
                .model
                .items()
                .iter()
                .find(|item| item.id == id)
        });
        let title = target
            .map(|item| item.summary.clone())
            .unwrap_or_else(|| l10n::actions(self.locale));
        let preview_key = crate::platform::primary_shortcut_label("Y");
        let refresh_key = crate::platform::primary_shortcut_label("R");
        let mut entries = vec![
            (0usize, IconName::Copy, l10n::copy(self.locale)),
            (1usize, IconName::Eye, l10n::preview(self.locale)),
            (2usize, IconName::Trash, l10n::delete_entry(self.locale)),
            (3usize, IconName::RefreshCw, l10n::refresh(self.locale)),
        ];
        if !show_inspector && target.is_some() {
            entries.push((4usize, IconName::Info, l10n::details(self.locale)));
        }
        components::action_popover_scaled("clipboard-actions", title, scale)
            .debug_selector(|| "clipboard-actions".into())
            .children(
                entries
                    .into_iter()
                    .filter(|(index, _, _)| {
                        target.is_some() || *index == Self::clipboard_refresh_action(self.screen)
                    })
                    .map(|(index, icon, label)| {
                        components::action_popover_row_scaled(
                            format!("clipboard-action-row-{index}"),
                            label,
                            icon,
                            self.clipboard.model.action_selected == index,
                            true,
                            match index {
                                1 => Some(preview_key.as_str()),
                                3 => Some(refresh_key.as_str()),
                                _ => None,
                            },
                            scale,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.execute_clipboard_action(index, cx)
                        }))
                    }),
            )
            .into_any_element()
    }

    pub(super) fn clipboard_copy_button(
        &self,
        id: String,
        item_id: i64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let label = l10n::copy(self.locale);
        components::primary_row_action_at(id, label.clone(), self.reading_scale())
            .test_support()
            .tooltip(components::text_tooltip(l10n::shortcut_hint(
                self.locale,
                &label,
                "↵",
            )))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.select_clipboard_item(item_id) {
                    this.copy_selected_clipboard(cx);
                }
            }))
    }

    pub(super) fn clipboard_leading_visual(
        item: &crate::host::ClipboardItem,
        selected: bool,
    ) -> AnyElement {
        if let Some(swatch) = detect_color_swatch(&item.summary) {
            return div()
                .size(px(metrics::ROW_ICON_SLOT))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(metrics::ICON_PLATE_RADIUS))
                .border(px(metrics::DIVIDER_WIDTH))
                .border_color(theme::control_border())
                .child(
                    div()
                        .size(px(metrics::COLOR_SWATCH_SIZE))
                        .rounded(px(metrics::SPACE_XS))
                        .bg(swatch)
                        .border(px(metrics::DIVIDER_WIDTH))
                        .border_color(theme::control_border()),
                )
                .into_any_element();
        }
        components::row_leading_icon(components::clipboard_kind_icon(&item.kind), selected)
            .into_any_element()
    }

    pub(super) fn clipboard_item_metadata(
        locale: Locale,
        item: &crate::host::ClipboardItem,
        copied: bool,
        compact: bool,
    ) -> String {
        if copied {
            return l10n::copied(locale);
        }
        let kind = components::clipboard_kind_label(locale, &item.kind);
        let time = {
            let relative = format_relative_time(item.copied_at_ms, current_unix_ms(), locale);
            if relative.is_empty() {
                components::clipboard_copy_date(item.copied_at_ms, compact)
            } else {
                relative
            }
        };
        let mut parts = vec![kind];
        if !time.is_empty() {
            parts.push(time);
        }
        if item.byte_count > 0 {
            parts.push(format_byte_count(item.byte_count));
        }
        parts.join(" · ")
    }

    fn render_clipboard_list_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.clipboard.model.visible_item(index) else {
            return div().into_any_element();
        };
        let selected = self.clipboard.model.browsing && self.clipboard.model.selected == index;
        let item_id = item.id;
        let summary = SharedString::from(item.summary.clone());
        let copied = selected && self.clipboard.model.copied_item == Some(item_id);
        let metadata = Self::clipboard_item_metadata(self.locale, item, copied, false);
        let scale = self.reading_scale();
        let leading = Self::clipboard_leading_visual(item, selected);
        let mut row = components::ListRow::new(format!("clipboard-item-{item_id}"))
            .density(components::RowDensity::Comfortable)
            .text_scale(scale)
            .selected(selected)
            .aria_label(summary.clone())
            .leading(leading)
            .title(summary.clone())
            .title_id(format!("clipboard-title-{item_id}"))
            .title_tooltip(summary)
            .title_highlight_query(self.clipboard.model.query.clone())
            .subtitle(metadata)
            .subtitle_color(if copied {
                theme::success()
            } else {
                theme::muted()
            });
        if selected {
            row = row.trailing(
                div()
                    .pl(px(metrics::SPACE_XS))
                    .child(self.clipboard_copy_button(
                        format!("clipboard-copy-{item_id}"),
                        item_id,
                        cx,
                    )),
            );
        }
        row.build()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.select_clipboard_row(index, window, cx);
                }),
            )
            .on_double_click(cx.listener(move |this, _, _, cx| {
                this.clipboard.model.selected = index;
                this.clipboard.model.browsing = true;
                this.copy_selected_clipboard(cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    this.open_clipboard_actions(item_id, cx);
                }),
            )
            .test_support()
            .into_any_element()
    }
}
