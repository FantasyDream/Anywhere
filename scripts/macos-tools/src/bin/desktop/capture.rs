use super::{vision, Blocked};
use anywhere_macos_tools::screen;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;

pub fn capture_window(pid: libc::pid_t, outer: CGRect) -> Result<CFRetained<CGImage>, Blocked> {
    screen::ocr_window(pid, outer).map_err(|error| Blocked::new(error.to_string()))
}

fn integral(rect: CGRect) -> CGRect {
    let rect = if rect.size.width < 0.0 || rect.size.height < 0.0 {
        CGRect::new(
            CGPoint::new(
                rect.origin.x + rect.size.width.min(0.0),
                rect.origin.y + rect.size.height.min(0.0),
            ),
            CGSize::new(rect.size.width.abs(), rect.size.height.abs()),
        )
    } else {
        rect
    };
    let min_x = rect.origin.x.floor();
    let min_y = rect.origin.y.floor();
    let max_x = (rect.origin.x + rect.size.width).ceil();
    let max_y = (rect.origin.y + rect.size.height).ceil();
    CGRect::new(
        CGPoint::new(min_x, min_y),
        CGSize::new(max_x - min_x, max_y - min_y),
    )
}

fn intersection(left: CGRect, right: CGRect) -> CGRect {
    let left = if left.size.width < 0.0 || left.size.height < 0.0 {
        CGRect::new(
            CGPoint::new(
                left.origin.x + left.size.width.min(0.0),
                left.origin.y + left.size.height.min(0.0),
            ),
            CGSize::new(left.size.width.abs(), left.size.height.abs()),
        )
    } else {
        left
    };
    let right = if right.size.width < 0.0 || right.size.height < 0.0 {
        CGRect::new(
            CGPoint::new(
                right.origin.x + right.size.width.min(0.0),
                right.origin.y + right.size.height.min(0.0),
            ),
            CGSize::new(right.size.width.abs(), right.size.height.abs()),
        )
    } else {
        right
    };
    let min_x = left.origin.x.max(right.origin.x);
    let min_y = left.origin.y.max(right.origin.y);
    let max_x = (left.origin.x + left.size.width).min(right.origin.x + right.size.width);
    let max_y = (left.origin.y + left.size.height).min(right.origin.y + right.size.height);
    if !(max_x > min_x && max_y > min_y) {
        return CGRect::ZERO;
    }
    CGRect::new(
        CGPoint::new(min_x, min_y),
        CGSize::new(max_x - min_x, max_y - min_y),
    )
}

pub fn capture_input(
    outer: CGRect,
    field: CGRect,
    pid: libc::pid_t,
    expected: &str,
) -> Result<bool, Blocked> {
    if !(outer.size.width > 0.0
        && outer.size.height > 0.0
        && field.size.width > 0.0
        && field.size.height > 0.0)
    {
        return Err(Blocked::new(
            "AX did not provide valid window or input bounds",
        ));
    }
    let image = capture_window(pid, outer)?;
    let image_width = CGImage::width(Some(&image)) as f64;
    let image_height = CGImage::height(Some(&image)) as f64;
    let scale_x = image_width / outer.size.width;
    let scale_y = image_height / outer.size.height;
    let region = CGRect::new(
        CGPoint::new(
            (field.origin.x - outer.origin.x) * scale_x,
            (field.origin.y - outer.origin.y) * scale_y,
        ),
        CGSize::new(field.size.width * scale_x, field.size.height * scale_y),
    );
    let image_rect = CGRect::new(CGPoint::ZERO, CGSize::new(image_width, image_height));
    let region = intersection(integral(region), image_rect);
    if region.is_empty() {
        return Err(Blocked::new(
            "The input crop is outside the captured window",
        ));
    }
    let cropped = CGImage::with_image_in_rect(Some(&image), region)
        .ok_or_else(|| Blocked::new("The input crop is outside the captured window"))?;
    vision::recognizes(expected, &cropped)
}

pub fn screen_capture_allowed() -> bool {
    objc2_core_graphics::CGPreflightScreenCaptureAccess()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_nearby_window_frames() {
        let frame = CGRect::new(CGPoint::new(10.0, 20.0), CGSize::new(300.0, 200.0));
        let close = CGRect::new(CGPoint::new(13.0, 17.0), CGSize::new(303.0, 197.0));
        let far = CGRect::new(CGPoint::new(13.1, 20.0), CGSize::new(300.0, 200.0));
        assert!(screen::near(frame, close, 3.));
        assert!(!screen::near(frame, far, 3.));
    }

    #[test]
    fn computes_integral_crop_and_clipped_intersection() {
        let crop = CGRect::new(CGPoint::new(1.2, 2.8), CGSize::new(3.1, 4.4));
        assert_eq!(
            integral(crop),
            CGRect::new(CGPoint::new(1.0, 2.0), CGSize::new(4.0, 6.0))
        );
        let image = CGRect::new(CGPoint::ZERO, CGSize::new(5.0, 6.0));
        assert_eq!(
            intersection(integral(crop), image),
            CGRect::new(CGPoint::new(1.0, 2.0), CGSize::new(4.0, 4.0))
        );
    }
}
