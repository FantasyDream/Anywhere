//! AppKit rasterization on the caller's graphics stack. The bitmap owns its storage.
use anyhow::Result;
use objc2::{
    rc::{autoreleasepool, Retained},
    AnyThread,
};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
    NSGraphicsContext, NSImage, NSWorkspace,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextGetData, CGColorSpace, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::{ns_string, NSBundle, NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::path::Path;

fn bundle_icon(path: &NSString) -> Option<Retained<NSImage>> {
    // Launch Services can still have a generic icon immediately after installation.
    let bundle = NSBundle::bundleWithPath(path)?;
    let entry = bundle
        .infoDictionary()?
        .objectForKey(ns_string!("CFBundleIconFile"))?;
    let name = entry.downcast_ref::<NSString>()?.to_string();
    if name.is_empty() {
        return None;
    }
    let mut resource = Path::new(&path.to_string())
        .join("Contents/Resources")
        .join(&name);
    if Path::new(&name).extension().is_none_or(|s| s.is_empty()) {
        resource.set_extension("icns");
    }
    NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(resource.to_str()?))
}

struct SavedGraphicsState;
impl Drop for SavedGraphicsState {
    fn drop(&mut self) {
        NSGraphicsContext::restoreGraphicsState_class();
    }
}

fn load_image(path: &str, size: u32, prefer_bundle: bool) -> Option<Retained<NSImage>> {
    if path.is_empty() || !(1..=512).contains(&size) {
        return None;
    }
    let path = NSString::from_str(path);
    Some(
        prefer_bundle
            .then(|| bundle_icon(&path))
            .flatten()
            .unwrap_or_else(|| NSWorkspace::sharedWorkspace().iconForFile(&path)),
    )
}

fn draw(context: &NSGraphicsContext, image: &NSImage, size: u32) {
    NSGraphicsContext::saveGraphicsState_class();
    let _restore = SavedGraphicsState;
    NSGraphicsContext::setCurrentContext(Some(context));
    image.drawInRect_fromRect_operation_fraction(
        NSRect::new(NSPoint::ZERO, NSSize::new(size.into(), size.into())),
        NSRect::ZERO,
        NSCompositingOperation::SourceOver,
        1.,
    );
}

pub(super) fn application_icon(path: &str, size: u32) -> Result<Option<Vec<u8>>> {
    anyhow::ensure!(!path.contains('\0'), "invalid icon path");
    Ok(autoreleasepool(|_| {
        let image = load_image(path, size, true)?;
        let side = size as isize;
        // SAFETY: null planes request an AppKit-owned RGBA bitmap with automatic stride.
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), side, side, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0
            )?
        };
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        draw(&context, &image, size);
        // SAFETY: the empty dictionary supplies no untyped image properties.
        let png = unsafe {
            rep.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )?
        };
        (png.length() > 0).then(|| png.to_vec())
    }))
}

pub(super) fn application_icon_bgra(path: &str, size: u32) -> Result<Option<crate::RawIconImage>> {
    icon_bgra(path, size, true)
}

pub(super) fn file_icon_bgra(path: &str, size: u32) -> Result<Option<crate::RawIconImage>> {
    icon_bgra(path, size, false)
}

fn icon_bgra(path: &str, size: u32, prefer_bundle: bool) -> Result<Option<crate::RawIconImage>> {
    anyhow::ensure!(!path.contains('\0'), "invalid icon path");
    Ok(autoreleasepool(|_| {
        let image = load_image(path, size, prefer_bundle)?;
        let side = size as usize;
        let space = CGColorSpace::new_device_rgb()?;
        let format = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
        // SAFETY: request Core Graphics-owned memory with a known stride, so even
        // an autoreleased AppKit context never outlives its backing store.
        let cg = unsafe {
            CGBitmapContextCreate(
                std::ptr::null_mut(),
                side,
                side,
                8,
                side * 4,
                Some(&space),
                format,
            )?
        };
        let data = std::ptr::NonNull::new(CGBitmapContextGetData(Some(&cg)).cast::<u8>())?;
        let len = side * side * 4;
        // SAFETY: the new bitmap is exclusively held here and sized to len bytes.
        unsafe { data.as_ptr().write_bytes(0, len) };
        let context = NSGraphicsContext::graphicsContextWithCGContext_flipped(&cg, false);
        draw(&context, &image, size);
        // SAFETY: the initialized bitmap remains live and no drawing is in progress.
        let bgra = unsafe { std::slice::from_raw_parts(data.as_ptr(), len) }.to_vec();
        Some(crate::RawIconImage {
            width: size,
            height: size,
            bgra,
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn png_and_bgra_icons_are_bounded_and_have_content() {
        let path = "/System/Applications/Calculator.app";
        for size in [0, 513, u32::MAX] {
            assert!(application_icon(path, size).unwrap().is_none());
            assert!(file_icon_bgra(path, size).unwrap().is_none());
        }
        let png = application_icon(path, 32).unwrap().unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        for icon in [
            application_icon_bgra(path, 32),
            file_icon_bgra("/System", 32),
        ] {
            let image = icon.unwrap().unwrap();
            assert_eq!(
                (image.width, image.height, image.bgra.len()),
                (32, 32, 4096)
            );
            let (pixels, remainder) = image.bgra.as_chunks::<4>();
            assert!(remainder.is_empty());
            assert!(pixels.iter().any(|px| px[3] > 0));
            assert!(pixels.iter().all(|px| px[..3].iter().all(|&c| c <= px[3])));
        }
    }
}
