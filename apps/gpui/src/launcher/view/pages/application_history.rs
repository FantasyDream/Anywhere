use super::*;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

impl LauncherView {
    pub(in crate::launcher::view) fn render_app_history(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = self.render_history_actions(cx);
        let content = self.render_history_results(cx);
        let page_title = l10n::app_history(self.locale);
        let refresh = components::page_refresh_button("app-history-refresh", self.locale)
            .disabled(self.app_history.model.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh_app_history_from_page_menu(cx)));
        let trailing = self.render_history_header_trailing(refresh, cx);
        let page = self
            .render_page_shell_with_trailing(
                SharedString::from(page_title),
                SharedString::default(),
                self.app_history.editor().map(|input| {
                    (
                        input,
                        "application-history-search",
                        l10n::app_history_search(self.locale),
                    )
                }),
                content,
                Some(trailing),
                cx,
            )
            .into_any_element();
        div()
            .id("app-history-surface")
            .key_context("ApplicationHistory")
            .track_focus(&self.surface_focus_handle)
            .on_action(cx.listener(Self::on_action_toggle_object_actions))
            .on_action(cx.listener(Self::on_action_refresh_page))
            .on_action(cx.listener(Self::on_action_focus_search))
            .size_full()
            .relative()
            .child(page)
            .when_some(panel, |page, panel| {
                page.child(self.render_action_overlay(panel, cx))
            })
            .into_any_element()
    }

    fn render_history_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.app_history.model.object_actions_active {
            Some(self.render_history_object_actions_panel(cx))
        } else if self.app_history.model.page_actions_open {
            Some(
                components::action_popover_scaled(
                    "app-history-page-actions-panel",
                    l10n::actions(self.locale),
                    self.reading_scale(),
                )
                .debug_selector(|| "app-history-page-actions-panel".into())
                .child(
                    components::action_popover_row_scaled(
                        "app-history-page-refresh",
                        l10n::refresh(self.locale),
                        IconName::RefreshCw,
                        true,
                        true,
                        None,
                        self.reading_scale(),
                    )
                    .on_click(
                        cx.listener(|this, _, _, cx| this.refresh_app_history_from_page_menu(cx)),
                    ),
                )
                .into_any_element(),
            )
        } else if self.app_history.model.fallback_actions_open {
            let generation = self.app_history.model.action_menu_generation();
            let title = self
                .app_history
                .model
                .selected_item()
                .map(|item| item.title.clone())
                .unwrap_or_else(|| l10n::actions(self.locale));
            Some(
                components::action_popover_scaled(
                    "app-history-fallback-actions-panel",
                    title,
                    self.reading_scale(),
                )
                .test_support()
                .debug_selector(|| "app-history-fallback-actions-panel".into())
                .children(
                    [
                        (IconName::Copy, l10n::app_history_copy_target(self.locale)),
                        (IconName::RefreshCw, l10n::refresh(self.locale)),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(index, (icon, label))| {
                        components::action_popover_row_scaled(
                            format!("app-history-fallback-action-{index}"),
                            label,
                            icon,
                            self.app_history.model.fallback_action_selected == index,
                            true,
                            None,
                            self.reading_scale(),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.execute_rendered_history_action(generation, index, cx)
                        }))
                    }),
                )
                .into_any_element(),
            )
        } else {
            None
        }
    }

    fn render_history_header_trailing(
        &self,
        actions: impl IntoElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let enabled_sources = self
            .app_history
            .model
            .sources
            .iter()
            .filter(|source| source.action_enabled)
            .map(|source| (source.id.clone(), source.title.clone()))
            .collect::<Vec<_>>();
        if enabled_sources.len() <= 1 {
            return actions.into_any_element();
        }
        let selected_id = self.app_history.model.selected_source.clone();
        let view = cx.weak_entity();
        div()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .child(
                Button::new("app-history-source-switcher")
                    .ghost()
                    .icon(IconName::Layers)
                    .accessibility_label(l10n::app_history(self.locale))
                    .tooltip(
                        self.app_history
                            .model
                            .sources
                            .iter()
                            .find(|source| Some(&source.id) == selected_id.as_ref())
                            .map(|source| source.title.clone())
                            .unwrap_or_else(|| l10n::app_history(self.locale)),
                    )
                    .dropdown_caret(true)
                    .dropdown_menu(move |mut menu, _, _| {
                        for (source_id, source_title) in &enabled_sources {
                            let view = view.clone();
                            let target_id = source_id.clone();
                            let checked = selected_id.as_deref() == Some(source_id.as_str());
                            menu = menu.item(
                                PopupMenuItem::new(source_title.clone())
                                    .checked(checked)
                                    .on_click(move |_, _, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            if this.app_history.model.selected_source.as_deref()
                                                != Some(target_id.as_str())
                                            {
                                                this.app_history.model.selected_source =
                                                    Some(target_id.clone());
                                                this.app_history.model.reset_selection();
                                                this.app_history.model.close_object_actions();
                                                this.request_app_history_search(cx);
                                                cx.notify();
                                            }
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .child(actions)
            .into_any_element()
    }

    fn render_history_results(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.app_history.model.items.is_empty() && self.app_history.model.loading {
            components::loading_state(l10n::loading(self.locale)).into_any_element()
        } else if self.app_history.model.items.is_empty() {
            self.empty_state_with_icon(
                IconName::Clock,
                l10n::no_matching_entries(self.locale),
                self.app_history.model.notice_text(self.locale),
            )
        } else {
            div()
                .flex_1()
                .min_h(px(0.))
                .relative()
                .child(
                    gpui_kit::uniform_list(
                        "application-history-list",
                        self.app_history.model.items.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|index| this.render_history_list_row(index, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .size_full()
                    .px(px(metrics::LIST_PADDING_X))
                    .track_scroll(&self.app_history.scroll),
                )
                .vertical_scrollbar(&self.app_history.scroll_base())
                .into_any_element()
        }
    }

    fn render_history_object_actions_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let language = match self.locale {
            Locale::En => "en",
            Locale::Zh => "zh",
        };
        let history = &self.app_history.model;
        let generation = history.action_menu_generation();
        let title = history
            .selected_item()
            .map(|item| item.title.clone())
            .unwrap_or_default();
        let selected = history.object_action_selected;
        let fallback = history.object_actions_fallback_copy();
        let row_count = history.object_actions.len()
            + usize::from(fallback)
            + usize::from(!history.object_actions_loading);
        let available = metrics::POPOVER_MAX_HEIGHT
            - metrics::MENU_HEADER_HEIGHT
            - 2. * metrics::CONTROL_BORDER_WIDTH;
        let list_height = (row_count as f32 * metrics::MENU_ROW_HEIGHT).min(available);
        let scroll = &self.app_history.actions_scroll;
        let mut rows = div()
            .id("history-object-action-list")
            .test_support()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(scroll);
        for (index, action) in history.object_actions.iter().enumerate() {
            let title = action
                .localized_titles
                .get(language)
                .unwrap_or(&action.title)
                .clone();
            rows = rows.child(
                components::action_popover_row_scaled(
                    format!("history-object-action-{index}"),
                    title,
                    IconName::ChevronRight,
                    selected == index,
                    action.enabled,
                    None,
                    self.reading_scale(),
                )
                .when(action.enabled, |row| {
                    row.on_click(cx.listener(move |this, _, _, cx| {
                        this.execute_rendered_history_action(generation, index, cx);
                    }))
                }),
            );
        }
        for (index, id, icon, label, visible) in [
            (
                0,
                "history-object-action-copy",
                IconName::Copy,
                l10n::app_history_copy_target(self.locale),
                fallback,
            ),
            (
                history.object_actions.len() + usize::from(fallback),
                "history-object-action-refresh",
                IconName::RefreshCw,
                l10n::refresh(self.locale),
                !history.object_actions_loading,
            ),
        ] {
            if visible {
                rows = rows.child(
                    components::action_popover_row_scaled(
                        id,
                        label,
                        icon,
                        selected == index,
                        true,
                        None,
                        self.reading_scale(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.execute_rendered_history_action(generation, index, cx);
                    })),
                );
            }
        }
        components::action_popover_scaled("history-object-actions", title, self.reading_scale())
            .debug_selector(|| "history-object-actions".into())
            .when(history.object_actions_loading, |panel| {
                panel.child(
                    div()
                        .caption_text_scaled(self.reading_scale())
                        .child(l10n::loading(self.locale)),
                )
            })
            .child(
                div()
                    .relative()
                    .h(px(list_height))
                    .flex_none()
                    .child(rows)
                    .vertical_scrollbar(scroll),
            )
            .into_any_element()
    }

    fn render_history_list_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.app_history.model.items[index];
        let selected = self.app_history.model.selected == index;
        let can_open = item.can_open;
        let item_id = SharedString::from(item.id.clone());
        let title = SharedString::from(item.title.clone());
        let path = SharedString::from(item.value.clone());
        let open_label = if can_open {
            l10n::open(self.locale)
        } else {
            l10n::copy(self.locale)
        };
        let display_path = if item.kind == "remote" {
            path.clone()
        } else {
            self.app_history
                .model
                .distinct_location(&item_id)
                .map_or_else(
                    || SharedString::from(format_path_middle_truncated(&item.value)),
                    |location| SharedString::from(location.to_owned()),
                )
        };
        let icon_name = match item.kind {
            "directory" => IconName::Folder,
            "workspace" => IconName::Code,
            "remote" => IconName::Globe,
            _ => IconName::File,
        };
        let scale = self.reading_scale();
        let mut row = components::ListRow::new(format!("history-item-{item_id}"))
            .density(components::RowDensity::Comfortable)
            .text_scale(scale)
            .selected(selected)
            .aria_label(title.clone())
            .leading(components::row_leading_icon(icon_name, selected))
            .title(title.clone())
            .title_tooltip(title)
            .title_highlight_query(self.app_history.model.query.clone())
            .subtitle(display_path)
            .subtitle_tooltip(path);
        if selected && !self.app_history.model.loading {
            let primary_id = item_id.clone();
            let menu_id = item_id.clone();
            row = row.trailing(
                div()
                    .pl(px(metrics::SPACE_XS))
                    .flex()
                    .items_center()
                    .child(
                        components::primary_row_action_at(
                            format!("history-open-{item_id}"),
                            open_label,
                            scale,
                        )
                        .test_support()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this.select_rendered_history_item(index, &primary_id) {
                                this.use_selected_history_item(cx);
                            }
                        })),
                    )
                    .child(
                        components::row_action_button_scaled(
                            format!("history-actions-{item_id}"),
                            l10n::actions(self.locale),
                            scale,
                        )
                        .test_support()
                        .gap(px(metrics::SPACE_XS))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if !this.select_rendered_history_item(index, &menu_id) {
                                return;
                            }
                            if can_open {
                                this.request_app_history_object_actions(cx);
                            } else {
                                this.toggle_fallback_app_history_actions(cx);
                            }
                        }))
                        .child(
                            Icon::new(IconName::Ellipsis)
                                .size(px(metrics::ICON_SIZE * scale))
                                .text_color(theme::result_ink(true)),
                        ),
                    ),
            );
        }
        let select_id = item_id.clone();
        let context_menu_id = item_id.clone();
        row.build()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.select_rendered_history_item(index, &select_id) {
                    return;
                }
                this.app_history.model.close_object_actions();
                this.notice = None;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    if !this.select_rendered_history_item(index, &context_menu_id) {
                        return;
                    }
                    this.notice = None;
                    if can_open {
                        this.request_app_history_object_actions(cx);
                    } else {
                        this.open_fallback_app_history_actions(cx);
                    }
                }),
            )
            .on_double_click(cx.listener(move |this, _, _, cx| {
                if this.select_rendered_history_item(index, &item_id) {
                    this.use_selected_history_item(cx);
                }
            }))
            .test_support()
            .into_any_element()
    }
}
