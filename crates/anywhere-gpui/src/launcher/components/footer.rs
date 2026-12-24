//! Shared footer bar and action descriptor consumed by buttons, menus,
//! tooltips, accessibility labels, and keyboard dispatch.
use crate::ui::{design_tokens::metrics, theme};
use gpui_kit::{
    div, prelude::*, px, AnyElement, Div, FontWeight, SharedString, Stateful, TestSupportExt as _,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActionDescriptor {
    pub id: SharedString,
    pub title: SharedString,
    pub shortcut: Option<SharedString>,
    pub enabled: bool,
    pub disabled_reason: Option<SharedString>,
}

impl ActionDescriptor {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            shortcut: None,
            enabled: true,
            disabled_reason: None,
        }
    }

    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[cfg(test)]
    pub fn disabled_reason(mut self, reason: Option<SharedString>) -> Self {
        self.disabled_reason = reason;
        self
    }

    pub fn accessibility_label(&self) -> SharedString {
        if !self.enabled {
            if let Some(reason) = &self.disabled_reason {
                return format!("{} ({})", self.title, reason).into();
            }
        }
        if let Some(shortcut) = &self.shortcut {
            format!("{} {}", self.title, shortcut).into()
        } else {
            self.title.clone()
        }
    }
}

pub fn footer_bar(
    id: &'static str,
    left: impl IntoElement,
    right: impl IntoElement,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .h(px(metrics::FOOTER_HEIGHT))
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(div().h(px(metrics::DIVIDER_WIDTH)).bg(theme::divider()))
        .child(
            div()
                .flex_1()
                .px(px(metrics::ROW_PADDING_X))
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

pub fn footer_action_button(
    descriptor: &ActionDescriptor,
    primary: bool,
    focused: bool,
    scale: f32,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let text_color = if !descriptor.enabled {
        theme::muted()
    } else if primary {
        theme::primary()
    } else {
        theme::secondary()
    };
    let font_size = metrics::CONTROL_FONT_SIZE * scale;
    let tooltip = descriptor
        .disabled_reason
        .clone()
        .unwrap_or_else(|| descriptor.accessibility_label());
    div()
        .id(descriptor.id.clone())
        .test_support()
        .role(gpui_kit::Role::Button)
        .aria_label(descriptor.accessibility_label())
        .tab_index(if descriptor.enabled { 0 } else { -1 })
        .h(px(metrics::CONTROL_HEIGHT * scale))
        .px(px(metrics::SPACE_SM))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(metrics::SPACE_XS))
        .rounded(px(metrics::CONTROL_RADIUS))
        .border(px(metrics::FOCUS_BORDER_WIDTH))
        .border_color(if focused {
            theme::focus_ring()
        } else {
            theme::transparent()
        })
        .focus_visible(|style| style.border_color(theme::focus_ring()))
        .text_size(px(font_size))
        .line_height(px(font_size * metrics::BODY_LINE_HEIGHT))
        .font_weight(if primary {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(text_color)
        .when(descriptor.enabled, |btn| {
            btn.cursor_pointer()
                .hover(|style| style.bg(theme::hover()).text_color(theme::primary()))
                .active(|style| style.bg(theme::interactive_pressed()))
        })
        .when(!descriptor.enabled, |btn| {
            btn.opacity(metrics::DISABLED_OPACITY).cursor_not_allowed()
        })
        .tooltip(super::text_tooltip(tooltip))
        .child(descriptor.title.clone())
        .when_some(descriptor.shortcut.clone(), |btn, shortcut| {
            btn.child(
                div()
                    .text_size(px(metrics::CAPTION_SIZE * scale))
                    .text_color(if descriptor.enabled {
                        theme::secondary()
                    } else {
                        theme::muted()
                    })
                    .child(shortcut),
            )
        })
}

pub fn footer_divider() -> AnyElement {
    div()
        .w(px(metrics::DIVIDER_WIDTH))
        .h(px(metrics::ROW_TITLE_REGULAR))
        .bg(theme::divider())
        .into_any_element()
}
