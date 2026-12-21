// SPDX-License-Identifier: MIT
//! The shared animation clock (C++ `singletons/helper/GifTimer`).
//!
//! Every animated image reads its phase off one clock, so all copies of an emote stay in step.
//! The clock is headless: whoever owns the UI timer calls [`AnimationClock::tick`] (about every
//! [`FRAME_LENGTH_MS`]) and then [`crate::advance_animations`] with the new position. Tests and
//! tools can step it by hand with [`AnimationClock::advance`].

use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// How often the UI timer should tick the clock (C++ `GIF_FRAME_LENGTH`).
pub const FRAME_LENGTH_MS: u64 = 20;

/// A tick never moves the clock by more than this (a minute), however long the pause was.
const MAX_TICK_MS: u64 = 60_000;

/// The clock all animations follow, in milliseconds since it was created.
#[derive(Debug)]
pub struct AnimationClock {
    position: AtomicU64,
    last_wall: Mutex<Instant>,
}

impl Default for AnimationClock {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimationClock {
    /// A clock at position 0 that follows wall time from now on.
    pub fn new() -> Self {
        Self {
            position: AtomicU64::new(0),
            last_wall: Mutex::new(Instant::now()),
        }
    }

    /// The current position in milliseconds.
    pub fn position(&self) -> u64 {
        self.position.load(Ordering::Relaxed)
    }

    /// Moves the clock forward by `ms` milliseconds and returns the new position.
    pub fn advance(&self, ms: u64) -> u64 {
        self.position.fetch_add(ms, Ordering::Relaxed) + ms
    }

    /// Moves the clock forward by the wall time that passed since the last tick and returns the
    /// new position.
    ///
    /// The position follows wall time (like a browser), not the number of ticks, because a busy
    /// UI thread drops ticks. The clock never pauses: when the window is idle only the redraws
    /// stop, and animations come back in the right phase. A tick moves it by at least 1 ms and
    /// at most a minute.
    pub fn tick(&self, now: Instant) -> u64 {
        let mut last = self
            .last_wall
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let delta = now.saturating_duration_since(*last).as_millis();
        *last = now;
        let delta = u64::try_from(delta)
            .unwrap_or(MAX_TICK_MS)
            .clamp(1, MAX_TICK_MS);
        self.advance(delta)
    }
}
