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
            .into_any_element();
        let page = self
            .render_page_shell_with_trailing(
                SharedString::from(title),
                SharedString::default(),
                self.web_list
                    .editor()
                    .map(|input| (input, "web-list-search", placeholder)),
                content,
                None,
                cx,
            )
            .into_any_element();
        self.render_tool_surface("web-list-surface", "WebList", page, panel, cx)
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
            self.render_scrollable_uniform_list(
                "web-list-results",
                self.web_list.model.items.len(),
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
        let badge = item.badge.as_deref().filter(|badge| !badge.is_empty());
        let raw_subtitle = item.subtitle.as_deref().unwrap_or("");
        let subtitle = badge
            .and_then(|badge| {
                raw_subtitle
                    .strip_prefix(&format!("{badge} · "))
                    .or_else(|| raw_subtitle.strip_prefix(&format!("{badge} ·")))
                    .map(str::trim)
                    .filter(|rest| !rest.is_empty())
            })
            .unwrap_or(raw_subtitle);
        if !subtitle.is_empty() {
            let sub = SharedString::from(subtitle.to_owned());
            row = row.subtitle(sub.clone()).subtitle_tooltip(sub);
        }
        if let Some(badge) = badge.filter(|badge| *badge != subtitle) {
            row = row.source_label(SharedString::from(badge.to_owned()));
        }
        if selected && item.actions.len() > 1 {
            let select_id = item.id.clone();
            row = row.trailing(self.render_row_actions_shortcut(
                format!("web-list-actions-{item_id}"),
                move |this, _, _, cx| {
                    if this
                        .web_list
                        .model
                        .select_rendered_item(revision, index, &select_id)
                    {
                        this.toggle_web_list_actions(cx);
                    }
                },
                cx,
            ));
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
