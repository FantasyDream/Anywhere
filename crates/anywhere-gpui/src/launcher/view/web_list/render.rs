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
        let content = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.render_web_list_results(cx))
            .child(self.render_web_list_footer(cx))
            .into_any_element();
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
        self.render_tool_surface("web-list-surface", "WebList", page, panel, cx)
            .into_any_element()
    }

    fn render_web_list_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.reading_scale();
        let count = self.web_list.model.items.len();
        let left = div()
            .text_size(px(metrics::LABEL_SIZE * scale))
            .text_color(theme::secondary())
            .child(l10n::file_found_count(self.locale, count as i64))
            .into_any_element();
        let primary = self.web_list.model.primary_action();
        let primary_label = primary
            .map(|action| action.title.clone())
            .unwrap_or_else(|| l10n::copy(self.locale));
        let copy_desc = components::ActionDescriptor::new("web-list-footer-primary", primary_label)
            .shortcut("↵")
            .enabled(primary.is_some());
        let has_actions = self
            .web_list
            .model
            .selected_item()
            .is_some_and(|item| item.actions.len() > 1);
        let actions_desc = components::ActionDescriptor::new(
            "web-list-footer-actions",
            l10n::actions(self.locale),
        )
        .shortcut(crate::platform::primary_shortcut_label("K"))
        .enabled(has_actions);
        let right = div()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .child(
                components::footer_action_button(&copy_desc, true, false, scale).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.run_web_list_primary_action(cx);
                    }),
                ),
            )
            .child(components::footer_divider())
            .child(
                components::footer_action_button(&actions_desc, false, false, scale).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.toggle_web_list_actions(cx);
                    }),
                ),
            );
        components::footer_bar("web-list-footer", left, right).into_any_element()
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
            self.render_scrollable_uniform_list(
                "web-list-results",
                self.web_list.model.items.len(),
                metrics::LIST_PADDING_X,
                &self.web_list.scroll,
                cx,
                Self::render_web_list_row,
            )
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
                row = row.trailing(self.render_row_primary_action(
                    format!("web-list-primary-{item_id}"),
                    primary.title.clone(),
                    move |this, _, _, cx| {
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
                    },
                    cx,
                ));
            }
        }
        let select_id = item.id.clone();
        let double_id = item.id.clone();
        row.build()
            .font_family(crate::platform::mono_font_family())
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
        let rows = item
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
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
                }))
                .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(self.render_scrollable_action_popover(
            "web-list-actions-panel",
            "web-list-object-action-list",
            item.title,
            item.actions.len(),
            &self.web_list.actions_scroll,
            None,
            rows,
        ))
    }
}
