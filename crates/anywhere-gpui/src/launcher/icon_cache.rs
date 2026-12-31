use anywhere_platform::RawIconImage;
use gpui_kit::RenderImage;
use hashlink::LinkedHashMap;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_APPLICATION_ICON_CACHE: usize = 96;
const IDLE_RETAINED_ICON_CACHE: usize = 32;
const VISIBLE_ICON_CACHE_BYTES: usize = 16 * 1024 * 1024;
const HIDDEN_ICON_CACHE_BYTES: usize = 4 * 1024 * 1024;
const MISSING_ICON_RETRY_DELAY: Duration = Duration::from_secs(30);

struct CachedApplicationIcon {
    image: Option<Arc<RenderImage>>,
    bytes: usize,
    retry_after: Option<Instant>,
}

#[derive(Default)]
pub(super) struct ApplicationIconCache {
    entries: LinkedHashMap<String, CachedApplicationIcon>,
    total_bytes: usize,
}

/// Convert native premultiplied BGRA8 into the straight-alpha BGRA8 that GPUI blends.
pub(super) fn raw_icon_to_render_image(mut raw: RawIconImage) -> Option<Arc<RenderImage>> {
    if raw.width == 0 || raw.height == 0 {
        return None;
    }
    for [blue, green, red, alpha] in raw.bgra.as_chunks_mut::<4>().0 {
        let alpha = u16::from(*alpha);
        if alpha == 0 {
            [blue, green, red]
                .into_iter()
                .for_each(|channel| *channel = 0);
        } else if alpha < 255 {
            for channel in [blue, green, red] {
                let straight = (u16::from(*channel) * 255 + alpha / 2) / alpha;
                *channel = u8::try_from(straight).unwrap_or(u8::MAX);
            }
        }
    }
    let buffer = image::RgbaImage::from_raw(raw.width, raw.height, raw.bgra)?;
    let frame = image::Frame::new(buffer);
    Some(Arc::new(RenderImage::new(smallvec::smallvec![frame])))
}

impl ApplicationIconCache {
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn contains(&self, key: &str) -> bool {
        self.contains_at(key, Instant::now())
    }

    fn contains_at(&self, key: &str, now: Instant) -> bool {
        self.entries
            .get(key)
            .is_some_and(|entry| entry.retry_after.is_none_or(|retry| now < retry))
    }

    pub(super) fn get(&mut self, key: &str) -> Option<Arc<RenderImage>> {
        self.entries.to_back(key)?.image.clone()
    }

    pub(super) fn insert(&mut self, key: String, image: Arc<RenderImage>) -> Vec<Arc<RenderImage>> {
        self.store(key, Some(image), None)
    }

    pub(super) fn insert_missing(&mut self, key: String) -> Vec<Arc<RenderImage>> {
        self.insert_missing_at(key, Instant::now())
    }

    fn insert_missing_at(&mut self, key: String, now: Instant) -> Vec<Arc<RenderImage>> {
        self.store(key, None, Some(now + MISSING_ICON_RETRY_DELAY))
    }

    /// Trim the cache when the launcher becomes idle, returning evicted GPU textures
    /// so the caller can explicitly release them via `Window::drop_image`.
    pub(super) fn trim_for_idle(&mut self) -> Vec<Arc<RenderImage>> {
        let mut evicted = Vec::new();
        self.evict_down_to(
            IDLE_RETAINED_ICON_CACHE,
            HIDDEN_ICON_CACHE_BYTES,
            &mut evicted,
        );
        evicted
    }

    fn store(
        &mut self,
        key: String,
        image: Option<Arc<RenderImage>>,
        retry_after: Option<Instant>,
    ) -> Vec<Arc<RenderImage>> {
        let bytes = image
            .as_ref()
            .and_then(|render| render.as_bytes(0))
            .map_or(0, <[u8]>::len);
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        let previous = self.entries.insert(
            key,
            CachedApplicationIcon {
                image,
                bytes,
                retry_after,
            },
        );
        let mut evicted = Vec::new();
        if let Some(old) = previous {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            if let Some(img) = old.image {
                evicted.push(img);
            }
        }
        self.evict_down_to(
            MAX_APPLICATION_ICON_CACHE,
            VISIBLE_ICON_CACHE_BYTES,
            &mut evicted,
        );
        evicted
    }

    fn evict_down_to(
        &mut self,
        max_entries: usize,
        max_bytes: usize,
        evicted: &mut Vec<Arc<RenderImage>>,
    ) {
        while self.entries.len() > max_entries || self.total_bytes > max_bytes {
            let Some((_, entry)) = self.entries.pop_front() else {
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
            evicted.extend(entry.image);
        }
    }

    #[cfg(test)]
    pub(super) fn clear(&mut self) -> Vec<Arc<RenderImage>> {
        self.total_bytes = 0;
        self.entries
            .drain()
            .filter_map(|(_, entry)| entry.image)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_render_image() -> Arc<RenderImage> {
        raw_icon_to_render_image(RawIconImage {
            width: 2,
            height: 2,
            bgra: vec![255; 16],
        })
        .unwrap()
    }

    #[test]
    fn native_icon_bytes_keep_color_channels_in_straight_alpha_bgra_order() {
        let image = raw_icon_to_render_image(RawIconImage {
            width: 3,
            height: 1,
            bgra: vec![32, 64, 128, 128, 17, 34, 51, 255, 0, 0, 0, 0],
        })
        .unwrap();
        assert_eq!(
            image.as_bytes(0).unwrap(),
            &[64, 128, 255, 128, 17, 34, 51, 255, 0, 0, 0, 0]
        );
    }

    #[test]
    fn missing_icons_retry_after_the_delay_and_success_replaces_the_miss() {
        let mut cache = ApplicationIconCache::default();
        let now = Instant::now();
        cache.insert_missing_at("app".into(), now);
        assert!(cache.contains_at("app", now));
        assert!(cache.contains_at("app", now + MISSING_ICON_RETRY_DELAY / 2));
        assert!(!cache.contains_at("app", now + MISSING_ICON_RETRY_DELAY));
        assert!(cache.get("app").is_none());

        let image = synthetic_render_image();
        let evicted = cache.insert("app".into(), image.clone());
        assert!(evicted.is_empty());
        assert!(cache.contains_at("app", now + MISSING_ICON_RETRY_DELAY * 2));
        assert!(Arc::ptr_eq(&cache.get("app").unwrap(), &image));
    }

    #[test]
    fn eviction_and_idle_trim_return_dropped_render_images_for_gpu_release() {
        let mut cache = ApplicationIconCache::default();
        let mut evicted_count = 0;
        for index in 0..=MAX_APPLICATION_ICON_CACHE {
            evicted_count += cache
                .insert(index.to_string(), synthetic_render_image())
                .len();
        }
        assert_eq!(cache.entries.len(), MAX_APPLICATION_ICON_CACHE);
        assert_eq!(evicted_count, 1);

        let trimmed = cache.trim_for_idle();
        assert_eq!(cache.entries.len(), IDLE_RETAINED_ICON_CACHE);
        assert_eq!(
            trimmed.len(),
            MAX_APPLICATION_ICON_CACHE - IDLE_RETAINED_ICON_CACHE
        );
        let cleared = cache.clear();
        assert_eq!(cleared.len(), IDLE_RETAINED_ICON_CACHE);
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn reads_promote_icons_and_replacement_returns_the_old_texture() {
        let mut cache = ApplicationIconCache::default();
        let original = synthetic_render_image();
        let replacement = synthetic_render_image();
        let looked_up = synthetic_render_image();
        cache.insert("first".into(), original.clone());
        cache.insert("second".into(), looked_up.clone());
        for index in 2..MAX_APPLICATION_ICON_CACHE {
            cache.insert(index.to_string(), synthetic_render_image());
        }

        assert!(cache.contains("first"));
        assert!(Arc::ptr_eq(&cache.get("second").unwrap(), &looked_up));
        let evicted = cache.insert("new".into(), synthetic_render_image());
        assert_eq!(evicted.len(), 1);
        assert!(Arc::ptr_eq(&evicted[0], &original));
        assert!(!cache.contains("first"));

        let replaced = cache.insert("second".into(), replacement.clone());
        assert_eq!(replaced.len(), 1);
        assert!(Arc::ptr_eq(&replaced[0], &looked_up));
        cache.trim_for_idle();
        assert!(Arc::ptr_eq(&cache.get("second").unwrap(), &replacement));
    }

    #[test]
    fn missing_icons_share_the_bounded_cache_and_clear_with_it() {
        let mut cache = ApplicationIconCache::default();
        let now = Instant::now();
        for index in 0..=MAX_APPLICATION_ICON_CACHE {
            cache.insert_missing_at(index.to_string(), now);
        }
        assert_eq!(cache.entries.len(), MAX_APPLICATION_ICON_CACHE);
        assert!(!cache.contains_at("0", now));
        let _ = cache.clear();
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn icon_cache_enforces_visible_16mib_and_hidden_4mib_byte_budgets() {
        let mut cache = ApplicationIconCache::default();
        // 512x512 RGBA image = 1 MiB per icon
        let one_mib = raw_icon_to_render_image(RawIconImage {
            width: 512,
            height: 512,
            bgra: vec![255; 512 * 512 * 4],
        })
        .unwrap();
        for index in 0..20 {
            cache.insert(format!("icon-{index}"), one_mib.clone());
        }
        assert!(
            cache.total_bytes <= VISIBLE_ICON_CACHE_BYTES,
            "visible bytes {} exceeded 16 MiB limit",
            cache.total_bytes
        );
        assert_eq!(cache.entries.len(), 16);

        let trimmed = cache.trim_for_idle();
        assert_eq!(trimmed.len(), 12);
        assert!(
            cache.total_bytes <= HIDDEN_ICON_CACHE_BYTES,
            "hidden bytes {} exceeded 4 MiB limit",
            cache.total_bytes
        );
        assert_eq!(cache.entries.len(), 4);
    }
}
