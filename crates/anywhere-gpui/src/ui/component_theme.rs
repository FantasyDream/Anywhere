//! Projection of Anywhere design tokens onto GPUI Kit controls.
use super::{design_tokens::metrics, theme};
use gpui_kit::{px, App as GpuiApp};

pub(crate) fn configure_component_theme(theme: &mut gpui_kit::component::Theme) {
    theme.font_family = crate::platform::ui_font_family().into();
    theme.font_size = px(metrics::BODY_SIZE);
    theme.mono_font_family = crate::platform::mono_font_family().into();
    theme.mono_font_size = px(metrics::PREVIEW_CODE_SIZE);
    theme.radius = px(metrics::CONTROL_RADIUS);
    theme.window_radius = px(crate::ui::LAUNCHER_CORNER_RADIUS);
    // GPUI Kit's Root paints this token underneath the product view. A clear
    // LauncherView alone cannot expose native glass through an opaque Root.
    theme.colors.background = theme::transparent();
    theme.tokens.background = theme::transparent().into();
    theme.colors.foreground = theme::primary();
    theme.colors.secondary_foreground = theme::secondary();
    theme.colors.muted_foreground = theme::placeholder();
    theme.colors.border = theme::border();
    theme.colors.popover = theme::action_menu_surface();
    theme.colors.popover_foreground = theme::primary();
    theme.colors.input = theme::control_border();
    theme.colors.ring = theme::selected_border();
    theme.colors.accent = theme::selection_fill();
    theme.colors.accent_foreground = theme::selection_ink();
    theme.colors.list_highlight_foreground = theme::accent();
    theme.colors.link = theme::accent();
    theme.colors.link_hover = theme::primary();
    theme.colors.link_active = theme::secondary();
    theme.colors.progress_bar = theme::accent();
    theme.colors.slider_bar = theme::accent();
    theme.colors.slider_thumb = theme::primary();
    theme.colors.caret = theme::accent();
    theme.colors.selection = theme::text_selection();
    theme.tokens.input = theme::control_border().into();
    theme.tokens.selection = theme::text_selection().into();
    theme.colors.primary = theme::commit_surface();
    theme.colors.primary_foreground = theme::commit_ink();
    theme.colors.primary_hover = theme::commit_surface();
    theme.colors.primary_active = theme::commit_surface();
    theme.tokens.primary = theme::commit_surface().into();
    theme.tokens.primary_hover = theme::commit_surface().into();
    theme.tokens.primary_active = theme::commit_surface().into();
    theme.colors.button_primary = theme::commit_surface();
    theme.colors.button_primary_foreground = theme::commit_ink();
    theme.colors.button_primary_hover = theme::commit_surface();
    theme.colors.button_primary_active = theme::commit_surface();
    theme.tokens.button_primary = theme::commit_surface().into();
    theme.tokens.button_primary_hover = theme::commit_surface().into();
    theme.tokens.button_primary_active = theme::commit_surface().into();
    theme.colors.button_danger = theme::transparent();
    theme.colors.button_danger_foreground = theme::danger();
    theme.colors.button_danger_hover = theme::hover();
    theme.colors.button_danger_active = theme::button_selection();
    theme.tokens.button_danger = theme::transparent().into();
    theme.tokens.button_danger_hover = theme::hover().into();
    theme.tokens.button_danger_active = theme::button_selection().into();
    theme.colors.button_secondary = theme::control_surface();
    theme.colors.button_secondary_foreground = theme::primary();
    theme.colors.button_secondary_hover = theme::hover();
    theme.colors.button_secondary_active = theme::button_selection();
    theme.tokens.button_secondary = theme::control_surface().into();
    theme.tokens.button_secondary_hover = theme::hover().into();
    theme.tokens.button_secondary_active = theme::button_selection().into();
    theme.colors.button = theme::control_surface();
    theme.colors.button_foreground = theme::primary();
    theme.colors.button_hover = theme::hover();
    theme.colors.button_active = theme::button_selection();
    theme.tokens.button = theme::control_surface().into();
    theme.tokens.button_hover = theme::hover().into();
    theme.tokens.button_active = theme::button_selection().into();
    theme.colors.list = theme::transparent();
    theme.colors.list_hover = theme::hover();
    theme.colors.list_active = theme::result_surface(true);
    theme.colors.list_active_border = theme::selection_outline();
    theme.tokens.list = theme::transparent().into();
    theme.tokens.list_hover = theme::hover().into();
    theme.tokens.list_active = theme::result_surface(true).into();
    theme.colors.switch = theme::switch_track();
    theme.colors.switch_thumb = theme::commit_ink();
    theme.colors.scrollbar_thumb = theme::control_border();
    theme.colors.scrollbar_thumb_hover = theme::secondary();
    theme.tokens.switch = theme::switch_track().into();
    theme.tokens.switch_thumb = theme::commit_ink().into();
    theme.tokens.scrollbar_thumb = theme::control_border().into();
    theme.tokens.scrollbar_thumb_hover = theme::secondary().into();
}

pub(crate) fn install_component_theme(cx: &mut GpuiApp) {
    gpui_kit::component::Theme::update(cx, |theme| {
        theme.mode = if theme::surface_is_light() {
            gpui_kit::component::ThemeMode::Light
        } else {
            gpui_kit::component::ThemeMode::Dark
        };
    });
    gpui_kit::component::Theme::update(cx, configure_component_theme);
}
