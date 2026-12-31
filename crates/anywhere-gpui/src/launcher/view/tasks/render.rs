use super::*;
use gpui_kit::Hsla;

fn task_status_style(status: anywhere_protocol::ExecutionSessionStatus) -> (Hsla, IconName) {
    use anywhere_protocol::ExecutionSessionStatus;
    let icon = match status {
        ExecutionSessionStatus::Running => IconName::LoaderCircle,
        ExecutionSessionStatus::Stopping => IconName::Clock3,
        ExecutionSessionStatus::Succeeded => IconName::CircleCheck,
        ExecutionSessionStatus::Failed => IconName::CircleX,
        ExecutionSessionStatus::Stopped => IconName::CirclePause,
    };
    let color = match status {
        ExecutionSessionStatus::Running => theme::accent(),
        ExecutionSessionStatus::Succeeded => theme::success(),
        ExecutionSessionStatus::Failed => theme::danger(),
        ExecutionSessionStatus::Stopping | ExecutionSessionStatus::Stopped => theme::muted(),
    };
    (color, icon)
}

fn task_status_label(status: anywhere_protocol::ExecutionSessionStatus, locale: Locale) -> String {
    use anywhere_protocol::ExecutionSessionStatus;
    match status {
        ExecutionSessionStatus::Running => l10n::running(locale),
        ExecutionSessionStatus::Stopping => l10n::stopping_progress(locale),
        ExecutionSessionStatus::Succeeded => l10n::completed(locale),
        ExecutionSessionStatus::Failed => l10n::failed(locale),
        ExecutionSessionStatus::Stopped => l10n::stopped(locale),
    }
}

fn render_task_status_strip(
    row: &crate::host::ExecutionRow,
    locale: Locale,
    status_color: Hsla,
    detail_color: Hsla,
    gap: f32,
    scale: f32,
) -> Div {
    let active = row.status.is_active();
    let (_, status_icon) = task_status_style(row.status);
    let status_label = task_status_label(row.status, locale);
    let elapsed = format_duration_ms(row.started_at_ms, row.finished_at_ms, current_unix_ms());
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(gap))
        .child(if active {
            components::status_badge_spinning_scaled(status_label, status_color, scale)
        } else {
            components::status_badge_scaled(status_label, status_color, status_icon, scale)
        })
        .when(!elapsed.is_empty(), |element| {
            element.child(
                div()
                    .caption_text_scaled(scale)
                    .text_color(detail_color)
                    .child(elapsed),
            )
        })
        .when_some(row.exit_code, |element, code| {
            element.child(
                div()
                    .caption_text_scaled(scale)
                    .text_color(detail_color)
                    .child(l10n::exit_code(locale, &code.to_string())),
            )
        })
}

fn task_status_mark(
    status: anywhere_protocol::ExecutionSessionStatus,
    selected: bool,
    scale: f32,
) -> AnyElement {
    let (status_color, icon) = task_status_style(status);
    let color = if selected {
        theme::result_ink(true)
    } else {
        status_color
    };
    if status.is_active() {
        Spinner::new().xsmall().color(color).into_any_element()
    } else {
        Icon::new(icon)
            .size(px(metrics::CAPTION_SIZE * scale))
            .text_color(color)
            .into_any_element()
    }
}

impl LauncherView {
    pub(in crate::launcher::view::tasks) fn tasks_sidebar_width(&self, window: &Window) -> f32 {
        let scale = self.reading_scale().min(1.25);
        let proportional = (f32::from(window.viewport_size().width) * 0.24).clamp(220.0, 260.0);
        proportional * scale
    }

    pub(in crate::launcher::view::tasks) fn tasks_is_narrow(&self, window: &Window) -> bool {
        window.viewport_size().width
            < px(self.tasks_sidebar_width(window) + metrics::TASK_OUTPUT_MIN_WIDTH)
    }

    pub(in crate::launcher::view::tasks) fn tasks_detail_visible(&self, window: &Window) -> bool {
        !self.tasks.model.rows.is_empty()
            && !self.tasks.model.visible_indices().is_empty()
            && self.tasks.model.detail.is_some()
            && (!self.tasks_is_narrow(window) || self.tasks.controls.show_narrow_detail)
    }

    pub(in crate::launcher::view) fn render_tasks(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let stop_confirmation = self.tasks.model.stop_confirmation.clone();
        if stop_confirmation.is_some() {
            self.capture_stop_confirmation_return_focus(window, cx);
        }
        let panel = (stop_confirmation.is_none()
            && (self.tasks.model.tool_options_open
                || (self.tasks.model.task_actions_open && self.tasks.model.detail.is_some())))
        .then(|| self.render_tasks_candidates(locale, cx));
        let indices = self.tasks.model.visible_indices();
        let visible_count = indices.len();
        let active_count = self
            .tasks
            .model
            .rows
            .iter()
            .filter(|row| row.status.is_active())
            .count();
        let subtitle = (!self.tasks.model.rows.is_empty()).then(|| {
            if active_count == 0 {
                l10n::all_tasks_finished(locale)
            } else {
                l10n::running_count(locale, active_count as i64)
            }
        });

        let sidebar_rows = self.render_scrollable_uniform_list(
            "task-list",
            visible_count,
            &self.tasks.scroll,
            cx,
            move |this, position, cx| this.render_task_list_row(indices[position], cx),
        );

        let narrow = self.tasks_is_narrow(window);
        let sidebar = self
            .render_tasks_sidebar(window, locale, sidebar_rows)
            .when(narrow, |sidebar| sidebar.w_full().flex_1().min_h_0());
        let detail_visible = !self.tasks.model.rows.is_empty()
            && visible_count > 0
            && self.tasks.model.detail.is_some()
            && (!narrow || self.tasks.controls.show_narrow_detail);
        let detail = detail_visible
            .then(|| self.tasks.model.detail.clone())
            .flatten();
        if let Some(detail) = detail.as_ref() {
            if let Some(request) = self
                .tasks
                .model
                .take_follow_output_request_for(&detail.row.id, self.tasks.model.diagnostics)
            {
                let scroll = ScrollHandles::base(&self.tasks.controls.output_scroll);
                let weak = cx.weak_entity();
                let window_handle = self.window_handle;
                window.on_next_frame(move |window, _cx| {
                    window.on_next_frame(move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if this.window_handle != window_handle
                                || this.screen != Screen::Tasks
                                || !this.presence.presented
                            {
                                return;
                            }
                            let visible = this.tasks_detail_visible(window);
                            if !visible {
                                this.tasks.model.rearm_follow_output_if_hidden(&request);
                                return;
                            }
                            if !this
                                .tasks
                                .model
                                .is_follow_output_request_current(&request, visible)
                            {
                                return;
                            }
                            let maximum = scroll.max_offset().y;
                            let target = -maximum;
                            if scroll.offset().y != target {
                                scroll.set_offset(gpui_kit::point(gpui_kit::px(0.), target));
                                cx.notify();
                            }
                        });
                    });
                });
            }
        }
        let detail_area = if self.tasks.model.rows.is_empty() {
            components::empty_state(
                IconName::Terminal,
                l10n::no_tasks_yet(locale),
                Some(l10n::choose_aproject_build_test_or_run(locale)),
            )
            .into_any_element()
        } else if visible_count == 0 {
            components::empty_state(IconName::Search, l10n::no_matching_tasks(locale), None)
                .into_any_element()
        } else if narrow && !self.tasks.controls.show_narrow_detail {
            div().into_any_element()
        } else if let Some(detail) = detail {
            self.render_tasks_detail_area(locale, &detail, cx)
        } else {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().color(theme::accent()))
                .into_any_element()
        };

        let body = if self.tasks.model.rows.is_empty() {
            detail_area
        } else if narrow {
            if self.tasks.controls.show_narrow_detail && visible_count > 0 {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        Button::new("tasks-back-to-list")
                            .ghost()
                            .icon(IconName::ArrowLeft)
                            .label(l10n::tasks(locale))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.tasks.controls.show_narrow_detail = false;
                                this.tasks.focus_input(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(detail_area)
                    .into_any_element()
            } else {
                sidebar.into_any_element()
            }
        } else {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(sidebar)
                .child(
                    div()
                        .w(px(metrics::DIVIDER_WIDTH))
                        .h_full()
                        .bg(theme::divider()),
                )
                .child(detail_area)
                .into_any_element()
        };

        let toolbar = self.render_tasks_toolbar(locale, subtitle, cx);
        div()
            .id("tasks-surface")
            .key_context("Tasks")
            .track_focus(&self.surface_focus_handle)
            .on_action(cx.listener(Self::on_action_toggle_object_actions))
            .on_action(cx.listener(Self::on_action_refresh_page))
            .on_action(cx.listener(Self::on_action_focus_search))
            .on_action(cx.listener(Self::on_action_restore_launcher))
            .on_action(cx.listener(Self::on_action_stop_selected_task))
            .on_action(cx.listener(Self::on_action_select_next_task_from_detail))
            .on_action(cx.listener(Self::on_action_select_previous_task_from_detail))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(self.kind == ViewKind::Tasks, |element| {
                element.child(self.render_window_titlebar(cx))
            })
            .child(toolbar)
            .when_some(self.notice.clone(), |element, notice| {
                let notice_kind = self.notice_kind;
                element.child(
                    div()
                        .px(px(metrics::SPACE_XL))
                        .pb(px(metrics::SPACE_MD))
                        .child(components::notice(notice, notice_kind)),
                )
            })
            .child(div().h(px(metrics::DIVIDER_WIDTH)).bg(theme::divider()))
            .child(body)
            .when_some(panel, |page, panel| {
                page.child(self.render_action_overlay(panel, cx))
            })
            .when_some(stop_confirmation, |page, confirmation| {
                page.child(self.render_stop_task_confirmation(&confirmation, cx))
            })
            .into_any_element()
    }

    fn render_stop_task_confirmation(
        &self,
        confirmation: &StopTaskConfirmation,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let scale = self.reading_scale();
        let target = crate::launcher::presentation::readable_extended_path(&confirmation.target)
            .unwrap_or_else(|| confirmation.target.clone());
        let task_title = SharedString::from(confirmation.title.clone());
        let target_text = SharedString::from(target);
        let extra = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_XS))
            .child(
                div()
                    .id("task-stop-confirmation-title")
                    .truncate()
                    .body_text_scaled(scale)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::primary())
                    .tooltip(components::text_tooltip(task_title.clone()))
                    .child(task_title),
            )
            .child(
                div()
                    .id("task-stop-confirmation-target")
                    .truncate()
                    .caption_text_scaled(scale)
                    .text_color(theme::secondary())
                    .tooltip(components::text_tooltip(target_text.clone()))
                    .child(target_text),
            )
            .into_any_element();
        let (cancel_focus, confirm_focus) = match &self.tasks.controls.stop_confirm_focus {
            Some(focus) => (Some(&focus.cancel), Some(&focus.confirm)),
            None => (None, None),
        };
        let stop_selected =
            self.tasks.model.stop_confirmation_choice == StopConfirmationChoice::Stop;
        let cancel = Button::new("task-stop-cancel")
            .secondary()
            .rounded(px(metrics::PILL_RADIUS))
            .when_some(cancel_focus, |button, focus| button.track_focus(focus))
            .selected(!stop_selected)
            .accessibility_label(l10n::cancel(locale))
            .label(l10n::cancel(locale))
            .child(components::keycap_scaled("Esc", scale))
            .on_click(cx.listener(|this, _, _, cx| this.cancel_stop_execution(cx)));
        let confirm = Button::new("task-stop-confirm")
            .danger()
            .rounded(px(metrics::PILL_RADIUS))
            .border(px(metrics::CONTROL_BORDER_WIDTH))
            .border_color(theme::danger())
            .when_some(confirm_focus, |button, focus| button.track_focus(focus))
            .selected(stop_selected)
            .accessibility_label(l10n::stop(locale))
            .label(l10n::stop(locale))
            .on_click(cx.listener(|this, _, _, cx| this.confirm_stop_execution(cx)));
        let actions = div()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(metrics::SPACE_SM))
            .child(components::dialog_navigation_hint(locale, scale))
            .child(cancel)
            .child(confirm);
        components::modal_shell_scaled(
            "task-stop-confirmation",
            IconName::CirclePause,
            theme::danger(),
            l10n::stop(locale),
            String::new(),
            Some(extra),
            actions,
            scale,
        )
    }

    fn render_tasks_sidebar(
        &self,
        window: &Window,
        locale: Locale,
        sidebar_rows: impl IntoElement,
    ) -> Div {
        div()
            .w(px(self.tasks_sidebar_width(window)))
            .h_full()
            .flex_none()
            .bg(theme::sidebar_surface())
            .flex()
            .flex_col()
            .when_some(self.tasks.editor(), |sidebar, input| {
                sidebar.child(
                    div()
                        .mx(px(metrics::CONTROL_PADDING_X))
                        .mt(px(metrics::SPACE_MD))
                        .mb(px(metrics::SPACE_SM))
                        .child(components::search_field(
                            "task-search",
                            input,
                            l10n::find_atask(locale),
                        )),
                )
            })
            .child(sidebar_rows)
    }

    fn render_tasks_detail_area(
        &mut self,
        locale: Locale,
        detail: &crate::host::ExecutionDetail,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metadata = self.render_tasks_metadata(locale, &detail.row, cx);
        let output_panel = self.render_tasks_output_panel(locale, detail, cx);
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme::content_surface())
            .flex()
            .flex_col()
            .child(metadata)
            .child(output_panel)
            .into_any_element()
    }

    fn render_tasks_metadata(
        &self,
        locale: Locale,
        row: &crate::host::ExecutionRow,
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = self.reading_scale();
        let active = row.status.is_active();
        let readable_directory =
            crate::launcher::presentation::readable_extended_path(&row.directory)
                .unwrap_or_else(|| row.directory.clone());
        let (status_color, _) = task_status_style(row.status);
        div()
            .px(px(metrics::SPACE_XL))
            .pt(px(metrics::SPACE_XL))
            .pb(px(metrics::SPACE_MD))
            .stack_vertical(metrics::SPACE_SM)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(metrics::SPACE_MD))
                    .child(
                        div()
                            .id("task-detail-title")
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .line_clamp(2)
                            .text_size(px(metrics::ICON_SIZE))
                            .line_height(px(metrics::ICON_SIZE * metrics::CAPTION_LINE_HEIGHT))
                            .font_weight(FontWeight::SEMIBOLD)
                            .tooltip(components::text_tooltip(row.title.clone()))
                            .child(row.title.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .row_centered(metrics::SPACE_XS)
                            .when(active, |element| {
                                element.child(
                                    Button::new("stop-execution")
                                        .danger()
                                        .rounded(px(metrics::PILL_RADIUS))
                                        .border(px(metrics::CONTROL_BORDER_WIDTH))
                                        .border_color(theme::danger())
                                        .label(if row.status
                                            == anywhere_protocol::ExecutionSessionStatus::Stopping
                                        {
                                            l10n::stopping_progress(locale)
                                        } else {
                                            l10n::stop(locale)
                                        })
                                        .disabled(
                                            row.status
                                                == anywhere_protocol::ExecutionSessionStatus::Stopping,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.stop_selected_execution(cx)
                                        })),
                                )
                            })
                            .child(
                                Button::new("task-more-actions")
                                    .ghost()
                                    .icon(IconName::Ellipsis)
                                    .accessibility_label(l10n::more_actions(locale))
                                    .tooltip(l10n::more_actions(locale))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if this.tasks.model.task_actions_open {
                                            this.close_task_actions(cx);
                                        } else {
                                            this.open_task_actions(window, cx);
                                        }
                                    })),
                            ),
                    ),
            )
            .child(render_task_status_strip(
                row,
                locale,
                status_color,
                theme::muted(),
                metrics::SPACE_MD,
                scale,
            ))
            .child(
                div()
                    .id("task-detail-directory")
                    .aria_label(readable_directory.clone())
                    .test_support()
                    .truncate()
                    .label_text_scaled(scale)
                    .text_color(theme::secondary())
                    .tooltip(components::text_tooltip(readable_directory.clone()))
                    .child(readable_directory.clone()),
            )
            .child(
                div()
                    .id("task-command-details-toggle")
                    .role(gpui_kit::Role::Button)
                    .h(px(metrics::MENU_ROW_HEIGHT * scale))
                    .row_centered(metrics::SPACE_XS)
                    .cursor_pointer()
                    .caption_text_scaled(scale)
                    .text_color(theme::muted())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tasks.model.command_details_open = !this.tasks.model.command_details_open;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if self.tasks.model.command_details_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(px(metrics::SPACE_MD)),
                    )
                    .child(l10n::command_details(locale)),
            )
            .when(self.tasks.model.command_details_open, |element| {
                element.child(
                    div()
                        .stack_vertical(metrics::SPACE_XS)
                        .font_family(crate::platform::mono_font_family())
                        .text_size(px(metrics::PREVIEW_CODE_SIZE * scale))
                        .line_height(px(
                            metrics::PREVIEW_CODE_SIZE * metrics::PREVIEW_CODE_LINE_HEIGHT * scale
                        ))
                        .text_color(theme::secondary())
                        .child(self.task_detail_copy_row(
                            "task-command-text", row.command.clone(), l10n::copy_command(locale),
                            None, cx,
                        ))
                        .child(self.task_detail_copy_row(
                            "task-command-directory", readable_directory.clone(),
                            l10n::copy_directory(locale), Some(row.id.clone()), cx,
                        )),
                )
            })
            .when_some(row.error.clone(), |element, error| {
                element.child(components::notice(error, components::NoticeKind::Error))
            })
            .when(row.output_truncated, |element| {
                element.child(components::notice(
                    l10n::showing_the_latest_output128_ki_bper(locale),
                    components::NoticeKind::Info,
                ))
            })
    }

    fn task_detail_copy_row(
        &self,
        id: &'static str,
        value: String,
        copy: String,
        directory_task: Option<String>,
        cx: &Context<Self>,
    ) -> Div {
        let copied = value.clone();
        div()
            .row_centered(metrics::SPACE_XS)
            .child(
                div()
                    .id(id)
                    .aria_label(value.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .child(value),
            )
            .child(
                Button::new(SharedString::from(format!("{id}-copy")))
                    .ghost()
                    .icon(IconName::Copy)
                    .accessibility_label(copy.clone())
                    .tooltip(copy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.copy_text_with_feedback(copied.clone(), cx);
                    })),
            )
            .when_some(directory_task, |row, task_id| {
                let label = l10n::open_working_directory(self.locale);
                row.child(
                    Button::new("task-open-working-directory")
                        .ghost()
                        .icon(IconName::FolderOpen)
                        .accessibility_label(label.clone())
                        .tooltip(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(live) = this.live.as_ref() {
                                let receiver = live.open_execution_directory(task_id.clone());
                                this.poll_screen_host(
                                    receiver,
                                    |this| this.screen == Screen::Tasks,
                                    |_, (), _| {},
                                    cx,
                                );
                            }
                        })),
                )
            })
    }

    fn render_tasks_output_panel(
        &mut self,
        locale: Locale,
        detail: &crate::host::ExecutionDetail,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = detail.row.status.is_active();
        let output = if self.tasks.model.diagnostics {
            detail.stderr.clone()
        } else {
            detail.stdout.clone()
        };
        let copy_output = if output.is_empty() {
            None
        } else {
            Some(output.clone())
        };
        let empty_output = if self.tasks.model.diagnostics {
            l10n::no_diagnostic_output(locale)
        } else if active {
            l10n::waiting_for_output(locale)
        } else {
            l10n::no_standard_output(locale)
        };
        let rendered_output = if output.is_empty() {
            SharedString::from(empty_output)
        } else {
            output
        };
        let (lines, longest_line) = self
            .tasks
            .model
            .output_lines_and_longest(rendered_output.clone());
        let diagnostic_output = self.tasks.model.diagnostics;
        let scale = self.reading_scale();
        let header =
            self.render_tasks_output_header(locale, !detail.stderr.is_empty(), copy_output, cx);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme::editor_surface())
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        gpui_kit::uniform_list(
                            "task-output-scroll",
                            lines.len(),
                            move |range, _, _| {
                                range
                                    .map(|index| {
                                        div()
                                            .h(px(metrics::PREVIEW_CODE_SIZE
                                                * metrics::PREVIEW_CODE_LINE_HEIGHT
                                                * scale))
                                            .font_family(crate::platform::mono_font_family())
                                            .text_size(px(metrics::PREVIEW_CODE_SIZE * scale))
                                            .line_height(px(metrics::PREVIEW_CODE_SIZE
                                                * metrics::PREVIEW_CODE_LINE_HEIGHT
                                                * scale))
                                            .text_color(if diagnostic_output {
                                                theme::warning()
                                            } else {
                                                theme::primary()
                                            })
                                            .child(rendered_output[lines[index].clone()].to_owned())
                                    })
                                    .collect::<Vec<_>>()
                            },
                        )
                        .size_full()
                        .p(px(metrics::SPACE_LG))
                        .with_width_from_item(longest_line)
                        .with_horizontal_sizing_behavior(
                            gpui_kit::ListHorizontalSizingBehavior::Unconstrained,
                        )
                        .track_scroll(&self.tasks.controls.output_scroll)
                        .on_scroll(cx.listener(|this, _, _, cx| {
                            let previous = this.tasks.model.follow_output;
                            this.tasks.model.update_follow_output(
                                ScrollHandles::base(&this.tasks.controls.output_scroll)
                                    .offset()
                                    .y,
                                ScrollHandles::base(&this.tasks.controls.output_scroll)
                                    .max_offset()
                                    .y,
                            );
                            if previous != this.tasks.model.follow_output {
                                cx.notify();
                            }
                        })),
                    )
                    .vertical_scrollbar(&ScrollHandles::base(&self.tasks.controls.output_scroll))
                    .horizontal_scrollbar(&ScrollHandles::base(&self.tasks.controls.output_scroll)),
            )
    }

    fn render_tasks_candidates(&self, locale: Locale, cx: &mut Context<Self>) -> AnyElement {
        let options = self.tasks.model.tool_options_open;
        let selected = if options {
            self.tasks.model.tool_option_selected
        } else {
            self.tasks.model.task_action_selected
        };
        let entries = if options {
            vec![
                ("tasks-refresh", IconName::RefreshCw, l10n::refresh(locale)),
                (
                    "tasks-open-launcher",
                    IconName::ArrowLeft,
                    l10n::launcher(locale),
                ),
                (
                    "tasks-keyboard-help",
                    IconName::Keyboard,
                    l10n::keyboard_help(locale),
                ),
            ]
        } else {
            vec![
                (
                    "task-action-copy-command",
                    IconName::Copy,
                    l10n::copy_command(locale),
                ),
                (
                    "task-action-remove-result",
                    IconName::Trash,
                    l10n::remove_result(locale),
                ),
            ]
        };
        components::action_popover_scaled(
            "task-action-candidates",
            if options {
                l10n::tool_options(locale)
            } else {
                l10n::more_actions(locale)
            },
            self.reading_scale(),
        )
        .debug_selector(move || {
            if options {
                "tasks-tool-options-panel".into()
            } else {
                "tasks-actions".into()
            }
        })
        .children(
            entries
                .into_iter()
                .enumerate()
                .filter(|(index, _)| {
                    options
                        || *index == 0
                        || self
                            .tasks
                            .model
                            .detail
                            .as_ref()
                            .is_some_and(|detail| !detail.row.status.is_active())
                })
                .map(|(index, (id, icon, label))| {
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
                        if options {
                            this.execute_tool_option(index, cx)
                        } else {
                            this.execute_task_action(index, cx)
                        }
                    }))
                }),
        )
        .into_any_element()
    }

    pub(in crate::launcher::view) fn select_task_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row_id) = self.tasks.model.rows.get(index).map(|row| row.id.clone()) else {
            return;
        };
        self.tasks.model.pending_selection = None;
        self.tasks.model.selected = index;
        self.tasks.model.clear_detail();
        self.tasks.model.set_diagnostics(false);
        self.tasks.model.command_details_open = false;
        self.tasks.model.tool_options_open = false;
        self.tasks.model.tool_option_selected = 0;
        self.tasks.model.task_actions_open = false;
        self.tasks.model.task_action_selected = 0;
        self.request_task_detail(row_id, cx);
        self.surface_focus_handle.focus(window, cx);
        cx.notify();
    }
    fn render_task_list_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.reading_scale();
        let locale = self.locale;
        let row = self.tasks.model.rows[index].clone();
        let selected = self.tasks.model.selected == index;
        let row_id = format!("execution-row-{index}");
        let title = SharedString::from(row.title.clone());
        let status = task_status_label(row.status, locale);
        let aria_label = SharedString::from(format!("{} · {status}", row.title));
        let mark = task_status_mark(row.status, selected, scale);
        components::ListRow::new(row_id)
            .density(components::RowDensity::Compact)
            .text_scale(scale)
            .selected(selected)
            .aria_label(aria_label)
            .leading(mark)
            .title(title.clone())
            .title_tooltip(title)
            .build()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.tasks.controls.show_narrow_detail = true;
                if this.tasks.model.follow_output {
                    this.tasks.model.request_follow_output();
                }
                this.select_task_row(index, window, cx);
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }

    fn render_tasks_toolbar(
        &self,
        locale: Locale,
        subtitle: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let tool_options = div()
            .id("tasks-tool-options")
            .test_support()
            .role(gpui_kit::Role::Button)
            .aria_label(l10n::tool_options(locale))
            .h(px(metrics::ICON_BUTTON_SIZE))
            .px(px(metrics::SPACE_SM))
            .row_centered(metrics::SPACE_XS)
            .rounded(px(metrics::PILL_RADIUS))
            .hover(|style| style.bg(theme::hover()))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| {
                if this.tasks.model.tool_options_open {
                    this.close_tool_options(cx);
                } else {
                    this.open_tool_options(window, cx);
                }
            }))
            .child(
                Icon::new(IconName::Ellipsis)
                    .size(px(metrics::ICON_SIZE))
                    .text_color(theme::secondary()),
            )
            .child(
                div()
                    .caption_text_scaled(self.reading_scale())
                    .text_color(theme::muted())
                    .child(l10n::tool_options(locale)),
            )
            .child(components::keycap_scaled(
                crate::platform::primary_shortcut_label("K"),
                self.reading_scale(),
            ));
        div()
            .debug_selector(|| "tasks-toolbar".into())
            .relative()
            .px(px(metrics::SPACE_XL))
            .pt(px(metrics::SPACE_XS))
            .pb(px(metrics::SPACE_SM))
            .row_centered(metrics::CONTROL_PADDING_X)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .body_text()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                            .child(l10n::running_tasks(locale)),
                    )
                    .when_some(subtitle, |title, subtitle| {
                        title.child(
                            div()
                                .truncate()
                                .caption_text()
                                .text_color(theme::muted())
                                .child(subtitle),
                        )
                    }),
            )
            .child(tool_options)
    }

    fn render_tasks_output_header(
        &self,
        locale: Locale,
        has_stderr: bool,
        copy_output: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .h(px(40.))
            .px(px(metrics::SPACE_SM))
            .py(px(metrics::ROW_INSET_Y_COMFORTABLE))
            .flex()
            .items_center()
            .child(
                components::filter_chip(
                    "task-output-tab",
                    l10n::output(locale),
                    !self.tasks.model.diagnostics,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.tasks.model.set_diagnostics(false);
                    cx.notify();
                })),
            )
            .child(
                components::filter_chip(
                    "task-diagnostics-tab",
                    l10n::diagnostics(locale),
                    self.tasks.model.diagnostics,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.tasks.model.set_diagnostics(true);
                    cx.notify();
                }))
                .when(has_stderr && !self.tasks.model.diagnostics, |element| {
                    element.child(
                        div()
                            .size(px(metrics::SPACE_XS))
                            .rounded(px(metrics::SPACE_XS))
                            .bg(theme::warning()),
                    )
                }),
            )
            .child(div().flex_1())
            .when(!self.tasks.model.follow_output, |bar| {
                bar.child(
                    Button::new("follow-task-output")
                        .ghost()
                        .label(l10n::latest(locale))
                        .tooltip(l10n::jump_to_latest_output(locale))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tasks.model.request_follow_output();
                            cx.notify();
                        })),
                )
            })
            .when_some(copy_output, |bar, output| {
                bar.child(
                    Button::new("copy-task-output")
                        .ghost()
                        .icon(IconName::Copy)
                        .accessibility_label(l10n::copy_output(locale))
                        .tooltip(l10n::copy_output(locale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(output.to_string()));
                            this.show_hud_toast(
                                l10n::copied(locale),
                                IconName::Check,
                                components::NoticeKind::Success,
                                cx,
                            );
                            cx.notify();
                        })),
                )
            })
    }
}
