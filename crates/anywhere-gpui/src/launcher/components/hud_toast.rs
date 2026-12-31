use crate::ui::{design_tokens::metrics, styles::AppStyle as _, theme};
use gpui_kit::{
    assets::IconName, component::Icon, div, prelude::*, px, AnyElement, FontWeight, Hsla,
    IntoElement, SharedString, TestSupportExt as _,
};

/// Compact floating HUD pill for transient non-closing confirmations (e.g. "Copied").
pub fn hud_toast(message: impl Into<SharedString>, icon: IconName, tint: Hsla) -> AnyElement {
    div()
        .id("hud-toast")
        .test_support()
        .px(px(metrics::SPACE_MD))
        .py(px(metrics::SPACE_XS))
        .flex()
        .items_center()
        .gap(px(metrics::SPACE_SM))
        .rounded(px(metrics::TOAST_RADIUS))
        .bg(theme::action_menu_surface())
        .border(px(metrics::DIVIDER_WIDTH))
        .border_color(theme::control_border())
        .child(
            Icon::new(icon)
                .size(px(metrics::ICON_SIZE))
                .text_color(tint),
        )
        .child(
            div()
                .caption_text()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::primary())
                .child(message.into()),
        )
        .into_any_element()
}
