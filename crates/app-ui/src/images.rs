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
use chat_model::message::MessagePlatform;
use gpui::{Bounds, Pixels, RenderImage, Window};

/// How often unused GPUI copies are looked for, and how long one may stay unused.
const SWEEP_INTERVAL: Duration = Duration::from_secs(5);
const UNUSED_LIFETIME: Duration = Duration::from_secs(30);

/// The 1x and 2x pictures of a service's badge, both drawn from the same SVG so they stay
/// sharp (`svgBadge`).
fn svg_badge(svg: &[u8]) -> Option<ImageSet> {
    use resvg::{tiny_skia, usvg};

    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let drawn = |side: u32, scale: f64| {
        let mut pixels = tiny_skia::Pixmap::new(side, side)?;
        let size = tree.size();
        let fit = tiny_skia::Transform::from_scale(
            side as f32 / size.width(),
            side as f32 / size.height(),
        );
        resvg::render(&tree, fit, &mut pixels.as_mut());
        let bitmap = Bitmap::new(side, side, pixels.take())?;
        Some(chat_images::Image::from_bitmap(Arc::new(bitmap), scale))
    };
    let (one, two) = (drawn(18, 1.0)?, drawn(36, 0.5)?);
    Some(ImageSet::new(one, two, chat_images::Image::empty()))
}

thread_local! {
    /// Those of Twitch, Kick and destiny.gg.
    static PLATFORM_BADGES: [Option<ImageSet>; 3] = [
        include_bytes!("../../../resources/badges/platform-twitch.svg").as_slice(),
        include_bytes!("../../../resources/badges/platform-kick.svg").as_slice(),
        include_bytes!("../../../resources/badges/platform-dgg.svg").as_slice(),
    ]
    .map(svg_badge);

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

    fn platform_badge(&self, platform: MessagePlatform) -> Option<ImageSet> {
        PLATFORM_BADGES.with(|badges| {
            let [twitch, kick, dgg] = badges;
            Some(match platform {
                MessagePlatform::AnyOrTwitch => twitch,
                MessagePlatform::Kick => kick,
                MessagePlatform::Dgg => dgg,
            })
            .cloned()
            .flatten()
        })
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

/// A place in the chat, the picture that is there and the one to show instead.
type Changed = (Option<Bounds<Pixels>>, Arc<Bitmap>, Arc<Bitmap>);

/// What moves in the last painted picture of a view, to paint it again only once that has changed.
#[derive(Debug)]
pub(crate) struct Moving<Img> {
    /// The animated images, each with the frame that was painted.
    images: Vec<(Img, Arc<Bitmap>, Option<Bounds<Pixels>>)>,
    /// Something without frames, a rainbow nick, which is different at every tick.
    always: bool,
    /// Something that only a new paint can bring up to date, as a 7TV name with a moving picture.
    repaint: bool,
}

impl<Img> Default for Moving<Img> {
    fn default() -> Self {
        Self {
            images: Vec::new(),
            always: false,
            repaint: false,
        }
    }
}

impl<Img: Clone + PaintImage> Moving<Img> {
    /// Forgets everything, before the view is painted again.
    pub(crate) fn clear(&mut self) {
        self.images.clear();
        self.always = false;
        self.repaint = false;
    }

    /// `image` was painted into `area`, if that is known yet, showing `frame`. Still images are not
    /// kept.
    pub(crate) fn painted(
        &mut self,
        image: &Img,
        frame: &Arc<Bitmap>,
        area: Option<Bounds<Pixels>>,
    ) {
        if image.animated() {
            self.images.push((image.clone(), frame.clone(), area));
        }
    }

    /// A rainbow nick was painted, whose glyphs can get their new colours on screen.
    pub(crate) fn painted_text(&mut self) {
        self.always = true;
    }

    /// Something was painted that has to be painted anew to change, or that still loads.
    pub(crate) fn painted_unfinished(&mut self) {
        self.repaint = true;
    }

    /// Whether the picture on screen can't be brought up to date without a paint.
    pub(crate) fn needs_repaint(&self) -> bool {
        self.repaint
    }

    /// How many animated images were painted.
    pub(crate) fn images(&self) -> u32 {
        u32::try_from(self.images.len()).unwrap_or(u32::MAX)
    }

    /// The animated images whose picture has changed: where they are, what is on screen there and what
    /// replaces it. Copies of an emote can share pictures without being in step, so each is listed.
    /// Notes the new pictures as painted, so the caller has to show them.
    pub(crate) fn take_changed(&mut self) -> Vec<Changed> {
        let mut changed = Vec::new();
        for (image, painted, area) in &mut self.images {
            let Some(now) = image.loaded_bitmap() else {
                continue;
            };
            if Arc::ptr_eq(&now, painted) {
                continue;
            }
            let shown = std::mem::replace(painted, now.clone());
            changed.push((*area, shown, now));
        }
        changed
    }

    /// Whether a rainbow nick was painted.
    pub(crate) fn rainbow(&self) -> bool {
        self.always
    }

    /// Whether painting now would show something else.
    pub(crate) fn outdated(&self) -> bool {
        self.always
            || self.repaint
            || self.images.iter().any(|(image, painted, _)| {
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

    /// The copy of `bitmap`, if it was painted.
    pub(crate) fn painted(&self, bitmap: &Arc<Bitmap>) -> Option<Arc<RenderImage>> {
        let cached = self.images.get(&(Arc::as_ptr(bitmap) as usize))?;
        Some(cached.image.clone())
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
    use gpui::{
        AnyView, App, Bounds, Context, Entity, IntoElement, Render, RenderImage, StyleRefinement,
        TestAppContext, VisualTestContext, Window, canvas, div, point, prelude::*, px,
    };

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
        painted.painted(&moving, &first, None);
        painted.painted(&still, &first, None);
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
        assert!(!painted.needs_repaint(), "it only gets new colours");

        painted.clear();
        painted.painted_unfinished();
        assert!(painted.outdated() && painted.needs_repaint());
        assert!(!painted.rainbow());
        painted.clear();
        assert!(!painted.outdated() && !painted.needs_repaint());
    }

    #[test]
    fn changed_frames_are_taken_once() {
        let frame = || Arc::new(Bitmap::new(1, 1, vec![0; 4]).unwrap());
        let (first, second) = (frame(), frame());
        let image = Fake {
            frame: Rc::new(RefCell::new(Some(first.clone()))),
            animated: true,
        };
        let mut painted = Moving::default();
        // twice in the chat, and a copy that started later
        let later = Fake {
            frame: Rc::new(RefCell::new(Some(first.clone()))),
            animated: true,
        };
        let area = |y| {
            Some(Bounds::new(
                point(px(0.0), px(y)),
                gpui::size(px(28.0), px(28.0)),
            ))
        };
        painted.painted(&image, &first, area(0.0));
        painted.painted(&image, &first, area(30.0));
        painted.painted(&later, &first, area(60.0));
        assert!(painted.take_changed().is_empty());

        image.frame.replace(Some(second.clone()));
        let changed = painted.take_changed();
        assert_eq!(
            changed.iter().map(|(area, ..)| *area).collect::<Vec<_>>(),
            [area(0.0), area(30.0)]
        );
        for (_, shown, next) in &changed {
            assert!(Arc::ptr_eq(shown, &first) && Arc::ptr_eq(next, &second));
        }
        assert!(!painted.outdated());
        assert!(painted.take_changed().is_empty());
    }

    /// Paints one image, as a chat paints an emote.
    struct Drawn(Arc<RenderImage>);

    impl Render for Drawn {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let image = self.0.clone();
            let paint = move |bounds, (), window: &mut Window, _: &mut App| {
                window
                    .paint_image(bounds, bounds, Default::default(), image, 0, false)
                    .unwrap();
            };
            canvas(|_, _, _| (), paint).size(px(28.0))
        }
    }

    struct Holder(Entity<Drawn>);

    impl Render for Holder {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let kept = StyleRefinement::default().size(px(28.0));
            div()
                .size_full()
                .child(AnyView::from(self.0.clone()).cached(kept))
        }
    }

    #[gpui::test]
    fn a_swapped_picture_stays_when_the_frame_is_replayed(cx: &mut TestAppContext) {
        let [first, second, other] = [1, 2, 3].map(|shade| {
            let buffer = image::RgbaImage::from_pixel(4, 4, image::Rgba([shade; 4]));
            Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
        });
        let shown = first.clone();
        let (holder, cx) = cx.add_window_view(move |_, cx| Holder(cx.new(|_| Drawn(shown))));
        cx.run_until_parked();
        let tile = |cx: &mut VisualTestContext| {
            cx.update(|window, _| {
                let sprites = &window.rendered_scene().polychrome_sprites;
                assert_eq!(sprites.len(), 1);
                sprites[0].tile
            })
        };
        let swap = |cx: &mut VisualTestContext, from: &Arc<RenderImage>, to: &Arc<_>| {
            let swaps = [(None, from.clone(), Arc::clone(to))];
            cx.update(|window, _| window.touch_up(&swaps, None).unwrap())
        };
        let before = tile(cx);
        assert!(!swap(cx, &other, &second), "that one is not on screen");
        assert_eq!(tile(cx), before);
        assert!(swap(cx, &first, &second));
        let after = tile(cx);
        assert_ne!(after, before);

        // the picture's view is kept, so its part of the frame is replayed
        holder.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(tile(cx), after);
        assert!(swap(cx, &second, &first));
        assert_eq!(tile(cx), before);
    }

    /// Paints one picture twice, as two messages with the same emote do.
    struct Twice(Arc<RenderImage>);

    impl Render for Twice {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().flex_col().children((0..2).map(|_| {
                let image = self.0.clone();
                let paint = move |bounds, (), window: &mut Window, _: &mut App| {
                    window
                        .paint_image(bounds, bounds, Default::default(), image, 0, false)
                        .unwrap();
                };
                canvas(|_, _, _| (), paint).size(px(28.0))
            }))
        }
    }

    #[gpui::test]
    fn copies_of_a_picture_change_on_their_own(cx: &mut TestAppContext) {
        let [first, second] = [1, 2].map(|shade| {
            let buffer = image::RgbaImage::from_pixel(4, 4, image::Rgba([shade; 4]));
            Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
        });
        let shown = first.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Twice(shown));
        cx.run_until_parked();
        let tiles = |cx: &mut VisualTestContext| {
            cx.update(|window, _| {
                let sprites = &window.rendered_scene().polychrome_sprites;
                sprites.iter().map(|sprite| sprite.tile).collect::<Vec<_>>()
            })
        };
        let area = |y| Bounds::new(point(px(0.0), px(y)), gpui::size(px(28.0), px(28.0)));
        let before = tiles(cx);
        assert_eq!(before.len(), 2);
        assert_eq!(before[0], before[1]);

        let swap = |cx: &mut VisualTestContext, y, from: &Arc<_>, to: &Arc<_>| {
            let swaps = [(Some(area(y)), Arc::clone(from), Arc::clone(to))];
            cx.update(|window, _| window.touch_up(&swaps, None).unwrap())
        };
        assert!(swap(cx, 28.0, &first, &second));
        let after = tiles(cx);
        assert_eq!(after[0], before[0], "the other copy stays");
        assert_ne!(after[1], before[1]);
        // the first is still known to be on screen
        assert!(swap(cx, 0.0, &first, &second));
        assert_eq!(tiles(cx), [after[1]; 2]);
    }

    #[test]
    fn converts_premultiplied_rgba() {
        assert_eq!(straight_bgra(&[64, 32, 0, 128]), [0, 64, 128, 128]);
        assert_eq!(straight_bgra(&[0, 0, 0, 0]), [0, 0, 0, 0]);
    }
}
