//! Render the launcher icon with the original 1024-point AppKit canvas.
use anyhow::{Context, Result};
use objc2::{rc::autoreleasepool, AnyThread};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSGraphicsContext, NSImage};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGColor, CGColorSpace, CGContext as C, CGGradient, CGGradientDrawingOptions, CGLineCap, CGPath,
};
use objc2_foundation::NSDictionary;

fn gradient(colors: [f64; 8]) -> Result<CFRetained<CGGradient>> {
    let space = CGColorSpace::new_device_rgb().context("RGB space")?;
    // SAFETY: two RGBA tuples and two stops, read only during this call.
    unsafe {
        CGGradient::with_color_components(Some(&space), colors.as_ptr(), [0., 1.].as_ptr(), 2)
    }
    .context("gradient")
}

fn draw(ctx: &C) -> Result<()> {
    let c = Some(ctx);
    let side = 1024.;
    let rect = CGRect::new(CGPoint::new(26., 26.), CGSize::new(972., 972.));
    // SAFETY: null transform requests the untransformed path.
    let clip = unsafe { CGPath::with_rounded_rect(rect, 224., 224., std::ptr::null()) };
    let background = gradient([0.169, 0.204, 0.278, 1., 0.067, 0.086, 0.133, 1.])?;
    let glow = gradient([1., 1., 1., 0.13, 1., 1., 1., 0.])?;
    C::save_g_state(c);
    C::add_path(c, Some(&clip));
    C::clip(c);
    C::draw_linear_gradient(
        c,
        Some(&background),
        CGPoint::new(26., 998.),
        CGPoint::new(998., 26.),
        CGGradientDrawingOptions::empty(),
    );
    let highlight = CGPoint::new(side * 0.5, side * 0.86);
    C::draw_radial_gradient(
        c,
        Some(&glow),
        highlight,
        0.,
        highlight,
        side * 0.62,
        CGGradientDrawingOptions::empty(),
    );
    C::restore_g_state(c);

    let lens = CGPoint::new(side * 0.435, side * 0.565);
    let radius = side * 0.225;
    C::save_g_state(c);
    C::set_shadow_with_color(
        c,
        CGSize::new(0., -side * 0.012),
        side * 0.045,
        Some(&CGColor::new_srgb(0., 0., 0., 0.45)),
    );
    C::set_line_cap(c, CGLineCap::Round);
    C::set_stroke_color_with_color(c, Some(&CGColor::new_srgb(0.949, 0.961, 0.988, 1.)));
    C::set_line_width(c, side * 0.105);
    C::move_to_point(c, lens.x + radius * 0.72, lens.y - radius * 0.72);
    C::add_line_to_point(c, side * 0.775, side * 0.225);
    C::stroke_path(c);
    C::set_line_width(c, side * 0.076);
    C::add_arc(c, lens.x, lens.y, radius, 0., std::f64::consts::TAU, 0);
    C::stroke_path(c);
    C::restore_g_state(c);
    C::set_fill_color_with_color(c, Some(&CGColor::new_srgb(0.435, 0.647, 1., 1.)));
    C::add_arc(
        c,
        lens.x,
        lens.y,
        side * 0.056,
        0.,
        std::f64::consts::TAU,
        0,
    );
    C::fill_path(c);
    Ok(())
}

#[allow(deprecated)] // Preserve AppKit's original backing scale and TIFF conversion.
fn render() -> Result<Vec<u8>> {
    let image = NSImage::initWithSize(NSImage::alloc(), CGSize::new(1024., 1024.));
    image.lockFocus();
    let result = NSGraphicsContext::currentContext()
        .context("image context")
        .and_then(|ctx| draw(&ctx.CGContext()));
    image.unlockFocus();
    result?;
    let tiff = image.TIFFRepresentation().context("TIFF image")?;
    let bitmap =
        NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &tiff).context("bitmap")?;
    // SAFETY: no custom PNG properties.
    let png = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .context("PNG image")?;
    Ok(png.to_vec())
}

fn main() -> Result<()> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "icon_1024.png".into());
    std::fs::write(&path, autoreleasepool(|_| render())?)?;
    println!("wrote {path}");
    Ok(())
}
