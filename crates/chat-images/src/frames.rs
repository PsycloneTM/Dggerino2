// SPDX-License-Identifier: MIT
//! The frames of one image and which of them is showing (C++ `detail::Frames` with its
//! `CachedFrames` storage).
//!
//! Animated frames loop on the shared clock, so all copies of an emote are in step. With
//! `one_shot` the frames play once from the first one and the last one stays.
//!
//! The CSS "poses" storage (`PosedLiveFrames`: a slide, a shake or a flip drawn over the current
//! frame) is the second kind of storage, made by [`Frames::new_posed`].

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use chat_util::debug_count::{self, DebugObject};

use emote_css::SpriteSheetSpec;

use crate::bitmap::Bitmap;
use crate::clock::FRAME_LENGTH_MS;
use crate::decode::Frame;
use crate::sprite::{apply_sprite_pose, pad_sprite_frame};

/// A sprite animation that plays this often or more is cut off here (C++ `MAX_SPRITE_PLAYS`).
pub(crate) const MAX_SPRITE_PLAYS: i32 = 50;

/// The pose cache of one emote is kept under this many bytes; oldest entries are evicted first.
const MAX_POSE_CACHE_BYTES: i64 = 50 * 1024 * 1024;

/// The offset a looping animation starts at is capped at a minute.
const MAX_START_OFFSET_MS: u64 = 60_000;

/// A tick never adds more than this to a one-shot animation without a captured CSS start time.
/// The clock never pauses, so after a pause the delta can be huge and the animation would be over
/// before anybody saw it.
const MAX_ONE_SHOT_STEP_MS: u64 = 100;

/// All frames of an image and the current one.
#[derive(Debug)]
pub struct Frames {
    items: Vec<Frame>,
    index: usize,
    duration_offset: u64,
    last_position: u64,
    one_shot: bool,
    /// When set, a finite CSS sprite animation follows the message's absolute start time instead
    /// of accumulating capped frame deltas from when the image loaded.
    one_shot_start: Option<u64>,
    /// Set instead of `items` for frames with CSS poses.
    posed: Option<Posed>,
}

/// What all copies of one posed emote have in common: the image's frames and the pictures drawn
/// from them so far. Every copy runs on its own clock, but a pose of a frame is drawn only once,
/// so it is also uploaded to the GPU only once, however many messages show the emote.
#[derive(Debug)]
pub(crate) struct PosedArt {
    /// The image's frames, padded with the glow margin.
    sources: Vec<Arc<Bitmap>>,
    durations: Vec<u64>,
    native_total: u64,
    bytes: i64,
    drawn: Mutex<Drawn>,
}

/// The pictures drawn so far, by frame and pose.
#[derive(Debug, Default)]
struct Drawn {
    cache: HashMap<(usize, usize), Arc<Bitmap>>,
    order: VecDeque<(usize, usize)>,
    bytes: i64,
}

impl PosedArt {
    pub(crate) fn new(native: &[Frame], glow_margin: i32) -> Self {
        let mut art = Self {
            sources: Vec::with_capacity(native.len()),
            durations: Vec::with_capacity(native.len()),
            native_total: 0,
            bytes: 0,
            drawn: Mutex::default(),
        };
        for frame in native {
            let source = pad_sprite_frame(&frame.bitmap, glow_margin);
            art.bytes += source.byte_len() as i64;
            art.sources.push(Arc::new(source));
            let d = if frame.duration_ms > 0 {
                u64::from(frame.duration_ms)
            } else {
                100
            };
            art.durations.push(d.max(20));
            art.native_total += d.max(20);
        }
        art
    }

    /// Frame `ni` in pose `pi` (one past the last pose is the rest pose), drawn on first use.
    fn picture(&self, spec: &SpriteSheetSpec, ni: usize, pi: usize) -> Option<Arc<Bitmap>> {
        let mut drawn = self.drawn.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = drawn.cache.get(&(ni, pi)) {
            return Some(Arc::clone(cached));
        }
        let source = self.sources.get(ni)?;
        let pose = spec.poses.get(pi).unwrap_or(&spec.rest_pose);
        let picture = Arc::new(apply_sprite_pose(source, pose, spec.glow_margin));
        drawn.bytes += picture.byte_len() as i64;
        drawn.cache.insert((ni, pi), Arc::clone(&picture));
        drawn.order.push_back((ni, pi));
        // Evict oldest entries while the cache is over its byte budget.
        while drawn.bytes > MAX_POSE_CACHE_BYTES {
            let Some(old) = drawn.order.pop_front() else {
                break;
            };
            if let Some(bitmap) = drawn.cache.remove(&old) {
                drawn.bytes -= bitmap.byte_len() as i64;
            }
        }
        Some(picture)
    }
}

/// The image's own frames (an APNG or GIF) and the CSS poses of its emote (a slide in, a shake, a
/// flip) as two separate animations (C++ `PosedLiveFrames`). The image loops on the shared clock
/// like any animated image; the poses run on their own clock, from the moment this copy starts.
/// What is on screen is the current image frame with the current pose applied.
#[derive(Debug)]
struct Posed {
    spec: Arc<SpriteSheetSpec>,
    art: Arc<PosedArt>,
    pose_durations: Vec<u64>,
    pose_total: u64,
    start_position: u64,
    current_key: Option<(usize, usize)>,
    current: Option<Arc<Bitmap>>,
}

impl Posed {
    fn new(art: Arc<PosedArt>, spec: Arc<SpriteSheetSpec>) -> Self {
        let mut posed = Self {
            pose_durations: Vec::with_capacity(spec.durations_ms.len()),
            pose_total: 0,
            start_position: 0,
            current_key: None,
            current: None,
            art,
            spec,
        };
        for &ms in &posed.spec.durations_ms {
            let d = u64::try_from(ms).unwrap_or(0).max(20);
            posed.pose_durations.push(d);
            posed.pose_total += d;
        }
        if !posed.art.sources.is_empty() && !posed.spec.poses.is_empty() {
            posed.show(0, 0);
        }
        posed
    }

    fn is_empty(&self) -> bool {
        self.art.sources.is_empty() || self.spec.poses.is_empty()
    }

    fn animated(&self) -> bool {
        self.art.sources.len() > 1 || self.spec.poses.len() > 1
    }

    fn start(&mut self, position: u64) {
        self.start_position = position;
        self.advance(position);
    }

    fn advance(&mut self, position: u64) {
        // the image: its phase is read off the shared clock, so it is in step with every other
        // copy of it, whatever the poses do
        let mut ni = 0;
        if self.art.native_total > 0 {
            let mut phase = position % self.art.native_total;
            while ni + 1 < self.art.sources.len() && phase >= self.art.durations[ni] {
                phase -= self.art.durations[ni];
                ni += 1;
            }
        }

        // the poses: their own clock, which starts with this copy
        let pose_count = self.spec.poses.len();
        let elapsed = position.saturating_sub(self.start_position);
        let loop_count = self.spec.loop_count;
        let mut pi = 0;
        if pose_count == 1 && loop_count <= 0 {
            // never changes (a flip)
        } else if self.pose_total > 0 {
            let plays = u64::try_from(loop_count.min(MAX_SPRITE_PLAYS)).unwrap_or(0);
            if loop_count > 0 && elapsed >= self.pose_total.saturating_mul(plays) {
                pi = pose_count; // done: the rest pose stays
            } else {
                let mut t = elapsed % self.pose_total;
                while pi + 1 < pose_count && t >= self.pose_durations[pi] {
                    t -= self.pose_durations[pi];
                    pi += 1;
                }
            }
        }
        self.show(ni, pi);
    }

    fn show(&mut self, ni: usize, pi: usize) {
        let key = (ni, pi);
        if self.current_key == Some(key) {
            return;
        }
        let Some(picture) = self.art.picture(&self.spec, ni, pi) else {
            return;
        };
        self.current_key = Some(key);
        self.current = Some(picture);
    }
}

impl Default for Frames {
    fn default() -> Self {
        Self::new(Vec::new(), false, 0)
    }
}

impl Frames {
    /// Frames that start playing at clock position `position`.
    pub fn new(items: Vec<Frame>, one_shot: bool, position: u64) -> Self {
        Self {
            items,
            index: 0,
            duration_offset: 0,
            last_position: 0,
            one_shot,
            one_shot_start: None,
            posed: None,
        }
        .registered(position)
    }

    /// A finite CSS animation whose start was captured when the message was built. If its image
    /// loads late, show the frame belonging to the current absolute timeline position immediately.
    pub fn new_with_start(
        items: Vec<Frame>,
        start_position: u64,
        current_position: u64,
    ) -> Self {
        let frames = Self {
            items,
            index: 0,
            duration_offset: 0,
            last_position: 0,
            one_shot: true,
            one_shot_start: Some(start_position),
            posed: None,
        }
        .registered(start_position);
        let mut frames = frames;
        frames.advance(current_position);
        frames
    }

    /// The image's own frames with the CSS poses of `spec` drawn over the current one (C++
    /// `PosedLiveFrames`). The frames loop on the shared clock; the poses start at `position`.
    pub(crate) fn new_posed(art: Arc<PosedArt>, spec: Arc<SpriteSheetSpec>, position: u64) -> Self {
        Self {
            items: Vec::new(),
            index: 0,
            duration_offset: 0,
            last_position: 0,
            one_shot: false,
            one_shot_start: None,
            posed: Some(Posed::new(art, spec)),
        }
        .registered(position)
    }

    /// Posed counterpart of [`Self::new_with_start`]. The GIF/APNG frames still follow the global
    /// clock; only the CSS pose timeline is anchored to the message's insertion time.
    pub(crate) fn new_posed_with_start(
        art: Arc<PosedArt>,
        spec: Arc<SpriteSheetSpec>,
        start_position: u64,
        current_position: u64,
    ) -> Self {
        let frames = Self {
            items: Vec::new(),
            index: 0,
            duration_offset: 0,
            last_position: 0,
            one_shot: false,
            one_shot_start: None,
            posed: Some(Posed::new(art, spec)),
        }
        .registered(start_position);
        let mut frames = frames;
        frames.advance(current_position);
        frames
    }

    /// The debug counters and, for an animation, the start.
    fn registered(mut self, position: u64) -> Self {
        debug_count::increase(DebugObject::Image);
        if !self.is_empty() {
            debug_count::increase(DebugObject::LoadedImage);
        }
        if self.animated() {
            debug_count::increase(DebugObject::AnimatedImage);
            self.start(position);
        }
        let usage = self.memory_usage();
        debug_count::increase_by(DebugObject::BytesImageCurrent, usage);
        debug_count::increase_by(DebugObject::BytesImageLoaded, usage);
        self
    }

    /// Whether there is no frame.
    pub fn is_empty(&self) -> bool {
        match &self.posed {
            Some(posed) => posed.is_empty(),
            None => self.items.is_empty(),
        }
    }

    /// Whether there is more than one frame (or, with poses, more than one picture to show).
    pub fn animated(&self) -> bool {
        match &self.posed {
            Some(posed) => posed.animated(),
            None => self.items.len() > 1,
        }
    }

    /// The frame that should be showing.
    pub fn current(&self) -> Option<Arc<Bitmap>> {
        if let Some(posed) = &self.posed {
            return if posed.is_empty() {
                None
            } else {
                posed.current.clone()
            };
        }
        self.items
            .get(self.index)
            .map(|frame| Arc::clone(&frame.bitmap))
    }

    /// The size of the first frame, if one has been loaded.
    pub fn frame_size(&self) -> Option<(u32, u32)> {
        if let Some(posed) = &self.posed {
            return posed.art.sources.first().map(|source| source.size());
        }
        self.items.first().map(|frame| frame.bitmap.size())
    }

    /// Bytes of RAM all frames take. With poses, those of the image's frames only.
    pub fn memory_usage(&self) -> i64 {
        if let Some(posed) = &self.posed {
            // constant: the debug counters add it on creation and take it off again on drop
            return posed.art.bytes;
        }
        self.items
            .iter()
            .map(|frame| frame.bitmap.byte_len() as i64)
            .sum()
    }

    /// Frees all frames.
    pub fn clear(&mut self) {
        if !self.is_empty() {
            debug_count::decrease(DebugObject::LoadedImage);
        }
        let usage = self.memory_usage();
        debug_count::decrease_by(DebugObject::BytesImageCurrent, usage);
        debug_count::increase_by(DebugObject::BytesImageUnloaded, usage);
        if self.animated() {
            debug_count::decrease(DebugObject::AnimatedImage);
        }
        self.items.clear();
        self.posed = None;
        self.index = 0;
        self.duration_offset = 0;
        self.one_shot_start = None;
    }

    fn start(&mut self, position: u64) {
        if let Some(posed) = &mut self.posed {
            posed.start(position);
            return;
        }
        self.last_position = position;
        if self.one_shot {
            // starts at the first frame, whatever the clock says
            self.index = 0;
            self.duration_offset = 0;
            return;
        }
        let total = self.total_duration();
        self.duration_offset = if total == 0 {
            0
        } else {
            (position % total).min(MAX_START_OFFSET_MS)
        };
        self.process_offset();
    }

    fn total_duration(&self) -> u64 {
        self.items
            .iter()
            .map(|frame| u64::from(frame.duration_ms))
            .sum()
    }

    /// Moves to the frame that belongs to clock position `position`. Call this on every tick
    /// of the shared clock; it does nothing for a still image.
    pub fn advance(&mut self, position: u64) {
        if !self.animated() {
            return;
        }
        if let Some(posed) = &mut self.posed {
            posed.advance(position);
            return;
        }
        if self.one_shot_start.is_some() {
            // CSS animations are tied to the message's insertion time. `start()` initialized
            // last_position to that timestamp, so the first delta includes any time spent loading
            // the image. Later ticks add only the time since the previous tick; adding absolute
            // elapsed time again would count old frames repeatedly and make the animation run
            // progressively faster.
            let delta = position.saturating_sub(self.last_position);
            self.last_position = position;
            self.duration_offset = self.duration_offset.saturating_add(delta);
            self.process_offset();
            return;
        }
        // The clock follows wall time and can jump by more than one tick when the UI thread was
        // busy: advance by what really passed.
        let delta = if position >= self.last_position {
            position - self.last_position
        } else {
            FRAME_LENGTH_MS
        };
        self.last_position = position;
        if !self.one_shot {
            // an endless loop: read the phase off the clock every time, so no rounding or paused
            // time can ever add up
            let total = self.total_duration();
            if total > 0 {
                self.index = 0;
                self.duration_offset = position % total;
                self.process_offset();
                return;
            }
        }
        self.duration_offset += delta.min(MAX_ONE_SHOT_STEP_MS);
        self.process_offset();
    }

    fn duration_at(&self, index: usize) -> u64 {
        self.items
            .get(index)
            .map_or(0, |frame| u64::from(frame.duration_ms))
    }

    /// A frame changes once its duration is exceeded, not when it is reached (C++
    /// `CachedFrames::processOffset`).
    fn process_offset(&mut self) {
        if self.items.is_empty() {
            return;
        }
        if self.one_shot {
            // never wraps: the last frame stays
            while self.index + 1 < self.items.len()
                && self.duration_offset > self.duration_at(self.index)
            {
                self.duration_offset -= self.duration_at(self.index);
                self.index += 1;
            }
            if self.index + 1 >= self.items.len() {
                // resting; keeps the offset from growing for ever
                self.duration_offset = 0;
            }
            return;
        }
        loop {
            self.index %= self.items.len();
            let duration = self.duration_at(self.index);
            if self.duration_offset > duration {
                self.duration_offset -= duration;
                self.index = (self.index + 1) % self.items.len();
            } else {
                break;
            }
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        debug_count::decrease(DebugObject::Image);
        if !self.is_empty() {
            debug_count::decrease(DebugObject::LoadedImage);
        }
        if self.animated() {
            debug_count::decrease(DebugObject::AnimatedImage);
        }
        let usage = self.memory_usage();
        debug_count::decrease_by(DebugObject::BytesImageCurrent, usage);
        debug_count::increase_by(DebugObject::BytesImageUnloaded, usage);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use crate::bitmap::Bitmap;
    use crate::decode::Frame;

    use super::Frames;

    #[test]
    fn finite_css_animation_catches_up_from_message_insertion_time() {
        let frames = (0_u8..4)
            .map(|shade| Frame {
                bitmap: Arc::new(Bitmap::new(1, 1, vec![shade, 0, 0, 255]).unwrap()),
                duration_ms: 100,
            })
            .collect();

        // The image finishes loading 350ms after the CSS animation was applied. The first
        // rendered frame must already be the fourth animation frame, not the beginning.
        let frames = Frames::new_with_start(frames, 1_000, 1_350);
        assert_eq!(frames.index, 3);
        assert_eq!(frames.last_position, 1_350);

        // The finite animation stays on its resting frame after its total duration.
        let mut frames = frames;
        frames.advance(1_500);
        assert_eq!(frames.index, 3);
    }

    #[test]
    fn finite_css_animation_does_not_double_count_elapsed_time() {
        // DANKMEMES has 57 steps over 1.995s: 35ms per frame. Include the resting frame, as
        // slice_sprite_sheet does for a finite CSS sprite animation.
        let frames = (0_u8..=57)
            .map(|shade| Frame {
                bitmap: Arc::new(Bitmap::new(1, 1, vec![shade, 0, 0, 255]).unwrap()),
                duration_ms: if shade == 57 { 1_000 } else { 35 },
            })
            .collect();
        // The image loads 40ms after CSS started. The initial catch-up selects frame one.
        let mut frames = Frames::new_with_start(frames, 1_000, 1_040);
        assert_eq!(frames.index, 1);

        // The clock ticks every 20ms. Each later tick adds only its delta; it must not count
        // absolute elapsed time again from the frame selected on the previous tick.
        frames.advance(1_060);
        assert_eq!(frames.index, 1);
        frames.advance(1_080);
        assert_eq!(frames.index, 2);
        frames.advance(1_120);
        assert_eq!(frames.index, 3);
    }
}
