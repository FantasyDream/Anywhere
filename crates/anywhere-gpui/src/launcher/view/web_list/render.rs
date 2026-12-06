use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn render_web_list(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = if self.web_list.model.title.is_empty() {
            l10n::web_tool_title(self.locale)
        } else {
            self.web_list.model.title.clone()
        };
        let placeholder = self
            .web_list
            .model
            .placeholder
            .clone()
            .unwrap_or_else(|| l10n::web_list_search_placeholder(self.locale));
        let panel = self.render_web_list_actions_panel(cx);
        let content = self.render_web_list_results(cx);
        let has_actions = self.web_list.model.primary_action().is_some()
            && self
                .web_list
                .model
                .selected_item()
                .is_some_and(|item| item.actions.len() > 1);
        let trailing = has_actions.then(|| {
            components::page_actions_button(
                "web-list-page-actions",
                l10n::actions(self.locale),
                self.web_list.model.actions_open,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_web_list_actions(cx)))
            .into_any_element()
        });
        let page = self
            .render_page_shell_with_trailing(
                SharedString::from(title),
                SharedString::default(),
                self.web_list
                    .editor()
                    .map(|input| (input, "web-list-search", placeholder)),
                content,
                trailing,
                cx,
            )
            .into_any_element();
        div()
            .id("web-list-surface")
            .key_context("WebList")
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

    fn render_web_list_results(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.web_list.model.items.is_empty() && self.web_list.model.loading {
            components::loading_state(l10n::loading(self.locale)).into_any_element()
        } else if let Some(error) = &self.web_list.model.error {
            self.empty_page_state(
                error.clone(),
                Some(l10n::return_to_launcher_and_try_again(self.locale)),
            )
        } else if self.web_list.model.items.is_empty() {
            let empty_title = self
                .web_list
                .model
                .empty_title
                .clone()
                .unwrap_or_else(|| l10n::no_matching_entries(self.locale));
            self.empty_state_with_icon(
                IconName::Search,
                empty_title,
                self.web_list.model.empty_subtitle.clone(),
            )
        } else {
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(
                    gpui_kit::uniform_list(
                        "web-list-results",
                        self.web_list.model.items.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|index| this.render_web_list_row(index, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .size_full()
                    .px(px(metrics::LIST_PADDING_X))
                    .track_scroll(&self.web_list.scroll),
                )
                .vertical_scrollbar(&self.web_list.scroll_base())
                .into_any_element()
        }
    }

    fn render_web_list_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.web_list.model.items[index];
        let revision = self.web_list.model.revision;
        let selected = self.web_list.model.selected == index;
        let item_id = SharedString::from(item.id.clone());
        let title = SharedString::from(item.title.clone());
        let icon = match item.icon.as_deref() {
            Some("code") => IconName::Code,
            Some("copy") => IconName::Copy,
            Some("file") => IconName::File,
            Some("globe") => IconName::Globe,
            Some("clipboard") => IconName::Clipboard,
            _ => IconName::Search,
        };
        let mut row = components::ListRow::new(format!("web-list-item-{item_id}"))
            .density(components::RowDensity::Comfortable)
            .text_scale(self.reading_scale())
            .selected(selected)
            .aria_label(title.clone())
            .leading(components::row_leading_icon(icon, selected))
            .title(title.clone())
            .title_tooltip(title)
            .title_highlight_query(self.web_list.model.query.clone());
        if let Some(subtitle) = &item.subtitle {
            let sub = SharedString::from(subtitle.clone());
            row = row.subtitle(sub.clone()).subtitle_tooltip(sub);
        }
        if let Some(badge) = &item.badge {
            row = row.source_label(SharedString::from(badge.clone()));
        }
        if selected {
            if let Some(primary) = item.actions.first() {
                let click_item = item.id.clone();
                let click_action = primary.id.clone();
                let select_id = item.id.clone();
                row = row.trailing(
                    div().pl(px(metrics::SPACE_XS)).flex().items_center().child(
                        components::primary_row_action_at(
                            format!("web-list-primary-{item_id}"),
                            primary.title.clone(),
                            self.reading_scale(),
                        )
                        .test_support()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this
                                .web_list
                                .model
                                .select_rendered_item(revision, index, &select_id)
                            {
                                this.execute_web_list_item_action(
                                    click_item.clone(),
                                    click_action.clone(),
                                    cx,
                                );
                            }
                        })),
                    ),
                );
            }
        }
        let select_id = item.id.clone();
        let double_id = item.id.clone();
        row.build()
            .on_click(cx.listener(move |this, _, _, cx| {
                if this
                    .web_list
                    .model
                    .select_rendered_item(revision, index, &select_id)
                {
                    this.web_list.model.close_actions();
                    cx.notify();
                }
            }))
            .on_double_click(cx.listener(move |this, _, _, cx| {
                if this
                    .web_list
                    .model
                    .select_rendered_item(revision, index, &double_id)
                {
                    this.run_web_list_primary_action(cx);
                }
            }))
            .test_support()
            .into_any_element()
    }

    fn render_web_list_actions_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.web_list.model.actions_open {
            return None;
        }
        let item = self.web_list.model.selected_item()?.clone();
        let revision = self.web_list.model.revision;
        if item.actions.is_empty() {
            return None;
        }
        let available = metrics::POPOVER_MAX_HEIGHT
            - metrics::MENU_HEADER_HEIGHT
            - 2. * metrics::CONTROL_BORDER_WIDTH;
        let list_height = (item.actions.len() as f32 * metrics::MENU_ROW_HEIGHT).min(available);
        let mut rows = div()
            .id("web-list-object-action-list")
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.web_list.actions_scroll);
        for (index, action) in item.actions.iter().enumerate() {
            let item_id = item.id.clone();
            let action_id = action.id.clone();
            let icon = match action.icon.as_deref() {
                Some("copy") => IconName::Copy,
                Some("code") => IconName::Code,
                Some("globe") => IconName::Globe,
                Some("file") => IconName::File,
                Some("clipboard") => IconName::Clipboard,
                _ => IconName::ChevronRight,
            };
            rows = rows.child(
                components::action_popover_row_scaled(
                    format!("web-list-action-{index}"),
                    action.title.clone(),
                    icon,
                    self.web_list.model.action_selected == index,
                    true,
                    None,
                    self.reading_scale(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.web_list.model.actions_open && this.web_list.model.can_execute(revision)
                    {
                        this.execute_web_list_item_action(item_id.clone(), action_id.clone(), cx);
                    }
                })),
            );
        }
        Some(
            components::action_popover_scaled(
                "web-list-actions-panel",
                item.title,
                self.reading_scale(),
            )
            .debug_selector(|| "web-list-actions-panel".into())
            .child(
                div()
                    .relative()
                    .h(px(list_height))
                    .flex_none()
                    .child(rows)
                    .vertical_scrollbar(&self.web_list.actions_scroll),
            )
            .into_any_element(),
        )
    }
}
