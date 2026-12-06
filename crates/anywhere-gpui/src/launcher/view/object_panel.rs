use super::*;

pub(super) struct ObjectPanel {
    pub input: Entity<InputState>,
    pub scroll: ScrollHandle,
    pub ready: bool,
    pub preview_selected: bool,
    target: SharedString,
    parent_query: String,
    parent: Option<ParentList>,
    previewable: bool,
    return_focus: Option<gpui_kit::FocusHandle>,
    _query_subscription: Subscription,
}

#[derive(Clone)]
struct ParentList {
    rows: Vec<LauncherRow>,
    selected: usize,
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    inset: gpui_kit::Pixels,
    scroll_offset: gpui_kit::Point<gpui_kit::Pixels>,
    size: gpui_kit::Size<gpui_kit::Pixels>,
}

impl ParentList {
    fn capture(view: &LauncherView, window: &Window) -> Option<Self> {
        let scroll = if view.screen == Screen::FileSearch {
            view.scrolls.file_search_base()
        } else {
            view.scrolls.launcher_base()
        };
        let bounds = scroll.bounds();
        let row_height = px(components::RowDensity::Regular.height_at(view.reading_scale()));
        let scroll_offset = scroll.offset();
        let start = (-scroll_offset.y).max(gpui_kit::Pixels::ZERO);
        let first = (start / row_height).floor() as usize;
        let selected = view.model.selected.checked_sub(first)?;
        let count = (bounds.size.height / row_height).ceil() as usize + 1;
        if selected >= count || bounds.size.height <= gpui_kit::Pixels::ZERO {
            return None;
        }
        let rows = (first..view.model.rows.len().min(first + count))
            .filter_map(|index| view.model.rows.get(index).map(std::borrow::Cow::into_owned))
            .collect();
        Some(Self {
            rows,
            selected,
            bounds,
            inset: row_height * first as f32 - start,
            scroll_offset,
            size: window.viewport_size(),
        })
    }

    fn panel_bounds(
        &self,
        window: &Window,
        row_height: f32,
        scale: f32,
    ) -> Option<(gpui_kit::Pixels, gpui_kit::Pixels)> {
        let size = window.viewport_size();
        if size != self.size || size.width < px(metrics::LAUNCHER_REFLOW_WIDTH * scale.max(1.0)) {
            return None;
        }
        let top = self.bounds.origin.y + self.inset + px(row_height * self.selected as f32);
        let bottom = top + px(row_height);
        let margin = px(metrics::SPACE_SM);
        let below = size.height - bottom - margin * 2.;
        let above = top - self.bounds.origin.y - margin * 2.;
        let minimum = px((metrics::MENU_HEADER_HEIGHT
            + metrics::SEARCH_FIELD_HEIGHT
            + 3. * metrics::MENU_ROW_HEIGHT)
            * scale);
        let max = px(metrics::POPOVER_MAX_HEIGHT * scale.max(1.0));
        if below >= minimum {
            Some((bottom + margin, below.min(max)))
        } else if above >= minimum {
            let height = above.min(max);
            Some((top - margin - height, height))
        } else {
            None
        }
    }
}

impl LauncherView {
    pub(super) fn begin_object_panel(
        &mut self,
        row: &LauncherRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = ParentList::capture(self, window);
        let previewable = self.can_preview_selected_file();
        let return_focus = window.focused(cx);
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(l10n::object_action_search(self.locale))
        });
        let subscription = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && this.model.object_actions_active {
                this.model
                    .set_object_action_query(input.read(cx).value().to_string());
                this.sync_object_panel_selection();
                cx.notify();
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.object_panel = Some(ObjectPanel {
            input,
            scroll: ScrollHandle::new(),
            ready: false,
            preview_selected: false,
            target: row.title.clone(),
            parent_query: self.model.query.clone(),
            parent,
            previewable,
            return_focus,
            _query_subscription: subscription,
        });
    }

    pub(super) fn restore_object_panel_state(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.object_panel.take() else {
            return;
        };
        let panel_focused = panel.input.read(cx).focus_handle(cx).is_focused(window);
        if let Some(parent) = panel.parent {
            let scroll = if self.screen == Screen::FileSearch {
                self.scrolls.file_search_base()
            } else {
                self.scrolls.launcher_base()
            };
            if scroll.offset() != parent.scroll_offset {
                scroll.set_offset(parent.scroll_offset);
            }
        }
        if panel_focused || panel.return_focus.is_some() {
            if let Some(focus) = panel.return_focus {
                focus.focus(window, cx);
            } else {
                self.focus_active_editor(window, cx);
            }
        }
    }

    pub(super) fn close_object_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model.hide_object_actions();
        self.restore_object_panel_state(window, cx);
        self.resize_current_window(cx);
        cx.notify();
    }

    pub(super) fn preview_row_matches(&self, panel: &ObjectPanel) -> bool {
        if !panel.previewable {
            return false;
        }
        let query = self.model.object_action_query().trim();
        if query.is_empty() {
            return true;
        }
        let label = l10n::preview(self.locale);
        !components::compute_match_highlights(&label, query).is_empty()
            || label.to_lowercase().contains(&query.to_lowercase())
            || "preview".contains(&query.to_lowercase())
    }

    pub(super) fn sync_object_panel_selection(&mut self) {
        let preview_matches = self
            .object_panel
            .as_ref()
            .is_some_and(|panel| self.preview_row_matches(panel));
        if let Some(panel) = &mut self.object_panel {
            if self.model.rows.is_empty() && panel.ready && preview_matches {
                panel.preview_selected = true;
            } else if !preview_matches {
                panel.preview_selected = false;
            }
        }
    }

    pub(super) fn move_object_panel_selection(&mut self, direction: i8) {
        let row_count = self.model.rows.len();
        let preview_matches = self
            .object_panel
            .as_ref()
            .is_some_and(|panel| panel.ready && self.preview_row_matches(panel));
        let Some(panel) = &mut self.object_panel else {
            return;
        };
        if !preview_matches {
            panel.preview_selected = false;
            if direction < 0 {
                self.model.select_previous();
            } else {
                self.model.select_next();
            }
            self.reveal_result_row(self.model.selected);
            return;
        }
        let total = row_count + 1;
        let current = if panel.preview_selected || row_count == 0 {
            row_count
        } else {
            self.model.selected.min(row_count - 1)
        };
        let next = if direction < 0 {
            (current + total - 1) % total
        } else {
            (current + 1) % total
        };
        if next == row_count {
            panel.preview_selected = true;
            panel.scroll.scroll_to_item(row_count);
        } else {
            panel.preview_selected = false;
            self.model.select_row(next);
            self.reveal_result_row(next);
        }
    }

    pub(super) fn activate_object_panel_selection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let activate_preview = self.object_panel.as_ref().is_some_and(|panel| {
            panel.ready && panel.preview_selected && self.preview_row_matches(panel)
        });
        if activate_preview {
            self.close_object_panel(window, cx);
            self.request_preview(cx);
            return true;
        }
        false
    }

    pub(super) fn object_panel_window_size(
        &self,
        window: &Window,
    ) -> Option<gpui_kit::Size<gpui_kit::Pixels>> {
        let parent = self.object_panel.as_ref()?.parent.as_ref()?;
        let scale = self.reading_scale();
        parent.panel_bounds(
            window,
            components::RowDensity::Regular.height_at(scale),
            scale,
        )?;
        self.model.object_actions_active.then_some(parent.size)
    }

    pub(super) fn render_object_panel(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let scale = self.reading_scale();
        let panel = self
            .object_panel
            .as_ref()
            .filter(|_| self.model.object_actions_active)?;
        let title = l10n::object_action_title(self.locale, &panel.target);
        let parent = panel.parent.clone();
        let position = parent.as_ref().and_then(|parent| {
            parent.panel_bounds(
                window,
                components::RowDensity::Regular.height_at(scale),
                scale,
            )
        });
        let parent_query = panel.parent_query.clone();
        let body = self.render_object_panel_body(panel, cx);
        let key_scope = div()
            .id("object-actions-surface")
            .key_context(if self.screen == Screen::FileSearch {
                "FileSearch"
            } else {
                "Launcher"
            })
            .track_focus(&self.surface_focus_handle)
            .on_action(cx.listener(Self::on_action_toggle_object_actions))
            .size_full()
            .relative();
        if let Some(((top, height), parent)) = position.zip(parent) {
            let menu = components::action_popover_scaled("object-actions-popup", title, scale)
                .h(height)
                .child(body)
                .test_support();
            return Some(
                key_scope
                    .child(self.render_object_parent(&parent_query, &parent, cx))
                    .child(self.render_action_overlay_at(menu.into_any_element(), top, cx))
                    .into_any_element(),
            );
        }
        Some(
            key_scope
                .flex()
                .flex_col()
                .child(
                    self.render_page_header(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .body_text_scaled(scale)
                            .child(title),
                        None,
                        cx,
                    ),
                )
                .child(Self::page_header_divider())
                .child(body)
                .into_any_element(),
        )
    }

    fn render_object_parent_header(
        &self,
        parent_query: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.reading_scale();
        if self.screen == Screen::FileSearch {
            let subtitle = self.file_range_label();
            let text = if parent_query.is_empty() {
                SharedString::from(l10n::search_files_folders(self.locale))
            } else {
                SharedString::from(parent_query.to_owned())
            };
            return self
                .render_page_header(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(metrics::PAGE_TITLE_GAP))
                        .child(
                            div()
                                .truncate()
                                .caption_text_scaled(scale)
                                .text_color(theme::muted())
                                .child(subtitle),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(metrics::PAGE_HEADING_SIZE * scale))
                                .line_height(px(metrics::PAGE_HEADING_LINE_HEIGHT * scale))
                                .text_color(if parent_query.is_empty() {
                                    theme::muted()
                                } else {
                                    theme::primary()
                                })
                                .child(text),
                        ),
                    None,
                    cx,
                )
                .into_any_element();
        }
        let mode_badge = self.header_mode_label().map(|label| {
            div()
                .px(px(metrics::SPACE_SM))
                .py(px(metrics::ROW_INSET_Y_COMPACT))
                .rounded(px(metrics::CONTROL_RADIUS))
                .border(px(metrics::CONTROL_BORDER_WIDTH))
                .border_color(theme::control_border())
                .caption_text_scaled(scale)
                .text_color(theme::secondary())
                .child(label)
        });
        let query_display = if parent_query.is_empty() {
            SharedString::from(self.desired_search_placeholder())
        } else {
            SharedString::from(parent_query.to_owned())
        };
        div()
            .h(px(self.launcher_input_height()))
            .px(px(metrics::SPACE_XL))
            .flex()
            .items_center()
            .gap(px(metrics::ROW_ICON_GAP))
            .child(self.launcher_header_leading_control(false, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(metrics::PAGE_HEADING_SIZE * scale))
                    .line_height(px(metrics::PAGE_HEADING_LINE_HEIGHT * scale))
                    .text_color(if parent_query.is_empty() {
                        theme::muted()
                    } else {
                        theme::primary()
                    })
                    .child(query_display),
            )
            .children(mode_badge)
            .into_any_element()
    }

    fn render_object_parent(
        &mut self,
        parent_query: &str,
        parent: &ParentList,
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = self.reading_scale();
        let header = self.render_object_parent_header(parent_query, cx);
        let screen = self.screen;
        let object_actions_active = self.model.object_actions_active;
        let rendered_rows: Vec<_> = parent
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let row_selected = index == parent.selected;
                let display = super::candidate_row::candidate_row_display(
                    &mut self.icons.cache,
                    row,
                    screen,
                    object_actions_active,
                    row_selected,
                );
                super::candidate_row::build_candidate_display_row(
                    format!("object-action-parent-{index}"),
                    row,
                    display,
                    parent_query,
                    row_selected,
                    scale,
                )
                .build()
            })
            .collect();
        div()
            .size_full()
            .child(header)
            .child(Self::page_header_divider())
            .child(
                div()
                    .id("object-action-parent-list")
                    .absolute()
                    .top(parent.bounds.origin.y)
                    .left(px(metrics::LIST_PADDING_X))
                    .right(px(metrics::LIST_PADDING_X))
                    .h(parent.bounds.size.height)
                    .overflow_hidden()
                    .child(div().relative().top(parent.inset).children(rendered_rows)),
            )
    }

    fn render_object_panel_body(&self, panel: &ObjectPanel, cx: &Context<Self>) -> Div {
        let locale = self.locale;
        let scale = self.reading_scale();
        let show_preview = self.preview_row_matches(panel);
        let preview_selected = panel.preview_selected && show_preview;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(metrics::SPACE_SM))
                    .pb(px(metrics::SPACE_XS))
                    .child(
                        Input::new(&panel.input)
                            .id("object-action-query")
                            .aria_label(l10n::object_action_search(locale))
                            .text_size(px(metrics::BODY_SIZE * scale))
                            .cleanable(true),
                    ),
            )
            .child(
                div()
                    .id("object-actions-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&panel.scroll)
                    .px(px(metrics::SPACE_XS))
                    .when(!panel.ready, |list| {
                        list.child(
                            div()
                                .p(px(metrics::SPACE_SM))
                                .caption_text_scaled(scale)
                                .child(l10n::loading(locale)),
                        )
                    })
                    .when(
                        panel.ready && self.model.rows.is_empty() && !show_preview,
                        |list| {
                            list.child(
                                div()
                                    .p(px(metrics::SPACE_SM))
                                    .caption_text_scaled(scale)
                                    .child(if self.model.object_action_query().is_empty() {
                                        l10n::no_actions_available(locale)
                                    } else {
                                        l10n::no_matching_actions(locale)
                                    }),
                            )
                        },
                    )
                    .when(panel.ready, |list| {
                        list.children((0..self.model.rows.len()).filter_map(|index| {
                            let row = self.model.rows.get(index)?;
                            let revision = self.model.revision;
                            let request = self.object_action_generation;
                            let id = row.id.clone();
                            Some(
                                components::action_popover_row_scaled(
                                    format!("object-action-{index}"),
                                    row.title.clone(),
                                    action_icon_appearance(&row.icon, row.kind).glyph,
                                    !preview_selected && self.model.selected == index,
                                    row.enabled,
                                    None,
                                    scale,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if this
                                            .object_panel
                                            .as_ref()
                                            .is_some_and(|panel| panel.ready)
                                            && this.model.object_actions_active
                                            && this.model.revision == revision
                                            && this.object_action_generation == request
                                            && this.model.rows.id(index) == Some(id.as_ref())
                                        {
                                            if let Some(panel) = &mut this.object_panel {
                                                panel.preview_selected = false;
                                            }
                                            this.model.select_row(index);
                                            this.activate_selection(cx);
                                        }
                                    },
                                )),
                            )
                        }))
                        .when(show_preview, |list| {
                            list.child(
                                components::action_popover_row_scaled(
                                    "object-action-preview",
                                    l10n::preview(locale),
                                    IconName::Eye,
                                    preview_selected,
                                    true,
                                    Some(&crate::platform::primary_shortcut_label("Y")),
                                    scale,
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.close_object_panel(window, cx);
                                        this.request_preview(cx);
                                    },
                                )),
                            )
                        })
                    }),
            )
    }
}

impl LauncherView {
    pub(super) fn show_object_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen == Screen::FileSearch && !self.file_search.browsing {
            return;
        }
        let Some(row) = self.model.selected_row().map(std::borrow::Cow::into_owned) else {
            return;
        };
        if !matches!(self.screen, Screen::Launcher | Screen::FileSearch) {
            return;
        }
        if !self
            .model
            .can_show_object_actions(&row, self.screen == Screen::FileSearch)
        {
            return;
        }
        let Some(live) = self.live.clone() else {
            return;
        };
        self.begin_object_panel(&row, window, cx);
        self.model.show_object_actions();
        self.model.clear_rows_until_snapshot();
        self.notice = None;
        let receiver = live.object_actions(self.model.revision, row.id.to_string());
        self.poll_auxiliary_state(receiver, self.live_state.generation, cx);
        cx.notify();
    }
}
