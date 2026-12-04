use super::{
    composite_ink, plan_macos_window_material, remember_material_plan, remember_native_surfaces,
    NativeSurfaces, WindowAppearance, WindowMaterialEnvironment, WindowMaterialMode,
    WindowMaterialPlan,
};
use crate::ui::design_tokens::colors;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSApplication, NSAutoresizingMaskOptions,
    NSBezierPath, NSBitmapImageRep, NSColor, NSColorSpace, NSDeviceRGBColorSpace,
    NSGraphicsContext, NSImage, NSUserInterfaceItemIdentification, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWorkspace,
};
use objc2_foundation::{NSArray, NSEdgeInsets, NSPoint, NSRect, NSSize, NSString};
use std::cell::Cell;

const MATERIAL_WRAPPER_ID: &str = "dev.anywhere.window-material-wrapper";
const MATERIAL_CONTENT_ID: &str = "dev.anywhere.window-material-content";

fn glass_style(
    appearance: WindowAppearance,
    modern_compositor: bool,
) -> (NSVisualEffectMaterial, u32) {
    // These sRGB bounds leave headroom beyond the sampled glass. They only
    // calibrate foregrounds. AppKit draws the entire window backdrop.
    match (appearance, modern_compositor) {
        (WindowAppearance::Dark, _) => (NSVisualEffectMaterial::Menu, 0xff6e_6e6e),
        (WindowAppearance::Light, true) => (NSVisualEffectMaterial::Popover, 0xff88_8888),
        (WindowAppearance::Light, false) => (NSVisualEffectMaterial::Menu, 0xffa0_a0a0),
    }
}

fn text_backdrop(appearance: WindowAppearance, glass: u32) -> u32 {
    // Include the interaction surface that most reduces ordinary label contrast.
    let fill = match appearance {
        WindowAppearance::Light => colors::GLASS_LIGHT.button_selection,
        WindowAppearance::Dark => colors::GLASS_DARK.hover,
    };
    composite_ink(fill, glass)
}

fn is_material_wrapper(view: &NSView) -> bool {
    view.identifier()
        .is_some_and(|identifier| identifier.to_string() == MATERIAL_WRAPPER_ID)
}

fn material_content(wrapper: &NSView) -> Option<objc2::rc::Retained<NSView>> {
    wrapper.subviews().iter().find(|view| {
        view.identifier()
            .is_some_and(|identifier| identifier.to_string() == MATERIAL_CONTENT_ID)
    })
}

fn restore_content_view(window: &NSWindow, wrapper: &NSView, content: &NSView) {
    content.setFrame(wrapper.bounds());
    content.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    window.setContentView(Some(content));
}

fn configure_material_wrapper(wrapper: &NSView, plan: WindowMaterialPlan) {
    wrapper.setIdentifier(Some(&NSString::from_str(MATERIAL_WRAPPER_ID)));
    wrapper.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    wrapper.setAppearance(None);
    wrapper.setWantsLayer(true);
    if let Some(layer) = wrapper.layer() {
        layer.setCornerRadius(plan.corner_radius);
        layer.setMasksToBounds(plan.corner_radius > 0.0);
    }
}

fn mask_material_corners(view: &NSVisualEffectView, radius: f64) {
    if radius <= 0.0 {
        return;
    }
    // Backdrop clipping is owned by AppKit. Its mask also shapes the native
    // window shadow, independently of the layer mask on GPUI's content.
    let size = NSSize::new(2.0 * radius + 1.0, 2.0 * radius + 1.0);
    let density = view
        .window()
        .map_or(2.0, |window| window.backingScaleFactor());
    let side = (size.width * density).ceil() as isize;
    // Null planes request an AppKit-owned RGBA bitmap.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), side, side, 8, 4, true, false,
            NSDeviceRGBColorSpace, 0, 0,
        )
    };
    let Some(bitmap) = bitmap else { return };
    let Some(context) = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap) else {
        return;
    };
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    NSColor::blackColor().setFill();
    let rect = NSRect::new(NSPoint::ZERO, NSSize::new(side as f64, side as f64));
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        rect,
        radius * density,
        radius * density,
    )
    .fill();
    NSGraphicsContext::restoreGraphicsState_class();
    bitmap.setSize(size);
    let mask = NSImage::initWithSize(NSImage::alloc(), size);
    mask.addRepresentation(&bitmap);
    mask.setCapInsets(NSEdgeInsets {
        top: radius,
        left: radius,
        bottom: radius,
        right: radius,
    });
    view.setMaskImage(Some(&mask));
}

fn install_transparent_window_background(window: &NSWindow) {
    window.setOpaque(false);
    // GPUI needs a non-nil near-clear background so AppKit retains the floating
    // window shadow while all visible fill comes from the material adapter.
    let transparent = NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.0001);
    window.setBackgroundColor(Some(&transparent));
}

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

    let backdrop = (plan.mode == WindowMaterialMode::Blurred).then(|| {
        let (_, glass) = glass_style(plan.appearance, objc2::available!(macos = 26.0));
        text_backdrop(plan.appearance, glass)
    });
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
    let application = NSApplication::sharedApplication(marker);
    let appearance = application.effectiveAppearance();
    let environment = read_environment(&appearance);
    let plan =
        plan_macos_window_material(environment, f64::from(crate::ui::LAUNCHER_CORNER_RADIUS));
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

// AppKit owns the backdrop. The GPUI Metal layer is presented directly so
// the window server can compose it over the native background.
fn configure_backdrop(wrapper: &NSView, window: &NSWindow, plan: WindowMaterialPlan) {
    configure_material_wrapper(wrapper, plan);
    match plan.mode {
        WindowMaterialMode::Opaque => {
            window
                .effectiveAppearance()
                .performAsCurrentDrawingAppearance(&block2::StackBlock::new(|| {
                    if let Some(layer) = wrapper.layer() {
                        layer.setBackgroundColor(Some(&NSColor::windowBackgroundColor().CGColor()));
                    }
                }));
        }
        WindowMaterialMode::Blurred => {}
    }
}

pub(super) fn install_window_material(window: &NSWindow) -> bool {
    let Some(marker) = MainThreadMarker::new() else {
        return false;
    };
    let Some(mut content) = window.contentView() else {
        return false;
    };

    let wrapped = is_material_wrapper(&content);
    let environment = read_environment(&window.effectiveAppearance());
    let plan =
        plan_macos_window_material(environment, f64::from(crate::ui::LAUNCHER_CORNER_RADIUS));
    let (glass, _) = glass_style(plan.appearance, objc2::available!(macos = 26.0));
    install_transparent_window_background(window);

    if wrapped {
        let effect = content.downcast_ref::<NSVisualEffectView>();
        let current_mode = if effect.is_some() {
            WindowMaterialMode::Blurred
        } else {
            WindowMaterialMode::Opaque
        };
        if current_mode == plan.mode {
            if let Some(effect) = effect.filter(|effect| effect.material() != glass) {
                effect.setMaterial(glass);
                tracing::debug!(?glass, "native_window_material_changed");
            }
            configure_backdrop(&content, window, plan);
            return true;
        }
    }

    // Reuse the GPUI view and its Metal layer. Preserve the current responder
    // when replacing the native backdrop, including an active WebKit editor.
    let responder = window.firstResponder();
    if wrapped {
        let Some(inner) = material_content(&content) else {
            return false;
        };
        restore_content_view(window, &content, &inner);
        content = inner;
    }
    content.setIdentifier(Some(&NSString::from_str(MATERIAL_CONTENT_ID)));
    let bounds = content.bounds();
    let wrapper: objc2::rc::Retained<NSView> = match plan.mode {
        WindowMaterialMode::Blurred => {
            let background = NSVisualEffectView::new(marker);
            background.setFrame(bounds);
            background.setMaterial(glass);
            background.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            background.setState(NSVisualEffectState::Active);
            mask_material_corners(&background, plan.corner_radius);
            background.addSubview(&content);
            background.into_super()
        }
        WindowMaterialMode::Opaque => {
            let background = NSView::new(marker);
            background.setFrame(bounds);
            background.addSubview(&content);
            background
        }
    };
    configure_backdrop(&wrapper, window, plan);
    content.setFrame(bounds);
    content.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    window.setContentView(Some(&wrapper));
    if let Some(responder) = responder {
        if window.firstResponder().as_deref() != Some(&*responder) {
            let _ = window.makeFirstResponder(Some(&responder));
        }
    }
    tracing::debug!(
        mode = ?plan.mode,
        glass = ?(plan.mode == WindowMaterialMode::Blurred).then_some(glass),
        "native_window_material_installed"
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::material::contrast_ratio;

    #[test]
    fn glass_style_preserves_contrast_in_both_appearances() {
        for (appearance, modern, expected, window, label, secondary, palette) in [
            (
                WindowAppearance::Dark,
                true,
                NSVisualEffectMaterial::Menu,
                0xff1e_1e1e,
                0xffff_ffff,
                0x99ff_ffff,
                &colors::GLASS_DARK,
            ),
            (
                WindowAppearance::Light,
                true,
                NSVisualEffectMaterial::Popover,
                0xfff2_f2f2,
                0xff00_0000,
                0x7300_0000,
                &colors::GLASS_LIGHT,
            ),
            (
                WindowAppearance::Light,
                false,
                NSVisualEffectMaterial::Menu,
                0xfff2_f2f2,
                0xff00_0000,
                0x7300_0000,
                &colors::GLASS_LIGHT,
            ),
        ] {
            let (style, glass) = glass_style(appearance, modern);
            assert_eq!(style, expected);
            let native = NativeSurfaces::with_backdrop(
                window,
                window,
                window,
                label,
                secondary,
                Some(text_backdrop(appearance, glass)),
            );
            for fill in [
                palette.window,
                palette.editor_surface,
                palette.hover,
                palette.selected_surface,
                palette.sidebar_selection,
                palette.button_selection,
            ] {
                let background = composite_ink(fill, glass);
                for ink in [native.label, native.secondary_label, palette.danger] {
                    assert!(
                        contrast_ratio(ink, background) >= 4.5,
                        "{appearance:?} text {ink:#010x} on {background:#010x}"
                    );
                }
                for outline in [native.control_outline, palette.selected_border] {
                    assert!(contrast_ratio(outline, background) >= 3.0);
                }
                for icon in [
                    palette.icon_blue,
                    palette.icon_green,
                    palette.icon_coral,
                    palette.icon_purple,
                    palette.icon_amber,
                    palette.icon_pink,
                    palette.icon_neutral,
                ] {
                    assert!(contrast_ratio(icon, background) >= 3.0);
                }
            }
            for ink in [palette.accent, palette.success, palette.warning] {
                assert!(contrast_ratio(ink, glass) >= 4.5);
            }
            for fill in [
                palette.result_surface_selected,
                palette.result_selected_hover,
            ] {
                let background = composite_ink(fill, glass);
                assert!(contrast_ratio(palette.result_selected_primary, background) >= 4.5);
                assert!(contrast_ratio(palette.result_selected_secondary, background) >= 4.5);
                assert!(contrast_ratio(palette.result_selected_indicator, background) >= 3.0);
            }
            assert!(
                contrast_ratio(native.label, composite_ink(palette.text_selection, glass)) >= 4.5
            );
        }
    }
}
