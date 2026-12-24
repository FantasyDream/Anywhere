use super::*;
use crate::host::{PluginWorkspaceAction, PluginWorkspaceDiagnostic};
use gpui_kit::component::input::Textarea;

impl LauncherView {
    pub(in crate::launcher::view) fn render_plugin_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.ensure_plugin_workspace_controls(window, cx);
        let Some(workspace) = self.plugin_workspace.model.workspace() else {
            let body = if let Some(error) = self.plugin_workspace.model.error.clone() {
                self.empty_page_state(error, None)
            } else {
                components::loading_state(l10n::loading(self.locale)).into_any_element()
            };
            let title = SharedString::from("");
            let page = self
                .render_page_shell(title, SharedString::default(), None, body, cx)
                .into_any_element();
            return self
                .render_tool_surface(
                    "plugin-workspace-surface",
                    "PluginWorkspace",
                    page,
                    None,
                    cx,
                )
                .into_any_element();
        };

        let title = self
            .plugin_workspace
            .model
            .localized_workspace_title(self.locale);
        let page_actions_open = self.plugin_workspace.model.actions_open;
        let has_actions = !workspace.page.actions.is_empty();
        let can_open_standalone = workspace.can_open_standalone;
        let input_len = workspace.input.len();
        let output_len = workspace.output.as_ref().map_or(0, String::len);
        let indentation = workspace.indentation;
        let toolbar = self.render_plugin_workspace_toolbar(workspace, cx);
        let feedback = self.render_plugin_workspace_feedback(workspace);
        let panel = self.render_plugin_workspace_actions_panel(workspace, cx);
        let mut trailing = div().row_centered(metrics::SPACE_XS);
        if self.kind == ViewKind::Main && can_open_standalone && self.tool_windows.opening.is_none()
        {
            let label = l10n::open_tool_window(self.locale);
            trailing = trailing.child(
                Button::new("plugin-workspace-open-window")
                    .ghost()
                    .icon(IconName::ExternalLink)
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_plugin_workspace_tool_window(window, cx);
                    })),
            );
        }
        trailing = trailing.child(
            components::page_refresh_button("plugin-workspace-reload", self.locale)
                .on_click(cx.listener(|this, _, _, cx| this.plugin_workspace_reload(cx))),
        );
        let clear_label = l10n::clear(self.locale);
        trailing = trailing.child(
            Button::new("plugin-workspace-clear")
                .ghost()
                .icon(IconName::X)
                .accessibility_label(clear_label.clone())
                .tooltip(clear_label)
                .on_click(cx.listener(|this, _, _, cx| this.plugin_workspace_clear(cx))),
        );
        if has_actions {
            trailing = trailing.child(
                components::page_actions_button(
                    "plugin-workspace-actions",
                    l10n::actions(self.locale),
                    page_actions_open,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_plugin_workspace_actions(window, cx)
                })),
            );
        }

        let footer = self.render_plugin_workspace_footer(workspace, indentation, cx);
        let panes =
            self.render_plugin_workspace_panes(window, input_len, output_len, indentation, cx);
        let body = div()
            .id("plugin-workspace-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(toolbar)
            .child(feedback)
            .child(panes)
            .child(footer)
            .into_any_element();

        let page = self
            .render_page_shell_with_trailing(
                SharedString::from(title),
                SharedString::default(),
                None,
                body,
                Some(trailing.into_any_element()),
                cx,
            )
            .into_any_element();
        self.render_tool_surface(
            "plugin-workspace-surface",
            "PluginWorkspace",
            page,
            panel,
            cx,
        )
        .into_any_element()
    }

    fn render_plugin_workspace_toolbar(
        &self,
        workspace: &crate::host::PluginWorkspace,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let locale = self.locale;
        let mode_items: Vec<_> = workspace
            .page
            .modes
            .iter()
            .map(|mode| {
                let label = model::localized(&mode.localized_titles, &mode.title, locale);
                let mode_id = mode.id.clone();
                let selected = workspace.mode == mode.id;
                div()
                    .id(SharedString::from(format!(
                        "plugin-workspace-mode-{}",
                        mode.id
                    )))
                    .test_support()
                    .role(gpui_kit::Role::Tab)
                    .aria_selected(selected)
                    .tab_index(0)
                    .h(px(metrics::CONTROL_HEIGHT - 4.0))
                    .px(px(metrics::CONTROL_PADDING_X))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .cursor_pointer()
                    .text_size(px(metrics::CONTROL_FONT_SIZE))
                    .font_weight(if selected {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .bg(if selected {
                        theme::editor_surface()
                    } else {
                        theme::transparent()
                    })
                    .text_color(if selected {
                        theme::primary()
                    } else {
                        theme::secondary()
                    })
                    .hover(|s| if selected { s } else { s.bg(theme::hover()) })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.plugin_workspace_select_mode(mode_id.clone(), cx)
                    }))
                    .child(label)
                    .test_support()
            })
            .collect();
        let mode_control =
            components::segmented_control("plugin-workspace-modes", mode_items).test_support();

        let prefix = self
            .plugin_workspace
            .model
            .selected_mode_prefix()
            .map(|prefix| {
                div()
                    .flex_none()
                    .font_family(crate::platform::mono_font_family())
                    .text_size(px(metrics::BODY_SIZE))
                    .text_color(theme::muted())
                    .child(prefix.to_owned())
            });
        let formula = self
            .plugin_workspace_controls()
            .map(|controls| controls.formula.clone());
        let formula_editor = formula.map(|formula| {
            Input::new(&formula)
                .accessibility_id("plugin-workspace-formula")
                .aria_label(l10n::input(locale))
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .font_family(crate::platform::mono_font_family())
                .text_size(px(metrics::BODY_SIZE))
                .p(px(metrics::SPACE_XS))
                .flex_1()
                .min_w(px(metrics::PLUGIN_WORKSPACE_FORMULA_MIN_WIDTH))
        });
        let disabled = self.plugin_workspace.model.composing
            || self.plugin_workspace.model.busy_action.is_some()
            || workspace.busy_action_id.is_some();
        let run_label = l10n::run(locale);
        let run = Button::new("plugin-workspace-run")
            .primary()
            .small()
            .icon(IconName::Play)
            .label(run_label.clone())
            .disabled(disabled)
            .accessibility_label(run_label)
            .tooltip(l10n::shortcut_hint(
                locale,
                &l10n::run(locale),
                &crate::platform::primary_shortcut_label("↵"),
            ))
            .on_click(cx.listener(|this, _, _, cx| this.plugin_workspace_run_now(cx)));

        let indent_label = workspace.indentation.to_string();
        let indentation = Button::new("plugin-workspace-indentation")
            .ghost()
            .small()
            .icon(IconName::ListChecks)
            .label(indent_label.clone())
            .accessibility_label(indent_label)
            .on_click(cx.listener(|this, _, _, cx| this.plugin_workspace_toggle_indentation(cx)));

        div()
            .id("plugin-workspace-toolbar")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(metrics::SPACE_SM))
            .px(px(metrics::SPACE_XL))
            .py(px(metrics::SPACE_MD))
            .child(mode_control)
            .child(
                div()
                    .flex_1()
                    .min_w(px(metrics::PLUGIN_WORKSPACE_CONTROLS_MIN_WIDTH))
                    .row_centered(metrics::SPACE_XS)
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .border(px(metrics::CONTROL_BORDER_WIDTH))
                    .border_color(theme::control_border())
                    .bg(theme::editor_surface())
                    .px(px(metrics::SPACE_MD))
                    .py(px(metrics::SPACE_XS))
                    .children(prefix)
                    .when_some(formula_editor, |row, editor| row.child(editor)),
            )
            .child(indentation)
            .child(run)
    }

    fn render_plugin_workspace_feedback(
        &self,
        workspace: &crate::host::PluginWorkspace,
    ) -> AnyElement {
        let locale = self.locale;
        let (icon, color, message) = if let Some(error) = self.plugin_workspace.model.error.clone()
        {
            (IconName::CircleX, theme::danger(), error)
        } else if self.plugin_workspace.model.compute_in_flight.is_some() {
            (
                IconName::LoaderCircle,
                theme::accent(),
                l10n::running(locale),
            )
        } else if let Some(feedback) = self.plugin_workspace.model.feedback.clone() {
            (IconName::CircleCheck, theme::success(), feedback)
        } else if let Some(diagnostic) = self.plugin_workspace.model.first_diagnostic() {
            (
                IconName::TriangleAlert,
                theme::danger(),
                format_diagnostic(diagnostic),
            )
        } else {
            let detail = match workspace.count {
                Some(count) => format!("{} {count}", l10n::results(locale)),
                None => String::new(),
            };
            return div()
                .id("plugin-workspace-feedback")
                .test_support()
                .role(gpui_kit::Role::Status)
                .aria_label(detail.clone())
                .h(px(metrics::SPACE_XL))
                .px(px(metrics::SPACE_XL))
                .flex()
                .items_center()
                .text_color(theme::muted())
                .child(detail)
                .into_any_element();
        };
        div()
            .id("plugin-workspace-feedback")
            .test_support()
            .role(gpui_kit::Role::Status)
            .aria_label(message.clone())
            .h(px(metrics::SPACE_XL))
            .px(px(metrics::SPACE_XL))
            .row_centered(metrics::SPACE_XS)
            .text_color(color)
            .tooltip(components::text_tooltip(message.clone()))
            .child(
                Icon::new(icon)
                    .size(px(metrics::ICON_SIZE))
                    .text_color(color),
            )
            .child(div().min_w_0().truncate().caption_text().child(message))
            .into_any_element()
    }

    fn render_plugin_workspace_panes(
        &mut self,
        window: &mut Window,
        input_len: usize,
        output_len: usize,
        indentation: u8,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let locale = self.locale;
        let source = self
            .plugin_workspace_controls()
            .expect("controls initialized")
            .source
            .clone();
        let output = self
            .plugin_workspace_controls()
            .expect("controls initialized")
            .output
            .clone();
        let view = cx.weak_entity();
        let paste_source = source.clone();
        let source_editor = Textarea::new(&source)
            .accessibility_id("plugin-workspace-input")
            .aria_label(l10n::input(locale))
            .appearance(true)
            .bordered(true)
            .bg(theme::editor_surface())
            .font_family(crate::platform::mono_font_family())
            .text_size(px(metrics::BODY_SIZE))
            .line_height(px(metrics::BODY_SIZE * metrics::BODY_LINE_HEIGHT))
            .p(px(metrics::SPACE_MD))
            .flex_1()
            .min_h_0()
            .w_full()
            .on_paste(move |item, _window, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.record_plugin_workspace_paste(item, &paste_source, cx);
                });
                false
            });
        let output_editor = Textarea::new(&output)
            .accessibility_id("plugin-workspace-output")
            .aria_label(l10n::output(locale))
            .readonly(true)
            .appearance(false)
            .bordered(false)
            .font_family(crate::platform::mono_font_family())
            .text_size(px(metrics::BODY_SIZE))
            .line_height(px(metrics::BODY_SIZE * metrics::BODY_LINE_HEIGHT))
            .p(px(metrics::SPACE_MD))
            .flex_1()
            .min_h_0()
            .w_full();

        let copy_result = self
            .plugin_workspace
            .model
            .copy_result_action()
            .cloned()
            .map(|action| {
                let label = model::localized(&action.localized_titles, &action.title, locale);
                Button::new("plugin-workspace-copy-result")
                    .ghost()
                    .small()
                    .icon(IconName::Copy)
                    .label(label.clone())
                    .accessibility_label(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.execute_plugin_workspace_action(action.id.clone(), cx)
                    }))
            });

        let pane_header = |title: String, detail: String, dot_color: gpui_kit::Hsla| {
            div()
                .h(px(metrics::PLUGIN_WORKSPACE_HEADER_HEIGHT))
                .flex_none()
                .px(px(metrics::SPACE_MD))
                .border_b(px(metrics::DIVIDER_WIDTH))
                .border_color(theme::divider())
                .row_centered(metrics::SPACE_SM)
                .child(
                    div()
                        .size(px(metrics::DRAFT_INDICATOR_SIZE))
                        .flex_none()
                        .rounded(px(metrics::SELECTION_INDICATOR_WIDTH))
                        .bg(dot_color),
                )
                .child(
                    div()
                        .caption_text()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::secondary())
                        .child(title),
                )
                .child(
                    div()
                        .caption_text()
                        .text_color(theme::muted())
                        .child(detail),
                )
        };
        let input_focused = source.read(cx).focus_handle(cx).is_focused(window);
        let output_focused = output.read(cx).focus_handle(cx).is_focused(window);
        let input_lines = source.read(cx).value().as_ref().lines().count().max(1);
        let output_lines = output.read(cx).value().as_ref().lines().count().max(1);
        let input_header = pane_header(
            l10n::input(locale),
            format!("{input_len} B · {input_lines}"),
            theme::accent(),
        )
        .child(div().flex_1())
        .child(
            div()
                .caption_text()
                .text_color(theme::muted())
                .child(indentation.to_string()),
        );
        let output_header = pane_header(
            l10n::output(locale),
            format!("{output_len} B · {output_lines}"),
            theme::success(),
        )
        .child(div().flex_1())
        .when_some(copy_result, |row, button| row.child(button));

        let input_editor_frame = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p(px(metrics::SPACE_XS))
            .child(source_editor);
        let input_pane = div()
            .id("plugin-workspace-input-pane")
            .test_support()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .rounded(px(metrics::CONTROL_RADIUS))
            .border(px(if input_focused {
                metrics::FIELD_FOCUS_BORDER_WIDTH
            } else {
                metrics::CONTROL_BORDER_WIDTH
            }))
            .border_color(if input_focused {
                theme::focus_ring()
            } else {
                theme::control_border()
            })
            .bg(theme::editor_surface())
            .overflow_hidden()
            .child(input_header)
            .child(input_editor_frame);
        let output_pane = div()
            .id("plugin-workspace-output-pane")
            .test_support()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .rounded(px(metrics::CONTROL_RADIUS))
            .border(px(if output_focused {
                metrics::FIELD_FOCUS_BORDER_WIDTH
            } else {
                metrics::CONTROL_BORDER_WIDTH
            }))
            .border_color(if output_focused {
                theme::focus_ring()
            } else {
                theme::control_border()
            })
            .bg(theme::editor_surface())
            .overflow_hidden()
            .child(output_header)
            .child(output_editor);

        let panes = div()
            .id("plugin-workspace-panes")
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(metrics::SPACE_XL))
            .pb(px(metrics::SPACE_SM))
            .gap(px(metrics::SPACE_MD));
        let narrow = window.viewport_size().width < px(metrics::PLUGIN_WORKSPACE_NARROW_WIDTH);
        if narrow {
            panes.flex_col().child(input_pane).child(output_pane)
        } else {
            panes.flex_row().child(input_pane).child(output_pane)
        }
    }

    fn render_plugin_workspace_footer(
        &self,
        workspace: &crate::host::PluginWorkspace,
        indentation: u8,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.reading_scale();
        let mode_label = workspace
            .page
            .modes
            .iter()
            .find(|m| m.id == workspace.mode)
            .map(|m| model::localized(&m.localized_titles, &m.title, self.locale))
            .unwrap_or_else(|| workspace.mode.clone());
        let left = div()
            .text_size(px(metrics::LABEL_SIZE * scale))
            .text_color(theme::secondary())
            .child(format!("{mode_label} · {indentation} · UTF-8"))
            .into_any_element();
        let copy_desc =
            components::ActionDescriptor::new("plugin-footer-copy", l10n::copy_output(self.locale))
                .shortcut(crate::platform::primary_shortcut_label("Shift+C"))
                .enabled(workspace.output.is_some());
        let run_desc =
            components::ActionDescriptor::new("plugin-footer-run", l10n::run(self.locale))
                .shortcut(crate::platform::primary_shortcut_label("↵"));
        let right = div()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .child(
                components::footer_action_button(&copy_desc, false, false, scale).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.copy_plugin_workspace_result(cx);
                    }),
                ),
            )
            .child(components::footer_divider())
            .child(
                components::footer_action_button(&run_desc, true, false, scale).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.plugin_workspace_run_now(cx);
                    }),
                ),
            );
        components::footer_bar("plugin-workspace-footer", left, right).into_any_element()
    }

    fn render_plugin_workspace_actions_panel(
        &self,
        workspace: &crate::host::PluginWorkspace,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.plugin_workspace.model.actions_open {
            return None;
        }
        let scale = self.reading_scale();
        let disabled = self.plugin_workspace.model.composing
            || self.plugin_workspace.model.draft_sync_failed
            || workspace.busy_action_id.is_some();
        let rows = workspace
            .page
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
                let label = model::localized(&action.localized_titles, &action.title, self.locale);
                let action_id = action.id.clone();
                let enabled = !disabled
                    && !(action.kind == crate::host::PluginWorkspaceActionKind::CopyResult
                        && workspace.output.is_none());
                components::action_popover_row_scaled(
                    format!("plugin-workspace-action-{index}"),
                    label,
                    action_icon(action),
                    self.plugin_workspace.model.action_selected == index,
                    enabled,
                    action.shortcut.as_deref(),
                    scale,
                )
                .aria_selected(self.plugin_workspace.model.action_selected == index)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.plugin_workspace.model.actions_open {
                        return;
                    }
                    this.plugin_workspace.actions_return_focus = None;
                    this.plugin_workspace.model.close_actions();
                    this.execute_plugin_workspace_action(action_id.clone(), cx);
                }))
                .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(
            components::action_popover_scaled(
                "plugin-workspace-actions-panel",
                l10n::actions(self.locale),
                scale,
            )
            .debug_selector(|| "plugin-workspace-actions-panel".into())
            .test_support()
            .children(rows)
            .into_any_element(),
        )
    }
}

fn action_icon(action: &PluginWorkspaceAction) -> IconName {
    match action.icon.as_deref() {
        Some("copy") => IconName::Copy,
        Some("code") => IconName::Code,
        Some("play") | Some("run") => IconName::Play,
        Some("clear") => IconName::X,
        Some("refresh") => IconName::RefreshCw,
        Some("clipboard") => IconName::Clipboard,
        _ => IconName::Puzzle,
    }
}

fn format_diagnostic(diagnostic: &PluginWorkspaceDiagnostic) -> String {
    match (diagnostic.line, diagnostic.column) {
        (Some(line), Some(column)) => {
            format!("{line}:{column} {}", diagnostic.message)
        }
        (Some(line), None) => format!("{line} {}", diagnostic.message),
        _ => diagnostic.message.clone(),
    }
}
