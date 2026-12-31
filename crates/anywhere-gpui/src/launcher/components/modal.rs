use super::*;

pub fn dialog_navigation_hint(locale: crate::l10n::Locale, scale: f32) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(metrics::CAPTION_SIZE * scale))
        .text_color(theme::secondary())
        .child(format!(
            "← →  {}     ↵  {}",
            crate::l10n::select_hint(locale),
            crate::l10n::confirm_hint(locale)
        ))
}

#[allow(clippy::too_many_arguments)]
pub fn modal_shell_scaled(
    id: &'static str,
    icon: IconName,
    icon_color: gpui_kit::Hsla,
    title: String,
    description: String,
    extra: Option<AnyElement>,
    actions: Div,
    scale: f32,
) -> AnyElement {
    let body = div()
        .px(px(metrics::SPACE_XL))
        .pt(px(metrics::SPACE_XL))
        .pb(px(metrics::SPACE_LG))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(metrics::SPACE_SM))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(metrics::SPACE_SM))
                .child(
                    Icon::new(icon)
                        .size(px(metrics::ROW_ICON_SIZE * scale))
                        .text_color(icon_color),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(metrics::MODAL_TITLE_SIZE * scale))
                        .line_height(px(metrics::MODAL_TITLE_SIZE
                            * metrics::BODY_LINE_HEIGHT
                            * scale))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::primary())
                        .child(title),
                ),
        )
        .when(!description.is_empty(), |body| {
            body.child(
                div()
                    .w_full()
                    .text_size(px(metrics::LABEL_SIZE * scale))
                    .line_height(px(metrics::LABEL_SIZE
                        * metrics::CAPTION_LINE_HEIGHT
                        * scale))
                    .whitespace_normal()
                    .text_color(theme::secondary())
                    .child(description),
            )
        })
        .children(extra);
    modal_frame(
        id,
        metrics::MODAL_WIDTH_COMPACT * scale.max(1.0),
        body,
        actions,
    )
    .into_any_element()
}

pub fn modal_frame(
    id: &'static str,
    width: f32,
    body: impl IntoElement,
    actions: Div,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .absolute()
        .inset_0()
        .bg(theme::modal_scrim())
        .flex()
        .items_center()
        .justify_center()
        .p(px(metrics::SPACE_SM))
        .occlude()
        .child(
            div()
                .id("modal-dialog")
                .w(px(width))
                .max_w_full()
                .max_h_full()
                .rounded(px(metrics::MODAL_RADIUS))
                .role(gpui_kit::Role::Dialog)
                .bg(theme::action_menu_surface())
                .border(px(metrics::DIVIDER_WIDTH))
                .border_color(theme::control_border())
                .shadow_lg()
                .overflow_hidden()
                .text_color(theme::primary())
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("modal-scroll-body")
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(body),
                )
                .child(
                    div()
                        .flex_none()
                        .h(px(metrics::DIVIDER_WIDTH))
                        .bg(theme::divider()),
                )
                .child(actions.flex_none().flex_wrap()),
        )
}
