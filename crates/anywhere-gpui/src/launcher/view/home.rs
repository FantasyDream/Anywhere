//! Launcher home, search header, and scope bar.
use super::*;

impl LauncherView {
    pub(super) fn render_launcher(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let compact = self.compact_home();
        let has_scope_bar = self.has_scope_bar();
        let has_panel = self.launcher_has_panel();
        let context_strip = self.render_current_app_context_strip();
        let scope_controls = has_scope_bar.then(|| self.render_launcher_scope_bar(cx));
        let result_heading = self.result_heading();

        let search_header = self.render_launcher_search_header(cx);

        let mut root = div()
            .id("launcher-surface")
            .key_context("Launcher")
            .track_focus(&self.surface_focus_handle)
            .on_action(cx.listener(Self::on_action_toggle_preview))
            .on_action(cx.listener(Self::on_action_close_preview_to_editor))
            .on_action(cx.listener(Self::on_action_toggle_object_actions))
            .on_action(cx.listener(Self::on_action_switch_root_mode))
            .size_full()
            .flex()
            .flex_col()
            .child(search_header);
        if compact {
            return root.into_any_element();
        }
        if self.root_navigation_open {
            return root
                .child(div().h(px(metrics::DIVIDER_WIDTH)).bg(theme::divider()))
                .child(self.render_root_navigation(cx))
                .into_any_element();
        }
        root = root.child(div().h(px(metrics::DIVIDER_WIDTH)).bg(theme::divider()));
        if let Some(strip) = context_strip {
            root = root.child(strip);
        }
        if let Some(controls) = scope_controls {
            root = root.child(controls);
        }
        if let Some(title) = result_heading {
            root = root.child(
                div()
                    .id("launcher-result-heading")
                    .test_support()
                    .aria_label(title.clone())
                    .h(px(metrics::SECTION_HEADER_HEIGHT))
                    .px(px(22.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(metrics::LABEL_SIZE * self.reading_scale()))
                            .line_height(px(metrics::LABEL_SIZE
                                * metrics::CAPTION_LINE_HEIGHT
                                * self.reading_scale()))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::secondary())
                            .child(title),
                    ),
            );
        }
        if has_panel {
            let rows = self.render_launcher_rows(cx);
            root = root.child(div().flex_1().min_h_0().flex().flex_col().child(rows));
        }
        if let Some(notice) = self.notice.clone() {
            root = root.child(self.render_launcher_notice(notice, cx));
        }
        root.into_any_element()
    }

    fn render_launcher_notice(&self, notice: String, cx: &Context<Self>) -> AnyElement {
        let scale = self.reading_scale();
        let notice_height = self.launcher_notice_height();
        let (_, surface, border) = components::notice_style(self.notice_kind);
        let line_height = px(metrics::CAPTION_SIZE * metrics::NOTICE_LINE_HEIGHT * scale);
        let text_color = if self.notice_kind == components::NoticeKind::Progress {
            theme::secondary()
        } else {
            theme::primary()
        };
        let dismissible = self.notice_kind != components::NoticeKind::Progress;
        div()
            .id("launcher-notice")
            .test_support()
            .h(px(notice_height))
            .w_full()
            .flex_shrink_0()
            .border_t(px(metrics::DIVIDER_WIDTH))
            .border_color(border)
            .bg(surface)
            .child(
                div()
                    .id("launcher-notice-scroll")
                    .test_support()
                    .size_full()
                    .track_scroll(&self.scrolls.notice)
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .min_h_full()
                            .px(px(metrics::SPACE_XL))
                            .py(px(metrics::SPACE_SM))
                            .flex()
                            .items_center()
                            .gap(px(metrics::SPACE_SM))
                            .child(
                                div()
                                    .flex_none()
                                    .h(line_height)
                                    .flex()
                                    .items_center()
                                    .child(components::notice_leading_indicator(
                                        self.notice_kind,
                                        scale,
                                    )),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_size(px(metrics::CAPTION_SIZE * scale))
                                    .line_height(line_height)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(text_color)
                                    .child(notice),
                            )
                            .when(dismissible, |row| {
                                row.child(
                                    div()
                                        .id("launcher-notice-dismiss")
                                        .test_support()
                                        .role(gpui_kit::Role::Button)
                                        .aria_label(l10n::close(self.locale))
                                        .flex_none()
                                        .p(px(metrics::SPACE_XS))
                                        .rounded(px(metrics::CONTROL_RADIUS))
                                        .cursor_pointer()
                                        .text_color(theme::muted())
                                        .hover(|style| {
                                            style.bg(theme::hover()).text_color(theme::primary())
                                        })
                                        .child(
                                            Icon::new(IconName::X)
                                                .size(px(metrics::ROW_KEYCAP_ICON_SIZE * scale)),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.clear_notice();
                                            this.return_to_search_input(window, cx);
                                            this.resize_current_window(cx);
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .vertical_scrollbar(&self.scrolls.notice),
            )
            .into_any_element()
    }

    fn render_launcher_scope_bar(&self, cx: &Context<Self>) -> AnyElement {
        let scale = self.reading_scale();
        div()
            .h(px(metrics::PAGE_TOOLBAR_HEIGHT))
            .flex_none()
            .px(px(metrics::ROW_PADDING_X))
            .pt(px(metrics::SPACE_SM))
            .row_centered(metrics::SPACE_SM)
            .child(
                div()
                    .id("launcher-scope-scroll")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .row_centered(metrics::SPACE_XS)
                    .overflow_x_scroll()
                    .track_scroll(&self.scrolls.scope)
                    .children(
                        self.model
                            .scopes
                            .iter()
                            .map(|scope| self.scope_button(scope, cx)),
                    ),
            )
            .child(
                div()
                    .id("launcher-scope-hint")
                    .test_support()
                    .flex_none()
                    .w(px(metrics::PAGE_TOOLBAR_HEIGHT * scale))
                    .flex()
                    .justify_center()
                    .text_size(px(metrics::KEYCAP_FONT_SIZE * scale))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::muted())
                    .child("Tab"),
            )
            .into_any_element()
    }

    fn scope_button(
        &self,
        scope: &crate::launcher::LauncherScope,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        use anywhere_core::core::action::group::groups;

        let selected = self.model.selected_scope.as_deref() == Some(scope.id.as_str());
        let scale = self.reading_scale();
        let glyph = match scope.id.as_str() {
            _ if scope.is_current_app => IconName::AppWindow,
            groups::FOLDER => IconName::Folder,
            groups::FILE => IconName::File,
            groups::GIT => IconName::GitBranch,
            groups::WEB => IconName::Globe,
            groups::JSON => IconName::Braces,
            groups::TOOLS => IconName::Command,
            groups::RUST | groups::NODE | groups::MAVEN | groups::GRADLE | groups::SPRING_BOOT => {
                IconName::Code
            }
            _ => IconName::Blocks,
        };
        let ink = if selected {
            theme::accent_ink()
        } else {
            theme::secondary()
        };
        let tooltip = if scope.is_current_app {
            l10n::all_actions_available_in_the_current_app(self.locale)
        } else {
            l10n::filter_actions(self.locale, &scope.label)
        };
        let id = scope.id.clone();
        div()
            .id(SharedString::from(format!("scope-{id}")))
            .test_support()
            .role(gpui_kit::Role::Button)
            .aria_label(scope.label.clone())
            .aria_selected(selected)
            .tooltip(components::text_tooltip(l10n::shortcut_hint(
                self.locale,
                &tooltip,
                "Tab / Shift+Tab",
            )))
            .flex_none()
            .h(px(metrics::FILTER_HEIGHT))
            .max_w(px(metrics::MENU_WIDTH * scale))
            .px(px(metrics::LIST_PADDING_X))
            .row_centered(metrics::SPACE_XS)
            .rounded(px(metrics::PILL_RADIUS))
            .bg(if selected {
                theme::accent_fill()
            } else {
                theme::control_surface()
            })
            .when(!selected, |chip| {
                chip.hover(|style| style.bg(theme::selected()))
            })
            .cursor_pointer()
            .text_color(ink)
            .text_size(px(metrics::FILTER_SIZE * scale))
            .line_height(px(metrics::FILTER_SIZE
                * metrics::CAPTION_LINE_HEIGHT
                * scale))
            .font_weight(FontWeight::MEDIUM)
            .child(
                Icon::new(glyph)
                    .size(px(metrics::ROW_KEYCAP_ICON_SIZE * scale))
                    .text_color(ink),
            )
            .child(div().min_w_0().truncate().child(scope.label.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.return_to_search_input(window, cx);
                this.mark_scope_user_controlled();
                this.model.select_scope(Some(id.clone()));
                this.reveal_selected_scope();
                this.request_live_update(cx);
                this.clear_notice();
                this.resize_current_window(cx);
                cx.notify();
            }))
    }

    pub(super) fn current_app_label(&self) -> Option<String> {
        if self.input_mode != InputMode::Environment {
            return None;
        }
        self.model
            .scopes
            .iter()
            .find(|scope| scope.is_current_app)
            .map(|scope| scope.label.clone())
            .or_else(|| {
                self.model
                    .context_summary()
                    .iter()
                    .find(|ctx| ctx.source == ContextSource::ForegroundApplication)
                    .map(|ctx| ctx.label.clone())
            })
            .filter(|label| !label.trim().is_empty())
    }

    pub(super) fn current_app_target_context(
        &self,
    ) -> Option<&anywhere_protocol::ContextPresentation> {
        if self.screen != Screen::Launcher
            || self.input_mode != InputMode::Environment
            || self.root_navigation_open
            || self.model.object_actions_active
            || self.model.menu_path().is_some()
        {
            return None;
        }
        self.model.context_summary().iter().find(|ctx| {
            matches!(
                ctx.source,
                ContextSource::FinderSelection
                    | ContextSource::SelectedText
                    | ContextSource::BrowserCurrentPage
            ) && !ctx.label.trim().is_empty()
        })
    }

    fn render_current_app_context_strip(&self) -> Option<AnyElement> {
        let ctx = self.current_app_target_context()?;
        let scale = self.reading_scale();
        let icon = match ctx.source {
            ContextSource::FinderSelection => IconName::Folder,
            ContextSource::SelectedText => IconName::FileText,
            ContextSource::BrowserCurrentPage => IconName::Globe,
            _ => IconName::Layers,
        };
        let source_tag = match ctx.source {
            ContextSource::FinderSelection => {
                crate::platform::capabilities::file_selection_label(self.locale)
            }
            ContextSource::SelectedText => l10n::selected_text(self.locale),
            ContextSource::BrowserCurrentPage => l10n::browser_current_page(self.locale),
            _ => String::new(),
        };
        let detail = if ctx.detail.trim().is_empty() {
            None
        } else {
            Some(format_path_middle_truncated(&ctx.detail))
        };
        Some(
            div()
                .id("launcher-current-app-context")
                .test_support()
                .h(px(metrics::PAGE_TOOLBAR_HEIGHT))
                .flex_shrink_0()
                .px(px(metrics::SPACE_XL))
                .bg(theme::selected().opacity(0.32))
                .border_b(px(metrics::DIVIDER_WIDTH))
                .border_color(theme::divider())
                .flex()
                .items_center()
                .gap(px(metrics::SPACE_SM))
                .child(
                    Icon::new(icon)
                        .size(px(metrics::ICON_SIZE))
                        .text_color(theme::secondary()),
                )
                .child(
                    div()
                        .flex_none()
                        .max_w_1_2()
                        .truncate()
                        .caption_text_scaled(scale)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::primary())
                        .child(ctx.label.clone()),
                )
                .when_some(detail, |row, detail| {
                    row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .caption_text_scaled(scale)
                            .text_color(theme::muted())
                            .child(detail),
                    )
                })
                .when(ctx.detail.trim().is_empty(), |row| {
                    row.child(div().flex_1())
                })
                .when(!source_tag.is_empty(), |row| {
                    row.child(
                        div()
                            .flex_none()
                            .px(px(metrics::SPACE_SM))
                            .py(px(metrics::KEYCAP_PADDING_Y))
                            .rounded(px(metrics::PILL_RADIUS))
                            .bg(theme::control_surface())
                            .caption_text_scaled(scale)
                            .text_color(theme::secondary())
                            .child(source_tag),
                    )
                })
                .into_any_element(),
        )
    }

    pub(super) fn can_route_launcher_query(&self) -> bool {
        self.screen == Screen::Launcher
            && self.input_mode == InputMode::Search
            && !self.model.query.trim().is_empty()
            && self.model.menu_path().is_none()
            && !self.model.object_actions_active
            && !self.root_navigation_open
            && !self.model.loading
    }

    pub(super) fn can_search_launcher_query_in_files(&self) -> bool {
        self.can_route_launcher_query()
            && self.model.selected_scope.is_none()
            && self.preferences.file_search_enabled
            && self.live.is_some()
    }

    pub(super) fn search_files_from_launcher(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_search_launcher_query_in_files() || self.search_input_is_composing(window, cx)
        {
            return false;
        }
        self.open_screen(Screen::FileSearch, window, cx);
        true
    }

    pub(super) fn launcher_empty_action(&self) -> Option<LauncherEmptyAction> {
        if !self.can_route_launcher_query()
            || self.model.query_differs_from_snapshot()
            || !self.model.rows.is_empty()
        {
            return None;
        }
        if self.model.selected_scope.is_some() {
            Some(LauncherEmptyAction::SearchAllScopes)
        } else if self.can_search_launcher_query_in_files() {
            Some(LauncherEmptyAction::SearchFiles)
        } else {
            None
        }
    }

    pub(super) fn use_launcher_empty_action(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.launcher_empty_action() {
            Some(LauncherEmptyAction::SearchFiles) => {
                self.search_files_from_launcher(window, cx);
            }
            Some(LauncherEmptyAction::SearchAllScopes) => {
                self.mark_scope_user_controlled();
                self.model.select_scope(None);
                self.reveal_selected_scope();
                self.request_live_update(cx);
                self.clear_notice();
                self.resize_current_window(cx);
            }
            None => return,
        }
        cx.notify();
    }

    pub(super) fn render_search_files_shortcut(
        &self,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let scale = self.reading_scale();
        let label = l10n::search_files_for(self.locale, self.model.query.trim());
        let shortcut = l10n::shift_enter(self.locale);
        let hint = l10n::shortcut_hint(self.locale, &label, &shortcut);
        let button = Button::new("launcher-search-files")
            .ghost()
            .small()
            .accessibility_label(label)
            .tooltip(hint)
            .on_click(cx.listener(|this, _, window, cx| {
                this.search_files_from_launcher(window, cx);
            }));
        if compact {
            button.icon(IconName::Files)
        } else {
            button
                .text_size(px(metrics::CONTROL_FONT_SIZE * scale))
                .label(l10n::files(self.locale))
                .child(components::keycap_scaled(shortcut, scale))
        }
    }

    pub(super) fn render_launcher_rows(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.model.loading {
            div()
                .flex_1()
                .min_h(px(metrics::PAGE_HEADER_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(metrics::SPACE_SM))
                .text_size(px(metrics::BODY_SIZE * self.reading_scale()))
                .text_color(theme::secondary())
                .child(Spinner::new().xsmall().color(theme::accent()))
                .child(l10n::searching(self.locale))
                .into_any_element()
        } else if self.model.rows.is_empty() {
            div()
                .flex_1()
                .min_h(px(metrics::PAGE_HEADER_HEIGHT))
                .flex_col()
                .gap(px(metrics::SPACE_XS))
                .flex()
                .items_center()
                .justify_center()
                .px(px(metrics::SPACE_XL))
                .child(
                    div()
                        .body_text_scaled(self.reading_scale())
                        .text_color(theme::secondary())
                        .truncate()
                        .child(self.launcher_empty_message()),
                )
                .when(
                    self.can_route_launcher_query()
                        && self.model.selected_scope.is_none()
                        && !self.model.query_differs_from_snapshot()
                        && !self.preferences.file_search_enabled,
                    |row| {
                        row.child(
                            div()
                                .caption_text_scaled(self.reading_scale())
                                .text_color(theme::muted())
                                .truncate()
                                .child(l10n::try_another_keyword(self.locale)),
                        )
                    },
                )
                .when_some(self.launcher_empty_action(), |row, action| {
                    row.child(
                        Button::new("launcher-empty-recovery")
                            .ghost()
                            .label(if action == LauncherEmptyAction::SearchFiles {
                                l10n::search_files_for(self.locale, self.model.query.trim())
                            } else {
                                l10n::search_all_scopes(self.locale)
                            })
                            .child(components::keycap_scaled("↵", self.reading_scale()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.use_launcher_empty_action(window, cx);
                            })),
                    )
                })
                .into_any_element()
        } else {
            self.render_scrollable_uniform_list(
                "launcher-results",
                self.model.rows.len(),
                &self.scrolls.tool_lists.launcher,
                cx,
                |this, index, cx| {
                    this.render_row(index, this.model.selected == index, cx)
                        .into_any_element()
                },
            )
            .into_any_element()
        }
    }

    pub(super) fn launcher_header_leading_control(
        &self,
        browsing: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let back_label = if browsing {
            Some(l10n::back_to_results(self.locale))
        } else if self.input_mode == InputMode::Content {
            Some(l10n::back_esc(self.locale))
        } else {
            None
        };
        if let Some(label) = back_label {
            div()
                .id("launcher-back")
                .test_support()
                .role(gpui_kit::Role::Button)
                .aria_label(label.clone())
                .cursor_pointer()
                .size(px(metrics::ROW_ICON_SLOT))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(metrics::PILL_RADIUS))
                .hover(|style| style.bg(theme::hover()))
                .tooltip(components::text_tooltip(label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if browsing {
                        this.go_back(window, cx);
                    } else {
                        this.escape_launcher_root(window, cx);
                    }
                }))
                .child(
                    Icon::new(IconName::ArrowLeft)
                        .size(px(metrics::SEARCH_LEADING_ICON_SIZE))
                        .text_color(theme::primary()),
                )
                .into_any_element()
        } else if self.input_mode == InputMode::Environment {
            div()
                .size(px(metrics::ROW_ICON_SLOT))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(metrics::CONTROL_RADIUS))
                .bg(theme::selected())
                .child(
                    Icon::new(IconName::AppWindow)
                        .size(px(metrics::SPACE_LG))
                        .text_color(theme::primary()),
                )
                .into_any_element()
        } else {
            div()
                .size(px(metrics::ROW_ICON_SLOT))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Search)
                        .size(px(metrics::SEARCH_LEADING_ICON_SIZE))
                        .text_color(theme::primary()),
                )
                .into_any_element()
        }
    }

    pub(super) fn render_launcher_search_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.reading_scale();
        let mode_label = self.header_mode_label();
        let browsing = self.model.object_actions_active || self.model.menu_path().is_some();
        let leading_control = self.launcher_header_leading_control(browsing, cx);
        let current_app_name = self.current_app_label().filter(|_| {
            !self.has_scope_bar() || !self.model.scopes.iter().any(|scope| scope.is_current_app)
        });
        let mode_control = (!browsing && self.input_mode != InputMode::Content).then(|| {
            div()
                .id("launcher-mode-toggle")
                .test_support()
                .role(gpui_kit::Role::Button)
                .tab_index(0)
                .border(px(metrics::CONTROL_BORDER_WIDTH))
                .border_color(theme::control_border())
                .focus_visible(|style| style.border_color(theme::focus_ring()))
                .aria_label(l10n::navigation_modes(self.locale))
                .aria_expanded(self.root_navigation_open)
                .aria_disabled(self.model.loading)
                .min_h(px(metrics::CONTROL_HEIGHT + metrics::SPACE_XS))
                .px(px(metrics::LIST_PADDING_X))
                .text_size(px(metrics::LABEL_SIZE * scale))
                .line_height(px(metrics::LABEL_SIZE
                    * metrics::CAPTION_LINE_HEIGHT
                    * scale))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::primary())
                .flex_none()
                .row_centered(metrics::SPACE_SM)
                .rounded(px(metrics::PILL_RADIUS))
                .bg(if self.root_navigation_open {
                    theme::selected()
                } else {
                    theme::control_surface()
                })
                .tooltip(components::text_tooltip(l10n::shortcut_hint(
                    self.locale,
                    &l10n::navigation_modes(self.locale),
                    &crate::platform::primary_shortcut_label("Enter"),
                )))
                .when(!self.model.loading, |element| {
                    element
                        .cursor_pointer()
                        .hover(|style| style.bg(theme::selected()))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.preview.open || this.preview.busy {
                                this.close_preview(cx);
                            }
                            this.toggle_root_navigation(cx);
                            this.return_to_search_input(window, cx);
                        }))
                })
                .when(self.model.loading, |element| element.opacity(0.45))
                .child(
                    Icon::new(if self.input_mode == InputMode::Search {
                        IconName::Globe
                    } else {
                        IconName::Layers
                    })
                    .size(px(metrics::ICON_SIZE))
                    .text_color(theme::secondary()),
                )
                .child({
                    let label = div().max_w(px(metrics::SETTINGS_SIDEBAR_WIDTH)).truncate();
                    if let Some(name) = current_app_name {
                        label
                            .id("launcher-current-app-label")
                            .test_support()
                            .child(name)
                            .into_any_element()
                    } else {
                        label
                            .child(if self.input_mode == InputMode::Search {
                                l10n::global_search(self.locale)
                            } else {
                                l10n::current_app(self.locale)
                            })
                            .into_any_element()
                    }
                })
                .child(
                    Icon::new(if self.root_navigation_open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .size(px(metrics::ROW_KEYCAP_ICON_SIZE * scale)),
                )
                .into_any_element()
        });
        let launcher_editor = self.render_launcher_editor(scale);

        let compact_files = self.search_header_layout == SearchHeaderLayout::CompactButton;
        let wrapped = self.search_header_layout == SearchHeaderLayout::Wrapped;
        let controls = div()
            .flex_none()
            .row_centered(metrics::SPACE_XS)
            .when(
                self.can_search_launcher_query_in_files() && !self.model.rows.is_empty(),
                |controls| controls.child(self.render_search_files_shortcut(compact_files, cx)),
            )
            .children(mode_control)
            .into_any_element();
        let (inline, below) = if wrapped {
            (None, Some(controls))
        } else {
            (Some(controls), None)
        };
        let input_row = div()
            .h(px(self.launcher_input_height()
                - metrics::SPACE_MD
                - if wrapped {
                    metrics::PAGE_TOOLBAR_HEIGHT
                } else {
                    0.
                }))
            .flex_shrink_0()
            .px(px(metrics::ROW_PADDING_X))
            .flex()
            .items_center()
            .child(leading_control)
            .child(div().w(px(metrics::ROW_ICON_GAP)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .min_h(px(0.))
                    .gap(px(if self.input_mode == InputMode::Content {
                        6.
                    } else {
                        2.
                    }))
                    .when_some(mode_label, |element, label| {
                        element.child(
                            div()
                                .id(if self.input_mode == InputMode::Environment {
                                    "launcher-current-app-label"
                                } else {
                                    "launcher-mode-label"
                                })
                                .test_support()
                                .truncate()
                                .text_size(px(metrics::PAGE_MODE_SIZE))
                                .line_height(px(
                                    metrics::PAGE_MODE_SIZE * metrics::CAPTION_LINE_HEIGHT
                                ))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme::primary())
                                .child(label),
                        )
                    })
                    .child(
                        div()
                            .id("launcher-search-input-slot")
                            .test_support()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .w_full()
                            .child(launcher_editor),
                    ),
            )
            .children(inline);
        div()
            .id("launcher-search-header")
            .test_support()
            .flex_none()
            .flex()
            .flex_col()
            .mx(px(metrics::LIST_PADDING_X))
            .my(px(metrics::SPACE_MD / 2.))
            .child(input_row)
            .when_some(below, |header, controls| {
                header.child(
                    div()
                        .h(px(metrics::PAGE_TOOLBAR_HEIGHT))
                        .flex()
                        .items_center()
                        .justify_end()
                        .px(px(metrics::SPACE_LG))
                        .child(controls),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_launcher_editor(&self, scale: f32) -> AnyElement {
        if self.input_mode == InputMode::Content {
            Textarea::new(self.content_input())
                .accessibility_id("launcher-search-input")
                .aria_label(self.desired_search_placeholder())
                .appearance(false)
                .bordered(false)
                .text_size(px(metrics::CONTENT_INPUT_SIZE * scale))
                .p(px(0.))
                .w_full()
                .max_h(px(metrics::CONTENT_INPUT_MAX_HEIGHT))
                .into_any_element()
        } else if let Some(input) = &self.input {
            Input::new(input)
                .id("launcher-search-input")
                .aria_label(self.desired_search_placeholder())
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .cleanable(true)
                .text_size(px(metrics::PAGE_HEADING_SIZE * scale))
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(metrics::PAGE_HEADING_LINE_HEIGHT * scale))
                .p(px(0.))
                .w_full()
                .into_any_element()
        } else {
            div().into_any_element()
        }
    }

    pub(super) fn keycap(&self, value: impl Into<SharedString>) -> impl IntoElement {
        components::keycap_scaled(value, self.reading_scale())
    }
}

impl LauncherView {
    pub(super) fn reading_scale(&self) -> f32 {
        self.preferences.ui_text_scale.factor()
    }

    pub(super) fn search_header_min_text_width(&self) -> gpui_kit::Pixels {
        px(12. * metrics::PAGE_HEADING_SIZE * self.reading_scale())
    }

    pub(super) fn should_wrap_search_header(&self, width: gpui_kit::Pixels) -> bool {
        width < px(metrics::LAUNCHER_REFLOW_WIDTH)
            || width - px(metrics::SEARCH_REFLOW_TEXT_RESERVE) < self.search_header_min_text_width()
    }

    pub(super) fn resolve_search_header_layout(
        &self,
        width: gpui_kit::Pixels,
    ) -> SearchHeaderLayout {
        if self.input_mode == InputMode::Content
            || self.model.object_actions_active
            || self.model.menu_path().is_some()
        {
            return SearchHeaderLayout::Full;
        }
        let min_text = self.search_header_min_text_width();
        if width >= px(metrics::LAUNCHER_REFLOW_WIDTH)
            && width - px(metrics::SEARCH_REFLOW_TEXT_RESERVE) >= min_text
        {
            SearchHeaderLayout::Full
        } else if width >= px(metrics::LAUNCHER_REFLOW_WIDTH)
            && width - px(metrics::SEARCH_COMPACT_TEXT_RESERVE) >= min_text
            && self.can_search_launcher_query_in_files()
            && !self.model.rows.is_empty()
        {
            SearchHeaderLayout::CompactButton
        } else {
            SearchHeaderLayout::Wrapped
        }
    }

    pub(super) fn launcher_input_height(&self) -> f32 {
        metrics::PAGE_HEADER_HEIGHT
            + (self.reading_scale() - 1.) * metrics::PAGE_HEADING_LINE_HEIGHT
            + if self.search_header_layout == SearchHeaderLayout::Wrapped {
                metrics::PAGE_TOOLBAR_HEIGHT
            } else {
                0.
            }
            + if self.input_mode == InputMode::Content {
                2. * metrics::SPACE_MD
            } else {
                0.0
            }
    }

    pub(super) fn file_range_label(&self) -> String {
        let roots = self
            .model
            .file_search_progress()
            .map(|progress| progress.roots.as_slice())
            .unwrap_or_default();
        if roots.is_empty() {
            return l10n::file_search(self.locale);
        }
        if roots.len() > 1 {
            return l10n::file_locations(self.locale, roots.len() as i64);
        }
        let root = roots.first().map(String::as_str).unwrap_or_default();
        let name = root
            .split(['/', '\\'])
            .rfind(|part| !part.is_empty())
            .unwrap_or(root);
        l10n::file_range(self.locale, name)
    }

    pub(super) fn header_mode_label(&self) -> Option<String> {
        match self.screen {
            Screen::FileSearch => Some(self.file_range_label()),
            Screen::Launcher if self.input_mode == InputMode::Content => {
                let source = self
                    .model
                    .context_summary()
                    .iter()
                    .find_map(|context| match context.source {
                        ContextSource::SelectedText => Some(l10n::selected_text(self.locale)),
                        ContextSource::Clipboard => Some(l10n::clipboard_text(self.locale)),
                        _ => None,
                    })
                    .unwrap_or_else(|| l10n::clipboard_text(self.locale));
                Some(source)
            }
            Screen::Launcher if self.input_mode == InputMode::Environment => None,
            _ => None,
        }
    }

    pub(super) fn result_heading(&self) -> Option<String> {
        if self.screen != Screen::Launcher {
            return None;
        }
        if self.model.object_actions_active {
            return Some(l10n::actions(self.locale));
        }
        if let Some(path) = self.model.menu_path() {
            let path = if path.is_empty() {
                l10n::menus(self.locale)
            } else {
                format!("{} › {}", l10n::menus(self.locale), path.join(" › "))
            };
            return Some(path);
        }
        if self.input_mode == InputMode::Content {
            return Some(l10n::content_actions(self.locale));
        }
        None
    }

    pub(super) fn launcher_empty_message(&self) -> String {
        if self.input_mode == InputMode::Content {
            return l10n::no_content_actions(self.locale);
        }
        if self.model.selected_scope.is_some() {
            return if self.model.query.trim().is_empty() {
                l10n::no_actions_available(self.locale)
            } else {
                l10n::no_matching_actions(self.locale)
            };
        }
        if !self.model.query.trim().is_empty() {
            l10n::no_matching_actions(self.locale)
        } else {
            l10n::no_results(self.locale)
        }
    }
}

impl LauncherView {
    pub(super) fn has_scope_bar(&self) -> bool {
        if self.screen != Screen::Launcher || self.model.scopes.is_empty() {
            return false;
        }
        if self.input_mode == InputMode::Search
            && self.model.selected_scope.is_none()
            && self.model.query.trim().is_empty()
        {
            return false;
        }
        self.model.scopes.len() > 1 || !self.model.scopes[0].is_current_app
    }
}

impl LauncherView {
    pub(super) fn launcher_has_panel(&self) -> bool {
        self.input_mode == InputMode::Environment
            || self.model.loading
            || !self.model.rows.is_empty()
            || !self.model.query.trim().is_empty()
            || self.model.selected_scope.is_some()
            || self.input_mode == InputMode::Content
            || self.model.object_actions_active
            || self.model.menu_path().is_some()
            || self.result_heading().is_some()
    }

    pub(super) fn selected_scope_item_index(&self) -> usize {
        self.model
            .selected_scope
            .as_deref()
            .and_then(|selected| {
                self.model
                    .scopes
                    .iter()
                    .position(|scope| scope.id == selected)
            })
            .unwrap_or(0)
    }

    pub(super) fn reveal_selected_scope(&self) {
        if self.has_scope_bar() {
            self.scrolls
                .scope
                .scroll_to_item(self.selected_scope_item_index());
        }
    }

    pub(super) fn reveal_result_row(&self, index: usize) {
        if let Some(panel) = self
            .object_panel
            .as_ref()
            .filter(|_| self.model.object_actions_active)
        {
            panel.scroll.scroll_to_item(index);
            return;
        }
        let tool_scroll = match self.screen {
            Screen::Launcher => Some(&self.scrolls.tool_lists.launcher),
            Screen::FileSearch => Some(&self.scrolls.tool_lists.file_search),
            Screen::Clipboard => Some(&self.clipboard.scroll),
            Screen::ClipboardShelf => Some(&self.clipboard.controls.shelf_scroll),
            Screen::ApplicationHistory => Some(&self.app_history.scroll),
            Screen::BrowserWorkbench => Some(&self.browser.scroll),
            Screen::WebList => Some(&self.web_list.scroll),
            Screen::Tasks => Some(&self.tasks.scroll),
            _ => None,
        };
        if let Some(scroll) = tool_scroll {
            let index = if self.screen == Screen::Tasks {
                let Some(position) = self
                    .tasks
                    .model
                    .visible_indices()
                    .iter()
                    .position(|item| *item == index)
                else {
                    return;
                };
                position
            } else {
                index
            };
            scroll.scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
        } else {
            let scroll = match self.screen {
                Screen::WebPackages => &self.scrolls.web_packages,
                _ => return,
            };
            scroll.scroll_to_item(index);
        }
    }
}
