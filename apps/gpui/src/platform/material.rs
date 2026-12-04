//! Platform-neutral window backdrop policy and platform material adapters.
//!
//! Platform adapters own native backdrops and window clipping. The material
//! policy supplies the application's appearance and accessibility settings.

use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering},
    RwLock,
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowMaterialMode {
    /// Native translucent material on macOS or Windows.
    Blurred,
    /// Stable system color for content, accessibility, or unsupported hosts.
    Opaque,
}

impl WindowMaterialMode {
    const fn code(self) -> u8 {
        match self {
            Self::Blurred => 1,
            Self::Opaque => 2,
        }
    }

    fn from_code(value: u8) -> Self {
        match value {
            1 => Self::Blurred,
            _ => Self::Opaque,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowAppearance {
    Light,
    Dark,
}

impl WindowAppearance {
    const fn code(self) -> u8 {
        match self {
            Self::Light => 0,
            Self::Dark => 1,
        }
    }

    fn from_code(value: u8) -> Self {
        if value == 1 {
            Self::Dark
        } else {
            Self::Light
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WindowMaterialEnvironment {
    pub appearance: WindowAppearance,
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
    pub reduce_motion: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WindowMaterialPlan {
    pub mode: WindowMaterialMode,
    pub appearance: WindowAppearance,
    pub corner_radius: f64,
    pub increase_contrast: bool,
    pub reduce_motion: bool,
}

static MATERIAL_MODE: AtomicU8 = AtomicU8::new(WindowMaterialMode::Opaque.code());
static APPEARANCE: AtomicU8 = AtomicU8::new(WindowAppearance::Dark.code());
static INCREASE_CONTRAST: AtomicBool = AtomicBool::new(false);
static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
pub(crate) struct NativeSurfaces {
    pub(crate) window: u32,
    pub(crate) document: u32,
    pub(crate) menu: u32,
    pub(crate) label: u32,
    pub(crate) secondary_label: u32,
    pub(crate) control_outline: u32,
}

// WebView protocol handlers read a coherent snapshot without invoking UI APIs.
static NATIVE_SURFACES: RwLock<Option<NativeSurfaces>> = RwLock::new(None);

#[cfg(any(target_os = "macos", windows, test))]
impl NativeSurfaces {
    #[cfg(any(windows, test))]
    pub(crate) fn new(window: u32, document: u32, menu: u32, label: u32, secondary: u32) -> Self {
        Self::with_backdrop(window, document, menu, label, secondary, None)
    }

    pub(super) fn with_backdrop(
        window: u32,
        document: u32,
        menu: u32,
        label: u32,
        secondary: u32,
        backdrop: Option<u32>,
    ) -> Self {
        let surfaces = [window, document, menu];
        let label = label | 0xff00_0000;
        let readable = |ink, target| {
            surfaces
                .iter()
                .chain(backdrop.iter())
                .all(|&surface| contrast_ratio(ink, surface) >= target)
        };
        // Native secondary labels may carry alpha intended for the system's
        // own compositing context. Resolve it and check the actual host surfaces.
        let candidates = [label, 0xff00_0000, 0xffff_ffff];
        let label = candidates
            .into_iter()
            .find(|&ink| readable(ink, 4.5))
            .unwrap_or_else(|| {
                candidates
                    .into_iter()
                    .find(|&ink| contrast_ratio(ink, window) >= 4.5)
                    .unwrap_or(label)
            });
        let matching_surface = |surface| {
            if contrast_ratio(label, surface) >= 4.5 {
                surface
            } else {
                window
            }
        };
        let document = matching_surface(document);
        let menu = matching_surface(menu);
        let readable = |ink, target| {
            [window, document, menu]
                .iter()
                .chain(backdrop.iter())
                .all(|&surface| contrast_ratio(ink, surface) >= target)
        };
        let secondary = composite_ink(secondary, window);
        let secondary_label = (0..=16)
            .map(|step| blend_rgb(label, secondary, step, 16))
            .find(|&ink| readable(ink, 4.5))
            .unwrap_or(label);
        let control_outline = (1..=16)
            .map(|step| blend_rgb(label, window, step, 16))
            .find(|&ink| readable(ink, 3.0))
            .unwrap_or(label);
        Self {
            window,
            document,
            menu,
            label,
            secondary_label,
            control_outline,
        }
    }
}

#[cfg(any(target_os = "macos", windows, test))]
fn blend_rgb(ink: u32, background: u32, coverage: u32, steps: u32) -> u32 {
    let blend = |shift: u32| {
        let foreground = (ink >> shift) & 255;
        let backdrop = (background >> shift) & 255;
        (foreground * coverage + backdrop * (steps - coverage) + steps / 2) / steps
    };
    0xff00_0000 | (blend(16) << 16) | (blend(8) << 8) | blend(0)
}

#[cfg(any(target_os = "macos", windows, test))]
fn composite_ink(ink: u32, background: u32) -> u32 {
    blend_rgb(ink, background, ink >> 24, 255)
}

#[cfg(any(target_os = "macos", windows, test))]
fn contrast_ratio(a: u32, b: u32) -> f64 {
    fn luminance(argb: u32) -> f64 {
        let channel = |shift: u32| {
            let value = f64::from((argb >> shift) & 255) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    let a = luminance(a);
    let b = luminance(b);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn remember_native_surfaces(surfaces: Option<NativeSurfaces>) {
    *NATIVE_SURFACES
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = surfaces;
}

pub(crate) fn native_surfaces() -> Option<NativeSurfaces> {
    *NATIVE_SURFACES
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn current_mode() -> WindowMaterialMode {
    WindowMaterialMode::from_code(MATERIAL_MODE.load(Ordering::Acquire))
}

pub fn current_appearance() -> WindowAppearance {
    WindowAppearance::from_code(APPEARANCE.load(Ordering::Acquire))
}

pub fn uses_opaque_fallback() -> bool {
    current_mode() == WindowMaterialMode::Opaque
}

#[cfg(windows)]
pub(crate) fn apply_contrast_colors(palette: &mut crate::ui::design_tokens::Palette) {
    windows::apply_contrast_colors(palette);
}

#[cfg(windows)]
pub(crate) fn system_text_scale() -> f32 {
    windows::system_text_scale()
}

pub fn uses_increase_contrast() -> bool {
    INCREASE_CONTRAST.load(Ordering::Acquire)
}

pub fn uses_reduce_motion() -> bool {
    REDUCE_MOTION.load(Ordering::Acquire)
}

fn material_mode(environment: WindowMaterialEnvironment) -> WindowMaterialMode {
    if environment.reduce_transparency {
        WindowMaterialMode::Opaque
    } else {
        WindowMaterialMode::Blurred
    }
}

pub(crate) fn plan_window_material(
    environment: WindowMaterialEnvironment,
    corner_radius: f64,
) -> WindowMaterialPlan {
    WindowMaterialPlan {
        mode: material_mode(environment),
        appearance: environment.appearance,
        corner_radius,
        increase_contrast: environment.increase_contrast,
        reduce_motion: environment.reduce_motion,
    }
}

#[cfg(target_os = "macos")]
fn plan_macos_window_material(
    environment: WindowMaterialEnvironment,
    corner_radius: f64,
) -> WindowMaterialPlan {
    let mut plan = plan_window_material(environment, corner_radius);
    if environment.increase_contrast {
        plan.mode = WindowMaterialMode::Opaque;
    }
    plan
}

pub(super) fn remember_material_plan(plan: WindowMaterialPlan) {
    MATERIAL_MODE.store(plan.mode.code(), Ordering::Release);
    APPEARANCE.store(plan.appearance.code(), Ordering::Release);
    INCREASE_CONTRAST.store(plan.increase_contrast, Ordering::Release);
    REDUCE_MOTION.store(plan.reduce_motion, Ordering::Release);
}

pub(crate) fn prepare_window_material() {
    #[cfg(target_os = "macos")]
    {
        macos::prepare_window_material();
    }
    #[cfg(windows)]
    {
        windows::prepare_window_material();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        remember_material_plan(WindowMaterialPlan {
            mode: WindowMaterialMode::Opaque,
            appearance: WindowAppearance::Light,
            corner_radius: f64::from(crate::ui::LAUNCHER_CORNER_RADIUS),
            increase_contrast: false,
            reduce_motion: false,
        });
    }
}

pub(crate) fn set_application_appearance(appearance: Option<WindowAppearance>) -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::set_application_appearance(appearance)
    }
    #[cfg(windows)]
    {
        windows::set_application_appearance(appearance)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = appearance;
        false
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn install_window_material(window: &objc2_app_kit::NSWindow) -> bool {
    macos::install_window_material(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_labels_clear_body_and_control_contrast_on_host_surfaces() {
        for (window, document, menu, label, secondary) in [
            (
                0xff1e_1e1e,
                0xff20_2020,
                0xff2c_2c2c,
                0xffff_ffff,
                0x28ff_ffff,
            ),
            (
                0xfff2_f2f2,
                0xffff_ffff,
                0xfff6_f6f6,
                0xff00_0000,
                0x3000_0000,
            ),
        ] {
            let native = NativeSurfaces::new(window, document, menu, label, secondary);
            assert_ne!(native.secondary_label, native.label);
            for surface in [window, document, menu] {
                assert!(contrast_ratio(native.label, surface) >= 4.5);
                assert!(contrast_ratio(native.secondary_label, surface) >= 4.5);
                assert!(contrast_ratio(native.control_outline, surface) >= 3.0);
            }
        }
    }

    #[test]
    fn native_ink_and_result_states_keep_contrast() {
        let window = 0xff1e_1e1e;
        let native = NativeSurfaces::new(window, 0xffff_ffff, window, 0xd8ff_ffff, 0x8cff_ffff);
        assert_eq!(native.document, window);
        assert!(contrast_ratio(native.label, 0xffba_baba) < 2.0);
        assert!(contrast_ratio(native.label, native.window) >= 4.5);
        assert!(contrast_ratio(native.secondary_label, native.window) >= 4.5);

        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            for increased in [false, true] {
                let palette = crate::ui::theme::palette_for(appearance, false, increased);
                let bases = match appearance {
                    WindowAppearance::Light => [0xffa0_a0a0, 0xfff6_f6f6, 0xffff_ffff],
                    WindowAppearance::Dark => [0xff1e_1e1e, 0xff37_3737, 0xff6f_6f6f],
                };
                for base in bases {
                    for fill in [
                        palette.result_surface_selected,
                        palette.result_selected_hover,
                    ] {
                        let surface = composite_ink(fill, base);
                        assert!(contrast_ratio(palette.result_selected_primary, surface) >= 4.5);
                        assert!(contrast_ratio(palette.result_selected_secondary, surface) >= 4.5);
                        assert!(contrast_ratio(palette.result_selected_indicator, surface) >= 3.0);
                    }
                    assert!(contrast_ratio(palette.result_selected_indicator, base) >= 3.0);
                }
                assert!(
                    contrast_ratio(
                        palette.action_menu_selection_ink,
                        palette.action_menu_selection
                    ) >= 4.5
                );
                assert!(contrast_ratio(palette.commit_ink, palette.commit_surface) >= 4.5);
            }
        }
    }

    #[test]
    fn native_ink_accounts_for_the_translucent_reference() {
        for (window, label, secondary, backdrop) in [
            (0xff20_2020, 0xffff_ffff, 0x99ff_ffff, 0xff6f_6f6f),
            (0xfff2_f2f2, 0xff00_0000, 0x7300_0000, 0xffa0_a0a0),
        ] {
            let native = NativeSurfaces::with_backdrop(
                window,
                window,
                window,
                label,
                secondary,
                Some(backdrop),
            );
            for surface in [window, backdrop] {
                assert!(contrast_ratio(native.label, surface) >= 4.5);
                assert!(contrast_ratio(native.secondary_label, surface) >= 4.5);
                assert!(contrast_ratio(native.control_outline, surface) >= 3.0);
            }
        }
    }

    fn environment(
        appearance: WindowAppearance,
        reduce_transparency: bool,
        increase_contrast: bool,
    ) -> WindowMaterialEnvironment {
        WindowMaterialEnvironment {
            appearance,
            reduce_transparency,
            increase_contrast,
            reduce_motion: false,
        }
    }

    #[test]
    fn material_prefers_native_translucency_and_honors_reduce_transparency() {
        assert_eq!(
            material_mode(environment(WindowAppearance::Dark, false, false)),
            WindowMaterialMode::Blurred
        );
        assert_eq!(
            material_mode(environment(WindowAppearance::Dark, true, false)),
            WindowMaterialMode::Opaque
        );
    }

    #[test]
    fn base_plan_preserves_appearance_and_accessibility_options() {
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            let plan = plan_window_material(environment(appearance, false, true), 18.0);
            assert_eq!(plan.mode, WindowMaterialMode::Blurred);
            assert_eq!(plan.appearance, appearance);
            assert!(plan.increase_contrast);
            assert!(!plan.reduce_motion);
            assert_eq!(plan.corner_radius, 18.0);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_window_material_depends_on_system_accessibility_in_both_appearances() {
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            let normal = environment(appearance, false, false);
            assert_eq!(
                plan_macos_window_material(normal, 18.0).mode,
                WindowMaterialMode::Blurred
            );
            for (reduce_transparency, increase_contrast) in [(true, false), (false, true)] {
                let accessibility = environment(appearance, reduce_transparency, increase_contrast);
                assert_eq!(
                    plan_macos_window_material(accessibility, 18.0).mode,
                    WindowMaterialMode::Opaque
                );
            }
        }
    }

    #[test]
    fn reduce_motion_is_forwarded_without_changing_the_native_material() {
        let mut environment = environment(WindowAppearance::Dark, false, false);
        environment.reduce_motion = true;
        let plan = plan_window_material(environment, 18.0);
        assert_eq!(plan.mode, WindowMaterialMode::Blurred);
        assert!(plan.reduce_motion);
    }
}
