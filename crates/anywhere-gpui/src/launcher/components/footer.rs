//! Shared bottom status/action bar for workspace editors and package management.
use crate::ui::design_tokens::metrics;
use gpui_kit::{div, prelude::*, px, Div, Stateful, TestSupportExt as _};

pub fn footer_bar(
    id: &'static str,
    left: impl IntoElement,
    right: impl IntoElement,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .min_h(px(metrics::FOOTER_HEIGHT))
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .px(px(metrics::ROW_PADDING_X))
                .py(px(metrics::SPACE_XS))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(metrics::SPACE_SM))
                .child(div().min_w_0().flex().items_center().child(left))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(metrics::SPACE_SM))
                        .child(right),
                ),
        )
}
