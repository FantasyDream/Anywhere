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
        let reflow = self.should_wrap_search_header(window.viewport_size().width);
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
                (IconName::Search, l10n::type_file_name(self.locale), None)
            } else if has_issue {
                (
                    IconName::TriangleAlert,
                    l10n::file_search_incomplete(self.locale),
                    Some(l10n::file_search_incomplete_help(self.locale)),
                )
            } else {
                (
                    IconName::Search,
                    l10n::no_matching_files(self.locale),
                    Some(l10n::file_search_no_results_help(self.locale)),
                )
            };
            let empty = components::empty_state(icon, title, detail);
            let offer_all_types = !idle
                && self.file_search.filter != FileSearchFilter::All
                && !self.model.object_actions_active
                && progress.is_some_and(|progress| progress.finished && progress.issue_count == 0);
            empty
                .when(offer_all_types, |state| {
                    state.child(
                        components::flat_pill_button("file-search-all-types")
                            .label(l10n::search_all_file_types(self.locale))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.select_file_filter(FileSearchFilter::All, cx);
                                this.focus_active_editor(window, cx);
                            })),
                    )
                })
                .into_any_element()
        } else {
            self.render_scrollable_uniform_list_with_on_scroll(
                "file-search-list",
                self.model.rows.len(),
                &self.scrolls.tool_lists.file_search,
                |this, _, _, cx| {
                    if this.scrolls.file_search_base().offset().y
                        + this.scrolls.file_search_base().max_offset().y
                        <= px(24.)
                    {
                        this.request_more_files(false, cx);
                    }
                },
                cx,
                |this, index, cx| {
                    this.render_row(
                        index,
                        this.file_search.browsing && this.model.selected == index,
                        cx,
                    )
                    .into_any_element()
                },
            )
            .into_any_element()
        };

        let filter_bar = self.render_file_search_filter(cx);

        let title = self.page_search_title(
            SharedString::from(self.file_range_label()),
            self.search_input(),
            "file-search-input",
            l10n::search_files_folders(self.locale),
        );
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
        if let Some(notice) = self.notice.clone() {
            root = root.child(
                div()
                    .mx(px(metrics::SPACE_MD))
                    .mb(px(metrics::SPACE_SM))
                    .child(components::notice(notice, self.notice_kind)),
            );
        }
        let has_status = !awaiting_snapshot
            && (self.file_search.page_in_flight
                || progress.is_some_and(|progress| !progress.finished || progress.issue_count > 0));
        if has_status {
            root = root.child(
                div()
                    .px(px(metrics::ROW_PADDING_X))
                    .py(px(metrics::SPACE_XS))
                    .border_b(px(metrics::DIVIDER_WIDTH))
                    .border_color(theme::divider())
                    .child(self.render_file_search_status(progress, cx)),
            );
        }
        root.child(div().flex_1().min_h(px(0.)).flex().flex_col().child(rows))
            .into_any_element()
    }

    fn render_file_search_status(
        &self,
        progress: Option<&anywhere_protocol::FileSearchProgress>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let issues = progress.is_some_and(|progress| progress.issue_count > 0);
        let issue_count = progress.map_or(0, |progress| progress.issue_count);
        let finished = progress.is_some_and(|progress| progress.finished);
        let scanning = self.file_search.page_in_flight || !finished;
        let headline = if finished && issues {
            l10n::partial_results(self.locale)
        } else {
            l10n::searching(self.locale)
        };
        let detail = issues.then(|| l10n::search_issues(self.locale, issue_count as i64));
        let label = detail
            .as_ref()
            .map(|detail| format!("{headline} · {detail}"))
            .unwrap_or_else(|| headline.clone());
        let leading_indicator: AnyElement = if scanning && !issues {
            Spinner::new()
                .xsmall()
                .color(theme::accent())
                .into_any_element()
        } else {
            Icon::new(IconName::TriangleAlert)
                .size(px(metrics::ICON_SIZE))
                .text_color(theme::warning())
                .into_any_element()
        };
        div()
            .id("file-search-status")
            .test_support()
            .flex_1()
            .min_w_0()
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
                            .truncate()
                            .caption_text()
                            .text_color(theme::secondary())
                            .child(headline),
                    )
                    .when_some(detail, |row, detail| {
                        row.child(
                            div()
                                .truncate()
                                .caption_text()
                                .text_color(theme::muted())
                                .child(detail),
                        )
                    }),
            )
            .when(issues, |row| {
                let retry = l10n::retry(self.locale);
                row.child(
                    Button::new("retry-file-search")
                        .secondary()
                        .icon(IconName::RefreshCw)
                        .accessibility_label(retry.clone())
                        .tooltip(retry)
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
        components::flat_pill_button("file-search-controls")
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
