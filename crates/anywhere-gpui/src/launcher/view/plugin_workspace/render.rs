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
        let toolbar = self.render_plugin_workspace_toolbar(window, workspace, cx);
        let panel = self.render_plugin_workspace_actions_panel(workspace, cx);
        let footer = self.render_plugin_workspace_footer();
        let mut trailing = div().row_centered(metrics::SPACE_XS);
        if self.kind == ViewKind::Main && can_open_standalone && self.tool_windows.opening.is_none()
        {
            let label = l10n::open_tool_window(self.locale);
            trailing = trailing.child(
                Button::new("plugin-workspace-open-window")
                    .ghost()
                    .small()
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
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.plugin_workspace_reload(cx))),
        );
        let clear_label = l10n::clear(self.locale);
        trailing = trailing.child(
            Button::new("plugin-workspace-clear")
                .ghost()
                .small()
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
                .small()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_plugin_workspace_actions(window, cx)
                })),
            );
        }

        let panes = self.render_plugin_workspace_panes(window, input_len, output_len, cx);
        let body = div()
            .id("plugin-workspace-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(toolbar)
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
        window: &Window,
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
        let formula_focused = self.plugin_workspace_controls().is_some_and(|controls| {
            controls
                .formula
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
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
        let supports_formula = workspace
            .page
            .modes
            .iter()
            .any(|mode| !mode.prefix.is_empty());
        let run_label = l10n::run(locale);
        let run = components::flat_primary_pill_button("plugin-workspace-run")
            .small()
            .border_1()
            .border_color(theme::accent_ink().opacity(0.32))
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

        let indent_label = if locale == Locale::Zh {
            format!("{} 空格", workspace.indentation)
        } else {
            format!("{} sp", workspace.indentation)
        };
        let indentation = components::flat_pill_button("plugin-workspace-indentation")
            .small()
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
            .when(supports_formula, |bar| {
                bar.child(
                    div()
                        .flex_1()
                        .min_w(px(metrics::PLUGIN_WORKSPACE_CONTROLS_MIN_WIDTH))
                        .row_centered(metrics::SPACE_XS)
                        .rounded(px(metrics::PILL_RADIUS))
                        .border(px(metrics::FIELD_FOCUS_BORDER_WIDTH))
                        .border_color(if formula_focused {
                            theme::focus_ring()
                        } else {
                            theme::divider()
                        })
                        .bg(theme::editor_surface())
                        .px(px(metrics::SPACE_MD))
                        .py(px(metrics::SPACE_XS))
                        .children(prefix)
                        .when_some(formula_editor, |row, editor| row.child(editor)),
                )
                .child(indentation)
            })
            .when(!supports_formula, |bar| bar.child(div().flex_1()))
            .child(run)
    }

    fn render_plugin_workspace_panes(
        &mut self,
        window: &mut Window,
        input_len: usize,
        output_len: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let locale = self.locale;
        let Some((source, output)) = self
            .plugin_workspace_controls()
            .map(|controls| (controls.source.clone(), controls.output.clone()))
        else {
            return div()
                .id("plugin-workspace-panes")
                .flex()
                .flex_1()
                .min_h_0()
                .min_w_0();
        };
        let view = cx.weak_entity();
        let paste_source = source.clone();
        let source_editor = Textarea::new(&source)
            .accessibility_id("plugin-workspace-input")
            .aria_label(l10n::input(locale))
            .appearance(false)
            .bordered(false)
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

        let copy_disabled = self.plugin_workspace.model.composing
            || self.plugin_workspace.model.draft_sync_failed
            || !self.plugin_workspace.model.is_idle();
        let copy_result = self
            .plugin_workspace
            .model
            .copy_result_action()
            .cloned()
            .map(|action| {
                let label = model::localized(&action.localized_titles, &action.title, locale);
                let tooltip = action.shortcut.as_deref().map_or_else(
                    || label.clone(),
                    |shortcut| l10n::shortcut_hint(locale, &label, shortcut),
                );
                let action_id = action.id;
                components::flat_primary_pill_button("plugin-workspace-copy-result")
                    .small()
                    .border_1()
                    .border_color(theme::accent_ink().opacity(0.32))
                    .icon(IconName::Copy)
                    .label(label.clone())
                    .disabled(copy_disabled)
                    .accessibility_label(label)
                    .tooltip(tooltip)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.execute_plugin_workspace_action(action_id.clone(), cx)
                    }))
            });

        let input_focused = source.read(cx).focus_handle(cx).is_focused(window);
        let output_focused = output.read(cx).focus_handle(cx).is_focused(window);
        let input_lines = source.read(cx).value().as_ref().lines().count();
        let output_lines = output.read(cx).value().as_ref().lines().count();
        let line_unit = if locale == Locale::Zh { "行" } else { "ln" };
        let result_count = self
            .plugin_workspace
            .model
            .workspace()
            .and_then(|workspace| workspace.count);
        let input_header = pane_header(
            l10n::input(locale),
            format!("{input_lines} {line_unit} · {input_len} B"),
            input_focused,
            None,
        );
        let output_detail = match result_count {
            Some(count) => format!("{} {count} · {output_len} B", l10n::results(locale)),
            None => format!("{output_lines} {line_unit} · {output_len} B"),
        };
        let output_header = pane_header(
            l10n::output(locale),
            output_detail,
            output_focused,
            copy_result.map(|button| button.into_any_element()),
        );

        let input_editor_frame = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(source_editor);
        let input_pane = div()
            .id("plugin-workspace-input-pane")
            .test_support()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(input_header)
            .child(input_editor_frame);
        let mut output_pane = div()
            .id("plugin-workspace-output-pane")
            .test_support()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(output_header);
        let (blocks, has_output) = self
            .plugin_workspace
            .model
            .workspace
            .as_ref()
            .map(|workspace| (workspace.blocks.as_slice(), workspace.output.is_some()))
            .unwrap_or((&[], false));
        if !blocks.is_empty() {
            output_pane = output_pane.child(super::blocks::render_blocks(blocks));
        }
        if blocks.is_empty() || has_output {
            output_pane = output_pane.child(output_editor);
        }

        let panes = div()
            .id("plugin-workspace-panes")
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .mx(px(metrics::SPACE_XL))
            .mb(px(metrics::SPACE_SM))
            .rounded(px(metrics::CARD_RADIUS))
            .border(px(metrics::CONTROL_BORDER_WIDTH))
            .border_color(theme::control_border())
            .bg(theme::editor_surface())
            .overflow_hidden();
        let narrow = window.viewport_size().width < px(metrics::PLUGIN_WORKSPACE_NARROW_WIDTH);
        if narrow {
            panes
                .flex_col()
                .child(input_pane)
                .child(
                    div()
                        .h(px(metrics::DIVIDER_WIDTH))
                        .w_full()
                        .flex_none()
                        .bg(theme::divider()),
                )
                .child(output_pane)
        } else {
            panes
                .flex_row()
                .child(input_pane)
                .child(
                    div()
                        .w(px(metrics::DIVIDER_WIDTH))
                        .h_full()
                        .flex_none()
                        .bg(theme::divider()),
                )
                .child(output_pane)
        }
    }

    fn render_plugin_workspace_footer(&self) -> AnyElement {
        let locale = self.locale;
        let scale = self.reading_scale();
        let status = if let Some(error) = self.plugin_workspace.model.error.clone() {
            Some((IconName::CircleX, theme::danger(), error))
        } else if self.plugin_workspace.model.compute_in_flight.is_some() {
            Some((
                IconName::LoaderCircle,
                theme::accent(),
                l10n::running(locale),
            ))
        } else if let Some(feedback) = self.plugin_workspace.model.feedback.clone() {
            Some((IconName::CircleCheck, theme::success(), feedback))
        } else {
            self.plugin_workspace
                .model
                .first_diagnostic()
                .map(|diagnostic| {
                    (
                        IconName::TriangleAlert,
                        theme::danger(),
                        format_diagnostic(diagnostic),
                    )
                })
        };
        let left = status.map_or_else(
            || div().into_any_element(),
            |(icon, color, message)| {
                div()
                    .id("plugin-workspace-feedback")
                    .test_support()
                    .role(gpui_kit::Role::Status)
                    .aria_label(message.clone())
                    .flex_1()
                    .min_w_0()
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
            },
        );
        let right = div()
            .text_size(px(metrics::LABEL_SIZE * scale))
            .text_color(theme::muted())
            .child("UTF-8")
            .into_any_element();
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
        let rows = workspace
            .page
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
                let label = model::localized(&action.localized_titles, &action.title, self.locale);
                let action_id = action.id.clone();
                let enabled = self.plugin_workspace.model.action_enabled(action);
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
                    if !enabled || !this.plugin_workspace.model.actions_open {
                        return;
                    }
                    this.plugin_workspace.actions_return_focus = None;
                    this.plugin_workspace.model.close_actions();
                    this.execute_plugin_workspace_action(action_id.clone(), cx);
                }))
                .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(self.render_scrollable_action_popover(
            "plugin-workspace-actions-panel",
            "plugin-workspace-action-list",
            l10n::actions(self.locale),
            rows.len(),
            &self.plugin_workspace.actions_scroll,
            None,
            rows,
        ))
    }
}

fn pane_header(title: String, detail: String, focused: bool, trailing: Option<AnyElement>) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .border_b(px(metrics::DIVIDER_WIDTH))
        .border_color(theme::divider())
        .bg(if focused {
            theme::selected().opacity(0.32)
        } else {
            theme::transparent()
        })
        .child(
            div()
                .h(px(metrics::FOCUS_BORDER_WIDTH))
                .w_full()
                .bg(if focused {
                    theme::primary().opacity(0.55)
                } else {
                    theme::transparent()
                }),
        )
        .child(
            div()
                .h(px(
                    metrics::PLUGIN_WORKSPACE_HEADER_HEIGHT - metrics::FOCUS_BORDER_WIDTH
                ))
                .px(px(metrics::SPACE_MD))
                .row_centered(metrics::SPACE_SM)
                .child(
                    div()
                        .caption_text()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if focused {
                            theme::primary()
                        } else {
                            theme::secondary()
                        })
                        .child(title),
                )
                .child(
                    div()
                        .caption_text()
                        .text_color(theme::muted())
                        .child(detail),
                )
                .when_some(trailing, |row, item| row.child(div().flex_1()).child(item)),
        )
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
