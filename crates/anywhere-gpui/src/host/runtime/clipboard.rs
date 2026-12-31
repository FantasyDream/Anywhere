use super::*;

pub(crate) enum ClipboardDetail {
    Text(String),
    Image {
        thumbnail: image::RgbaImage,
        width: u32,
        height: u32,
    },
}

const MAX_IMAGE_DIMENSION: u32 = 16384;
const PREVIEW_WIDTH: u32 = 960;
const PREVIEW_HEIGHT: u32 = 720;

// Decode one output row at a time. A 6000 × 4000 RGBA screenshot otherwise
// needs a 96 MB source buffer just to produce a 960 × 640 preview.
// Only unsupported formats may fall back. Retrying a corrupt stream through
// the full decoder could allocate the entire image before discovering EOF.
fn png_thumbnail(bytes: &[u8]) -> anyhow::Result<Option<image::RgbaImage>> {
    use anyhow::Context as _;

    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    if info.interlaced || info.animation_control.is_some() || info.exif_metadata.is_some() {
        return Ok(None);
    }
    let channels = match reader.output_color_type() {
        (png::ColorType::Rgb, png::BitDepth::Eight) => 3,
        (png::ColorType::Rgba, png::BitDepth::Eight) => 4,
        _ => return Ok(None),
    };
    let scale = (f64::from(PREVIEW_WIDTH) / f64::from(width))
        .min(f64::from(PREVIEW_HEIGHT) / f64::from(height));
    let columns = (f64::from(width) * scale).round().max(1.0) as u32;
    let rows = (f64::from(height) * scale).round().max(1.0) as u32;
    let mut output = image::RgbaImage::new(columns, rows);
    let mut strip = Vec::with_capacity((width * height.div_ceil(rows) * channels) as usize);
    let mut start = 0;
    for y in 0..rows {
        let end = ((y + 1) * height).div_ceil(rows);
        strip.clear();
        for _ in start..end {
            strip.extend_from_slice(reader.next_row()?.context("missing PNG row")?.data());
        }
        let source = if channels == 4 {
            image::DynamicImage::ImageRgba8(
                image::RgbaImage::from_raw(width, end - start, strip)
                    .context("invalid PNG strip")?,
            )
        } else {
            image::DynamicImage::ImageRgb8(
                image::RgbImage::from_raw(width, end - start, strip)
                    .context("invalid PNG strip")?,
            )
        };
        let row = source.thumbnail_exact(columns, 1).into_rgba8();
        image::GenericImage::copy_from(&mut output, &row, 0, y)?;
        strip = source.into_bytes();
        start = end;
    }
    reader.finish()?;
    Ok(Some(output))
}

fn image_detail(bytes: &[u8]) -> Option<ClipboardDetail> {
    use image::{ImageDecoder as _, ImageFormat, ImageReader, Limits};

    let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format()?,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Tiff
            | ImageFormat::WebP
            | ImageFormat::Bmp
            | ImageFormat::Gif
    ) {
        return None;
    }
    const MAX_DECODE_BYTES: u64 = 96 * 1024 * 1024;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let is_png = reader.format() == Some(ImageFormat::Png);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MAX_DECODE_BYTES {
        return None;
    }
    let (width, height) = decoder.dimensions();
    let streamed = if is_png && (width > PREVIEW_WIDTH || height > PREVIEW_HEIGHT) {
        png_thumbnail(bytes).ok()?
    } else {
        None
    };
    let (mut thumbnail, width, height) = if let Some(thumbnail) = streamed {
        (thumbnail, width, height)
    } else {
        let orientation = decoder.orientation().ok();
        let mut decoded = image::DynamicImage::from_decoder(decoder).ok()?;
        if let Some(orientation) = orientation {
            decoded.apply_orientation(orientation);
        }
        let (width, height) = (decoded.width(), decoded.height());
        let thumbnail = if width > PREVIEW_WIDTH || height > PREVIEW_HEIGHT {
            decoded
                .thumbnail(PREVIEW_WIDTH, PREVIEW_HEIGHT)
                .into_rgba8()
        } else {
            decoded.into_rgba8()
        };
        (thumbnail, width, height)
    };
    // Convert to straight-alpha BGRA on the worker before publishing to GPUI.
    for pixel in thumbnail.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(ClipboardDetail::Image {
        thumbnail,
        width,
        height,
    })
}

impl LiveLauncher {
    pub fn clipboard_snapshot(&self, query: String) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            tracing::debug!(query_length = query.len(), "clipboard_snapshot_started");
            let snapshot = clipboard_snapshot_from(&application, Some(&query))?;
            tracing::debug!(
                item_count = snapshot.items.len(),
                "clipboard_snapshot_completed"
            );
            Ok(snapshot)
        })
    }

    pub(crate) fn clipboard_inspector(&self, id: i64) -> HostRequest<Option<ClipboardDetail>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            let detail = application
                .clipboard()
                .inspect_payload(id, |item, payload| {
                    if item.kind == "image" {
                        return Ok(payload
                            .formats
                            .iter()
                            .filter(|format| {
                                anywhere_core::features::clipboard::image_format(&format.name)
                            })
                            .find_map(|format| image_detail(&format.data)));
                    }
                    Ok(payload
                        .plain_text()
                        .map(|text| ClipboardDetail::Text(text.to_owned())))
                })?;
            Ok(detail.flatten())
        })
    }

    pub fn open_clipboard_in_json_workspace(
        &self,
        id: i64,
        session_id: Option<anywhere_protocol::SessionId>,
    ) -> HostRequest<Option<anywhere_protocol::ActionResult>> {
        let runtime = self.application.clone();
        self.blocking_request(move || {
            runtime.application().open_clipboard_in_native_workspace(
                &runtime.clipboard(),
                id,
                "native:dev.anywhere.json-workspace:open",
                session_id,
            )
        })
    }

    pub fn copy_clipboard(&self, id: i64, query: String) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application
                .clipboard()
                .copy(id, application.application().platform())?;
            clipboard_snapshot_from(&application, Some(&query))
        })
    }

    pub fn delete_clipboard(&self, id: i64, query: String) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application.clipboard().delete(id)?;
            clipboard_snapshot_from(&application, Some(&query))
        })
    }

    pub fn clipboard_settings_snapshot(&self) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || clipboard_snapshot_from(&application, None))
    }

    pub fn clear_clipboard(&self) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application
                .clipboard()
                .clear_with_platform(application.application().platform())?;
            clipboard_snapshot_from(&application, None)
        })
    }

    pub fn set_clipboard_pause(&self, minutes: u32) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application
                .clipboard()
                .pause(minutes, application.application().platform())?;
            clipboard_snapshot_from(&application, None)
        })
    }

    pub fn set_clipboard_retention(&self, days: u32) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application.clipboard().set_retention_days(days)?;
            clipboard_snapshot_from(&application, None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([5, 10, 90, 128]));
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn clipboard_thumbnail_bounds_pixels_and_preserves_source_dimensions() {
        let Some(ClipboardDetail::Image {
            thumbnail,
            width,
            height,
        }) = image_detail(&png(1920, 1080))
        else {
            panic!("expected thumbnail")
        };
        assert_eq!((width, height), (1920, 1080));
        assert_eq!(thumbnail.dimensions(), (960, 540));
        assert_eq!(thumbnail.get_pixel(0, 0).0, [90, 10, 5, 128]);
    }

    #[test]
    fn streamed_png_matches_box_filter_and_handles_partial_rows() {
        let source = image::RgbImage::from_fn(1920, 1080, |x, y| {
            image::Rgb([x as u8, y as u8, (x + y) as u8])
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        source
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let expected = image::DynamicImage::ImageRgb8(source)
            .thumbnail(960, 720)
            .into_rgba8();
        assert_eq!(png_thumbnail(bytes.get_ref()).unwrap().unwrap(), expected);
        let portrait = png_thumbnail(&png(1, 1501)).unwrap().unwrap();
        assert_eq!(portrait.dimensions(), (1, 720));
        assert_eq!(portrait.get_pixel(0, 719).0, [5, 10, 90, 128]);
        assert!(png_thumbnail(&bytes.get_ref()[..100]).is_err());
        assert!(image_detail(&bytes.get_ref()[..100]).is_none());
    }

    #[test]
    fn clipboard_thumbnail_rejects_invalid_or_oversized_images() {
        assert!(image_detail(b"bad image").is_none());
        assert!(image_detail(&png(16385, 1)).is_none());
    }
}
