use gpui_kit::{rgba, Hsla};

use super::{
    argb,
    design_tokens::{
        colors::{self, FixedColors},
        desktop::{self, DesktopPalette},
        Palette,
    },
};
use crate::platform::{current_window_appearance, uses_increase_contrast, WindowAppearance};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeInput {
    pub appearance: WindowAppearance,
    pub increase_contrast: bool,
    pub reduce_transparency: bool,
    pub reading_scale: f32,
}

impl Default for ThemeInput {
    fn default() -> Self {
        Self {
            appearance: WindowAppearance::Light,
            increase_contrast: false,
            reduce_transparency: false,
            reading_scale: 1.0,
        }
    }
}

pub(crate) fn token(value: u32) -> Hsla {
    rgba(argb(value)).into()
}

pub fn surface_is_light() -> bool {
    current_window_appearance() == WindowAppearance::Light
}

pub fn desktop_for(input: ThemeInput) -> DesktopPalette {
    let mut palette = match input.appearance {
        WindowAppearance::Light => desktop::LIGHT,
        WindowAppearance::Dark => desktop::DARK,
    };
    if input.increase_contrast {
        match input.appearance {
            WindowAppearance::Light => {
                palette.border = 0x5200_0000;
                palette.divider = 0x3800_0000;
                palette.control_border = 0x6600_0000;
                palette.secondary = palette.primary;
                palette.muted = palette.primary;
            }
            WindowAppearance::Dark => {
                palette.border = 0x66ff_ffff;
                palette.divider = 0x42ff_ffff;
                palette.control_border = 0x66ff_ffff;
                palette.secondary = palette.primary;
                palette.muted = palette.primary;
            }
        }
        palette.placeholder = palette.primary;
        #[cfg(windows)]
        crate::platform::apply_contrast_desktop_colors(&mut palette);
    }
    palette
}

pub fn desktop_palette() -> DesktopPalette {
    desktop_for(ThemeInput {
        appearance: current_window_appearance(),
        increase_contrast: uses_increase_contrast(),
        reduce_transparency: crate::platform::uses_opaque_fallback(),
        reading_scale: 1.0,
    })
}

pub fn palette_for(
    appearance: WindowAppearance,
    opaque_fallback: bool,
    increase_contrast: bool,
) -> &'static Palette {
    match (appearance, opaque_fallback, increase_contrast) {
        (WindowAppearance::Light, _, false) => &colors::GLASS_LIGHT,
        (WindowAppearance::Light, _, true) => &colors::GLASS_LIGHT_CONTRAST,
        (WindowAppearance::Dark, true, false) => &colors::OPAQUE_DARK,
        (WindowAppearance::Dark, true, true) => &colors::OPAQUE_DARK_CONTRAST,
        (WindowAppearance::Dark, false, false) => &colors::GLASS_DARK,
        (WindowAppearance::Dark, false, true) => &colors::GLASS_DARK_CONTRAST,
    }
}

pub(crate) fn window_palette(opaque: bool) -> Palette {
    let appearance = current_window_appearance();
    let contrast = uses_increase_contrast();
    let mut palette = *palette_for(appearance, opaque, contrast);
    let desktop = desktop_for(ThemeInput {
        appearance,
        increase_contrast: contrast,
        reduce_transparency: opaque,
        reading_scale: 1.0,
    });
    let fixed = fixed_for(contrast);
    let fallback = desktop.window;
    apply_native_surfaces(
        &mut palette,
        opaque,
        fallback,
        contrast.then(crate::platform::native_surfaces).flatten(),
    );
    if !contrast {
        // Keep shared desktop V4 foregrounds, selection, and accent semantics unified across platforms.
        palette.primary = desktop.primary;
        palette.secondary = desktop.secondary;
        palette.muted = desktop.muted;
        palette.accent = desktop.accent;
        palette.warning = desktop.warning;
        palette.danger = desktop.danger;
        palette.success = desktop.success;
        palette.text_selection = desktop.text_selection;
        palette.icon_blue = desktop.icon_blue;
        palette.icon_green = desktop.icon_green;
        palette.icon_coral = desktop.icon_coral;
        palette.icon_purple = desktop.icon_purple;
        palette.icon_amber = desktop.icon_amber;
        palette.icon_pink = desktop.icon_pink;
        palette.icon_neutral = desktop.icon_neutral;
        palette.commit_surface = desktop.accent_fill;
        palette.commit_ink = desktop.accent_ink;
        palette.selected_border = desktop.focus_ring;
        palette.action_menu_surface = desktop.elevated;
        palette.action_menu_selection = desktop.selection_fill;
        palette.action_menu_selection_ink = desktop.selection_ink;
        palette.result_surface_selected = desktop.selection_fill;
        palette.result_selected_primary = desktop.selection_ink;
        palette.result_selected_secondary = desktop.selection_secondary;
        palette.result_selected_indicator = desktop.accent;
    }
    let _ = fixed;
    #[cfg(windows)]
    if contrast {
        crate::platform::apply_contrast_colors(&mut palette);
    }
    palette
}

fn apply_native_surfaces(
    palette: &mut Palette,
    opaque: bool,
    fallback: u32,
    native: Option<crate::platform::NativeSurfaces>,
) {
    if opaque {
        palette.window = native.map_or(fallback, |surface| surface.window);
        if let Some(surface) = native {
            palette.editor_surface = surface.document;
        }
    }
    if let Some(surface) = native {
        palette.action_menu_surface = surface.menu;
        palette.field = surface.document;
        palette.elevated = surface.document;
        palette.primary = surface.label;
        palette.secondary = surface.secondary_label;
        palette.muted = surface.secondary_label;
        palette.control_border = surface.control_outline;
    }
}

pub fn palette() -> Palette {
    window_palette(crate::platform::uses_opaque_fallback())
}

pub fn window_base() -> Hsla {
    token(desktop_palette().window)
}

pub fn sidebar_surface() -> Hsla {
    token(desktop_palette().sidebar)
}

pub fn content_surface() -> Hsla {
    token(desktop_palette().surface)
}

pub fn elevated_surface() -> Hsla {
    token(desktop_palette().elevated)
}

pub fn settings_canvas_surface() -> Hsla {
    token(desktop_palette().window)
}

pub fn settings_card_surface() -> Hsla {
    token(desktop_palette().elevated)
}

pub fn inset_surface() -> Hsla {
    token(desktop_palette().field)
}

pub fn selection_fill() -> Hsla {
    token(desktop_palette().selection_fill)
}

pub fn selection_ink() -> Hsla {
    token(desktop_palette().selection_ink)
}

pub fn selection_secondary() -> Hsla {
    token(desktop_palette().selection_secondary)
}

pub fn accent_fill() -> Hsla {
    token(desktop_palette().accent_fill)
}

pub fn accent_ink() -> Hsla {
    token(desktop_palette().accent_ink)
}

pub fn control_surface() -> Hsla {
    token(desktop_palette().control_surface)
}

pub fn placeholder() -> Hsla {
    token(desktop_palette().placeholder)
}

pub fn interactive_hover() -> Hsla {
    token(desktop_palette().hover)
}

pub fn interactive_pressed() -> Hsla {
    token(desktop_palette().pressed)
}

pub fn focus_ring() -> Hsla {
    token(desktop_palette().focus_ring)
}

pub fn commit_surface() -> Hsla {
    accent_fill()
}

pub fn commit_ink() -> Hsla {
    accent_ink()
}

pub(crate) fn modal_scrim() -> Hsla {
    token(fixed().modal_scrim)
}

pub(crate) fn fixed() -> &'static FixedColors {
    fixed_for(uses_increase_contrast())
}

pub(crate) fn fixed_for(increase_contrast: bool) -> &'static FixedColors {
    if increase_contrast {
        &colors::FIXED_CONTRAST
    } else {
        &colors::FIXED
    }
}

pub fn window_background(opaque: bool) -> Hsla {
    if opaque {
        window_base()
    } else {
        token(desktop_palette().window_tint)
    }
}

pub fn action_menu_surface() -> Hsla {
    elevated_surface()
}

pub fn action_menu_selection() -> Hsla {
    selection_fill()
}

pub fn action_menu_selection_ink() -> Hsla {
    selection_ink()
}

pub fn selected_border() -> Hsla {
    focus_ring()
}

pub fn selected() -> Hsla {
    interactive_pressed()
}

pub fn result_surface(selected: bool) -> Hsla {
    if selected {
        selection_fill()
    } else {
        transparent()
    }
}

pub fn result_ink(selected: bool) -> Hsla {
    if selected {
        selection_ink()
    } else {
        primary()
    }
}

pub fn result_detail_ink(selected: bool) -> Hsla {
    if selected {
        selection_secondary()
    } else {
        secondary()
    }
}

pub fn result_indicator() -> Hsla {
    accent()
}

pub fn result_pressed() -> Hsla {
    interactive_pressed()
}

pub fn hover() -> Hsla {
    interactive_hover()
}

pub fn editor_surface() -> Hsla {
    inset_surface()
}

pub fn switch_track() -> Hsla {
    token(desktop_palette().switch_track)
}

pub fn control_selection() -> Hsla {
    token(fixed().control_selection)
}

pub fn control_border() -> Hsla {
    token(desktop_palette().control_border)
}

pub fn on_dark_control_border() -> Hsla {
    token(fixed().on_dark_control_border)
}

pub fn primary_button_surface() -> Hsla {
    token(fixed().primary_button_surface)
}

pub fn button_selection() -> Hsla {
    interactive_pressed()
}

pub fn text_selection() -> Hsla {
    token(desktop_palette().text_selection)
}

pub fn transparent() -> Hsla {
    token(0x00000000)
}

pub fn border() -> Hsla {
    token(desktop_palette().border)
}

pub fn selection_outline() -> Hsla {
    focus_ring()
}

pub fn on_dark_selection_outline() -> Hsla {
    token(fixed().on_dark_selection_outline)
}

/// Result rows rely on their neutral fill for selection; the focus-ring
/// outline is kept only when Increase Contrast asks for a stronger boundary.
pub fn result_selection_outline() -> Hsla {
    if uses_increase_contrast() {
        result_indicator()
    } else {
        transparent()
    }
}

pub fn on_dark_divider() -> Hsla {
    token(fixed().on_dark_divider)
}

pub fn divider() -> Hsla {
    token(desktop_palette().divider)
}

pub fn keycap_surface() -> Hsla {
    token(desktop_palette().keycap_surface)
}

pub fn keycap_border() -> Hsla {
    token(desktop_palette().keycap_border)
}

pub fn primary() -> Hsla {
    token(desktop_palette().primary)
}

pub fn secondary() -> Hsla {
    token(desktop_palette().secondary)
}

pub fn muted() -> Hsla {
    token(desktop_palette().muted)
}

pub fn accent() -> Hsla {
    token(desktop_palette().accent)
}

pub fn warning() -> Hsla {
    token(desktop_palette().warning)
}

pub fn danger() -> Hsla {
    token(desktop_palette().danger)
}

pub fn success() -> Hsla {
    token(desktop_palette().success)
}

pub fn on_dark_primary() -> Hsla {
    token(fixed().on_dark_primary)
}

pub fn on_dark_secondary() -> Hsla {
    token(fixed().on_dark_secondary)
}

pub fn on_dark_muted() -> Hsla {
    token(fixed().on_dark_muted)
}

pub fn on_dark_accent() -> Hsla {
    token(fixed().on_dark_accent)
}

pub fn on_dark_warning() -> Hsla {
    token(fixed().on_dark_warning)
}

pub fn on_dark_danger() -> Hsla {
    token(fixed().on_dark_danger)
}

pub fn on_dark_success() -> Hsla {
    token(fixed().on_dark_success)
}

pub fn on_dark_hover() -> Hsla {
    token(fixed().on_dark_hover)
}

pub fn icon_blue() -> Hsla {
    token(desktop_palette().icon_blue)
}

pub fn icon_green() -> Hsla {
    token(desktop_palette().icon_green)
}

pub fn icon_coral() -> Hsla {
    token(desktop_palette().icon_coral)
}

pub fn icon_purple() -> Hsla {
    token(desktop_palette().icon_purple)
}

pub fn icon_amber() -> Hsla {
    token(desktop_palette().icon_amber)
}

pub fn icon_pink() -> Hsla {
    token(desktop_palette().icon_pink)
}

pub fn icon_neutral() -> Hsla {
    token(desktop_palette().icon_neutral)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::rgb;

    #[test]
    fn native_window_material_has_no_gpui_fill_in_either_theme() {
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            for contrast in [false, true] {
                let mut palette = *palette_for(appearance, false, contrast);
                let native = crate::platform::NativeSurfaces::new(
                    0xff28_2828,
                    0xff1e_1e1e,
                    0xff30_3030,
                    0xffff_ffff,
                    0xb3ff_ffff,
                );
                apply_native_surfaces(&mut palette, false, 0xff20_2020, Some(native));
                assert_eq!(palette.window, 0);
                assert_eq!(palette.action_menu_surface, native.menu);
                let alpha = palette.editor_surface >> 24;
                assert!(alpha > 0 && alpha < 255);
                assert_eq!(palette.control_border, native.control_outline);
                assert_eq!(palette.primary, native.label);
                apply_native_surfaces(&mut palette, true, 0xff20_2020, Some(native));
                assert_eq!(palette.window, native.window);
                assert_eq!(palette.editor_surface, native.document);
                apply_native_surfaces(&mut palette, true, 0xff20_2020, None);
                assert_eq!(palette.window, 0xff20_2020);
            }
        }
        let tint = window_background(false);
        assert!(tint.a > 0.0 && tint.a < 1.0);
        assert_eq!(window_background(true).a, 1.0);
    }

    #[test]
    fn desktop_v3_light_and_dark_palettes_resolve_identically_without_os_branches() {
        let light = desktop_for(ThemeInput {
            appearance: WindowAppearance::Light,
            increase_contrast: false,
            reduce_transparency: false,
            reading_scale: 1.0,
        });
        assert_eq!(light.window, 0xfff6_f6f6);
        assert_eq!(light.sidebar, 0xffed_eded);
        assert_eq!(light.field, 0xffef_efef);
        assert_eq!(light.primary, 0xff08_0808);
        assert_eq!(light.secondary, 0xff42_4242);
        assert_eq!(light.accent, 0xff00_0000);
        assert_eq!(light.accent_fill, 0xff12_1212);
        assert_eq!(light.selection_fill, 0x1b00_0000);
        assert_eq!(light.selection_ink, 0xff00_0000);

        let dark = desktop_for(ThemeInput {
            appearance: WindowAppearance::Dark,
            increase_contrast: false,
            reduce_transparency: false,
            reading_scale: 1.0,
        });
        assert_eq!(dark.window, 0xff16_1616);
        assert_eq!(dark.sidebar, 0xff12_1212);
        assert_eq!(dark.field, 0xff10_1010);
        assert_eq!(dark.primary, 0xffff_ffff);
        assert_eq!(dark.secondary, 0xffd2_d2d2);
        assert_eq!(dark.accent, 0xffff_ffff);
        assert_eq!(dark.accent_fill, 0xfff7_f7f7);
        assert_eq!(dark.selection_fill, 0x1bff_ffff);
        assert_eq!(dark.selection_ink, 0xffff_ffff);

        let contrast_light = desktop_for(ThemeInput {
            appearance: WindowAppearance::Light,
            increase_contrast: true,
            reduce_transparency: true,
            reading_scale: 1.25,
        });
        assert_eq!(contrast_light.secondary, contrast_light.primary);
    }

    #[test]
    fn design_token_argb_colors_keep_their_alpha() {
        assert_eq!(
            token(colors::GLASS_DARK.selected_surface),
            rgba(0x00000020).into()
        );
        assert_eq!(token(colors::GLASS_DARK.window), rgba(0x00000000).into());
        assert_eq!(token(colors::GLASS_DARK.field), rgba(0xffffff10).into());
        assert_eq!(token(colors::FIXED.menu_surface), rgba(0x2b2e35ff).into());
        assert_eq!(token(colors::FIXED.content_scrim), rgba(0x30343800).into());
        assert_eq!(token(colors::FIXED.page_scrim), rgba(0x30343800).into());
        assert_eq!(modal_scrim(), rgba(0x000000a8).into());
        assert_eq!(token(colors::GLASS_DARK.result_surface), transparent());
        assert_eq!(
            token(colors::GLASS_DARK.result_surface_selected),
            rgba(0x00000020).into()
        );
    }

    #[test]
    fn opaque_light_uses_light_ink_with_normal_and_increased_contrast() {
        for contrast in [false, true] {
            assert_eq!(
                palette_for(WindowAppearance::Light, true, contrast).primary,
                palette_for(WindowAppearance::Light, false, contrast).primary,
            );
        }
        assert_eq!(
            token(colors::FIXED.light_fallback_surface),
            rgb(0xf6f6f6).into()
        );
    }

    #[test]
    fn opaque_and_menu_text_keeps_the_dark_surface_ink() {
        assert_eq!(on_dark_primary(), rgb(0xf9fafc).into());
        assert_eq!(on_dark_secondary(), rgb(0xedf0f5).into());
        assert_eq!(on_dark_muted(), rgb(0xdfe4ec).into());
        let opaque = palette_for(WindowAppearance::Dark, true, false);
        let glass_light = palette_for(WindowAppearance::Light, false, false);
        assert_eq!(token(opaque.accent), rgb(0xa7caff).into());
        assert_eq!(token(opaque.warning), rgb(0xedbc76).into());
        assert_eq!(token(opaque.danger), rgb(0xff9da5).into());
        assert_eq!(token(opaque.success), rgb(0x8bd5af).into());
        assert_eq!(token(opaque.selected_border), rgb(0xabd2ff).into());
        assert_eq!(token(glass_light.selected_border), rgb(0x182c43).into());
        assert_eq!(
            token(opaque.action_menu_selection_ink),
            rgb(0xf3f3f0).into()
        );
    }

    #[test]
    fn generated_palettes_preserve_theme_and_contrast_overrides() {
        let opaque = palette_for(WindowAppearance::Dark, true, false);
        let opaque_contrast = palette_for(WindowAppearance::Dark, true, true);
        let glass_dark = palette_for(WindowAppearance::Dark, false, false);
        let glass_dark_contrast = palette_for(WindowAppearance::Dark, false, true);
        let glass_light = palette_for(WindowAppearance::Light, false, false);
        let glass_light_contrast = palette_for(WindowAppearance::Light, false, true);

        assert_eq!(opaque.accent, 0xffa7_caff);
        assert_eq!(glass_dark.accent, 0xffee_f5ff);
        assert_eq!(glass_light.accent, 0xff0b_1b2d);
        assert_eq!(opaque_contrast.window, 0x0000_0000);
        assert_eq!(glass_dark_contrast.border, 0x66ff_ffff);
        assert_eq!(glass_light_contrast.window, 0x0000_0000);
        assert_eq!(glass_light_contrast.selection_outline, 0x8a00_0000);
        assert_eq!(glass_light_contrast.muted, glass_light.secondary);
        assert_eq!(opaque_contrast.muted, opaque.secondary);
        assert_eq!(colors::FIXED.on_dark_divider, 0x1fff_ffff);
        assert_eq!(colors::FIXED_CONTRAST.on_dark_divider, 0x42ff_ffff);
    }

    #[test]
    fn unchecked_switch_track_remains_distinct_from_checked_surface() {
        let _guard = crate::platform::test_material_lock();
        assert_ne!(switch_track(), commit_surface());
        assert_ne!(switch_track(), commit_ink());
        assert_ne!(switch_track(), secondary());
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            let desktop = desktop_for(ThemeInput {
                appearance,
                increase_contrast: false,
                reduce_transparency: false,
                reading_scale: 1.0,
            });
            assert_ne!(desktop.switch_track, desktop.accent_fill);
            assert_ne!(desktop.switch_track, desktop.accent_ink);
        }
    }
}
