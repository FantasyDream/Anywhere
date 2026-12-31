//! Shared row rendering and pointer actions for History and Shelf.
use super::*;

pub(super) fn clipboard_display_summary(
    locale: Locale,
    item: &crate::host::ClipboardItem,
) -> String {
    if item.kind == "image" && item.summary.trim().eq_ignore_ascii_case("image") {
        components::clipboard_kind_label(locale, &item.kind)
    } else {
        item.summary.clone()
    }
}

fn clipboard_action_toggle_closes(
    item_id: i64,
    actions_open: bool,
    action_target: Option<i64>,
) -> bool {
    actions_open && action_target == Some(item_id)
}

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
        let display_summary = clipboard_display_summary(self.locale, item);
        let summary = SharedString::from(display_summary);
        let (row_id, title_prefix, button_prefix, density) = if shelf {
            (
                "clipboard-shelf-item",
                "shelf-title",
                "shelf-actions",
                components::RowDensity::Compact,
            )
        } else {
            (
                "clipboard-item",
                "clipboard-title",
                "clipboard-actions",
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
            // Summaries can be truncated. Use the prefix only for prominence,
            // keeping the full text handoff available through the actions menu.
            let show_json = !shelf
                && item_supports_json_workspace(item)
                && item.summary.trim_start().starts_with(['{', '[']);
            row = row.trailing(
                div()
                    .pl(px(metrics::SPACE_XS))
                    .row_centered(metrics::SPACE_XS)
                    .when(show_json, |actions| {
                        actions.child(self.render_row_shortcut_action(
                            format!("clipboard-open-json-{item_id}"),
                            l10n::open_in_json_workspace(self.locale),
                            None,
                            move |this, _, _, cx| {
                                if this.screen == screen && this.select_clipboard_item(item_id) {
                                    this.open_clipboard_item_in_json_workspace(item_id, cx);
                                }
                            },
                            cx,
                        ))
                    })
                    .child(self.render_row_shortcut_action(
                        format!("{button_prefix}-{item_id}"),
                        l10n::actions(self.locale),
                        Some(SharedString::from(crate::platform::primary_shortcut_label(
                            "K",
                        ))),
                        move |this, _, _, cx| {
                            if this.screen == screen && this.select_clipboard_item(item_id) {
                                if clipboard_action_toggle_closes(
                                    item_id,
                                    this.clipboard.model.actions_open,
                                    this.clipboard.model.action_target,
                                ) {
                                    this.close_clipboard_actions(cx);
                                } else {
                                    this.open_clipboard_actions(item_id, cx);
                                }
                            }
                        },
                        cx,
                    )),
            );
        } else if shelf && self.show_quick_indices && index < 9 {
            row = row.trailing(
                div()
                    .flex_none()
                    .pl(px(metrics::SPACE_XS))
                    .text_size(px(metrics::CAPTION_SIZE * self.reading_scale()))
                    .text_color(theme::muted())
                    .child(crate::platform::primary_shortcut_label(
                        &(index + 1).to_string(),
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

    fn clipboard_leading_visual(item: &crate::host::ClipboardItem, selected: bool) -> AnyElement {
        if let Some(swatch) = detect_color_swatch(&item.summary) {
            return components::row_leading_tile(
                selected,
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

#[cfg(test)]
mod tests {
    use super::clipboard_action_toggle_closes;

    #[test]
    fn row_actions_toggle_only_the_open_target() {
        assert!(clipboard_action_toggle_closes(7, true, Some(7)));
        assert!(!clipboard_action_toggle_closes(8, true, Some(7)));
        assert!(!clipboard_action_toggle_closes(7, false, Some(7)));
    }
}
