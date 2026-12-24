use super::*;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

impl LauncherView {
    pub(in crate::launcher::view) fn render_file_search(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let snapshot_is_current = !self.model.query_differs_from_snapshot()
            && self.model.revision >= self.live_state.request_revision;
        let awaiting_snapshot = self.model.loading
            || (self.live.is_some() && !self.model.query.trim().is_empty() && !snapshot_is_current);
        let progress = self
            .model
            .file_search_progress()
            .filter(|_| snapshot_is_current && !awaiting_snapshot);
        let status = progress.map(|progress| self.render_file_search_status(progress, cx));
        let rows = if awaiting_snapshot {
            components::loading_state(l10n::searching(self.locale))
                .id("file-search-initial-loading")
                .test_support()
                .into_any_element()
        } else if self.model.rows.is_empty() && progress.is_some_and(|progress| !progress.finished)
        {
            div().into_any_element()
        } else if self.model.rows.is_empty() {
            let has_issue = progress.is_some_and(|progress| progress.issue_count > 0);
            let idle = self.model.query.trim().is_empty();
            let (icon, title, detail) = if idle {
                (
                    IconName::Search,
                    l10n::find_files_folders(self.locale),
                    Some(l10n::type_file_name(self.locale)),
                )
            } else if has_issue {
                (
                    IconName::TriangleAlert,
                    l10n::no_results(self.locale),
                    Some(l10n::file_search_incomplete_help(self.locale)),
                )
            } else {
                (IconName::Search, l10n::no_matching_files(self.locale), None)
            };
            let empty = components::empty_state(icon, title, detail);
            let offer_all_types = !idle
                && self.file_search.filter != FileSearchFilter::All
                && !self.model.object_actions_active
                && progress.is_some_and(|progress| progress.finished && progress.issue_count == 0);
            empty
                .when(offer_all_types, |state| {
                    state.child(
                        Button::new("file-search-all-types")
                            .secondary()
                            .label(l10n::search_all_file_types(self.locale))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.select_file_filter(FileSearchFilter::All, cx);
                                this.focus_active_editor(window, cx);
                            })),
                    )
                })
                .into_any_element()
        } else {
            let scroll_area = div()
                .flex_1()
                .min_h(px(0.))
                .relative()
                .child(
                    gpui_kit::uniform_list(
                        "file-search-list",
                        self.model.rows.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|index| {
                                    this.render_row(
                                        index,
                                        this.file_search.browsing && this.model.selected == index,
                                        cx,
                                    )
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .size_full()
                    .px(px(metrics::LIST_PADDING_X))
                    .track_scroll(&self.scrolls.tool_lists.file_search)
                    .on_scroll(cx.listener(|this, _, _, cx| {
                        if this.scrolls.file_search_base().offset().y
                            + this.scrolls.file_search_base().max_offset().y
                            <= px(24.)
                        {
                            this.request_more_files(false, cx);
                        }
                    })),
                )
                .vertical_scrollbar(&self.scrolls.file_search_base());
            let mut list = div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .child(scroll_area);
            if self.file_search.page_in_flight {
                list = list.child(
                    div()
                        .h(px(metrics::FOOTER_HEIGHT))
                        .px(px(metrics::SPACE_MD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(metrics::SPACE_SM))
                        .child(Spinner::new().xsmall().color(theme::accent()))
                        .child(
                            div()
                                .caption_text()
                                .text_color(theme::muted())
                                .child(l10n::loading(self.locale)),
                        ),
                );
            }
            list.into_any_element()
        };

        let filter_bar = self.render_file_search_filter(cx);

        let title = self.page_search_title(
            SharedString::from(self.file_range_label()),
            self.search_input(),
            "file-search-input",
            l10n::search_files_folders(self.locale),
        );
        let reflow = self.should_wrap_search_header(window.viewport_size().width);
        let (header_filter, row_filter) = if reflow {
            (None, Some(filter_bar))
        } else {
            (Some(filter_bar), None)
        };
        let mut root = div()
            .id("file-search-surface")
            .key_context("FileSearch")
            .track_focus(&self.surface_focus_handle)
            .on_action(cx.listener(Self::on_action_toggle_preview))
            .on_action(cx.listener(Self::on_action_close_preview_to_editor))
            .on_action(cx.listener(Self::on_action_toggle_object_actions))
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_page_header(title, header_filter, cx))
            .child(Self::page_header_divider())
            .when_some(row_filter, |root, filter| {
                root.child(
                    div()
                        .flex_none()
                        .px(px(metrics::SPACE_XL))
                        .pb(px(metrics::SPACE_XS))
                        .child(filter),
                )
            });
        root = root.children(status);
        if let Some(notice) = self.notice.clone() {
            root = root.child(
                div()
                    .mx(px(metrics::SPACE_MD))
                    .mb(px(metrics::SPACE_SM))
                    .child(components::notice(notice, self.notice_kind)),
            );
        }
        root.child(div().flex_1().min_h(px(0.)).flex().flex_col().child(rows))
            .child(self.render_file_search_footer(progress, cx))
            .into_any_element()
    }

    fn render_file_search_footer(
        &self,
        progress: Option<&anywhere_protocol::FileSearchProgress>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.reading_scale();
        let count = progress
            .map(|p| p.confirmed_matches as usize)
            .unwrap_or_else(|| self.model.rows.len());
        let left = div()
            .text_size(px(metrics::LABEL_SIZE * scale))
            .text_color(theme::secondary())
            .child(l10n::file_found_count(self.locale, count as i64))
            .into_any_element();
        let selected = self.model.selected_row();
        let can_open = selected.as_ref().is_some_and(|row| row.enabled);
        let can_preview = self.can_preview_selected_file();
        let preview_desc =
            components::ActionDescriptor::new("file-footer-preview", l10n::preview(self.locale))
                .shortcut("␣")
                .enabled(can_open && can_preview);
        let open_desc =
            components::ActionDescriptor::new("file-footer-primary", l10n::open(self.locale))
                .shortcut("↵")
                .enabled(can_open);
        let actions_desc =
            components::ActionDescriptor::new("file-footer-actions", l10n::actions(self.locale))
                .shortcut(crate::platform::primary_shortcut_label("K"))
                .enabled(can_open);
        let right = div()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .when(can_preview, |bar| {
                bar.child(
                    components::footer_action_button(&preview_desc, false, false, scale).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.request_preview(cx);
                        }),
                    ),
                )
            })
            .child(
                components::footer_action_button(&open_desc, true, false, scale).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.activate_selection(cx);
                    }),
                ),
            )
            .child(components::footer_divider())
            .child(
                components::footer_action_button(&actions_desc, false, false, scale).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.show_object_actions(window, cx);
                    }),
                ),
            );
        components::footer_bar("file-search-footer", left, right).into_any_element()
    }

    fn render_file_search_status(
        &self,
        progress: &anywhere_protocol::FileSearchProgress,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let awaiting_matches = !progress.finished && progress.confirmed_matches == 0;
        let headline = if awaiting_matches {
            l10n::searching(self.locale)
        } else {
            l10n::file_found_count(self.locale, progress.confirmed_matches as i64)
        };
        let issues = progress.issue_count > 0;
        let (icon, tint) = if issues {
            (IconName::TriangleAlert, theme::warning())
        } else if progress.finished {
            (IconName::Check, theme::secondary())
        } else {
            (IconName::Search, theme::accent())
        };
        let mut details = Vec::new();
        if !progress.finished && !awaiting_matches {
            details.push(l10n::searching(self.locale));
        } else if progress.finished && issues {
            details.push(l10n::partial_results(self.locale));
        }
        if issues {
            details.push(l10n::search_issues(
                self.locale,
                progress.issue_count as i64,
            ));
        }
        let detail = details.join(" · ");
        let label = if detail.is_empty() {
            headline.clone()
        } else {
            format!("{headline} · {detail}")
        };
        let leading_indicator: AnyElement = if !progress.finished && !issues {
            Spinner::new()
                .xsmall()
                .color(theme::accent())
                .into_any_element()
        } else {
            Icon::new(icon)
                .size(px(metrics::ICON_SIZE))
                .text_color(tint)
                .into_any_element()
        };
        div()
            .id("file-search-status")
            .test_support()
            .h(px(metrics::MENU_ROW_HEIGHT))
            .flex_shrink_0()
            .px(px(metrics::SPACE_XL))
            .row_centered(metrics::SPACE_SM)
            .child(
                div()
                    .id("file-search-summary")
                    .test_support()
                    .role(gpui_kit::Role::Status)
                    .aria_label(label)
                    .flex_1()
                    .min_w_0()
                    .row_centered(metrics::SPACE_SM)
                    .child(leading_indicator)
                    .child(
                        div()
                            .flex_none()
                            .caption_text()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                            .child(headline),
                    )
                    .when(!detail.is_empty(), |row| {
                        row.child(
                            div()
                                .truncate()
                                .caption_text()
                                .text_color(theme::secondary())
                                .child(detail),
                        )
                    }),
            )
            .when(issues, |row| {
                row.child(
                    Button::new("retry-file-search")
                        .ghost()
                        .h(px(metrics::CONTROL_HEIGHT))
                        .label(l10n::retry(self.locale))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.model.hide_object_actions();
                            this.request_live_update(cx);
                        })),
                )
            })
            .into_any_element()
    }

    fn render_file_search_filter(&self, cx: &Context<Self>) -> AnyElement {
        let filters = [
            (FileSearchFilter::All, l10n::all_types(self.locale)),
            (FileSearchFilter::Files, l10n::files(self.locale)),
            (FileSearchFilter::Folders, l10n::folders(self.locale)),
            (FileSearchFilter::Documents, l10n::documents(self.locale)),
            (FileSearchFilter::Pdf, l10n::pdf(self.locale)),
            (FileSearchFilter::Images, l10n::images(self.locale)),
            (FileSearchFilter::Audio, l10n::audio(self.locale)),
            (FileSearchFilter::Video, l10n::video(self.locale)),
            (FileSearchFilter::Archives, l10n::archives(self.locale)),
            (FileSearchFilter::Code, l10n::code(self.locale)),
        ];
        let selected = self.file_search.filter;
        let label = filters
            .iter()
            .find(|(filter, _)| *filter == selected)
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| l10n::all_types(self.locale));
        let owner = cx.weak_entity();
        Button::new("file-search-controls")
            .secondary()
            .label(label)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (filter, label) in &filters {
                    let owner = owner.clone();
                    let filter = *filter;
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(filter == selected)
                            .on_click(move |_, window, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    this.select_file_filter(filter, cx);
                                    this.focus_active_editor(window, cx);
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }
}
