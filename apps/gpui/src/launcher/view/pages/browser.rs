use super::*;
use crate::host::{BrowserKind, BrowserWorkbenchEntryKind, BrowserWorkbenchMode};
use crate::launcher::pages::BrowserRowAction;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

impl LauncherView {
    pub(in crate::launcher::view) fn render_browser_workbench(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = SharedString::from(l10n::browser_workbench(self.locale));
        let subtitle = SharedString::from(self.browser_mode_label(self.browser.model.mode));
        let placeholder = self.browser_search_placeholder();
        let panel = self.render_browser_actions_panel(cx);
        let confirm = self.render_browser_close_confirmation(cx);
        let content = self.render_browser_results(cx);
        let has_actions = self.browser.model.primary_action().is_some();
        let trailing = has_actions.then(|| {
            components::page_actions_button(
                "browser-page-actions",
                l10n::actions(self.locale),
                self.browser.model.actions_open,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_browser_actions(cx)))
            .into_any_element()
        });

        let body = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.render_browser_toolbar(cx))
            .child(content)
            .when(self.browser.model.truncated, |body| {
                body.child(components::notice(
                    l10n::browser_results_truncated(self.locale),
                    components::NoticeKind::Info,
                ))
            })
            .into_any_element();

        let page = self
            .render_page_shell_with_trailing(
                title,
                subtitle,
                self.browser
                    .editor()
                    .map(|input| (input, "browser-workbench-search", placeholder)),
                body,
                trailing,
                cx,
            )
            .into_any_element();

        div()
            .id("browser-workbench-surface")
            .key_context("BrowserWorkbench")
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
            .when_some(confirm, |page, dialog| page.child(dialog))
            .into_any_element()
    }

    fn render_browser_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let mode_pills = BrowserWorkbenchMode::ALL.into_iter().map(|mode| {
            let selected = self.browser.model.mode == mode;
            let button = Button::new(format!("browser-mode-{}", mode.id()))
                .small()
                .label(self.browser_mode_label(mode));
            if selected {
                button.primary()
            } else {
                button.ghost()
            }
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_browser_mode(mode, cx);
            }))
        });

        let browser = self.browser.model.browser;
        let mode = self.browser.model.mode;
        let profile_id = self.browser.model.profile_id.clone();
        let profiles = &self.browser.model.profiles;
        let selected_profile = profiles.iter().find(|p| Some(&p.id) == profile_id.as_ref());
        let label = selected_profile.map_or_else(
            || browser.display_name().to_owned(),
            |profile| format!("{} · {}", browser.display_name(), profile.display_name),
        );
        let view = cx.weak_entity();
        let locale = self.locale;
        let source = Button::new("browser-source")
            .ghost()
            .small()
            .label(label)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, cx| {
                let Some(owner) = view.upgrade() else {
                    return menu;
                };
                let profiles = &owner.read(cx).browser.model.profiles;
                for kind in BrowserKind::ALL {
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(kind.display_name())
                            .checked(kind == browser)
                            .on_click(move |_, _, cx| {
                                let _ =
                                    view.update(cx, |this, cx| this.select_browser_kind(kind, cx));
                            }),
                    );
                }
                if mode != BrowserWorkbenchMode::Tabs
                    && (profiles.len() > 1 || profile_id.is_some())
                {
                    menu = menu.separator();
                    for (id, name) in std::iter::once((None, l10n::browser_all_profiles(locale)))
                        .chain(
                            profiles
                                .iter()
                                .map(|p| (Some(p.id.clone()), p.display_name.clone())),
                        )
                    {
                        let view = view.clone();
                        menu =
                            menu.item(PopupMenuItem::new(name).checked(id == profile_id).on_click(
                                move |_, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        if this.browser.model.browser == browser
                                            && this.browser.model.mode == mode
                                        {
                                            this.select_browser_profile(id.clone(), cx);
                                        }
                                    });
                                },
                            ));
                    }
                }
                let view = view.clone();
                menu.separator()
                    .item(
                        PopupMenuItem::new(l10n::refresh(locale)).on_click(move |_, _, cx| {
                            let _ = view.update(cx, |this, cx| this.request_browser_query(cx));
                        }),
                    )
                    .scrollable(true)
            });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .px(px(metrics::LIST_PADDING_X))
            .py(px(metrics::SPACE_SM))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_XS))
                    .children(mode_pills),
            )
            .child(source)
    }

    fn render_browser_results(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.browser.model.items.is_empty() && self.browser.model.loading {
            components::loading_state(l10n::loading(self.locale)).into_any_element()
        } else if let Some(error) = &self.browser.model.error {
            self.empty_page_state(
                error.clone(),
                Some(l10n::return_to_launcher_and_try_again(self.locale)),
            )
        } else if let Some((icon, title, detail)) = self.browser_availability_message() {
            if self.browser.model.items.is_empty() {
                self.empty_state_with_icon(icon, title, detail)
            } else {
                self.render_browser_list(cx)
            }
        } else if self.browser.model.items.is_empty() {
            self.empty_state_with_icon(
                IconName::Search,
                l10n::no_matching_entries(self.locale),
                None,
            )
        } else {
            self.render_browser_list(cx)
        }
    }

    fn render_browser_list(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                gpui_kit::uniform_list(
                    "browser-workbench-results",
                    self.browser.model.items.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|index| this.render_browser_row(index, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .size_full()
                .px(px(metrics::LIST_PADDING_X))
                .track_scroll(&self.browser.scroll),
            )
            .vertical_scrollbar(&self.browser.scroll_base())
            .into_any_element()
    }

    fn render_browser_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.browser.model.items[index];
        let revision = self.browser.model.revision;
        let selected = self.browser.model.selected == index;
        let item_id = SharedString::from(item.id.clone());
        let title = SharedString::from(item.title.clone());
        let icon = match item.kind {
            BrowserWorkbenchEntryKind::Tab => IconName::Globe,
            BrowserWorkbenchEntryKind::Bookmark => IconName::BookOpen,
            BrowserWorkbenchEntryKind::History => IconName::Clock3,
        };
        let badge = if item.kind == BrowserWorkbenchEntryKind::Tab {
            if item.incognito {
                l10n::browser_incognito_badge(self.locale)
            } else if item.active {
                l10n::browser_active_tab_badge(self.locale)
            } else {
                item.location_label.clone()
            }
        } else {
            item.location_label.clone()
        };

        let mut row = components::ListRow::new(format!("browser-item-{item_id}"))
            .density(components::RowDensity::Comfortable)
            .text_scale(self.reading_scale())
            .selected(selected)
            .aria_label(title.clone())
            .leading(components::row_leading_icon(icon, selected))
            .title(title.clone())
            .title_tooltip(title)
            .title_highlight_query(self.browser.model.query.clone())
            .subtitle(SharedString::from(item.subtitle.clone()))
            .subtitle_tooltip(SharedString::from(item.url.clone()))
            .source_label(SharedString::from(badge));

        if selected {
            if let Some(primary) = self.browser.model.primary_action() {
                let primary_label = self.browser_action_label(primary);
                let select_id = item.id.clone();
                row = row.trailing(
                    div().pl(px(metrics::SPACE_XS)).flex().items_center().child(
                        components::primary_row_action_at(
                            format!("browser-primary-{item_id}"),
                            primary_label,
                            self.reading_scale(),
                        )
                        .test_support()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this
                                .browser
                                .model
                                .select_rendered_item(revision, index, &select_id)
                            {
                                this.execute_browser_row_action(primary, cx);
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
                    .browser
                    .model
                    .select_rendered_item(revision, index, &select_id)
                {
                    this.browser.model.close_actions();
                    cx.notify();
                }
            }))
            .on_double_click(cx.listener(move |this, _, _, cx| {
                if this
                    .browser
                    .model
                    .select_rendered_item(revision, index, &double_id)
                {
                    this.run_browser_primary_action(cx);
                }
            }))
            .test_support()
            .into_any_element()
    }

    fn render_browser_actions_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.browser.model.actions_open {
            return None;
        }
        let item = self.browser.model.selected_item()?.clone();
        let revision = self.browser.model.revision;
        let actions = self.browser.model.actions_for_selected();
        if actions.is_empty() {
            return None;
        }
        let available = metrics::POPOVER_MAX_HEIGHT
            - metrics::MENU_HEADER_HEIGHT
            - 2. * metrics::CONTROL_BORDER_WIDTH;
        let list_height = (actions.len() as f32 * metrics::MENU_ROW_HEIGHT).min(available);
        let mut rows = div()
            .id("browser-object-action-list")
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.browser.actions_scroll);
        for (index, action) in actions.iter().enumerate() {
            let chosen = *action;
            let item_id = item.id.clone();
            let icon = match chosen {
                BrowserRowAction::ActivateTab => IconName::Globe,
                BrowserRowAction::CloseTab => IconName::Trash,
                BrowserRowAction::OpenInProfile | BrowserRowAction::OpenInDefault => {
                    IconName::ExternalLink
                }
                BrowserRowAction::CopyUrl => IconName::Copy,
            };
            rows = rows.child(
                components::action_popover_row_scaled(
                    format!("browser-action-{index}"),
                    self.browser_action_label(chosen),
                    icon,
                    self.browser.model.action_selected == index,
                    true,
                    None,
                    self.reading_scale(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.browser.model.actions_open
                        && this.browser.model.can_execute(revision)
                        && this
                            .browser
                            .model
                            .selected_item()
                            .is_some_and(|item| item.id == item_id)
                    {
                        this.execute_browser_row_action(chosen, cx);
                    }
                })),
            );
        }
        Some(
            components::action_popover_scaled(
                "browser-actions-panel",
                item.title,
                self.reading_scale(),
            )
            .debug_selector(|| "browser-actions-panel".into())
            .child(
                div()
                    .relative()
                    .h(px(list_height))
                    .flex_none()
                    .child(rows)
                    .vertical_scrollbar(&self.browser.actions_scroll),
            )
            .into_any_element(),
        )
    }

    fn render_browser_close_confirmation(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let item = self.browser.model.close_confirmation.as_ref()?;
        let browser_name = item.browser.display_name();
        let title = l10n::browser_close_tab_title(self.locale, &item.title);
        let detail = l10n::browser_close_tab_detail(self.locale, browser_name);
        Some(
            div()
                .id("browser-close-confirm-overlay")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .on_click(cx.listener(|this, _, _, cx| this.cancel_close_browser_tab(cx)))
                .child(
                    div()
                        .id("browser-close-confirm-card")
                        .w(px(metrics::MODAL_WIDTH_COMPACT))
                        .p(px(metrics::SPACE_XL))
                        .rounded(px(metrics::CARD_RADIUS))
                        .bg(theme::action_menu_surface())
                        .border_1()
                        .border_color(theme::border())
                        .flex()
                        .flex_col()
                        .gap(px(metrics::SPACE_MD))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .text_size(px(metrics::BODY_SIZE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::primary())
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(metrics::CAPTION_SIZE))
                                .text_color(theme::muted())
                                .child(detail),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(metrics::SPACE_SM))
                                .child(
                                    Button::new("browser-close-cancel")
                                        .secondary()
                                        .label(l10n::cancel(self.locale))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_close_browser_tab(cx)
                                        })),
                                )
                                .child(
                                    Button::new("browser-close-confirm")
                                        .danger()
                                        .label(l10n::browser_close_tab(self.locale))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.confirm_close_browser_tab(cx)
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn browser_mode_label(&self, mode: BrowserWorkbenchMode) -> String {
        match mode {
            BrowserWorkbenchMode::Tabs => l10n::browser_workbench_tabs(self.locale),
            BrowserWorkbenchMode::Bookmarks => l10n::browser_workbench_bookmarks(self.locale),
            BrowserWorkbenchMode::History => l10n::browser_workbench_history(self.locale),
        }
    }

    fn browser_action_label(&self, action: BrowserRowAction) -> String {
        match action {
            BrowserRowAction::ActivateTab => l10n::browser_activate_tab(self.locale),
            BrowserRowAction::CloseTab => l10n::browser_close_tab(self.locale),
            BrowserRowAction::OpenInProfile => l10n::browser_open_in_profile(self.locale),
            BrowserRowAction::OpenInDefault => l10n::browser_open_in_default(self.locale),
            BrowserRowAction::CopyUrl => l10n::browser_copy_url(self.locale),
        }
    }
}
