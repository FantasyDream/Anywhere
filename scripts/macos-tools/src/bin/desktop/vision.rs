use std::ptr;

use objc2::AnyThread;
use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColor, CGColorSpace, CGContext, CGImage,
};
use objc2_core_text::{kCTFontAttributeName, kCTForegroundColorAttributeName, CTFont, CTLine};
use objc2_foundation::{NSArray, NSDictionary, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

use super::Blocked;

fn request_text(image: &CGImage, languages: &[&str]) -> Result<Vec<(String, f32)>, Blocked> {
    let request = VNRecognizeTextRequest::new();
    let languages = languages
        .iter()
        .map(|language| NSString::from_str(language))
        .collect::<Vec<_>>();
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&languages));
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(false);
    // SAFETY: the empty options dictionary contains no untyped entries.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            image,
            &NSDictionary::new(),
        )
    };
    let requests = NSArray::<VNRequest>::from_slice(&[&request]);
    handler
        .performRequests_error(&requests)
        .map_err(|error| Blocked::new(error.localizedDescription().to_string()))?;
    let Some(results) = request.results() else {
        return Ok(Vec::new());
    };
    Ok(results
        .iter()
        .filter_map(|observation| {
            let candidate = observation.topCandidates(1).firstObject()?;
            Some((candidate.string().to_string(), candidate.confidence()))
        })
        .collect())
}

pub fn normalized(text: &str) -> String {
    NSString::from_str(text)
        .precomposedStringWithCanonicalMapping()
        .to_string()
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect()
}

pub fn fold_ocr(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect()
}

pub fn recognizes(expected: &str, image: &CGImage) -> Result<bool, Blocked> {
    let expected = normalized(expected);
    let results = request_text(image, &["en-US"])?;
    Ok(results
        .iter()
        .any(|(candidate, confidence)| *confidence >= 0.5 && normalized(candidate) == expected))
}

pub fn recognize_text(image: &CGImage) -> Result<String, Blocked> {
    let results = request_text(image, &["zh-Hans", "en-US"])?;
    Ok(results
        .into_iter()
        .map(|(text, _)| text)
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn calibration_image() -> Option<CFRetained<CGImage>> {
    let color_space = CGColorSpace::new_device_rgb()?;
    // SAFETY: the null data pointer lets CoreGraphics allocate the pixel buffer, and all
    // geometry/format values describe a valid 8-bit RGB bitmap without skipped alpha.
    let context =
        unsafe { CGBitmapContextCreate(ptr::null_mut(), 360, 88, 8, 0, Some(&color_space), 5) }?;
    CGContext::set_gray_fill_color(Some(&context), 1.0, 1.0);
    CGContext::fill_rect(
        Some(&context),
        CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(360.0, 88.0)),
    );
    let font_name = CFString::from_str("Helvetica");
    // SAFETY: the font name is valid and a null matrix requests the default font matrix.
    let font = unsafe { CTFont::with_name(&font_name, 30.0, ptr::null()) };
    let black = CGColor::new_generic_gray(0.0, 1.0);
    let keys: [&CFString; 2] = unsafe { [kCTFontAttributeName, kCTForegroundColorAttributeName] };
    let font_value: &CFType = font.as_ref();
    let color_value: &CFType = black.as_ref();
    let values: [&CFType; 2] = [font_value, color_value];
    let attributes = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    let text = CFString::from_str("qaocr");
    // SAFETY: the attributed string copies valid string and attribute dictionary arguments.
    let attributed =
        unsafe { CFAttributedString::new(None, Some(&text), Some(attributes.as_ref())) }?;
    // SAFETY: attributed is a live CFAttributedString reference.
    let line = unsafe { CTLine::with_attributed_string(&attributed) };
    CGContext::set_text_position(Some(&context), 24.0, 32.0);
    // SAFETY: line and context are both live Core Text/Core Graphics objects.
    unsafe { line.draw(&context) };
    CGBitmapContextCreateImage(Some(&context))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_folds_recognized_text() {
        assert_eq!(normalized(" e\u{301}\tqa OCR\n"), "éqaOCR");
        assert_eq!(fold_ocr(" QA OCR\n中文 "), "qaocr中文");
    }
}
