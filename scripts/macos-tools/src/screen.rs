use anyhow::{bail, ensure, Context, Result};
use block2::RcBlock;
use objc2::{rc::autoreleasepool, AnyThread};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGImage, CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow,
};
use serde_json::{json, Value};
use std::{sync::mpsc, time::Duration};

pub enum Target {
    Bounds(i32, CGRect, f64),
    Id(u32),
    Region(CGRect),
}

fn content<F>(work: F) -> Result<Value>
where
    F: Fn(&SCShareableContent) -> Result<Value> + Send + Sync + 'static,
{
    let (tx, rx) = mpsc::channel();
    let done = RcBlock::new(move |raw: *mut SCShareableContent, err: *mut NSError| {
        // SAFETY: ScreenCaptureKit lends these pointers for the duration of the callback.
        let result = autoreleasepool(|_| unsafe {
            if let Some(error) = err.as_ref() {
                bail!("{}", error.localizedDescription());
            }
            work(raw.as_ref().context("no screen content")?)
        });
        let _ = tx.send(result);
    });
    // SAFETY: the copied completion owns its sender and all inputs.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false,true,&done)
    };
    rx.recv_timeout(Duration::from_secs(20))?
}

pub fn list() -> Result<Value> {
    content(|content| {
        // SAFETY: only reading immutable ScreenCaptureKit snapshots inside their callback.
        let windows: Vec<_> = unsafe { content.windows() }
            .iter()
            .map(|w| unsafe {
                let f = w.frame();
                let app = w.owningApplication();
                json!({"window_id":w.windowID(),"owner_pid":app.as_ref().map_or(0,|a|a.processID()),
                "owner":app.map(|a|a.applicationName().to_string()).unwrap_or_default(),
                "title":w.title().map(|s|s.to_string()).unwrap_or_default(),"layer":w.windowLayer(),
                "x":f.origin.x,"y":f.origin.y,"width":f.size.width,"height":f.size.height})
            })
            .collect();
        Ok(json!({"windows":windows}))
    })
}

pub fn near(a: CGRect, b: CGRect, tolerance: f64) -> bool {
    [
        (a.origin.x - b.origin.x),
        (a.origin.y - b.origin.y),
        (a.size.width - b.size.width),
        (a.size.height - b.size.height),
    ]
    .iter()
    .all(|x| x.abs() <= tolerance)
}
fn overlap(a: CGRect, b: CGRect) -> f64 {
    let axis = |a: f64, b: f64, x: f64, y: f64| ((a + x).min(b + y) - a.max(b)).max(0.);
    axis(a.origin.x, b.origin.x, a.size.width, b.size.width)
        * axis(a.origin.y, b.origin.y, a.size.height, b.size.height)
}
fn frame_filter(
    content: &SCShareableContent,
    target: &Target,
) -> Result<(objc2::rc::Retained<SCContentFilter>, CGRect)> {
    // SAFETY: filters reference only displays/windows from this live content snapshot.
    unsafe {
        if let Target::Region(r) = target {
            let display = content
                .displays()
                .iter()
                .max_by(|a, b| overlap(a.frame(), *r).total_cmp(&overlap(b.frame(), *r)))
                .context("no display available")?;
            Ok((
                SCContentFilter::initWithDisplay_excludingWindows(
                    SCContentFilter::alloc(),
                    &display,
                    &NSArray::new(),
                ),
                display.frame(),
            ))
        } else {
            let matches: Vec<_> = content
                .windows()
                .iter()
                .filter(|w| match target {
                    Target::Id(id) => w.windowID() == *id,
                    Target::Bounds(pid, r, tolerance) => {
                        w.owningApplication().is_some_and(|a| a.processID() == *pid)
                            && near(w.frame(), *r, *tolerance)
                    }
                    _ => false,
                })
                .collect();
            if matches.len() != 1 && matches!(target, Target::Bounds(_, _, _)) {
                bail!("No unique onscreen capture window matched the target PID and AX bounds");
            }
            ensure!(
                matches.len() == 1,
                "expected one window, got {}",
                matches.len()
            );
            let w: &SCWindow = &matches[0];
            Ok((
                SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), w),
                w.frame(),
            ))
        }
    }
}

fn encode(image: &CGImage, region: Option<CGRect>, frame: CGRect) -> Result<(Value, Vec<u8>)> {
    let crop = if let Some(r) = region {
        let w = CGImage::width(Some(image)) as f64;
        let h = CGImage::height(Some(image)) as f64;
        let x = w / frame.size.width.max(1.);
        let y = h / frame.size.height.max(1.);
        let left = (r.origin.x - frame.origin.x) * x;
        let top = (r.origin.y - frame.origin.y) * y;
        let origin = CGPoint::new(left.floor().max(0.), top.floor().max(0.));
        let size = CGSize::new(
            (left + r.size.width * x).ceil().min(w) - origin.x,
            (top + r.size.height * y).ceil().min(h) - origin.y,
        );
        ensure!(
            size.width > 0. && size.height > 0.,
            "screen crop outside display"
        );
        Some(
            CGImage::with_image_in_rect(Some(image), CGRect::new(origin, size))
                .context("crop failed")?,
        )
    } else {
        None
    };
    let image = crop.as_deref().unwrap_or(image);
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), image);
    // SAFETY: empty options, AppKit owns the source pixels.
    let bytes = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .context("PNG encode failed")?;
    Ok((
        json!({"ok":true,"width":CGImage::width(Some(image)),"height":CGImage::height(Some(image))}),
        bytes.to_vec(),
    ))
}

fn image(target: Target, scale: f64) -> Result<(CFRetained<CGImage>, Option<CGRect>, CGRect)> {
    let (tx, rx) = mpsc::channel();
    content(move |content| {
        let (filter, frame) = frame_filter(content, &target)?;
        let region = match target {
            Target::Region(r) => Some(r),
            _ => None,
        };
        let send = tx.clone();
        let done = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
            // SAFETY: retain the immutable image before returning from the completion.
            let result = autoreleasepool(|_| unsafe {
                if let Some(err) = error.as_ref() {
                    bail!("{}", err.localizedDescription())
                }
                let image = std::ptr::NonNull::new(image).context("empty screenshot")?;
                Ok((CFRetained::retain(image), region, frame))
            });
            let _ = send.send(result);
        });
        // SAFETY: new configuration with integral pixel dimensions from the selected display/window.
        unsafe {
            let config = SCStreamConfiguration::new();
            config.setWidth((frame.size.width * scale).round().max(1.) as usize);
            config.setHeight((frame.size.height * scale).round().max(1.) as usize);
            config.setShowsCursor(false);
            config.setIgnoreShadowsSingleWindow(region.is_none());
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &config,
                Some(&done),
            );
        }
        Ok(Value::Null)
    })?;
    rx.recv_timeout(Duration::from_secs(20))?
}

pub fn ocr_window(pid: i32, bounds: CGRect) -> Result<CFRetained<CGImage>> {
    ensure!(
        bounds.size.width > 0. && bounds.size.height > 0.,
        "AX did not provide valid window bounds"
    );
    image(Target::Bounds(pid, bounds, 3.), 2.).map(|(image, _, _)| image)
}

pub fn capture(target: Target, scale: f64, path: &str) -> Result<Value> {
    let (image, region, frame) = image(target, scale)?;
    let (result, bytes) = encode(&image, region, frame)?;
    std::fs::write(path, bytes)?;
    Ok(result)
}

pub fn cg_windows() -> Value {
    let Some(array) = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    ) else {
        return json!({"windows":[]});
    };
    type Info = NSDictionary<NSString, objc2::runtime::AnyObject>;
    // SAFETY: CGWindowListCopyWindowInfo returns a toll-free bridged array of window dictionaries.
    let windows = unsafe { &*std::ptr::from_ref(&*array).cast::<NSArray<Info>>() };
    let items:Vec<_>=windows.iter().map(|info|{
        let get=|key:&str|info.objectForKey(&NSString::from_str(key));
        let int=|key| get(key).and_then(|n|n.downcast::<NSNumber>().ok()).map_or(0,|n|n.intValue());
        let text=|key| get(key).and_then(|s|s.downcast::<NSString>().ok()).map(|s|s.to_string()).unwrap_or_default();
        let bounds=get("kCGWindowBounds").and_then(|v|v.downcast::<NSDictionary>().ok());
        let coord=|key:&str|bounds.as_ref().and_then(|d|d.objectForKey(&NSString::from_str(key))).and_then(|v|v.downcast::<NSNumber>().ok()).map_or(0.,|v|v.doubleValue());
        json!({"window_id":int("kCGWindowNumber"),"owner_pid":int("kCGWindowOwnerPID"),"owner":text("kCGWindowOwnerName"),"title":text("kCGWindowName"),"layer":int("kCGWindowLayer"),"x":coord("X"),"y":coord("Y"),"width":coord("Width"),"height":coord("Height")})
    }).collect();
    json!({"windows":items})
}
