use super::*;

pub fn action_popover_scaled(
    id: &'static str,
    title: impl Into<SharedString>,
    scale: f32,
) -> Stateful<Div> {
    let title = title.into();
    div()
        .id(id)
        .role(gpui_kit::Role::ListBox)
        .aria_label(title.clone())
        .occlude()
        .w(px(metrics::MENU_WIDTH * scale.max(1.0)))
        .max_w_full()
        .max_h(px(metrics::POPOVER_MAX_HEIGHT * scale.max(1.0)))
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(metrics::FILTER_RADIUS))
        .bg(theme::action_menu_surface())
        .border(px(metrics::CONTROL_BORDER_WIDTH))
        .border_color(theme::control_border())
        .shadow_lg()
        .child(
            div()
                .h(px(metrics::MENU_HEADER_HEIGHT * scale))
                .flex_none()
                .flex()
                .items_center()
                .px(px(metrics::SPACE_MD))
                .caption_text_scaled(scale)
                .text_color(theme::secondary())
                .child(div().min_w_0().truncate().child(title)),
        )
}

pub fn action_popover_row_scaled(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    icon: IconName,
    selected: bool,
    enabled: bool,
    shortcut: Option<&str>,
    scale: f32,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let label = label.into();
    let color = if !enabled {
        theme::muted()
    } else if selected {
        theme::result_ink(true)
    } else if icon == IconName::Trash {
        theme::danger()
    } else {
        theme::primary()
    };
    div()
        .id(id.into())
        .test_support()
        .role(gpui_kit::Role::ListBoxOption)
        .aria_label(label.clone())
        .aria_selected(selected)
        .w_full()
        .min_h(px(metrics::MENU_ROW_HEIGHT * scale))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(metrics::SPACE_SM))
        .px(px(metrics::SPACE_MD))
        .py(px(metrics::ROW_INSET_Y_COMPACT))
        .result_row(selected, enabled)
        .focus_visible(|style| style.border_color(theme::selected_border()))
        .text_color(color)
        .when(enabled, |row| row.cursor_pointer())
        .child(
            Icon::new(icon)
                .size(px(metrics::ICON_SIZE * scale))
                .text_color(color),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .label_text_scaled(scale)
                .child(label),
        )
        .when_some(
            shortcut.or((selected && enabled).then_some("↵")),
            |row, key| {
                row.child(
                    div()
                        .caption_text_scaled(scale)
                        .text_color(theme::result_detail_ink(selected))
                        .child(key.to_owned()),
                )
            },
        )
}
