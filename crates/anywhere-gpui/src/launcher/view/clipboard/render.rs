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
        if show_inspector && self.clipboard.controls.narrow_layout {
            self.clipboard.controls.detail_overlay_open = false;
        }
        self.clipboard.controls.narrow_layout = !show_inspector;
        if show_inspector
            || self.clipboard.controls.detail_overlay_open
            || self.clipboard.model.delete_pending.is_some()
        {
            self.sync_clipboard_inspector(cx);
        }
        self.clipboard.controls.sync_thumbnail_atlas(window);
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.render_clipboard_results(show_inspector, cx))
            .into_any_element();
        let detail_overlay = (!show_inspector && self.clipboard.controls.detail_overlay_open)
            .then(|| self.clipboard.model.selected_item().cloned())
            .flatten()
            .map(|item| self.render_clipboard_detail_modal(item, cx));
        let panel = self
            .clipboard
            .model
            .actions_open
            .then(|| self.render_clipboard_actions_panel(window, cx));
        let refresh_label = l10n::refresh(self.locale);
        let refresh = components::flat_pill_button("clipboard-refresh")
            .icon(IconName::RefreshCw)
            .accessibility_label(refresh_label.clone())
            .tooltip(l10n::shortcut_hint(
                self.locale,
                &refresh_label,
                &crate::platform::primary_shortcut_label("R"),
            ))
            .disabled(self.clipboard.model.loading)
            .on_click(cx.listener(|this, _, _, cx| this.request_clipboard_search(cx)));
        let toolbar = div()
            .row_centered(metrics::SPACE_XS)
            .child(self.clipboard_filter_menu(cx))
            .child(refresh);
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
        self.render_tool_surface("clipboard-surface", "Clipboard", page, None, cx)
            .when_some(panel, |surface, panel| surface.child(panel))
            .on_action(cx.listener(Self::on_action_toggle_preview))
            .on_action(cx.listener(Self::on_action_close_preview_to_editor))
            .when_some(detail_overlay, |page, detail| page.child(detail))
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
            let list = self.render_scrollable_uniform_list(
                "clipboard-history-list",
                visible_len,
                &self.clipboard.scroll,
                cx,
                |this, index, cx| this.render_clipboard_row(Screen::Clipboard, index, cx),
            );
            let inspector = self
                .clipboard
                .model
                .selected_item()
                .filter(|_| show_inspector)
                .cloned()
                .map(|item| {
                    self.render_clipboard_inspector(item, false, cx)
                        .test_support()
                });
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
            ClipboardKindFilter::Link => components::clipboard_kind_label(locale, "link"),
            ClipboardKindFilter::Image => l10n::images(locale),
            ClipboardKindFilter::File => l10n::files(locale),
        };
        let filters = [
            ClipboardKindFilter::All,
            ClipboardKindFilter::Text,
            ClipboardKindFilter::Link,
            ClipboardKindFilter::Image,
            ClipboardKindFilter::File,
        ]
        .map(|filter| (filter, label(filter)));
        components::flat_pill_button("clipboard-kind-filters")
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
                                    if this.clipboard.model.actions_open {
                                        this.close_clipboard_actions(cx);
                                    }
                                    this.clipboard.controls.detail_overlay_open = false;
                                    if this.preview.open {
                                        this.close_preview(cx);
                                    }
                                    if this.clipboard.model.browsing {
                                        this.reveal_result_row(this.clipboard.model.selected);
                                    }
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
        let item_id = item.id;
        let scroll = &self.clipboard.controls.inspector_scroll;
        let inspector = self
            .clipboard
            .controls
            .inspector
            .as_ref()
            .filter(|inspector| inspector.item_id == item_id);
        let thumbnail = inspector.and_then(|state| state.thumbnail.as_ref());
        let display_summary = rows::clipboard_display_summary(self.locale, &item);
        let body = inspector
            .and_then(state::ClipboardInspector::body)
            .filter(|text| !(item.kind == "image" && text.trim().eq_ignore_ascii_case("image")))
            .unwrap_or(display_summary.as_str());
        let code = body.lines().nth(1).is_some()
            && (body.trim_start().starts_with(['{', '[', '$', '>'])
                || body
                    .lines()
                    .take(40)
                    .any(|line| line.starts_with("    ") || line.starts_with('\t')));
        let swatch = detect_color_swatch(&item.summary);
        let color_values = swatch.map(clipboard_color_strings);
        let pager = inspector
            .filter(|state| state.pages.len() > 1)
            .map(|state| (state.selected_page, state.pages.len()));
        // Never hide additional text or pages based on the abbreviated row summary.
        let pure_color_preview = swatch.is_some()
            && inspector.is_some_and(|state| {
                state.pages.len() == 1 && state.body().and_then(detect_color_swatch) == swatch
            });
        div()
            .id("clipboard-preview-inspector")
            .bg(theme::content_surface())
            .when(!full_width, |panel| panel.w_2_5().h_full().flex_none())
            .when(full_width, |panel| {
                panel
                    .w_full()
                    .max_h(px(380. * self.reading_scale()))
                    .when(pure_color_preview, |panel| {
                        panel.h(px(metrics::INSPECTOR_MIN_WIDTH))
                    })
            })
            .min_w_0()
            .flex()
            .flex_col()
            .p(px(metrics::SPACE_MD))
            .gap(px(metrics::SPACE_SM))
            .when_some(swatch.zip(color_values), |panel, (color, values)| {
                panel.child(
                    self.render_clipboard_color_section(color, values, pure_color_preview, cx)
                        .id("clipboard-color-section")
                        .test_support(),
                )
            })
            .when(!pure_color_preview, |panel| {
                panel.child(if let Some(thumb) = thumbnail {
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .overflow_hidden()
                        .when(full_width, |area| {
                            area.flex_none().h(px(metrics::INSPECTOR_MIN_WIDTH))
                        })
                        .child(
                            img(thumb.image.clone())
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                        .into_any_element()
                } else if item.kind == "image" {
                    div()
                        .flex_1()
                        .flex()
                        .justify_center()
                        .items_center()
                        .when(full_width, |area| {
                            area.flex_none().h(px(metrics::INSPECTOR_MIN_WIDTH / 2.))
                        })
                        .child(if inspector.is_some_and(|state| state.loading) {
                            l10n::loading(self.locale)
                        } else {
                            display_summary.clone()
                        })
                        .into_any_element()
                } else {
                    Self::render_clipboard_inspector_text(body, code, scroll)
                        .id("clipboard-inspector-text-preview")
                        .test_support()
                        .into_any_element()
                })
            })
            .when_some(pager, |panel, (selected, count)| {
                panel.child(self.render_clipboard_inspector_pager(item_id, selected, count, cx))
            })
            .child(
                Self::render_clipboard_inspector_metadata(self.locale, &item, thumbnail)
                    .id("clipboard-inspector-metadata")
                    .test_support(),
            )
            .when(
                full_width
                    || (item.kind == "image"
                        && thumbnail.is_none()
                        && !inspector.is_some_and(|state| state.loading)),
                |panel| {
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
                },
            )
    }

    fn render_clipboard_color_section(
        &self,
        color: gpui_kit::Hsla,
        values: [String; 2],
        fills_available_space: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let swatch = div()
            .w_full()
            .rounded(px(metrics::CONTROL_RADIUS))
            .bg(color)
            .border(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::control_border())
            .id("clipboard-color-swatch")
            .test_support();
        div()
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_SM))
            .when(fills_available_space, |section| section.flex_1().min_h_0())
            .child(if fills_available_space {
                swatch.flex_1().min_h(px(metrics::ROW_HEIGHT_COMFORTABLE))
            } else {
                swatch.h(px(metrics::ROW_HEIGHT_COMFORTABLE))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(metrics::SPACE_XS))
                    .children(values.into_iter().enumerate().map(|(index, value)| {
                        components::flat_pill_button(SharedString::from(format!(
                            "clipboard-copy-color-{index}"
                        )))
                        .icon(IconName::Copy)
                        .label(value.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy_text_with_feedback(value.clone(), cx);
                        }))
                    })),
            )
    }

    fn render_clipboard_inspector_text(body: &str, code: bool, scroll: &ScrollHandle) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .when(code, |preview| preview.bg(theme::editor_surface()))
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
                    .when(code, |text| {
                        text.font_family(crate::platform::mono_font_family())
                    })
                    .text_color(theme::primary())
                    .children(body.split('\n').map(|line| {
                        div().child(SharedString::from(if line.is_empty() { " " } else { line }))
                    })),
            )
            .vertical_scrollbar(scroll)
    }

    fn render_clipboard_inspector_pager(
        &self,
        item_id: i64,
        selected_page: usize,
        page_count: usize,
        cx: &mut Context<Self>,
    ) -> Div {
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
                        let page = selected_page.saturating_add_signed(step);
                        let label = l10n::clipboard_preview_page(self.locale, (page + 1) as i64);
                        Button::new(SharedString::from(format!(
                            "clipboard-inspector-page-{index}"
                        )))
                        .ghost()
                        .icon(icon)
                        .accessibility_label(label.clone())
                        .tooltip(label)
                        .disabled(page == selected_page || page >= page_count)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(state) = this.clipboard.controls.inspector.as_mut() {
                                if state.item_id == item_id && page < state.pages.len() {
                                    state.selected_page = page;
                                    this.clipboard
                                        .controls
                                        .inspector_scroll
                                        .set_offset(gpui_kit::point(px(0.), px(0.)));
                                    cx.notify();
                                }
                            }
                        }))
                    }),
            )
    }

    pub(super) fn render_clipboard_inspector_metadata(
        locale: Locale,
        item: &crate::host::ClipboardItem,
        thumbnail: Option<&state::ClipboardThumbnail>,
    ) -> Div {
        let kind = components::clipboard_kind_label(locale, &item.kind);
        let size = format_byte_count(item.byte_count);
        let relative = format_relative_time(item.copied_at_ms, current_unix_ms(), locale);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(metrics::SPACE_SM))
            .caption_text()
            .text_color(theme::muted())
            .child(kind)
            .when_some(thumbnail, |meta, thumb| {
                meta.child(format!("· {}", thumb.dimensions))
            })
            .when(!size.is_empty(), |meta| meta.child(format!("· {size}")))
            .when(!relative.is_empty(), |meta| {
                meta.child(format!("· {relative}"))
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
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_clipboard_detail_overlay(window, cx);
            }));
        let inspector = self.render_clipboard_inspector(item, true, cx);
        let actions = div()
            .flex()
            .justify_end()
            .p(px(metrics::SPACE_LG))
            .child(close);
        components::modal_frame(
            "clipboard-detail-modal",
            metrics::MODAL_WIDTH_PICKER * scale.max(1.0),
            div().p(px(metrics::SPACE_MD)).child(inspector),
            actions,
        )
        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            this.close_clipboard_detail_overlay(window, cx);
        }))
        .into_any_element()
    }

    fn render_clipboard_actions_panel(
        &self,
        window: &Window,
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
            .map(|item| rows::clipboard_display_summary(self.locale, item))
            .unwrap_or_else(|| l10n::actions(self.locale));
        let preview_key = crate::platform::primary_shortcut_label("Y");
        let refresh_key = crate::platform::primary_shortcut_label("R");
        let actions = self.current_clipboard_actions();
        let edge = px(metrics::SPACE_SM);
        let viewport = window.viewport_size();
        let menu_height = px((metrics::MENU_HEADER_HEIGHT
            + metrics::MENU_ROW_HEIGHT * actions.len() as f32)
            * scale
            + 2. * metrics::CONTROL_BORDER_WIDTH);
        let scroll = self.clipboard.scroll_base();
        let anchor = target
            .and_then(|item| self.clipboard.model.visible_position(item.id))
            .and_then(|index| scroll.bounds_for_item(index));
        let max_top = (viewport.height - edge - menu_height).max(edge);
        let mut top = max_top;
        let mut right = px(metrics::SPACE_XL);
        if let Some(row) = anchor {
            // Uniform-list bounds are in content coordinates, before scrolling.
            let below = row.bottom() + scroll.offset().y + px(metrics::SPACE_XS);
            let above = row.top() + scroll.offset().y - px(metrics::SPACE_XS) - menu_height;
            top = if below <= max_top {
                below.max(edge)
            } else if above >= edge {
                above.min(max_top)
            } else {
                below.min(max_top).max(edge)
            };
            right = (viewport.width - row.right()).max(edge);
        }
        let menu = components::action_popover_scaled("clipboard-actions", title, scale)
            .test_support()
            .debug_selector(|| "clipboard-actions".into())
            .children(actions.into_iter().enumerate().map(|(index, kind)| {
                let (icon, label, shortcut) = match kind {
                    ClipboardActionKind::Copy => (IconName::Copy, l10n::copy(self.locale), None),
                    ClipboardActionKind::CopyAndReturn => (
                        IconName::CornerUpLeft,
                        l10n::shelf_copy_and_return(self.locale),
                        None,
                    ),
                    ClipboardActionKind::Preview => (
                        IconName::Eye,
                        l10n::preview(self.locale),
                        Some(preview_key.as_str()),
                    ),
                    ClipboardActionKind::OpenInJsonWorkspace => (
                        IconName::Braces,
                        l10n::open_in_json_workspace(self.locale),
                        None,
                    ),
                    ClipboardActionKind::Delete => {
                        (IconName::Trash, l10n::delete_entry(self.locale), None)
                    }
                    ClipboardActionKind::Refresh => (
                        IconName::RefreshCw,
                        l10n::refresh(self.locale),
                        Some(refresh_key.as_str()),
                    ),
                    ClipboardActionKind::Details => {
                        (IconName::Info, l10n::details(self.locale), None)
                    }
                };
                components::action_popover_row_scaled(
                    format!("clipboard-action-row-{index}"),
                    label,
                    icon,
                    self.clipboard.model.action_selected == index,
                    true,
                    shortcut,
                    scale,
                )
                .on_click(
                    cx.listener(move |this, _, _, cx| this.execute_clipboard_action_kind(kind, cx)),
                )
            }))
            .into_any_element();
        self.render_action_overlay_box(
            div()
                .absolute()
                .top(top)
                .right(right)
                .max_w_full()
                .child(menu),
            cx,
        )
        .into_any_element()
    }
}
