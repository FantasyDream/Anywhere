mod action_popover;
mod controls;
pub mod footer;
mod modal;
#[cfg(test)]
pub mod tool_icon;

#[allow(unused_imports)]
pub use action_popover::{action_popover_row_scaled, action_popover_scaled};
#[allow(unused_imports)]
pub use controls::{
    filter_chip, flat_pill_button, flat_primary_pill_button, search_field, segmented_control,
};
#[allow(unused_imports)]
pub use footer::footer_bar;
#[allow(unused_imports)]
pub use modal::{dialog_navigation_hint, modal_frame, modal_shell_scaled};
#[cfg(test)]
#[allow(unused_imports)]
pub use tool_icon::ToolIconKind;

mod highlight;
mod hud_toast;
mod list_row;

pub use highlight::{compute_match_highlights, highlighted_text};
pub use hud_toast::hud_toast;
#[allow(unused_imports)]
pub use list_row::{
    row_action_button_scaled, row_leading_icon, row_leading_icon_tinted, row_leading_tile,
    row_shortcut_action_at, ListRow, RowDensity, RowKind, RowVisualState,
};

use crate::ui::styles::AppStyle as _;
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants as _},
        tooltip::Tooltip,
        Icon, Selectable as _,
    },
    div,
    prelude::*,
    px, AnyElement, AnyView, App, Div, FontWeight, Hsla, IntoElement, SharedString, Stateful,
    Window,
};

pub fn page_actions_button(id: &'static str, label: String, open: bool) -> Button {
    Button::new(id)
        .ghost()
        .icon(IconName::Ellipsis)
        .accessibility_label(label.clone())
        .tooltip(label)
        .open(open)
}

pub fn page_refresh_button(id: &'static str, locale: Locale) -> Button {
    let label = l10n::refresh(locale);
    Button::new(id)
        .ghost()
        .icon(IconName::RefreshCw)
        .accessibility_label(label.clone())
        .tooltip(l10n::shortcut_hint(
            locale,
            &label,
            &crate::platform::primary_shortcut_label("R"),
        ))
}

use crate::{
    l10n::{self, Locale},
    ui::{design_tokens::metrics, theme},
};

/// A second level replaces the page results and uses the same selection semantics.
pub fn action_candidates(id: &'static str, title: impl Into<SharedString>) -> Stateful<Div> {
    let title = title.into();
    div()
        .id(id)
        .role(gpui_kit::Role::ListBox)
        .aria_label(title.clone())
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .px(px(metrics::SPACE_MD))
        .child(
            div()
                .flex_none()
                .truncate()
                .px(px(metrics::SPACE_SM))
                .py(px(metrics::SPACE_SM))
                .caption_text()
                .text_color(theme::secondary())
                .child(title),
        )
}

pub fn text_tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

pub fn loading_state(label: impl Into<SharedString>) -> Div {
    use gpui_kit::component::spinner::Spinner;
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(metrics::SPACE_SM))
        .body_text()
        .text_color(theme::secondary())
        .child(Spinner::new().color(theme::accent()))
        .child(label.into())
}

pub fn keycap(value: impl Into<SharedString>) -> Div {
    keycap_scaled(value, 1.0)
}

pub fn keycap_scaled(value: impl Into<SharedString>, scale: f32) -> Div {
    keycap_scaled_with_ink(value, scale, theme::secondary())
}

pub(super) fn keycap_scaled_with_ink(value: impl Into<SharedString>, scale: f32, ink: Hsla) -> Div {
    let value = value.into();
    let content = if value.as_ref() == "↵" {
        Icon::new(IconName::CornerDownLeft)
            .size(px(metrics::ROW_KEYCAP_ICON_SIZE * scale))
            .text_color(ink)
            .into_any_element()
    } else {
        div()
            .text_size(px(metrics::KEYCAP_FONT_SIZE * scale))
            .line_height(px(metrics::KEYCAP_FONT_SIZE
                * metrics::KEYCAP_LINE_HEIGHT
                * scale))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
            .child(value)
            .into_any_element()
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .min_w(px(metrics::KEYCAP_MIN_WIDTH))
        .px(px(metrics::KEYCAP_PADDING_X))
        .py(px(metrics::KEYCAP_PADDING_Y))
        .rounded(px(metrics::KEYCAP_RADIUS))
        .border(px(metrics::DIVIDER_WIDTH))
        .border_color(theme::keycap_border())
        .bg(theme::keycap_surface())
        .child(content)
}

pub fn empty_state(
    icon: gpui_kit::assets::IconName,
    title: impl Into<SharedString>,
    detail: Option<String>,
) -> Div {
    div()
        .flex_1()
        .min_h(px(metrics::EMPTY_STATE_MIN_HEIGHT))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(metrics::SPACE_SM))
        .p(px(metrics::SPACE_XXL))
        .child(
            Icon::new(icon)
                .size(px(metrics::ROW_ICON_SLOT))
                .text_color(theme::muted()),
        )
        .child(
            div()
                .text_size(px(metrics::HEADING_SIZE))
                .line_height(px(metrics::HEADING_SIZE * metrics::BODY_LINE_HEIGHT))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::primary())
                .child(title.into()),
        )
        .when_some(detail, |element, detail| {
            element.child(
                div()
                    .max_w(px(460.))
                    .text_center()
                    .text_size(px(metrics::LABEL_SIZE))
                    .line_height(px(metrics::LABEL_SIZE * metrics::CAPTION_LINE_HEIGHT))
                    .text_color(theme::muted())
                    .child(detail),
            )
        })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NoticeKind {
    #[default]
    Info,
    Progress,
    Warning,
    Error,
    Success,
}

/// Visual tokens `(accent_ink, surface_bg, border_color)` for a notice kind.
pub fn notice_style(kind: NoticeKind) -> (Hsla, Hsla, Hsla) {
    match kind {
        NoticeKind::Progress => (
            theme::secondary(),
            theme::control_surface().opacity(0.45),
            theme::divider(),
        ),
        NoticeKind::Info => (
            theme::secondary(),
            theme::control_surface(),
            theme::divider(),
        ),
        NoticeKind::Warning => (
            theme::warning(),
            theme::warning().opacity(0.08),
            theme::warning().opacity(0.24),
        ),
        NoticeKind::Error => (
            theme::danger(),
            theme::danger().opacity(0.09),
            theme::danger().opacity(0.26),
        ),
        NoticeKind::Success => (
            theme::success(),
            theme::success().opacity(0.08),
            theme::success().opacity(0.22),
        ),
    }
}

pub fn notice_leading_indicator(kind: NoticeKind, scale: f32) -> AnyElement {
    use gpui_kit::component::{spinner::Spinner, Sizable as _};
    let (color, _, _) = notice_style(kind);
    match kind {
        NoticeKind::Progress => Spinner::new().xsmall().color(color).into_any_element(),
        NoticeKind::Info => Icon::new(gpui_kit::assets::IconName::Info)
            .size(px(metrics::ICON_SIZE * scale))
            .text_color(color)
            .into_any_element(),
        NoticeKind::Warning => Icon::new(gpui_kit::assets::IconName::TriangleAlert)
            .size(px(metrics::ICON_SIZE * scale))
            .text_color(color)
            .into_any_element(),
        NoticeKind::Error => Icon::new(gpui_kit::assets::IconName::CircleX)
            .size(px(metrics::ICON_SIZE * scale))
            .text_color(color)
            .into_any_element(),
        NoticeKind::Success => Icon::new(gpui_kit::assets::IconName::CircleCheck)
            .size(px(metrics::ICON_SIZE * scale))
            .text_color(color)
            .into_any_element(),
    }
}

pub fn notice(message: impl Into<SharedString>, kind: NoticeKind) -> AnyElement {
    notice_at_scale(message, kind, 1.)
}

pub fn notice_at_scale(
    message: impl Into<SharedString>,
    kind: NoticeKind,
    scale: f32,
) -> AnyElement {
    let (_, surface, border) = notice_style(kind);
    let line_height = px(metrics::CAPTION_SIZE * metrics::NOTICE_LINE_HEIGHT * scale);
    let text_color = if kind == NoticeKind::Progress {
        theme::secondary()
    } else {
        theme::primary()
    };
    div()
        .w_full()
        .px(px(metrics::SPACE_MD))
        .py(px(metrics::SPACE_SM))
        .flex()
        .items_start()
        .gap(px(metrics::SPACE_SM))
        .rounded(px(metrics::CONTROL_RADIUS))
        .bg(surface)
        .border(px(metrics::DIVIDER_WIDTH))
        .border_color(border)
        .child(
            div()
                .flex_none()
                .h(line_height)
                .flex()
                .items_center()
                .child(notice_leading_indicator(kind, scale)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_size(px(metrics::CAPTION_SIZE * scale))
                .line_height(line_height)
                .text_color(text_color)
                .child(message.into()),
        )
        .into_any_element()
}

pub fn status_badge_scaled(
    label: impl Into<SharedString>,
    color: Hsla,
    icon: gpui_kit::assets::IconName,
    scale: f32,
) -> Div {
    div()
        .flex_none()
        .px(px(metrics::SPACE_SM))
        .py(px(metrics::ROW_INSET_Y_COMPACT))
        .flex()
        .items_center()
        .gap(px(metrics::SPACE_XS))
        .child(
            Icon::new(icon)
                .size(px(metrics::CAPTION_SIZE * scale))
                .text_color(color),
        )
        .child(
            div()
                .caption_text_scaled(scale)
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(label.into()),
        )
}

pub fn status_badge_spinning_scaled(
    label: impl Into<SharedString>,
    color: Hsla,
    scale: f32,
) -> Div {
    use gpui_kit::component::{spinner::Spinner, Sizable as _};
    div()
        .flex_none()
        .px(px(metrics::SPACE_SM))
        .py(px(metrics::ROW_INSET_Y_COMPACT))
        .flex()
        .items_center()
        .gap(px(metrics::SPACE_XS))
        .child(Spinner::new().xsmall().color(color))
        .child(
            div()
                .caption_text_scaled(scale)
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(label.into()),
        )
}

pub fn clipboard_kind_icon(kind: &str) -> gpui_kit::assets::IconName {
    use gpui_kit::assets::IconName;
    match kind {
        "link" => IconName::Link,
        "image" => IconName::Image,
        "files" => IconName::Files,
        "rich_text" => IconName::FileText,
        "binary" => IconName::File,
        _ => IconName::Type,
    }
}

pub fn clipboard_kind_label(locale: Locale, kind: &str) -> String {
    match kind {
        "link" => l10n::link(locale),
        "image" => l10n::image(locale),
        "files" => l10n::files(locale),
        "rich_text" => l10n::rich_text(locale),
        "binary" => l10n::data(locale),
        _ => l10n::text(locale),
    }
}

pub fn clipboard_copy_date(milliseconds: i64, compact: bool) -> String {
    use chrono::{Local, TimeZone as _};
    type DateCache = (
        std::time::Instant,
        chrono::NaiveDate,
        i32,
        std::collections::HashMap<(i64, bool), String>,
    );
    thread_local! {
        static DATES: std::cell::RefCell<Option<DateCache>> = const { std::cell::RefCell::new(None) };
    }
    DATES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache
            .as_ref()
            .is_none_or(|(at, ..)| at.elapsed() >= std::time::Duration::from_secs(1))
        {
            let now = Local::now();
            let today = now.date_naive();
            let offset = now.offset().local_minus_utc();
            if let Some((at, previous_day, previous_offset, values)) = cache.as_mut() {
                if *previous_day != today || *previous_offset != offset {
                    values.clear();
                }
                *at = std::time::Instant::now();
                *previous_day = today;
                *previous_offset = offset;
            } else {
                *cache = Some((std::time::Instant::now(), today, offset, Default::default()));
            }
        }
        let (_, today, _, values) = cache.as_mut().unwrap();
        if let Some(value) = values.get(&(milliseconds, compact)) {
            return value.clone();
        }
        // Resolve the timestamp's historical offset once, including DST. Using
        // today's offset for old clipboard records would display the wrong time.
        let Some(date) = Local.timestamp_millis_opt(milliseconds).single() else {
            return String::new();
        };
        let value = if compact && date.date_naive() == *today {
            date.format("%H:%M").to_string()
        } else {
            date.format("%x · %H:%M").to_string()
        };
        if values.len() >= 256 {
            values.clear();
        }
        values.insert((milliseconds, compact), value.clone());
        value
    })
}
