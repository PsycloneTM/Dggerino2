// SPDX-License-Identifier: MIT
//! Connects `chat-images` to the layout and to GPUI.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use chat_images::{Bitmap, ImagePtr, ImageSet, image::MarginsF};
use chat_layout::ImageSource;
use gpui::{RenderImage, Window};

/// How often unused GPUI copies are looked for, and how long one may stay unused.
const SWEEP_INTERVAL: Duration = Duration::from_secs(5);
const UNUSED_LIFETIME: Duration = Duration::from_secs(30);

/// Lays out [`ImageSet`] emotes with `chat-images`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImageSetSource;

impl ImageSource<ImagePtr, ImageSet> for ImageSetSource {
    fn pick(&self, set: &ImageSet, scale: f32) -> Option<ImagePtr> {
        let image = set.get_image_or_loaded(scale);
        (!image.is_empty()).then(|| image.clone())
    }

    fn size(&self, image: &ImagePtr) -> (f64, f64) {
        // A sprite's canvas can reach beyond the room the emote takes in the line.
        let (width, height) = image.size();
        let margins = image.canvas_margins();
        (
            (width - margins.left - margins.right).max(0.0),
            (height - margins.top - margins.bottom).max(0.0),
        )
    }
}

/// A layout image the view can paint.
pub trait PaintImage {
    /// The frame to show now, if it is ready.
    fn current_bitmap(&self) -> Option<Arc<Bitmap>>;

    /// Whether the picture changes over time.
    fn animated(&self) -> bool {
        false
    }

    /// The layout size, without the margins.
    fn layout_size(&self) -> (f64, f64) {
        (0.0, 0.0)
    }

    /// How far the picture reaches beyond its layout size.
    fn margins(&self) -> MarginsF {
        MarginsF::default()
    }
}

/// The addresses of an emote's images.
pub trait ImageLinks {
    /// The largest image there is, or `None` without one.
    fn largest_url(&self) -> Option<String>;
}

impl ImageLinks for ImageSet {
    fn largest_url(&self) -> Option<String> {
        [self.image3(), self.image2(), self.image1()]
            .into_iter()
            .find(|image| !image.is_empty())
            .map(|image| image.url().as_str().to_owned())
    }
}

impl PaintImage for ImagePtr {
    fn current_bitmap(&self) -> Option<Arc<Bitmap>> {
        self.bitmap_or_load()
    }

    fn animated(&self) -> bool {
        chat_images::Image::animated(self)
    }

    fn layout_size(&self) -> (f64, f64) {
        ImageSetSource.size(self)
    }

    fn margins(&self) -> MarginsF {
        self.canvas_margins()
    }
}

impl PaintImage for () {
    fn current_bitmap(&self) -> Option<Arc<Bitmap>> {
        None
    }
}

/// GPUI copies of bitmaps, so each is converted and uploaded only once.
pub(crate) struct RenderCache {
    // The `Arc<Bitmap>` is kept so that its address, the key, is not reused.
    images: HashMap<usize, Cached>,
    swept: Instant,
    diag_new: u32,
    diag_sizes: HashMap<(u32, u32), u32>,
}

struct Cached {
    _bitmap: Arc<Bitmap>,
    image: Arc<RenderImage>,
    used: Instant,
}

impl Default for RenderCache {
    fn default() -> Self {
        Self {
            images: HashMap::new(),
            swept: Instant::now(),
            diag_new: 0,
            diag_sizes: HashMap::new(),
        }
    }
}

impl RenderCache {
    pub(crate) fn get(&mut self, bitmap: Arc<Bitmap>) -> Option<Arc<RenderImage>> {
        let key = Arc::as_ptr(&bitmap) as usize;
        if let Some(cached) = self.images.get_mut(&key) {
            cached.used = Instant::now();
            return Some(cached.image.clone());
        }
        let buffer = image::RgbaImage::from_raw(
            bitmap.width(),
            bitmap.height(),
            straight_bgra(bitmap.data()),
        )?;
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        self.diag_new += 1;
        *self
            .diag_sizes
            .entry((bitmap.width(), bitmap.height()))
            .or_default() += 1;
        self.images.insert(
            key,
            Cached {
                _bitmap: bitmap,
                image: image.clone(),
                used: Instant::now(),
            },
        );
        Some(image)
    }

    /// Frees the copies that have not been painted for a while, also on the GPU.
    pub(crate) fn sweep(&mut self, window: &mut Window) {
        let now = Instant::now();
        if now.duration_since(self.swept) < SWEEP_INTERVAL {
            return;
        }
        self.swept = now;
        let before = self.images.len();
        self.images.retain(|_, cached| {
            let keep = now.duration_since(cached.used) < UNUSED_LIFETIME;
            if !keep && let Err(error) = window.drop_image(cached.image.clone()) {
                tracing::warn!(%error, "could not free an image");
            }
            keep
        });
        let drop_ms = now.elapsed().as_secs_f64() * 1000.0;
        let mut sizes: Vec<_> = self.diag_sizes.drain().collect();
        sizes.sort_unstable_by_key(|&(_, count)| std::cmp::Reverse(count));
        sizes.truncate(5);
        tracing::info!(
            target: "diag",
            "sweep: view={:p} held={} new={} dropped={} drop_ms={drop_ms:.1} sizes={sizes:?}",
            std::ptr::from_ref(self),
            self.images.len(),
            std::mem::take(&mut self.diag_new),
            before - self.images.len(),
        );
    }
}

/// Premultiplied RGBA (ours) to straight-alpha BGRA (GPUI's).
fn straight_bgra(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    for [r, g, b, a] in out.as_chunks_mut::<4>().0 {
        std::mem::swap(r, b);
        if *a > 0 {
            let alpha = u32::from(*a);
            for channel in [r, g, b] {
                let value = (u32::from(*channel) * 255 + alpha / 2) / alpha;
                *channel = value.min(255) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::straight_bgra;

    #[test]
    fn converts_premultiplied_rgba() {
        assert_eq!(straight_bgra(&[64, 32, 0, 128]), [0, 64, 128, 128]);
        assert_eq!(straight_bgra(&[0, 0, 0, 0]), [0, 0, 0, 0]);
    }
}
