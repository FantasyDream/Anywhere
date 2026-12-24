//! Shared semantic presentation. Pages own data, actions and layout composition.
//! These helpers never paint a window background; native material owns it.
use super::{design_tokens::metrics, theme};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{div, px, Div, InteractiveElement, ParentElement, Styled};

pub trait AppStyle: Styled + Sized {
    fn stack_vertical(self, gap: f32) -> Self {
        self.flex().flex_col().gap(px(gap))
    }

    fn row_centered(self, gap: f32) -> Self {
        self.flex().items_center().gap(px(gap))
    }

    fn body_text(self) -> Self {
        self.body_text_scaled(1.0)
    }
    fn body_text_scaled(self, scale: f32) -> Self {
        let size = metrics::BODY_SIZE * scale;
        self.text_size(px(size))
            .line_height(px(size * metrics::BODY_LINE_HEIGHT))
    }
    fn caption_text(self) -> Self {
        self.caption_text_scaled(1.0)
    }
    fn caption_text_scaled(self, scale: f32) -> Self {
        let size = metrics::CAPTION_SIZE * scale;
        self.text_size(px(size))
            .line_height(px(size * metrics::CAPTION_LINE_HEIGHT))
    }
    fn label_text_scaled(self, scale: f32) -> Self {
        let size = metrics::LABEL_SIZE * scale;
        self.text_size(px(size))
            .line_height(px(size * metrics::CAPTION_LINE_HEIGHT))
    }
    fn result_style(self, selected: bool) -> Self {
        self.rounded(px(metrics::RESULT_RADIUS))
            .border(px(metrics::DIVIDER_WIDTH))
            .bg(theme::result_surface(selected))
            .border_color(if selected {
                theme::result_selection_outline()
            } else {
                theme::transparent()
            })
    }

    fn result_row(self, selected: bool, enabled: bool) -> Self
    where
        Self: InteractiveElement + ParentElement,
    {
        let selected = selected && enabled;
        let row = self.relative().result_style(selected);
        if selected {
            row.child(
                result_selection_marker(true)
                    .absolute()
                    .left(px(metrics::SPACE_XS)),
            )
        } else if enabled {
            row.hover(|style| style.bg(theme::hover()))
        } else {
            row
        }
    }
    fn selected_surface(self) -> Self {
        self.bg(theme::selected())
            .border(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::selection_outline())
    }
}
impl<T: Styled> AppStyle for T {}

pub fn result_selection_marker(selected: bool) -> Div {
    div()
        .flex_none()
        .w(px(metrics::ROW_ACCENT_INDICATOR_WIDTH))
        .h(px(metrics::ROW_ACCENT_INDICATOR_HEIGHT))
        .rounded(px(metrics::ROW_ACCENT_INDICATOR_WIDTH))
        .when(selected, |marker| marker.bg(theme::result_indicator()))
}
