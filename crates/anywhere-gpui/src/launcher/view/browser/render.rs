use super::*;
use crate::host::{BrowserKind, BrowserWorkbenchEntryKind, BrowserWorkbenchMode};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

impl LauncherView {
    pub(in crate::launcher::view) fn render_browser_workbench(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = SharedString::from(l10n::browser_workbench(self.locale));
        let placeholder = self.browser_search_placeholder();
        let panel = self.render_browser_actions_panel(cx);
        let confirm = self.render_browser_close_confirmation(cx);
        let content = self.render_browser_results(cx);
        let trailing = Some(self.render_browser_source(cx));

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
                SharedString::default(),
                self.browser
                    .editor()
                    .map(|input| (input, "browser-workbench-search", placeholder)),
                body,
                trailing,
                cx,
            )
            .into_any_element();

        self.render_tool_surface(
            "browser-workbench-surface",
            "BrowserWorkbench",
            page,
            panel,
            cx,
        )
        .when_some(confirm, |page, dialog| page.child(dialog))
        .into_any_element()
    }

    fn render_browser_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let mode_items: Vec<_> = self
            .browser
            .model
            .available_modes()
            .into_iter()
            .map(|mode| {
                let selected = self.browser.model.mode == mode;
                div()
                    .id(SharedString::from(format!("browser-mode-{}", mode.id())))
                    .test_support()
                    .role(gpui_kit::Role::Tab)
                    .aria_selected(selected)
                    .tab_index(0)
                    .h(px(metrics::CONTROL_HEIGHT - metrics::SWITCH_INSET * 2.))
                    .px(px(metrics::CONTROL_PADDING_X))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(metrics::PILL_RADIUS))
                    .cursor_pointer()
                    .text_size(px(metrics::CONTROL_FONT_SIZE))
                    .font_weight(if selected {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .bg(if selected {
                        theme::selected()
                    } else {
                        theme::transparent()
                    })
                    .text_color(if selected {
                        theme::primary()
                    } else {
                        theme::secondary()
                    })
                    .hover(|style| {
                        if selected {
                            style
                        } else {
                            style.bg(theme::hover())
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_browser_mode(mode, cx);
                    }))
                    .child(self.browser_mode_label(mode))
            })
            .collect();
        let mode_control =
            components::segmented_control("browser-modes", mode_items).test_support();
        div()
            .flex()
            .items_center()
            .px(px(metrics::LIST_PADDING_X))
            .py(px(metrics::SPACE_SM))
            .child(mode_control)
    }

    fn render_browser_source(&self, cx: &mut Context<Self>) -> AnyElement {
        let browser = self.browser.model.browser;
        let mode = self.browser.model.mode;
        let profile_id = self.browser.model.profile_id.clone();
        let profiles = &self.browser.model.profiles;
        let selected_profile = profiles
            .iter()
            .find(|profile| Some(&profile.id) == profile_id.as_ref());
        let label = match (selected_profile, profile_id.as_deref()) {
            (Some(profile), _) => format!("{} · {}", browser.display_name(), profile.display_name),
            (None, Some(id)) => format!("{} · {}", browser.display_name(), id),
            (None, None) => browser.display_name().to_owned(),
        };
        let view = cx.weak_entity();
        let locale = self.locale;
        components::flat_pill_button("browser-source")
            .small()
            .label(label.clone())
            .accessibility_label(label)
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
                        .chain(profiles.iter().map(|profile| {
                            (Some(profile.id.clone()), profile.display_name.clone())
                        }))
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
            })
            .into_any_element()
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
        self.render_scrollable_uniform_list(
            "browser-workbench-results",
            self.browser.model.items.len(),
            &self.browser.scroll,
            cx,
            Self::render_browser_row,
        )
        .into_any_element()
    }

    fn render_browser_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.browser.model.items[index];
        let revision = self.browser.model.revision;
        let selected = self.browser.model.selected == index;
        let item_id = SharedString::from(item.id.clone());
        let emphasized_profile = item
            .profile_name
            .as_deref()
            .filter(|profile| !profile.is_empty())
            .filter(|profile| {
                self.browser.model.items.iter().any(|other| {
                    other.id != item.id
                        && other.title == item.title
                        && other
                            .profile_name
                            .as_deref()
                            .is_some_and(|other_profile| other_profile != *profile)
                })
            });
        let title = SharedString::from(item.title.clone());
        let aria_label = emphasized_profile.map_or_else(
            || title.clone(),
            |profile| SharedString::from(format!("{} · {profile}", item.title)),
        );
        let icon = match item.kind {
            BrowserWorkbenchEntryKind::Tab => IconName::Globe,
            BrowserWorkbenchEntryKind::Bookmark => IconName::BookOpen,
            BrowserWorkbenchEntryKind::History => IconName::Clock3,
        };
        let badge = if emphasized_profile.is_some() {
            String::new()
        } else if item.kind == BrowserWorkbenchEntryKind::Tab {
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

        let raw_subtitle = item.subtitle.as_str();
        let prefix = emphasized_profile.unwrap_or(&badge);
        let deduped_subtitle = raw_subtitle
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_prefix(" ·"))
            .map(str::trim)
            .filter(|rest| !rest.is_empty())
            .unwrap_or(raw_subtitle);

        let scale = self.reading_scale();
        let mut row = components::ListRow::new(format!("browser-item-{item_id}"))
            .density(components::RowDensity::Comfortable)
            .text_scale(scale)
            .selected(selected)
            .aria_label(aria_label)
            .leading(components::row_leading_icon(icon, selected))
            .title(title.clone())
            .title_tooltip(title)
            .title_highlight_query(self.browser.model.query.clone())
            .subtitle(SharedString::from(deduped_subtitle.to_owned()))
            .subtitle_tooltip(SharedString::from(item.url.clone()));
        if !badge.is_empty() && badge != deduped_subtitle {
            row = row.source_label(SharedString::from(badge));
        }
        let show_actions = selected && self.browser.model.primary_action().is_some();
        if show_actions || emphasized_profile.is_some() {
            let mut trailing = div().flex().items_center().gap(px(metrics::SPACE_XS));
            if show_actions {
                let select_id = item.id.clone();
                trailing = trailing.child(self.render_row_actions_shortcut(
                    format!("browser-actions-{item_id}"),
                    move |this, _, _, cx| {
                        if this
                            .browser
                            .model
                            .select_rendered_item(revision, index, &select_id)
                        {
                            this.toggle_browser_actions(cx);
                        }
                    },
                    cx,
                ));
            }
            if let Some(profile) = emphasized_profile {
                trailing = trailing.child(
                    div()
                        .flex_none()
                        .px(px(metrics::SPACE_SM))
                        .py(px(metrics::ROW_INSET_Y_COMPACT))
                        .rounded(px(metrics::PILL_RADIUS))
                        .border(px(metrics::DIVIDER_WIDTH))
                        .border_color(theme::control_border())
                        .bg(theme::control_surface())
                        .text_size(px(metrics::KEYCAP_FONT_SIZE * scale))
                        .line_height(px(metrics::KEYCAP_FONT_SIZE
                            * metrics::KEYCAP_LINE_HEIGHT
                            * scale))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::result_ink(selected))
                        .max_w(px(12. * metrics::KEYCAP_FONT_SIZE * scale))
                        .truncate()
                        .child(profile.to_owned()),
                );
            }
            row = row.trailing(trailing);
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
        let rows = actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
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
                }))
                .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(self.render_scrollable_action_popover(
            "browser-actions-panel",
            "browser-object-action-list",
            item.title,
            actions.len(),
            &self.browser.actions_scroll,
            None,
            rows,
        ))
    }

    fn render_browser_close_confirmation(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let prompt = self.browser.model.close_confirmation.as_ref()?;
        let item = &prompt.item;
        let browser_name = item.browser.display_name();
        let title = l10n::browser_close_tab_title(self.locale, &item.title);
        let detail = l10n::browser_close_tab_detail(self.locale, browser_name);
        let body = div()
            .p(px(metrics::SPACE_XL))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_SM))
            .child(
                div()
                    .whitespace_normal()
                    .text_size(px(metrics::BODY_SIZE * self.reading_scale()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::primary())
                    .child(title),
            )
            .child(
                div()
                    .whitespace_normal()
                    .caption_text()
                    .text_color(theme::secondary())
                    .child(detail),
            );
        let actions = div()
            .flex()
            .justify_end()
            .p(px(metrics::SPACE_LG))
            .gap(px(metrics::SPACE_SM))
            .items_center()
            .child(components::dialog_navigation_hint(
                self.locale,
                self.reading_scale(),
            ))
            .child(
                Button::new("browser-close-cancel")
                    .track_focus(&prompt.buttons[0])
                    .secondary()
                    .accessibility_label(l10n::cancel(self.locale))
                    .label(l10n::cancel(self.locale))
                    .child(components::keycap_scaled("Esc", self.reading_scale()))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_close_browser_tab(cx))),
            )
            .child(
                Button::new("browser-close-confirm")
                    .track_focus(&prompt.buttons[1])
                    .danger()
                    .label(l10n::browser_close_tab(self.locale))
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_close_browser_tab(cx))),
            );
        Some(
            components::modal_frame(
                "browser-close-confirm-overlay",
                metrics::MODAL_WIDTH_COMPACT * self.reading_scale().max(1.0),
                body,
                actions,
            )
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                this.cancel_close_browser_tab(cx);
            }))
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
