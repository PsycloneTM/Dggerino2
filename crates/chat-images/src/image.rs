// SPDX-License-Identifier: MIT
//! A lazily loaded, shared image (C++ `messages/Image`).
//!
//! An [`Image`] is created from a URL and does nothing until [`Image::load`] (or
//! [`Image::bitmap_or_load`], which painting calls). It then fetches and decodes in the
//! background through the installed [`crate::ImageRuntime`] and stores the frames. Frames that
//! were not used for ten minutes are freed by [`free_old_images`] and fetched again on next use.
//! Images with the same URL are shared.
//!
//! Sprite sheets ([`Image::from_sprite_sheet`]) are images whose URL is a sheet that is cut into
//! frames on load; see [`crate::sprite`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use chat_util::aliases::Url;
use chat_util::debug_count::{self, DebugObject};
use emote_css::SpriteSheetSpec;

use crate::bitmap::Bitmap;
use crate::decode::{DecodeError, DecodeOptions, Frame, MAX_BYTES_RAM, decode_image};
use crate::frames::{Frames, MAX_SPRITE_PLAYS, PosedArt};
use crate::runtime::runtime;
use crate::sprite::{
    apply_sprite_filters, compose_image_layers_bitmap, pad_sprite_frame, slice_sprite_sheet_with,
};

/// How often [`free_old_images`] should run.
pub const IMAGE_POOL_CLEANUP_INTERVAL: Duration = Duration::from_secs(60);

/// How long an image's frames are kept after its last use.
pub const IMAGE_POOL_IMAGE_LIFETIME: Duration = Duration::from_secs(10 * 60);

/// Shared image (`ImagePtr`).
pub type ImagePtr = Arc<Image>;

#[derive(Debug)]
struct State {
    scale: f64,
    /// An estimate of the size once loaded, so layouts don't jump when it arrives.
    expected_size: (u32, u32),
    should_load: bool,
    /// Size this image should take when loaded, in both dimensions. Set for images whose scale is
    /// only known after loading: `scale` becomes `auto_scale / actual size`.
    auto_scale: Option<u16>,
    last_used: Instant,
    /// `None` only for the empty image.
    frames: Option<Frames>,
}

/// A shared, lazily loaded image. Thread safe.
#[derive(Debug)]
pub struct Image {
    url: Url,
    empty: AtomicBool,
    state: Mutex<State>,
    /// If set, `url` is a sprite sheet that is cut into frames on load.
    sprite: Option<Arc<SpriteSheetSpec>>,
    /// CSS animation start captured when the message was built, before the sprite sheet loads.
    /// This is set only for per-use finite CSS animations.
    animation_start_position: Option<u64>,
    /// Keeps the frames this image shares with others alive.
    shared: Mutex<Option<Arc<SharedFrames>>>,
}

/// How far a sprite's canvas reaches beyond the layout size of the image on each side, in
/// device-independent pixels (C++ `QMarginsF`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MarginsF {
    /// Left.
    pub left: f64,
    /// Top.
    pub top: f64,
    /// Right.
    pub right: f64,
    /// Bottom.
    pub bottom: f64,
}

type UrlCache = Mutex<HashMap<Url, Weak<Image>>>;

/// The frames cut from a sheet, for all the images that show them.
#[derive(Debug)]
struct SharedFrames {
    frames: Vec<Frame>,
    one_shot: bool,
    /// Set instead of `frames` for frames with CSS poses.
    posed: Option<Arc<PosedArt>>,
}

/// Held weakly: the frames go with the last image that shows them.
fn shared_frames() -> MutexGuard<'static, HashMap<String, Weak<SharedFrames>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Weak<SharedFrames>>>> = OnceLock::new();
    lock(CACHE.get_or_init(Mutex::default))
}

fn url_cache() -> &'static UrlCache {
    static CACHE: OnceLock<UrlCache> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only means another thread panicked; the data is still usable.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn scaled_expected(size: (u32, u32), scale: f64) -> (u32, u32) {
    let scale_dim = |v: u32| (f64::from(v) * scale).round().max(0.0) as u32;
    (scale_dim(size.0), scale_dim(size.1))
}

impl Image {
    /// The image at `url`, shared with every other user of the same URL (the scale and expected
    /// size only matter for the first creation). `expected_size` defaults to 16x16 times
    /// `scale`.
    pub fn from_url(url: &Url, scale: f64, expected_size: Option<(u32, u32)>) -> ImagePtr {
        let mut cache = lock(url_cache());
        if let Some(shared) = cache.get(url).and_then(Weak::upgrade) {
            return shared;
        }
        let expected = expected_size.unwrap_or_else(|| scaled_expected((16, 16), scale));
        let shared = Arc::new(Self {
            url: url.clone(),
            empty: AtomicBool::new(false),
            sprite: None,
            animation_start_position: None,
            shared: Mutex::default(),
            state: Mutex::new(State {
                scale,
                expected_size: expected,
                should_load: true,
                auto_scale: None,
                last_used: Instant::now(),
                frames: Some(Frames::default()),
            }),
        });
        cache.insert(url.clone(), Arc::downgrade(&shared));
        // Dead entries pile up as images are dropped: sweep them whenever the map has doubled.
        static SWEEP_AT: AtomicUsize = AtomicUsize::new(1024);
        if cache.len() >= SWEEP_AT.load(Ordering::Relaxed) {
            cache.retain(|_, weak| weak.strong_count() > 0);
            SWEEP_AT.store((cache.len() * 2).max(1024), Ordering::Relaxed);
        }
        shared
    }

    /// Like [`Image::from_url`], but the image is scaled so that its smaller side is
    /// `auto_scale` once loaded, and is never decoded larger than twice that.
    pub fn from_autoscaled_url(url: &Url, auto_scale: u16) -> ImagePtr {
        let shared = Self::from_url(
            url,
            1.0,
            Some((u32::from(auto_scale), u32::from(auto_scale))),
        );
        lock(&shared.state).auto_scale = Some(auto_scale);
        shared
    }

    /// The frames `spec` describes, cut out of the sheet at `url`. Images are shared by URL and
    /// spec, so everything that wants the same frames gets one image. A spec that plays once
    /// needs a unique `instance_id` for each use.
    pub fn from_sprite_sheet(url: &Url, spec: &SpriteSheetSpec) -> ImagePtr {
        Self::from_sprite_sheet_with_start(url, spec, None)
    }

    /// Like [`Self::from_sprite_sheet`], but a finite CSS animation may carry the clock position
    /// at which its message was built. The animation then advances from that point even if the
    /// sprite sheet finishes loading later.
    pub fn from_sprite_sheet_with_start(
        url: &Url,
        spec: &SpriteSheetSpec,
        animation_start_position: Option<u64>,
    ) -> ImagePtr {
        static CACHE: OnceLock<Mutex<HashMap<String, Weak<Image>>>> = OnceLock::new();
        let mut cache = lock(CACHE.get_or_init(Mutex::default));
        let key = format!("{}#{}", url.as_str(), spec.cache_key());
        if let Some(shared) = cache.get(&key).and_then(Weak::upgrade) {
            return shared;
        }
        let shared = Arc::new(Self {
            url: url.clone(),
            empty: AtomicBool::new(false),
            sprite: Some(Arc::new(spec.clone())),
            animation_start_position,
            shared: Mutex::default(),
            state: Mutex::new(State {
                scale: 1.0,
                expected_size: (
                    u32::try_from(spec.frame_size.w).unwrap_or(0),
                    u32::try_from(spec.frame_size.h).unwrap_or(0),
                ),
                should_load: true,
                auto_scale: None,
                last_used: Instant::now(),
                frames: Some(Frames::default()),
            }),
        });
        cache.insert(key, Arc::downgrade(&shared));
        // Each use of a finite-loop emote has a key of its own, so dead entries pile up. Drop
        // them whenever the map has doubled.
        static SWEEP_AT: AtomicUsize = AtomicUsize::new(1024);
        if cache.len() >= SWEEP_AT.load(Ordering::Relaxed) {
            cache.retain(|_, weak| weak.strong_count() > 0);
            SWEEP_AT.store((cache.len() * 2).max(1024), Ordering::Relaxed);
        }
        shared
    }

    /// An image that is already decoded (C++ `fromResourcePixmap`). Unlike C++ these are not
    /// cached by source: the caller holds on to the `Arc`.
    pub fn from_bitmap(bitmap: Arc<Bitmap>, scale: f64) -> ImagePtr {
        let position = runtime().map_or(0, |runtime| runtime.clock.position());
        let frames = Frames::new(
            vec![Frame {
                bitmap,
                duration_ms: 1,
            }],
            false,
            position,
        );
        Arc::new(Self {
            url: Url::default(),
            empty: AtomicBool::new(false),
            sprite: None,
            animation_start_position: None,
            shared: Mutex::default(),
            state: Mutex::new(State {
                scale,
                expected_size: (16, 16),
                should_load: false,
                auto_scale: None,
                last_used: Instant::now(),
                frames: Some(frames),
            }),
        })
    }

    /// The one empty image (shown for nothing; `is_empty` is true).
    pub fn empty() -> ImagePtr {
        static EMPTY: OnceLock<ImagePtr> = OnceLock::new();
        Arc::clone(EMPTY.get_or_init(|| {
            Arc::new(Self {
                url: Url::default(),
                empty: AtomicBool::new(true),
                sprite: None,
                animation_start_position: None,
                shared: Mutex::default(),
                state: Mutex::new(State {
                    scale: 1.0,
                    expected_size: (16, 16),
                    should_load: false,
                    auto_scale: None,
                    last_used: Instant::now(),
                    frames: None,
                }),
            })
        }))
    }

    /// Where the image comes from.
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// Whether the image is known to be unusable: the empty image, or one that failed to load.
    pub fn is_empty(&self) -> bool {
        self.empty.load(Ordering::Relaxed)
    }

    /// Whether a frame is ready.
    pub fn loaded(&self) -> bool {
        lock(&self.state)
            .frames
            .as_ref()
            .and_then(Frames::current)
            .is_some()
    }

    /// The scale (display size over bitmap size).
    pub fn scale(&self) -> f64 {
        lock(&self.state).scale
    }

    /// Whether the image has several frames.
    pub fn animated(&self) -> bool {
        lock(&self.state)
            .frames
            .as_ref()
            .is_some_and(Frames::animated)
    }

    /// The current frame, starting the load if it has not started. Painting calls this, which
    /// also marks the image as used.
    pub fn bitmap_or_load(self: &Arc<Self>) -> Option<Arc<Bitmap>> {
        {
            let mut state = lock(&self.state);
            state.frames.as_ref()?;
            // Any time this image is painted, this is invoked.
            state.last_used = Instant::now();
        }
        self.load();
        lock(&self.state).frames.as_ref().and_then(Frames::current)
    }

    /// The current frame, if it is loaded. Unlike [`Self::bitmap_or_load`] this neither loads the
    /// image nor marks it as used, so it only tells whether what was painted is still current.
    pub fn loaded_bitmap(&self) -> Option<Arc<Bitmap>> {
        lock(&self.state).frames.as_ref().and_then(Frames::current)
    }

    /// Starts loading, if that has not happened yet.
    pub fn load(self: &Arc<Self>) {
        {
            let mut state = lock(&self.state);
            if !state.should_load {
                return;
            }
            state.should_load = false;
        }
        self.actually_load();
        pool().add(self);
    }

    /// The layout width in device-independent pixels (the expected size until loaded).
    pub fn width(&self) -> i32 {
        self.size_f().map_or(0, |(w, _)| w as i32)
    }

    /// The layout height in device-independent pixels (the expected size until loaded).
    pub fn height(&self) -> i32 {
        self.size_f().map_or(0, |(_, h)| h as i32)
    }

    /// The layout size (the expected size until loaded); `(0, 0)` for the empty image.
    pub fn size(&self) -> (f64, f64) {
        self.size_f().unwrap_or((0.0, 0.0))
    }

    fn size_f(&self) -> Option<(f64, f64)> {
        let state = lock(&self.state);
        let frames = state.frames.as_ref()?;
        Some(match frames.frame_size() {
            Some((w, h)) => (f64::from(w) * state.scale, f64::from(h) * state.scale),
            // No frames loaded, use the expected size
            None => (
                f64::from(state.expected_size.0) * state.scale,
                f64::from(state.expected_size.1) * state.scale,
            ),
        })
    }

    /// How far the canvas of a sprite sheet reaches beyond the layout size (C++
    /// `canvasMargins`): the room for a glow, or the overhang of an animation that flies out of
    /// the emote's box. All zero for other images, and until the frames are loaded (the layout
    /// works with the expected size until then).
    pub fn canvas_margins(&self) -> MarginsF {
        let Some(spec) = &self.sprite else {
            return MarginsF::default();
        };
        if spec.canvas_size.is_empty() && spec.glow_margin <= 0 {
            return MarginsF::default();
        }
        let state = lock(&self.state);
        if state.frames.as_ref().and_then(Frames::frame_size).is_none() {
            return MarginsF::default();
        }
        let margins = spec.canvas_margins();
        let scale = state.scale;
        MarginsF {
            left: f64::from(margins.left) * scale,
            top: f64::from(margins.top) * scale,
            right: f64::from(margins.right) * scale,
            bottom: f64::from(margins.bottom) * scale,
        }
    }

    /// Moves an animation to clock position `position`.
    pub fn advance(&self, position: u64) {
        if let Some(frames) = lock(&self.state).frames.as_mut() {
            frames.advance(position);
        }
    }

    fn expire_frames(&self) {
        let mut state = lock(&self.state);
        let Some(frames) = state.frames.as_mut() else {
            return;
        };
        frames.clear();
        *lock(&self.shared) = None;
        // Mark as needing load again
        state.should_load = true;
    }

    fn actually_load(self: &Arc<Self>) {
        let Some(runtime) = runtime() else {
            // Nothing to load with yet; try again on the next use.
            lock(&self.state).should_load = true;
            return;
        };
        // Another message already has these frames: no need to fetch or decode.
        if self.take_shared_frames(true) {
            return;
        }
        let weak = Arc::downgrade(self);
        runtime.loader.load(
            &self.url,
            Box::new(move |data| {
                let Some(shared) = weak.upgrade() else { return };
                match data {
                    // fourtf: is this the right thing to do?
                    None => shared.empty.store(true, Ordering::Relaxed),
                    Some(bytes) => shared.finish_load(&bytes),
                }
            }),
        );
    }

    /// Decodes the fetched bytes and stores the frames (runs on the loader's thread).
    fn finish_load(&self, bytes: &[u8]) {
        if let Some(spec) = &self.sprite {
            self.finish_load_sprite(bytes, spec);
            return;
        }
        let auto_scale = lock(&self.state).auto_scale;
        let options = DecodeOptions {
            auto_scale,
            max_bytes: MAX_BYTES_RAM,
        };
        match decode_image(bytes, options) {
            Ok(decoded) => self.assign_frames(decoded.frames, false, false),
            Err(error) => {
                tracing::debug!(url = %self.url, %error, "image could not be decoded");
                self.empty.store(true, Ordering::Relaxed);
                if error == DecodeError::TooLarge {
                    invalidate_layouts();
                }
            }
        }
    }

    /// Decodes a sprite sheet and builds the frames its spec describes (the sprite branch of
    /// C++ `Image::actuallyLoad`).
    fn finish_load_sprite(&self, bytes: &[u8], spec: &Arc<SpriteSheetSpec>) {
        // Loads that started together: only the first has to decode.
        if self.take_shared_frames(false) {
            return;
        }
        let options = DecodeOptions {
            auto_scale: None,
            max_bytes: MAX_BYTES_RAM,
        };
        let decoded = match decode_image(bytes, options) {
            Ok(decoded) => decoded,
            Err(error) => {
                tracing::debug!(url = %self.url, %error, "sprite sheet could not be decoded");
                self.empty.store(true, Ordering::Relaxed);
                return;
            }
        };
        let size = decoded.native_size;
        let animated = decoded.frames.len() > 1;
        let frame_size = (
            u32::try_from(spec.frame_size.w).ok(),
            u32::try_from(spec.frame_size.h).ok(),
        );
        let whole_image = frame_size == (Some(size.0), Some(size.1));
        let all_at_origin = spec.offsets.iter().all(|p| p.x == 0 && p.y == 0);

        // An animated image drawn several times into one wider box (the combo lines of ARRIVE):
        // every frame of the image is put through the layers, and the result loops on the shared
        // clock like any animated image.
        if animated && spec.has_image_layers() {
            let mut native = decoded.frames;
            // Every native frame becomes a canvas of `spec.frame_size`, which can be much bigger
            // than the frame it replaces. Over the cap the emote stays a still picture (its first
            // frame), as `slice_sprite_sheet` does for a sheet.
            let canvas_bytes =
                f64::from(spec.frame_size.w.max(0)) * f64::from(spec.frame_size.h.max(0)) * 4.0;
            if canvas_bytes * native.len() as f64 > MAX_BYTES_RAM as f64 {
                tracing::debug!(url = %self.url, "layered animation too large in RAM, showing the first frame only");
                native.truncate(1);
            }
            for frame in &mut native {
                match compose_image_layers_bitmap(&frame.bitmap, spec) {
                    Some(bitmap) => frame.bitmap = Arc::new(bitmap),
                    None => {
                        self.empty.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
            self.share_frames(native, false);
            return;
        }

        // An animated image (an APNG or GIF) whose CSS animates transform, opacity, filter or
        // clip-path as well: the poses play on top of the image's own frames, each with its own
        // clock, as in a browser.
        let native_posed = animated
            && spec.has_poses()
            && !spec.has_overlays()
            && spec.canvas_size.is_empty()
            && whole_image
            && all_at_origin;
        if native_posed {
            if spec.poses.len() != spec.durations_ms.len() {
                self.empty.store(true, Ordering::Relaxed);
                return;
            }
            let art = Arc::new(PosedArt::new(&decoded.frames, spec.glow_margin));
            self.share_posed(&art);
            self.store_posed(art, spec, false);
            return;
        }

        // Some emotes are animated GIFs with CSS filters rather than sprite sheets: the CSS
        // describes one frame at the origin that covers the whole image. Keep every native frame
        // and filter each one; slicing only the first would freeze the emote.
        let full_image_frame = !spec.has_poses()
            && !spec.has_image_layers()
            && !spec.has_overlays()
            && spec.canvas_size.is_empty()
            && spec.offsets.len() == 1
            && all_at_origin
            && whole_image;
        if animated && full_image_frame {
            let mut frames = decoded.frames;
            if !spec.filters.is_empty() {
                for frame in &mut frames {
                    let padded = pad_sprite_frame(&frame.bitmap, spec.glow_margin);
                    frame.bitmap = Arc::new(apply_sprite_filters(&padded, &spec.filters));
                }
            }
            self.share_frames(frames, false);
            return;
        }

        // A sprite sheet: the frames are cut out of its first (or only) picture.
        let Some(sheet) = decoded.frames.first() else {
            self.empty.store(true, Ordering::Relaxed);
            return;
        };
        let text = runtime().and_then(|runtime| runtime.text_renderer());
        let sliced = slice_sprite_sheet_with(&sheet.bitmap, spec, MAX_BYTES_RAM, text.as_deref());
        if sliced.is_empty() {
            self.empty.store(true, Ordering::Relaxed);
            return;
        }
        let to_frame = |frame: &crate::sprite::SpriteFrame| Frame {
            bitmap: Arc::new(frame.image.clone()),
            duration_ms: if frame.duration_ms > 0 {
                frame.duration_ms
            } else {
                100
            },
        };

        // One more frame than there are offsets: the one a limited animation rests on.
        let one_shot = spec.plays_once() && sliced.len() == spec.offsets.len() + 1;
        let frames: Vec<Frame> = if one_shot {
            // The bitmaps are shared, so playing the frames several times costs a few pointers.
            let plays = usize::try_from(spec.loop_count.min(MAX_SPRITE_PLAYS)).unwrap_or(1);
            let cycle = sliced.len() - 1;
            let once: Vec<Frame> = sliced[..cycle].iter().map(to_frame).collect();
            let mut frames = Vec::with_capacity(cycle * plays + 1);
            for _ in 0..plays {
                frames.extend(once.iter().cloned());
            }
            let mut rest = to_frame(&sliced[cycle]);
            // never left again
            rest.duration_ms = 1000;
            frames.push(rest);
            frames
        } else {
            sliced.iter().map(to_frame).collect()
        };
        tracing::debug!(
            url = %self.url,
            frames = sliced.len(),
            one_shot,
            "sprite sheet sliced"
        );
        self.share_frames(frames, one_shot);
    }

    /// Under which this image shares its frames. Only images that play on their own need to:
    /// all others are already one image for each URL and spec.
    fn frames_key(&self) -> Option<String> {
        let spec = self.sprite.as_ref().filter(|spec| spec.instance_id != 0)?;
        let mut spec = SpriteSheetSpec::clone(spec);
        spec.instance_id = 0;
        Some(format!("{}#{}", self.url.as_str(), spec.cache_key()))
    }

    /// Shows the frames another image has cut already, from their start. `false` if none has.
    fn take_shared_frames(&self, at_once: bool) -> bool {
        let Some(key) = self.frames_key() else {
            return false;
        };
        let Some(shared) = shared_frames().get(&key).and_then(Weak::upgrade) else {
            return false;
        };
        if let Some(art) = &shared.posed
            && let Some(spec) = &self.sprite
        {
            *lock(&self.shared) = Some(Arc::clone(&shared));
            self.store_posed(Arc::clone(art), spec, at_once);
            return true;
        }
        let (frames, one_shot) = (shared.frames.clone(), shared.one_shot);
        *lock(&self.shared) = Some(shared);
        self.assign_frames(frames, one_shot, at_once);
        true
    }

    /// [`Self::assign_frames`], and keeps the frames for the images still to come.
    fn share_frames(&self, frames: Vec<Frame>, one_shot: bool) {
        if let Some(key) = self.frames_key() {
            self.keep_shared(
                key,
                SharedFrames {
                    frames: frames.clone(),
                    one_shot,
                    posed: None,
                },
            );
        }
        self.assign_frames(frames, one_shot, false);
    }

    /// Keeps the frames and poses of a posed emote for the images still to come.
    fn share_posed(&self, art: &Arc<PosedArt>) {
        if let Some(key) = self.frames_key() {
            self.keep_shared(
                key,
                SharedFrames {
                    frames: Vec::new(),
                    one_shot: false,
                    posed: Some(Arc::clone(art)),
                },
            );
        }
    }

    fn keep_shared(&self, key: String, shared: SharedFrames) {
        let shared = Arc::new(shared);
        let mut cache = shared_frames();
        cache.retain(|_, weak| weak.strong_count() > 0);
        cache.insert(key, Arc::downgrade(&shared));
        *lock(&self.shared) = Some(shared);
    }

    /// Shows `art` with the poses of `spec`, anchored to the CSS animation start when supplied.
    fn store_posed(&self, art: Arc<PosedArt>, spec: &Arc<SpriteSheetSpec>, at_once: bool) {
        let now = runtime().map_or(0, |runtime| runtime.clock.position());
        let start = self.animation_start_position.unwrap_or(now);
        let frames = if self.animation_start_position.is_some() {
            Frames::new_posed_with_start(art, Arc::clone(spec), start, now)
        } else {
            Frames::new_posed(art, Arc::clone(spec), now)
        };
        self.store_frames(frames, at_once);
    }

    /// Stores decoded frames and asks for a new layout. A finite CSS animation uses the message's
    /// insertion time, not the time its asynchronously loaded sprite sheet became available.
    pub(crate) fn assign_frames(&self, frames: Vec<Frame>, one_shot: bool, at_once: bool) {
        let now = runtime().map_or(0, |runtime| runtime.clock.position());
        let frames = if one_shot {
            if let Some(start) = self.animation_start_position {
                Frames::new_with_start(frames, start, now)
            } else {
                Frames::new(frames, true, now)
            }
        } else {
            Frames::new(frames, false, now)
        };
        self.store_frames(frames, at_once);
    }

    /// `at_once` if whoever asked for the load gets the frames right away. Then a new layout is only
    /// needed when the picture takes other room than expected.
    fn store_frames(&self, frames: Frames, at_once: bool) {
        let expected = self.room();
        {
            let mut state = lock(&self.state);
            if let (Some(auto_scale), Some((w, h))) = (state.auto_scale, frames.frame_size()) {
                // FIXME (C++): the pixmaps themselves are not scaled, only the scale changes.
                state.scale = f64::from(auto_scale) / f64::from(w.min(h).max(1));
            }
            state.frames = Some(frames);
        }
        if !at_once || self.room() != expected {
            invalidate_layouts();
        }
    }

    /// The room the image takes in a line, in whole pixels.
    fn room(&self) -> (i64, i64) {
        let ((width, height), margins) = (self.size(), self.canvas_margins());
        (
            (width - margins.left - margins.right).round() as i64,
            (height - margins.top - margins.bottom).round() as i64,
        )
    }
}

fn invalidate_layouts() {
    if let Some(runtime) = runtime() {
        (runtime.on_layout_invalidated)();
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        pool().remove(self as *const Self as usize);
    }
}

/// Which images have loaded frames that may need freeing (C++ `ImageExpirationPool`).
#[derive(Default)]
struct ExpirationPool {
    images: Mutex<HashMap<usize, Weak<Image>>>,
}

fn pool() -> &'static ExpirationPool {
    static POOL: OnceLock<ExpirationPool> = OnceLock::new();
    POOL.get_or_init(ExpirationPool::default)
}

impl ExpirationPool {
    fn add(&self, image: &Arc<Image>) {
        lock(&self.images).insert(Arc::as_ptr(image) as usize, Arc::downgrade(image));
    }

    fn remove(&self, key: usize) {
        lock(&self.images).remove(&key);
    }

    /// Strong references to all tracked images. Taken out of the lock so that dropping the last
    /// reference of an image (which removes it from the pool) can't deadlock.
    fn snapshot(&self) -> Vec<(usize, Arc<Image>)> {
        let mut images = lock(&self.images);
        images.retain(|_, weak| weak.strong_count() > 0);
        images
            .iter()
            .filter_map(|(key, weak)| Some((*key, weak.upgrade()?)))
            .collect()
    }
}

/// Frees the frames of every image that was not used for [`IMAGE_POOL_IMAGE_LIFETIME`]. Call it
/// every [`IMAGE_POOL_CLEANUP_INTERVAL`].
pub fn free_old_images() {
    let now = Instant::now();
    let snapshot = pool().snapshot();
    let mut eligible = 0;
    let mut expired = Vec::new();
    for (key, image) in &snapshot {
        let (empty, last_used) = {
            let state = lock(&image.state);
            (
                state.frames.as_ref().is_none_or(Frames::is_empty),
                state.last_used,
            )
        };
        if empty {
            // No frame data, nothing to do
            continue;
        }
        eligible += 1;
        if now.saturating_duration_since(last_used) > IMAGE_POOL_IMAGE_LIFETIME {
            image.expire_frames();
            expired.push(*key);
        }
    }
    let left = {
        let mut images = lock(&pool().images);
        for key in &expired {
            images.remove(key);
        }
        images.len()
    };
    debug_count::set(DebugObject::LastImageGcExpired, expired.len() as i64);
    debug_count::set(DebugObject::LastImageGcEligible, eligible);
    debug_count::set(DebugObject::LastImageGcLeft, left as i64);
}

/// Frees the frames of every tracked image (a debug aid for hunting leaks), then runs
/// [`free_old_images`].
pub fn free_all_images() {
    let snapshot = pool().snapshot();
    for (key, image) in &snapshot {
        image.expire_frames();
        pool().remove(*key);
    }
    free_old_images();
}

/// Moves every animated image to clock position `position`. Call it from the UI timer after
/// [`crate::AnimationClock::tick`].
pub fn advance_animations(position: u64) {
    for (_, image) in pool().snapshot() {
        image.advance(position);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use chat_util::aliases::Url;
    use emote_css::{Point, Size, SpritePose, SpriteSheetSpec};

    use super::{Image, ImagePtr, lock};

    fn current(image: &ImagePtr) -> Arc<crate::Bitmap> {
        lock(&image.state)
            .frames
            .as_ref()
            .and_then(crate::Frames::current)
            .unwrap()
    }

    #[test]
    fn plays_of_one_emote_share_their_frames() {
        let mut png = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 2, image::Rgba([9, 9, 9, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let mut spec = SpriteSheetSpec {
            frame_size: Size { w: 2, h: 2 },
            offsets: vec![Point { x: 0, y: 0 }, Point { x: 2, y: 0 }],
            durations_ms: vec![100, 100],
            loop_count: 1,
            instance_id: 1,
            ..SpriteSheetSpec::default()
        };
        let url = Url::from("https://example.invalid/shared-frames.png");
        let first = Image::from_sprite_sheet(&url, &spec);
        spec.instance_id = 2;
        let second = Image::from_sprite_sheet(&url, &spec);
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(!second.take_shared_frames(true));

        first.finish_load(png.get_ref());
        assert!(second.take_shared_frames(true));
        assert!(Arc::ptr_eq(&current(&first), &current(&second)));
    }

    #[test]
    fn copies_of_a_posed_emote_share_their_poses() {
        let mut gif = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
            for shade in [10, 200] {
                let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([shade, 9, 9, 255]));
                encoder.encode_frame(image::Frame::new(picture)).unwrap();
            }
        }
        let mut spec = SpriteSheetSpec {
            frame_size: Size { w: 2, h: 2 },
            offsets: vec![Point { x: 0, y: 0 }, Point { x: 0, y: 0 }],
            durations_ms: vec![100, 100],
            poses: vec![SpritePose::default(), SpritePose::default()],
            loop_count: 1,
            instance_id: 1,
            ..SpriteSheetSpec::default()
        };
        let url = Url::from("https://example.invalid/shared-poses.gif");
        let first = Image::from_sprite_sheet(&url, &spec);
        spec.instance_id = 2;
        let second = Image::from_sprite_sheet(&url, &spec);

        first.finish_load(&gif);
        assert!(second.take_shared_frames(true));
        assert!(Arc::ptr_eq(&current(&first), &current(&second)));
    }
}
