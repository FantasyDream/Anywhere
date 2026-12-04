use gpui_kit::{rgba, Hsla};

use super::{
    argb,
    design_tokens::{
        colors::{self, FixedColors},
        Palette,
    },
};
use crate::platform::{current_window_appearance, uses_increase_contrast, WindowAppearance};

fn token(value: u32) -> Hsla {
    rgba(argb(value)).into()
}

pub fn surface_is_light() -> bool {
    current_window_appearance() == WindowAppearance::Light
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
    let fixed = fixed_for(contrast);
    let fallback = if appearance == WindowAppearance::Light {
        fixed.light_fallback_surface
    } else {
        fixed.fallback_surface
    };
    apply_native_surfaces(
        &mut palette,
        opaque,
        fallback,
        crate::platform::native_surfaces(),
    );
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

pub fn commit_surface() -> Hsla {
    token(palette().commit_surface)
}

pub fn commit_ink() -> Hsla {
    token(palette().commit_ink)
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
        token(window_palette(true).window)
    } else {
        transparent()
    }
}

pub fn action_menu_surface() -> Hsla {
    token(palette().action_menu_surface)
}

pub fn action_menu_selection() -> Hsla {
    token(palette().action_menu_selection)
}

pub fn action_menu_selection_ink() -> Hsla {
    token(palette().action_menu_selection_ink)
}

pub fn selected_border() -> Hsla {
    token(palette().selected_border)
}

pub fn selected() -> Hsla {
    token(palette().selected_surface)
}

pub fn result_surface(selected: bool) -> Hsla {
    let p = palette();
    token(if selected {
        p.result_surface_selected
    } else {
        p.result_surface
    })
}

pub fn result_ink(selected: bool) -> Hsla {
    if selected {
        token(palette().result_selected_primary)
    } else {
        primary()
    }
}

pub fn result_detail_ink(selected: bool) -> Hsla {
    if selected {
        token(palette().result_selected_secondary)
    } else {
        secondary()
    }
}

pub fn result_indicator() -> Hsla {
    token(palette().result_selected_indicator)
}

pub fn result_pressed() -> Hsla {
    token(palette().result_selected_hover)
}

pub fn hover() -> Hsla {
    token(palette().hover)
}

pub fn editor_surface() -> Hsla {
    token(palette().editor_surface)
}

pub fn switch_track() -> Hsla {
    secondary()
}

pub fn control_selection() -> Hsla {
    token(fixed().control_selection)
}

pub fn control_border() -> Hsla {
    token(palette().control_border)
}

pub fn on_dark_control_border() -> Hsla {
    token(fixed().on_dark_control_border)
}

pub fn primary_button_surface() -> Hsla {
    token(fixed().primary_button_surface)
}

pub fn button_selection() -> Hsla {
    token(palette().button_selection)
}

pub fn text_selection() -> Hsla {
    token(palette().text_selection)
}

pub fn transparent() -> Hsla {
    token(0x00000000)
}

pub fn border() -> Hsla {
    token(palette().border)
}

pub fn selection_outline() -> Hsla {
    token(palette().selection_outline)
}

pub fn on_dark_selection_outline() -> Hsla {
    token(fixed().on_dark_selection_outline)
}

/// Result rows rely on their fill for selection; the focus-ring outline is
/// kept only when Increase Contrast asks for a stronger boundary.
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
    token(palette().divider)
}

pub fn keycap_surface() -> Hsla {
    token(palette().keycap_surface)
}

pub fn keycap_border() -> Hsla {
    token(palette().keycap_border)
}

pub fn primary() -> Hsla {
    token(palette().primary)
}

pub fn secondary() -> Hsla {
    token(palette().secondary)
}

pub fn muted() -> Hsla {
    token(palette().muted)
}

pub fn accent() -> Hsla {
    token(palette().accent)
}

pub fn warning() -> Hsla {
    token(palette().warning)
}

pub fn danger() -> Hsla {
    token(palette().danger)
}

pub fn success() -> Hsla {
    token(palette().success)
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

pub fn on_dark_selected() -> Hsla {
    token(fixed().on_dark_selected_surface)
}

pub fn icon_blue() -> Hsla {
    token(palette().icon_blue)
}

pub fn icon_green() -> Hsla {
    token(palette().icon_green)
}

pub fn icon_coral() -> Hsla {
    token(palette().icon_coral)
}

pub fn icon_purple() -> Hsla {
    token(palette().icon_purple)
}

pub fn icon_amber() -> Hsla {
    token(palette().icon_amber)
}

pub fn icon_pink() -> Hsla {
    token(palette().icon_pink)
}

pub fn icon_neutral() -> Hsla {
    token(palette().icon_neutral)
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
        assert_eq!(window_background(false), transparent());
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
        assert_eq!(switch_track(), secondary());
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            for opaque in [false, true] {
                for contrast in [false, true] {
                    let palette = palette_for(appearance, opaque, contrast);
                    assert_ne!(
                        palette.secondary, palette.commit_surface,
                        "switch track must stay distinct from checked surface ({appearance:?}, opaque={opaque}, contrast={contrast})"
                    );
                    assert_ne!(
                        palette.commit_ink, palette.secondary,
                        "switch thumb must contrast against track ({appearance:?}, opaque={opaque}, contrast={contrast})"
                    );
                }
            }
        }
    }
}
