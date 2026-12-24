use gpui_kit::{
    assets::IconName, component::Icon, div, prelude::*, px, AnyElement, Div, FontWeight, Hsla,
    IntoElement, SharedString, Stateful, TestSupportExt as _,
};

use super::text_tooltip;
use crate::ui::{design_tokens::metrics, styles::AppStyle as _, theme};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowDensity {
    Regular,
    Comfortable,
    Compact,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowKind {
    Recent,
    Search,
    CurrentApp,
    Standard,
}

impl RowKind {
    pub fn height_at(self, scale: f32) -> f32 {
        match self {
            Self::Recent => (metrics::RECENT_ROW_HEIGHT * scale).max(metrics::RECENT_ROW_HEIGHT),
            Self::Search => (metrics::SEARCH_ROW_HEIGHT * scale).max(metrics::SEARCH_ROW_HEIGHT),
            Self::CurrentApp => {
                (metrics::CURRENT_APP_ROW_HEIGHT * scale).max(metrics::CURRENT_APP_ROW_HEIGHT)
            }
            Self::Standard => RowDensity::Regular.height_at(scale),
        }
    }

    #[cfg(test)]
    pub fn step_at(self, scale: f32) -> f32 {
        match self {
            Self::Recent => self.height_at(scale),
            Self::Search => (metrics::SEARCH_ROW_STEP * scale).max(metrics::SEARCH_ROW_STEP),
            Self::CurrentApp => {
                (metrics::CURRENT_APP_ROW_STEP * scale).max(metrics::CURRENT_APP_ROW_STEP)
            }
            Self::Standard => self.height_at(scale),
        }
    }

    fn as_density(self) -> RowDensity {
        match self {
            Self::Recent => RowDensity::Compact,
            Self::CurrentApp => RowDensity::Comfortable,
            Self::Search | Self::Standard => RowDensity::Regular,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RowVisualState {
    pub enabled: bool,
    pub selected: bool,
    pub active_region: bool,
    pub hovered: bool,
    pub keyboard_focus: bool,
}

impl RowVisualState {
    pub const fn new(enabled: bool, selected: bool) -> Self {
        Self {
            enabled,
            selected,
            active_region: true,
            hovered: false,
            keyboard_focus: false,
        }
    }
}

impl RowDensity {
    pub fn height_at(self, scale: f32) -> f32 {
        let vertical_padding = if self == Self::Compact {
            metrics::ROW_PADDING_Y_COMPACT
        } else {
            metrics::ROW_PADDING_Y
        };
        let content = (self.title_line_height() + self.subtitle_line_height()) * scale
            + self.default_text_gap()
            + vertical_padding;
        self.min_height().max(content.ceil())
    }

    fn min_height(self) -> f32 {
        match self {
            Self::Regular => metrics::ROW_HEIGHT,
            Self::Comfortable => metrics::ROW_HEIGHT_COMFORTABLE,
            Self::Compact => metrics::ROW_HEIGHT_COMPACT,
        }
    }

    pub fn inset_y(self) -> f32 {
        match self {
            Self::Regular => metrics::ROW_INSET_Y_REGULAR,
            Self::Comfortable => metrics::ROW_INSET_Y_COMFORTABLE,
            Self::Compact => metrics::ROW_INSET_Y_COMPACT,
        }
    }

    fn default_leading_gap(self) -> f32 {
        metrics::ROW_ICON_GAP
    }

    fn default_text_gap(self) -> f32 {
        match self {
            Self::Regular | Self::Comfortable => metrics::ROW_TEXT_GAP,
            Self::Compact => metrics::ROW_TEXT_GAP_COMPACT,
        }
    }

    fn title_size(self) -> f32 {
        match self {
            Self::Regular | Self::Comfortable => metrics::ROW_TITLE_REGULAR,
            Self::Compact => metrics::ROW_TITLE_COMPACT,
        }
    }

    fn title_line_height(self) -> f32 {
        if self == Self::Compact {
            metrics::ROW_TITLE_COMPACT_LINE_HEIGHT
        } else {
            metrics::ROW_TITLE_LINE_HEIGHT
        }
    }

    pub(crate) fn title_weight(self) -> FontWeight {
        FontWeight::MEDIUM
    }

    fn subtitle_size(self) -> f32 {
        match self {
            Self::Regular | Self::Comfortable => metrics::ROW_SUBTITLE_REGULAR,
            Self::Compact => metrics::ROW_SUBTITLE_COMPACT,
        }
    }

    fn subtitle_line_height(self) -> f32 {
        metrics::ROW_SUBTITLE_LINE_HEIGHT
    }
}

pub struct ListRow {
    id: SharedString,
    density: RowDensity,
    kind: Option<RowKind>,
    text_scale: f32,
    selected: bool,
    enabled: bool,
    active_region: bool,
    hovered: bool,
    keyboard_focus: bool,
    aria_label: Option<SharedString>,
    leading: Option<AnyElement>,
    title: Option<SharedString>,
    title_highlight_query: Option<String>,
    title_id: Option<SharedString>,
    title_weight: Option<FontWeight>,
    title_tooltip: Option<SharedString>,
    subtitle: Option<SharedString>,
    source_label: Option<SharedString>,
    subtitle_id: Option<SharedString>,
    subtitle_color: Option<Hsla>,
    subtitle_tooltip: Option<SharedString>,
    trailing: Vec<AnyElement>,
}

impl ListRow {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            density: RowDensity::Regular,
            kind: None,
            text_scale: 1.,
            selected: false,
            enabled: true,
            active_region: true,
            hovered: false,
            keyboard_focus: false,
            aria_label: None,
            leading: None,
            title: None,
            title_highlight_query: None,
            title_id: None,
            title_weight: None,
            title_tooltip: None,
            subtitle: None,
            source_label: None,
            subtitle_id: None,
            subtitle_color: None,
            subtitle_tooltip: None,
            trailing: Vec::new(),
        }
    }

    pub fn density(mut self, density: RowDensity) -> Self {
        self.density = density;
        self
    }

    pub fn row_kind(mut self, kind: RowKind) -> Self {
        self.kind = Some(kind);
        self.density = kind.as_density();
        self
    }

    pub fn visual_state(mut self, state: RowVisualState) -> Self {
        self.enabled = state.enabled;
        self.selected = state.selected;
        self.active_region = state.active_region;
        self.hovered = state.hovered;
        self.keyboard_focus = state.keyboard_focus;
        self
    }

    pub fn text_scale(mut self, scale: f32) -> Self {
        self.text_scale = scale;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn title_highlight_query(mut self, query: impl Into<String>) -> Self {
        let query = query.into();
        if !query.trim().is_empty() {
            self.title_highlight_query = Some(query);
        }
        self
    }

    pub fn title_id(mut self, id: impl Into<SharedString>) -> Self {
        self.title_id = Some(id.into());
        self
    }

    pub fn title_weight(mut self, weight: FontWeight) -> Self {
        self.title_weight = Some(weight);
        self
    }

    pub fn title_tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.title_tooltip = Some(tooltip.into());
        self
    }

    pub fn source_label(mut self, label: SharedString) -> Self {
        self.source_label = Some(label);
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn subtitle_id(mut self, id: impl Into<SharedString>) -> Self {
        self.subtitle_id = Some(id.into());
        self
    }

    pub fn subtitle_color(mut self, color: Hsla) -> Self {
        self.subtitle_color = Some(color);
        self
    }

    pub fn subtitle_tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.subtitle_tooltip = Some(tooltip.into());
        self
    }

    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }

    pub fn build(self) -> Stateful<Div> {
        let leading_gap = self.density.default_leading_gap();
        let is_search_kind = self.kind == Some(RowKind::Search);
        let text_gap = if is_search_kind {
            metrics::ROW_TEXT_GAP_COMPACT
        } else {
            self.density.default_text_gap()
        };
        let title_line_height = if is_search_kind {
            metrics::ROW_TITLE_COMPACT_LINE_HEIGHT
        } else {
            self.density.title_line_height()
        };
        let inset_y = if is_search_kind {
            metrics::ROW_INSET_Y_COMPACT
        } else {
            self.density.inset_y()
        };
        let aria_label = self
            .aria_label
            .or_else(|| self.title.clone())
            .unwrap_or_default();
        let description = match (&self.source_label, &self.subtitle) {
            (Some(source), Some(subtitle)) => Some(format!("{source} · {subtitle}").into()),
            (Some(source), None) => Some(source.clone()),
            (None, subtitle) => subtitle.clone(),
        };
        let active_selected = self.selected && self.enabled && self.active_region;
        let inactive_selected = self.selected && self.enabled && !self.active_region;
        let title_color = if self.enabled {
            theme::result_ink(active_selected)
        } else {
            theme::muted()
        };
        let subtitle_color = if active_selected {
            theme::result_detail_ink(true)
        } else {
            self.subtitle_color.unwrap_or_else(|| {
                if self.enabled {
                    theme::secondary()
                } else {
                    theme::warning()
                }
            })
        };
        let source_color = if active_selected {
            subtitle_color
        } else {
            theme::muted()
        };
        let highlight_query = self.title_highlight_query.as_deref();
        let title_element = self.title.map(|title| {
            let content = match highlight_query {
                Some(query) if self.enabled => super::highlighted_text(title, query, title_color),
                _ => title.into_any_element(),
            };
            let node = div()
                .truncate()
                .text_size(px(self.density.title_size() * self.text_scale))
                .line_height(px(title_line_height * self.text_scale))
                .font_weight(
                    self.title_weight
                        .unwrap_or_else(|| self.density.title_weight()),
                )
                .text_color(title_color)
                .child(content);
            let id = self
                .title_id
                .unwrap_or_else(|| format!("{}-title", self.id).into());
            let node = node.id(id).test_support();
            if let Some(tooltip) = self.title_tooltip {
                node.tooltip(text_tooltip(tooltip)).into_any_element()
            } else {
                node.into_any_element()
            }
        });
        let subtitle_element = description.as_ref().map(|_| {
            let has_subtitle = self.subtitle.is_some();
            let has_source = self.source_label.is_some();
            let node = div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(metrics::SPACE_XS))
                .text_size(px(self.density.subtitle_size() * self.text_scale))
                .line_height(px(self.density.subtitle_line_height() * self.text_scale))
                .text_color(subtitle_color)
                .when_some(self.source_label, |row, label| {
                    row.child(
                        div()
                            .max_w_1_3()
                            .min_w_0()
                            .truncate()
                            .text_color(source_color)
                            .child(label),
                    )
                })
                .when(has_source && has_subtitle, |row| {
                    row.child(div().flex_none().text_color(source_color).child("·"))
                })
                .when_some(self.subtitle, |row, subtitle| {
                    row.child(div().min_w_0().truncate().child(subtitle))
                });
            let id = self
                .subtitle_id
                .unwrap_or_else(|| format!("{}-subtitle", self.id).into());
            let node = node.id(id).test_support();
            if let Some(tooltip) = self.subtitle_tooltip {
                node.tooltip(text_tooltip(tooltip)).into_any_element()
            } else {
                node.into_any_element()
            }
        });
        let center = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(text_gap))
            .children(title_element)
            .children(subtitle_element)
            .into_any_element();
        let mut surface = div()
            .h_full()
            .relative()
            .px(px(metrics::ROW_PADDING_X - metrics::DIVIDER_WIDTH))
            .flex()
            .items_center()
            .result_row_state(
                self.selected,
                self.active_region,
                self.enabled,
                self.keyboard_focus,
            )
            .when(
                self.hovered && self.enabled && !active_selected && !inactive_selected,
                |el| el.bg(theme::hover()),
            );
        if let Some(leading) = self.leading {
            surface = surface
                .child(
                    div()
                        .flex_none()
                        .when(self.density != RowDensity::Compact, |slot| {
                            slot.w(px(metrics::ROW_ICON_SLOT))
                                .flex()
                                .items_center()
                                .justify_center()
                        })
                        .child(leading),
                )
                .child(div().w(px(leading_gap)));
        }
        surface = surface.child(center);
        for trailing in self.trailing {
            surface = surface.child(div().flex_none().child(trailing));
        }
        let row_height = self.kind.map_or_else(
            || self.density.height_at(self.text_scale),
            |kind| kind.height_at(self.text_scale),
        );
        div()
            .id(self.id)
            .role(gpui_kit::Role::ListBoxOption)
            .aria_label(aria_label)
            .aria_selected(self.selected)
            .when_some(description, |row, description| {
                row.aria_description(description)
            })
            .h(px(row_height))
            .flex_shrink_0()
            .py(px(inset_y))
            .when(self.enabled, |row| row.cursor_pointer())
            .when(!self.enabled, |row| row.cursor_not_allowed())
            .child(surface)
    }
}

pub fn row_leading_icon(icon: IconName, selected: bool) -> Div {
    div()
        .size(px(metrics::ROW_ICON_SLOT))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(
            Icon::new(icon)
                .size(px(metrics::SEARCH_LEADING_ICON_SIZE))
                .text_color(theme::result_detail_ink(selected)),
        )
}

pub fn row_action_button_scaled(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    scale: f32,
) -> Stateful<Div> {
    let font_size = metrics::CONTROL_FONT_SIZE * scale;
    div()
        .id(id.into())
        .role(gpui_kit::Role::Button)
        .aria_label(label.into())
        .tab_index(0)
        .border(px(metrics::FOCUS_BORDER_WIDTH))
        .border_color(theme::transparent())
        .focus_visible(|style| style.border_color(theme::result_indicator()))
        .min_h(px(metrics::ICON_BUTTON_SIZE * scale))
        .min_w(px(metrics::ICON_BUTTON_SIZE * scale))
        .flex_none()
        .px(px(metrics::CONTROL_PADDING_X))
        .flex()
        .items_center()
        .gap(px(metrics::SPACE_XS))
        .rounded(px(metrics::TOOLTIP_RADIUS))
        .text_size(px(font_size))
        .line_height(px(font_size * metrics::BODY_LINE_HEIGHT))
        .text_color(theme::result_ink(true))
        .hover(|style| style.bg(theme::result_pressed()))
        .active(|style| style.bg(theme::result_pressed()))
        .cursor_pointer()
}

pub fn primary_row_action_at(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    scale: f32,
) -> Stateful<Div> {
    let label = label.into();
    row_action_button_scaled(id, label.clone(), scale)
        .gap(px(metrics::SPACE_XS))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
        .child(
            Icon::new(IconName::CornerDownLeft)
                .size(px(metrics::ROW_KEYCAP_ICON_SIZE * scale))
                .text_color(theme::result_detail_ink(true)),
        )
}
