//! Shared row rendering and pointer actions for History and Shelf.
use super::*;

impl LauncherView {
    pub(super) fn render_clipboard_row(
        &self,
        screen: Screen,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shelf = screen == Screen::ClipboardShelf;
        let Some(item) = self.clipboard.model.visible_item(index) else {
            return div().into_any_element();
        };
        let item_id = item.id;
        let selected = self.clipboard.model.browsing && self.clipboard.model.selected == index;
        let copied = selected && self.clipboard.model.copied_item == Some(item_id);
        let summary = SharedString::from(item.summary.clone());
        let (row_id, title_prefix, button_prefix, density) = if shelf {
            (
                "clipboard-shelf-item",
                "shelf-title",
                "shelf-copy",
                components::RowDensity::Compact,
            )
        } else {
            (
                "clipboard-item",
                "clipboard-title",
                "clipboard-copy",
                components::RowDensity::Comfortable,
            )
        };
        let mut row = components::ListRow::new(format!("{row_id}-{item_id}"))
            .density(density)
            .text_scale(self.reading_scale())
            .selected(selected)
            .aria_label(summary.clone())
            .leading(Self::clipboard_leading_visual(item, selected))
            .title(summary.clone())
            .title_id(format!("{title_prefix}-{item_id}"))
            .title_tooltip(summary)
            .title_highlight_query(self.clipboard.model.query.clone())
            .subtitle(Self::clipboard_item_metadata(
                self.locale,
                item,
                copied,
                shelf,
            ))
            .subtitle_color(if copied {
                theme::success()
            } else {
                theme::muted()
            });
        if selected {
            row = row.trailing(
                div()
                    .pl(px(metrics::SPACE_XS))
                    .flex()
                    .items_center()
                    .when(shelf, |actions| {
                        actions.child(self.shelf_more_button(item_id, cx))
                    })
                    .child(self.clipboard_copy_button(
                        format!("{button_prefix}-{item_id}"),
                        screen,
                        item_id,
                        cx,
                    )),
            );
        }
        row.build()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.select_clipboard_row(screen, index, item_id, window, cx);
                }),
            )
            .on_double_click(cx.listener(move |this, _, _, cx| {
                if this.select_rendered_clipboard_item(screen, index, item_id) {
                    this.copy_selected_clipboard(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    if this.is_current_clipboard_row(screen, index, item_id) {
                        this.open_clipboard_actions(item_id, cx);
                    }
                }),
            )
            .test_support()
            .into_any_element()
    }

    fn shelf_more_button(&self, item_id: i64, cx: &Context<Self>) -> impl IntoElement {
        let scale = self.reading_scale();
        let label = l10n::actions(self.locale);
        components::row_action_button_scaled(format!("shelf-more-{item_id}"), label.clone(), scale)
            .test_support()
            .tooltip(components::text_tooltip(l10n::shortcut_hint(
                self.locale,
                &label,
                &crate::platform::primary_shortcut_label("K"),
            )))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.screen == Screen::ClipboardShelf {
                    this.open_clipboard_actions(item_id, cx);
                }
            }))
            .child(
                Icon::new(IconName::Ellipsis)
                    .size(px(metrics::ICON_SIZE * scale))
                    .text_color(theme::result_ink(true)),
            )
    }

    fn clipboard_copy_button(
        &self,
        id: String,
        screen: Screen,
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
                if this.screen == screen && this.select_clipboard_item(item_id) {
                    this.copy_selected_clipboard(cx);
                }
            }))
    }

    fn clipboard_leading_visual(item: &crate::host::ClipboardItem, selected: bool) -> AnyElement {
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

    fn clipboard_item_metadata(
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
}
