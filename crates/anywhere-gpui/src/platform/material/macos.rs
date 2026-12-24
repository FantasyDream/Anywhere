use super::{
    plan_window_material, remember_material_plan, remember_native_surfaces, set_effect_unavailable,
    NativeSurfaces, WindowAppearance, WindowMaterialEnvironment, WindowMaterialMode,
    WindowMaterialPlan,
};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAppearance, NSApplication, NSColor, NSColorSpace, NSWorkspace};
use objc2_foundation::NSArray;
use std::cell::Cell;

fn appearance_is_dark(appearance: &NSAppearance) -> bool {
    let names = NSArray::from_slice(&[unsafe { objc2_app_kit::NSAppearanceNameAqua }, unsafe {
        objc2_app_kit::NSAppearanceNameDarkAqua
    }]);
    appearance
        .bestMatchFromAppearancesWithNames(&names)
        .is_some_and(|best| &*best == unsafe { objc2_app_kit::NSAppearanceNameDarkAqua })
}

fn read_environment(appearance: &NSAppearance) -> WindowMaterialEnvironment {
    let workspace = NSWorkspace::sharedWorkspace();
    WindowMaterialEnvironment {
        appearance: if appearance_is_dark(appearance) {
            WindowAppearance::Dark
        } else {
            WindowAppearance::Light
        },
        reduce_transparency: workspace.accessibilityDisplayShouldReduceTransparency(),
        increase_contrast: workspace.accessibilityDisplayShouldIncreaseContrast(),
        reduce_motion: workspace.accessibilityDisplayShouldReduceMotion(),
    }
}

pub(super) fn set_application_appearance(appearance: Option<WindowAppearance>) -> bool {
    let Some(marker) = MainThreadMarker::new() else {
        return false;
    };
    let application = NSApplication::sharedApplication(marker);
    let requested = match appearance {
        Some(appearance) => {
            let name = match appearance {
                WindowAppearance::Light => unsafe { objc2_app_kit::NSAppearanceNameAqua },
                WindowAppearance::Dark => unsafe { objc2_app_kit::NSAppearanceNameDarkAqua },
            };
            let Some(appearance) = NSAppearance::appearanceNamed(name) else {
                return false;
            };
            Some(appearance)
        }
        None => None,
    };
    if application.appearance().as_deref().map(NSAppearance::name)
        == requested.as_deref().map(NSAppearance::name)
    {
        return false;
    }
    application.setAppearance(requested.as_deref());
    true
}

fn read_native_surfaces(
    appearance: &NSAppearance,
    plan: WindowMaterialPlan,
) -> Option<NativeSurfaces> {
    fn argb(color: &NSColor) -> Option<u32> {
        let color = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
        let channel = |value: f64| (value.clamp(0., 1.) * 255.).round() as u8;
        Some(u32::from_be_bytes([
            channel(color.alphaComponent()),
            channel(color.redComponent()),
            channel(color.greenComponent()),
            channel(color.blueComponent()),
        ]))
    }

    let backdrop = (plan.mode == WindowMaterialMode::Blurred).then_some(
        if plan.appearance == WindowAppearance::Dark {
            0xff6e_6e6e
        } else {
            0xff88_8888
        },
    );
    let surfaces = Cell::new(None);
    appearance.performAsCurrentDrawingAppearance(&block2::StackBlock::new(|| {
        let read = || {
            Some(NativeSurfaces::with_backdrop(
                argb(&NSColor::windowBackgroundColor())? | 0xff00_0000,
                argb(&NSColor::textBackgroundColor())? | 0xff00_0000,
                argb(&NSColor::controlBackgroundColor())? | 0xff00_0000,
                argb(&NSColor::labelColor())?,
                argb(&NSColor::secondaryLabelColor())?,
                backdrop,
            ))
        };
        surfaces.set(read());
    }));
    surfaces.get()
}

pub(super) fn prepare_window_material() {
    let Some(marker) = MainThreadMarker::new() else {
        return;
    };
    set_effect_unavailable(false);
    let application = NSApplication::sharedApplication(marker);
    let appearance = application.effectiveAppearance();
    let environment = read_environment(&appearance);
    let plan = plan_window_material(environment, f64::from(crate::ui::LAUNCHER_CORNER_RADIUS));
    remember_native_surfaces(read_native_surfaces(&appearance, plan));
    remember_material_plan(plan);
    tracing::debug!(
        mode = ?plan.mode,
        appearance = ?plan.appearance,
        reduce_transparency = environment.reduce_transparency,
        increase_contrast = environment.increase_contrast,
        reduce_motion = environment.reduce_motion,
        "native_window_material_mode_prepared"
    );
}
