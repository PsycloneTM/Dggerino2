// SPDX-License-Identifier: MIT
//! Connects `chat-images` to the layout and to GPUI.

use std::{collections::HashMap, sync::Arc};

use chat_images::{Bitmap, ImagePtr, ImageSet};
use chat_layout::ImageSource;
use gpui::RenderImage;

/// Lays out [`ImageSet`] emotes with `chat-images`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImageSetSource;

impl ImageSource<ImagePtr, ImageSet> for ImageSetSource {
    fn pick(&self, set: &ImageSet, scale: f32) -> Option<ImagePtr> {
        let image = set.get_image(scale);
        (!image.is_empty()).then(|| image.clone())
    }

    fn size(&self, image: &ImagePtr) -> (f64, f64) {
        image.size()
    }
}

/// A layout image the view can paint.
pub trait PaintImage {
    /// The frame to show now, if it is ready.
    fn current_bitmap(&self) -> Option<Arc<Bitmap>>;
}

impl PaintImage for ImagePtr {
    fn current_bitmap(&self) -> Option<Arc<Bitmap>> {
        self.bitmap_or_load()
    }
}

impl PaintImage for () {
    fn current_bitmap(&self) -> Option<Arc<Bitmap>> {
        None
    }
}

/// GPUI copies of bitmaps, so each is converted and uploaded only once.
///
/// Nothing is evicted yet; that comes with loading from the network.
#[derive(Default)]
pub(crate) struct RenderCache {
    // The `Arc<Bitmap>` is kept so that its address, the key, is not reused.
    images: HashMap<usize, (Arc<Bitmap>, Arc<RenderImage>)>,
}

impl RenderCache {
    pub(crate) fn get(&mut self, bitmap: Arc<Bitmap>) -> Option<Arc<RenderImage>> {
        let key = Arc::as_ptr(&bitmap) as usize;
        if let Some((_, image)) = self.images.get(&key) {
            return Some(image.clone());
        }
        let buffer = image::RgbaImage::from_raw(
            bitmap.width(),
            bitmap.height(),
            straight_bgra(bitmap.data()),
        )?;
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        self.images.insert(key, (bitmap, image.clone()));
        Some(image)
    }
}

/// Premultiplied RGBA (ours) to straight-alpha BGRA (GPUI's).
fn straight_bgra(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    for pixel in out.chunks_exact_mut(4) {
        if let [r, g, b, a] = pixel {
            std::mem::swap(r, b);
            if *a > 0 {
                let alpha = u32::from(*a);
                for channel in [r, g, b] {
                    let value = (u32::from(*channel) * 255 + alpha / 2) / alpha;
                    *channel = value.min(255) as u8;
                }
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
