//! Shared horizontal quick-tool strip rendered on the launcher home screen.
use super::tool_icon::{tool_icon, ToolIconKind};
use crate::ui::{design_tokens::metrics, theme};
use gpui_kit::{
    div, prelude::*, px, AnyElement, FontWeight, SharedString, Stateful, TestSupportExt as _,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolStripItem {
    pub id: SharedString,
    pub title: SharedString,
    pub icon: ToolIconKind,
    pub enabled: bool,
    pub muted_icon: bool,
    pub disabled_reason: Option<SharedString>,
}

pub struct ToolStripProps<'a> {
    pub items: &'a [ToolStripItem],
    pub active_index: Option<usize>,
    pub keyboard_focused: bool,
    pub scale: f32,
}

const TOOL_STRIP_ITEM_MIN_WIDTH: f32 = 64.0;

pub fn tool_strip_item_colors(
    enabled: bool,
    muted_icon: bool,
    active: bool,
) -> (gpui_kit::Hsla, gpui_kit::Hsla) {
    let icon_color = if !enabled || muted_icon {
        theme::muted()
    } else if active {
        theme::selection_ink()
    } else {
        theme::accent()
    };
    let label_color = if !enabled {
        theme::muted()
    } else if active {
        theme::selection_ink()
    } else {
        theme::secondary()
    };
    (icon_color, label_color)
}

pub fn render_tool_strip_item(
    index: usize,
    item: &ToolStripItem,
    active: bool,
    keyboard_focused: bool,
    scale: f32,
) -> gpui_kit::base::ObservedElement<Stateful<gpui_kit::Div>> {
    let (icon_color, label_color) =
        tool_strip_item_colors(item.enabled, item.muted_icon, active && item.enabled);
    let tooltip = item
        .disabled_reason
        .clone()
        .unwrap_or_else(|| item.title.clone());
    div()
        .id(SharedString::from(format!("home-tool-{index}-{}", item.id)))
        .test_support()
        .role(gpui_kit::Role::Button)
        .aria_label(item.title.clone())
        .aria_selected(active)
        .flex_1()
        .min_w(px(TOOL_STRIP_ITEM_MIN_WIDTH))
        .h(px(metrics::QUICK_TOOL_ITEM_HEIGHT * scale))
        .px(px(metrics::SPACE_XS))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(metrics::QUICK_TOOL_ITEM_GAP))
        .rounded(px(metrics::CONTROL_RADIUS))
        .border(px(metrics::FOCUS_BORDER_WIDTH))
        .border_color(if active && keyboard_focused {
            theme::selection_ink()
        } else {
            theme::transparent()
        })
        .bg(if active && item.enabled {
            theme::selection_fill()
        } else if active {
            theme::interactive_hover()
        } else {
            theme::transparent()
        })
        .when(item.enabled, |el| {
            el.cursor_pointer().when(!active, |el| {
                el.hover(|style| style.bg(theme::interactive_hover()))
                    .active(|style| style.bg(theme::interactive_pressed()))
            })
        })
        .when(!item.enabled, |el| {
            el.opacity(metrics::DISABLED_OPACITY).cursor_not_allowed()
        })
        .tooltip(super::text_tooltip(tooltip))
        .child(tool_icon(
            item.icon,
            metrics::QUICK_TOOL_ICON_SIZE * scale,
            icon_color,
        ))
        .child(
            div()
                .w_full()
                .truncate()
                .text_center()
                .text_size(px(metrics::QUICK_TOOL_LABEL_SIZE * scale))
                .line_height(px(metrics::QUICK_TOOL_LABEL_SIZE
                    * metrics::BODY_LINE_HEIGHT
                    * scale))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(label_color)
                .child(item.title.clone()),
        )
}

pub fn render_tool_strip_grid(props: ToolStripProps<'_>, slots: Vec<AnyElement>) -> gpui_kit::Div {
    let _ = (props.items, props.active_index, props.keyboard_focused);
    div()
        .w_full()
        .px(px(metrics::QUICK_TOOL_GRID_PADDING_X))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(metrics::QUICK_TOOL_GRID_GAP * props.scale))
        .children(slots)
}
