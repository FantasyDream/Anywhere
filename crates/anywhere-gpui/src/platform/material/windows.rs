//! Native Windows material environment, appearance, and accessibility readers.
use super::{
    plan_window_material, remember_material_plan, remember_native_surfaces, set_effect_unavailable,
    NativeSurfaces, WindowAppearance, WindowMaterialEnvironment,
};
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicU32, Ordering},
        RwLock,
    },
};
use windows_sys::Win32::UI::{
    Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
    WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST},
};

thread_local! {
    static APPEARANCE_OVERRIDE: Cell<Option<WindowAppearance>> = const { Cell::new(None) };
}

static CONTRAST_COLORS: RwLock<Option<ContrastColors>> = RwLock::new(None);
static TEXT_SCALE_PERCENT: AtomicU32 = AtomicU32::new(100);

pub(in crate::platform) fn system_text_scale() -> f32 {
    TEXT_SCALE_PERCENT.load(Ordering::Relaxed) as f32 / 100.0
}

fn update_text_scale() {
    if let Ok(scale) = windows::UI::ViewManagement::UISettings::new()
        .and_then(|settings| settings.TextScaleFactor())
    {
        TEXT_SCALE_PERCENT.store((scale * 100.0).round().max(100.0) as u32, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
pub(in crate::platform) struct ContrastColors {
    pub background: u32,
    pub text: u32,
    pub highlight: u32,
    pub highlight_text: u32,
}

impl ContrastColors {
    fn read() -> Self {
        use windows_sys::Win32::Graphics::Gdi::{
            GetSysColor, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT,
            SYS_COLOR_INDEX,
        };
        let color = |role: SYS_COLOR_INDEX| {
            // GetSysColor returns a COLORREF in BGR order.
            let value = unsafe { GetSysColor(role) };
            0xff00_0000 | ((value & 0xff) << 16) | (value & 0xff00) | ((value >> 16) & 0xff)
        };
        Self {
            background: color(COLOR_WINDOW),
            text: color(COLOR_WINDOWTEXT),
            highlight: color(COLOR_HIGHLIGHT),
            highlight_text: color(COLOR_HIGHLIGHTTEXT),
        }
    }
}

pub(in crate::platform) fn apply_contrast_colors(palette: &mut crate::ui::design_tokens::Palette) {
    if let Some(colors) = *CONTRAST_COLORS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        palette.window = colors.background;
        palette.primary = colors.text;
        palette.secondary = colors.text;
        palette.muted = colors.text;
        palette.border = colors.text;
        palette.divider = colors.text;
        palette.control_border = colors.text;
        palette.selection_outline = colors.text;
        palette.selected_border = colors.text;
        palette.accent = colors.text;
        palette.field = colors.background;
        palette.card = colors.background;
        palette.action_menu_surface = colors.background;
        palette.action_menu_selection = colors.highlight;
        palette.action_menu_selection_ink = colors.highlight_text;
        palette.keycap_surface = colors.background;
        palette.editor_surface = colors.background;
        palette.elevated = colors.background;
        palette.hover = colors.background;
        palette.result_surface_selected = colors.highlight;
        palette.result_selected_primary = colors.highlight_text;
        palette.result_selected_secondary = colors.highlight_text;
        palette.result_selected_indicator = colors.highlight_text;
        palette.result_selected_hover = colors.highlight;
        palette.commit_surface = colors.highlight;
        palette.commit_ink = colors.highlight_text;
        palette.warning = colors.text;
        palette.danger = colors.text;
        palette.success = colors.text;
        palette.icon_blue = colors.text;
        palette.icon_purple = colors.text;
        palette.icon_pink = colors.text;
        palette.icon_amber = colors.text;
        palette.icon_coral = colors.text;
        palette.icon_green = colors.text;
        palette.icon_neutral = colors.text;
    }
}

pub(in crate::platform) fn apply_contrast_desktop_colors(
    palette: &mut crate::ui::design_tokens::desktop::DesktopPalette,
) {
    if let Some(colors) = *CONTRAST_COLORS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        palette.window = colors.background;
        palette.sidebar = colors.background;
        palette.surface = colors.background;
        palette.elevated = colors.background;
        palette.field = colors.background;
        palette.primary = colors.text;
        palette.secondary = colors.text;
        palette.muted = colors.text;
        palette.accent = colors.text;
        palette.selection_fill = colors.highlight;
        palette.selection_ink = colors.highlight_text;
        palette.hover = colors.background;
        palette.pressed = colors.highlight;
        palette.border = colors.text;
        palette.divider = colors.text;
        palette.control_border = colors.text;
        palette.focus_ring = colors.text;
        palette.warning = colors.text;
        palette.danger = colors.text;
        palette.success = colors.text;
        palette.keycap_surface = colors.background;
        palette.keycap_border = colors.text;
        palette.icon_blue = colors.text;
        palette.icon_green = colors.text;
        palette.icon_coral = colors.text;
        palette.icon_purple = colors.text;
        palette.icon_amber = colors.text;
        palette.icon_pink = colors.text;
        palette.icon_neutral = colors.text;
    }
}

fn dwm_composition_enabled() -> bool {
    let mut enabled = 0;
    let hr = unsafe { windows_sys::Win32::Graphics::Dwm::DwmIsCompositionEnabled(&mut enabled) };
    hr >= 0 && enabled != 0
}

fn transparency_enabled() -> bool {
    !matches!(
        windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|key| key.get_u32("EnableTransparency")),
        Ok(0)
    )
}

fn system_appearance() -> WindowAppearance {
    if let Some(appearance) = APPEARANCE_OVERRIDE.get() {
        return appearance;
    }
    if matches!(
        windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|key| key.get_u32("AppsUseLightTheme")),
        Ok(0)
    ) {
        return WindowAppearance::Dark;
    }
    WindowAppearance::Light
}

fn high_contrast_enabled() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            std::ptr::from_mut(&mut info).cast(),
            0,
        )
    };
    ok != 0 && (info.dwFlags & HCF_HIGHCONTRASTON) != 0
}

fn reduce_motion_enabled() -> bool {
    let mut animations_enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::from_mut(&mut animations_enabled).cast(),
            0,
        )
    };
    ok != 0 && animations_enabled == 0
}

fn read_environment() -> WindowMaterialEnvironment {
    let increase_contrast = high_contrast_enabled();
    let reduce_transparency = increase_contrast || !transparency_enabled();
    WindowMaterialEnvironment {
        appearance: system_appearance(),
        reduce_transparency,
        increase_contrast,
        reduce_motion: reduce_motion_enabled(),
    }
}

fn read_native_surfaces(appearance: WindowAppearance) -> Option<NativeSurfaces> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    let settings = UISettings::new().ok()?;
    let color = settings.GetColorValue(UIColorType::Background).ok()?;
    // WinRT resolves the system preference. Retain the requested app appearance
    // when it is explicitly set to the other scheme.
    let light = u32::from(color.R) * 2126 + u32::from(color.G) * 7152 + u32::from(color.B) * 722
        >= 128 * 10_000;
    if light != (appearance == WindowAppearance::Light) {
        return None;
    }
    let window = u32::from_be_bytes([255, color.R, color.G, color.B]);
    let foreground = settings.GetColorValue(UIColorType::Foreground).ok()?;
    let text = u32::from_be_bytes([255, foreground.R, foreground.G, foreground.B]);
    let secondary = (text & 0x00ff_ffff) | 0xb300_0000;
    Some(NativeSurfaces::new(window, window, window, text, secondary))
}

pub(super) fn prepare_window_material() {
    update_text_scale();
    set_effect_unavailable(!dwm_composition_enabled());
    let environment = read_environment();
    let contrast = environment.increase_contrast.then(ContrastColors::read);
    *CONTRAST_COLORS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = contrast;
    remember_native_surfaces(if let Some(colors) = contrast {
        Some(NativeSurfaces::new(
            colors.background,
            colors.background,
            colors.background,
            colors.text,
            colors.text,
        ))
    } else {
        read_native_surfaces(environment.appearance)
    });
    let plan = plan_window_material(environment, f64::from(crate::ui::LAUNCHER_CORNER_RADIUS));
    remember_material_plan(plan);
    tracing::debug!(
        mode = ?plan.mode,
        appearance = ?plan.appearance,
        reduce_transparency = environment.reduce_transparency,
        increase_contrast = environment.increase_contrast,
        reduce_motion = environment.reduce_motion,
        "windows_native_window_material_mode_prepared"
    );
}

pub(super) fn set_application_appearance(appearance: Option<WindowAppearance>) -> bool {
    APPEARANCE_OVERRIDE.set(appearance);
    let previous = super::current_appearance();
    prepare_window_material();
    previous != super::current_appearance()
}
