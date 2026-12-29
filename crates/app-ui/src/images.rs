// SPDX-License-Identifier: MIT
//! Connects `chat-images` to the layout and to GPUI.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use chat_images::{Bitmap, ImagePtr, ImageSet, image::MarginsF};
use chat_layout::{ImageSource, ModerationButton};
use gpui::{RenderImage, Window};

/// How often unused GPUI copies are looked for, and how long one may stay unused.
const SWEEP_INTERVAL: Duration = Duration::from_secs(5);
const UNUSED_LIFETIME: Duration = Duration::from_secs(30);

thread_local! {
    /// The buttons before the messages of splits in moderation mode. Every view lays them out,
    /// all on the thread of the windows.
    static MODERATION_BUTTONS: RefCell<Vec<ModerationButton<ImagePtr>>> = const { RefCell::new(Vec::new()) };
}

/// Changes the moderation buttons. Views have to lay out their messages again.
pub(crate) fn set_moderation_buttons(buttons: Vec<ModerationButton<ImagePtr>>) {
    MODERATION_BUTTONS.set(buttons);
}

/// Whether there is any moderation button.
pub(crate) fn has_moderation_buttons() -> bool {
    MODERATION_BUTTONS.with_borrow(|buttons| !buttons.is_empty())
}

/// Lays out [`ImageSet`] emotes with `chat-images`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImageSetSource;

impl ImageSource<ImagePtr, ImageSet> for ImageSetSource {
    fn pick(&self, set: &ImageSet, scale: f32) -> Option<ImagePtr> {
        let image = set.get_image_or_loaded(scale);
        (!image.is_empty()).then(|| image.clone())
    }

    fn exact(&self, set: &ImageSet, scale: f32) -> Option<ImagePtr> {
        let image = set.get_image(scale);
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

    fn moderation_buttons(&self) -> Vec<ModerationButton<ImagePtr>> {
        MODERATION_BUTTONS.with_borrow(Clone::clone)
    }
}

/// A layout image the view can paint.
pub trait PaintImage {
    /// The frame to show now, if it is ready.
    fn current_bitmap(&self) -> Option<Arc<Bitmap>>;

    /// The frame to show now, without loading it or counting as a use of the image.
    fn loaded_bitmap(&self) -> Option<Arc<Bitmap>>;

    /// Whether the picture changes over time.
    fn animated(&self) -> bool {
        false
    }

    /// The layout size, without the margins.
    fn layout_size(&self) -> (f64, f64) {
        (0.0, 0.0)
    }

    /// The layout size in the picture's own pixels.
    fn pixel_size(&self) -> (f64, f64) {
        self.layout_size()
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

    fn loaded_bitmap(&self) -> Option<Arc<Bitmap>> {
        chat_images::Image::loaded_bitmap(self)
    }

    fn animated(&self) -> bool {
        chat_images::Image::animated(self)
    }

    fn layout_size(&self) -> (f64, f64) {
        ImageSetSource.size(self)
    }

    fn pixel_size(&self) -> (f64, f64) {
        let (width, height) = self.layout_size();
        let scale = self.scale();
        if scale > 0.0 {
            (width / scale, height / scale)
        } else {
            (width, height)
        }
    }

    fn margins(&self) -> MarginsF {
        self.canvas_margins()
    }
}

impl PaintImage for () {
    fn current_bitmap(&self) -> Option<Arc<Bitmap>> {
        None
    }

    fn loaded_bitmap(&self) -> Option<Arc<Bitmap>> {
        None
    }
}

/// What moves in the last painted picture of a view, to paint it again only once that has changed.
#[derive(Debug)]
pub(crate) struct Moving<Img> {
    /// The animated images, each with the frame that was painted.
    images: Vec<(Img, Arc<Bitmap>)>,
    /// Something without frames, a rainbow nick, which is different at every tick.
    always: bool,
}

impl<Img> Default for Moving<Img> {
    fn default() -> Self {
        Self {
            images: Vec::new(),
            always: false,
        }
    }
}

impl<Img: Clone + PaintImage> Moving<Img> {
    /// Forgets everything, before the view is painted again.
    pub(crate) fn clear(&mut self) {
        self.images.clear();
        self.always = false;
    }

    /// `image` was painted, showing `frame`. Still images are not kept.
    pub(crate) fn painted(&mut self, image: &Img, frame: &Arc<Bitmap>) {
        if image.animated() {
            self.images.push((image.clone(), frame.clone()));
        }
    }

    /// Something that moves all the time was painted.
    pub(crate) fn painted_text(&mut self) {
        self.always = true;
    }

    /// How many animated images were painted.
    pub(crate) fn images(&self) -> u32 {
        u32::try_from(self.images.len()).unwrap_or(u32::MAX)
    }

    /// Whether painting now would show something else.
    pub(crate) fn outdated(&self) -> bool {
        self.always
            || self.images.iter().any(|(image, painted)| {
                // unused frames can have been freed: that alone is nothing new to show
                image
                    .loaded_bitmap()
                    .is_some_and(|now| !Arc::ptr_eq(&now, painted))
            })
    }
}

/// GPUI copies of bitmaps, so each is converted and uploaded only once.
pub(crate) struct RenderCache {
    // The `Arc<Bitmap>` is kept so that its address, the key, is not reused.
    images: HashMap<usize, Cached>,
    swept: Instant,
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
        self.images.retain(|_, cached| {
            let keep = now.duration_since(cached.used) < UNUSED_LIFETIME;
            if !keep && let Err(error) = window.drop_image(cached.image.clone()) {
                tracing::warn!(%error, "could not free an image");
            }
            keep
        });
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
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    use chat_images::Bitmap;

    use super::{Moving, PaintImage, straight_bgra};

    /// An image that shows the given frame, if any.
    #[derive(Clone)]
    struct Fake {
        frame: Rc<RefCell<Option<Arc<Bitmap>>>>,
        animated: bool,
    }

    impl PaintImage for Fake {
        fn current_bitmap(&self) -> Option<Arc<Bitmap>> {
            self.loaded_bitmap()
        }

        fn loaded_bitmap(&self) -> Option<Arc<Bitmap>> {
            self.frame.borrow().clone()
        }

        fn animated(&self) -> bool {
            self.animated
        }
    }

    #[test]
    fn a_view_is_painted_again_only_when_a_frame_has_changed() {
        let frame = || Arc::new(Bitmap::new(1, 1, vec![0; 4]).unwrap());
        let first = frame();
        let image = |animated| Fake {
            frame: Rc::new(RefCell::new(Some(first.clone()))),
            animated,
        };
        let (moving, still) = (image(true), image(false));
        let mut painted = Moving::default();
        assert!(!painted.outdated());
        painted.painted(&moving, &first);
        painted.painted(&still, &first);
        assert_eq!(painted.images(), 1);
        assert!(!painted.outdated(), "the same frame is still showing");

        moving.frame.replace(None);
        assert!(!painted.outdated(), "its frames were freed");
        moving.frame.replace(Some(frame()));
        assert!(painted.outdated());

        painted.clear();
        assert!(!painted.outdated());
        painted.painted_text();
        assert!(painted.outdated(), "a rainbow nick never rests");
    }

    #[test]
    fn converts_premultiplied_rgba() {
        assert_eq!(straight_bgra(&[64, 32, 0, 128]), [0, 64, 128, 128]);
        assert_eq!(straight_bgra(&[0, 0, 0, 0]), [0, 0, 0, 0]);
    }
}
