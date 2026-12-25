// SPDX-License-Identifier: MIT
//! C++ `tests/src/Image.cpp`. The shared timer is a clock position passed to `Frames`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use chat_images::{Bitmap, FRAME_LENGTH_MS, Frame, Frames};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn frame(side: u32, color: [u8; 4], duration_ms: u32) -> Frame {
    let data = color.repeat((side * side) as usize);
    Frame {
        bitmap: Arc::new(Bitmap::new(side, side, data).unwrap()),
        duration_ms,
    }
}

fn first_pixel(frames: &Frames) -> [u8; 4] {
    frames.current().unwrap().data()[..4].try_into().unwrap()
}

#[test]
fn empty_cached_frames() {
    let frames = Frames::default();
    assert!(frames.is_empty());
    assert!(!frames.animated());
    assert!(frames.current().is_none());
    assert!(frames.frame_size().is_none());
}

#[test]
fn static_cached_frame() {
    let mut frames = Frames::new(vec![frame(1, RED, 20)], false, 0);
    assert!(!frames.is_empty());
    assert!(!frames.animated());
    frames.advance(FRAME_LENGTH_MS);
    assert_eq!(first_pixel(&frames), RED);
}

#[test]
fn cached_frames_use_shared_timer() {
    let mut frames = Frames::new(vec![frame(1, RED, 20), frame(2, BLUE, 60)], false, 0);
    assert!(frames.animated());
    assert_eq!(frames.frame_size(), Some((1, 1)));
    frames.advance(FRAME_LENGTH_MS);
    assert_eq!(first_pixel(&frames), RED);
    frames.advance(2 * FRAME_LENGTH_MS);
    assert_eq!(first_pixel(&frames), BLUE);
    assert_eq!(frames.frame_size(), Some((1, 1)));
}

#[test]
fn cached_frames_clear_stops_the_animation() {
    let mut frames = Frames::new(vec![frame(1, RED, 20), frame(1, BLUE, 60)], false, 0);
    frames.clear();
    assert!(frames.is_empty());
    assert!(!frames.animated());
    assert!(frames.current().is_none());
    assert!(frames.frame_size().is_none());
    frames.advance(FRAME_LENGTH_MS);
    assert!(frames.current().is_none());
}
