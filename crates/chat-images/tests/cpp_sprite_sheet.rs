// SPDX-License-Identifier: MIT
//! C++ `tests/src/SpriteSheet.cpp`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chat_images::{Bitmap, SpriteFrame, slice_sprite_sheet};
use emote_css::{Point, Size, SpriteColorFilter, SpriteFilterKind, SpriteSheetSpec};

const PLENTY: u64 = 16 * 1024 * 1024;

/// `columns` frames in a row; frame `i` is filled with (10 * (i + 1), 20, 30).
fn sheet(columns: u32, w: u32, h: u32) -> Bitmap {
    let mut data = Vec::new();
    for _ in 0..h {
        for i in 0..columns {
            for _ in 0..w {
                data.extend_from_slice(&[10 * (i as u8 + 1), 20, 30, 255]);
            }
        }
    }
    Bitmap::new(columns * w, h, data).unwrap()
}

fn spec(w: i32, h: i32, offsets: &[(i32, i32)], duration_ms: i32) -> SpriteSheetSpec {
    SpriteSheetSpec {
        frame_size: Size { w, h },
        offsets: offsets.iter().map(|&(x, y)| Point { x, y }).collect(),
        durations_ms: vec![duration_ms; offsets.len()],
        ..SpriteSheetSpec::default()
    }
}

fn filter(kind: SpriteFilterKind, amount: f64) -> SpriteColorFilter {
    SpriteColorFilter {
        kind,
        amount,
        ..SpriteColorFilter::default()
    }
}

/// The pixel at (x, y) with straight alpha, like `QImage::pixel`.
fn pixel(frame: &SpriteFrame, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * frame.image.width() + x) * 4) as usize;
    let [r, g, b, a]: [u8; 4] = frame.image.data()[at..at + 4].try_into().unwrap();
    let straight = |c: u8| {
        if a == 0 {
            0
        } else {
            ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
        }
    };
    [straight(r), straight(g), straight(b), a]
}

#[test]
fn cuts_the_frames_in_play_order() {
    let spec = spec(4, 2, &[(8, 0), (0, 0), (4, 0)], 100);
    let frames = slice_sprite_sheet(&sheet(3, 4, 2), &spec, PLENTY);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0].image.size(), (4, 2));
    assert_eq!(pixel(&frames[0], 0, 0)[0], 30);
    assert_eq!(pixel(&frames[1], 3, 1)[0], 10);
    assert_eq!(pixel(&frames[2], 2, 0), [20, 20, 30, 255]);
}

#[test]
fn keeps_durations_but_not_below_the_clock_resolution() {
    let mut spec = spec(4, 2, &[(0, 0), (4, 0)], 100);
    spec.durations_ms = vec![100, 5];
    let frames = slice_sprite_sheet(&sheet(2, 4, 2), &spec, PLENTY);
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].duration_ms, 100);
    assert_eq!(frames[1].duration_ms, 20);
}

#[test]
fn a_single_frame_has_no_duration() {
    let spec = spec(4, 2, &[(4, 0)], 0);
    let frames = slice_sprite_sheet(&sheet(2, 4, 2), &spec, PLENTY);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].duration_ms, 0);
    assert_eq!(pixel(&frames[0], 0, 0)[0], 20);
}

#[test]
fn what_is_outside_of_the_sheet_is_transparent() {
    let spec = spec(4, 2, &[(10, 0)], 100);
    let frames = slice_sprite_sheet(&sheet(3, 4, 2), &spec, PLENTY);
    assert_eq!(frames.len(), 1);
    let alpha: Vec<u8> = (0..4).map(|x| pixel(&frames[0], x, 0)[3]).collect();
    assert_eq!(alpha, [255, 255, 0, 0]);
}

#[test]
fn an_image_that_is_too_big_is_reduced_to_its_first_frame() {
    let spec = spec(4, 2, &[(0, 0), (4, 0), (8, 0)], 100);
    let frames = slice_sprite_sheet(&sheet(3, 4, 2), &spec, 64);
    assert_eq!(frames.len(), 1);
    assert_eq!(pixel(&frames[0], 0, 0)[0], 10);
}

#[test]
fn nothing_comes_out_of_bad_input() {
    let good = spec(4, 2, &[(0, 0)], 100);
    let empty = Bitmap::new(0, 0, Vec::new()).unwrap();
    assert!(slice_sprite_sheet(&empty, &good, PLENTY).is_empty());

    let sheet = sheet(1, 4, 2);
    assert!(slice_sprite_sheet(&sheet, &spec(0, 2, &[(0, 0)], 100), PLENTY).is_empty());
    assert!(slice_sprite_sheet(&sheet, &spec(4, 2, &[], 100), PLENTY).is_empty());

    let mut mismatched = spec(4, 2, &[(0, 0), (4, 0)], 100);
    mismatched.durations_ms.pop();
    assert!(!mismatched.is_valid());
    assert!(slice_sprite_sheet(&sheet, &mismatched, PLENTY).is_empty());
}

fn filtered_pixel(kind: SpriteFilterKind, amount: f64) -> [u8; 4] {
    let mut spec = spec(2, 2, &[(0, 0)], 0);
    spec.filters.push(filter(kind, amount));
    let frames = slice_sprite_sheet(&sheet(1, 2, 2), &spec, PLENTY);
    assert_eq!(frames.len(), 1);
    pixel(&frames[0], 0, 0)
}

#[test]
fn invert_flips_the_colours_but_not_the_alpha() {
    assert_eq!(
        filtered_pixel(SpriteFilterKind::Invert, 1.0),
        [245, 235, 225, 255]
    );
}

#[test]
fn opacity_only_touches_the_alpha() {
    assert_eq!(
        filtered_pixel(SpriteFilterKind::Opacity, 0.5),
        [10, 20, 30, 128]
    );
}

#[test]
fn brightness_scales_and_clamps() {
    assert_eq!(
        filtered_pixel(SpriteFilterKind::Brightness, 20.0),
        [200, 255, 255, 255]
    );
}

#[test]
fn the_cache_key_tells_specs_apart() {
    let a = spec(4, 2, &[(0, 0), (4, 0)], 100);
    assert_eq!(a.cache_key(), a.clone().cache_key());
    assert_eq!(a, a.clone());

    let mut other_offset = a.clone();
    other_offset.offsets[1] = Point { x: 8, y: 0 };
    assert_ne!(a.cache_key(), other_offset.cache_key());

    let mut other_duration = a.clone();
    other_duration.durations_ms[0] = 50;
    assert_ne!(a.cache_key(), other_duration.cache_key());

    let mut filtered = a.clone();
    filtered.filters.push(filter(SpriteFilterKind::Sepia, 1.0));
    assert_ne!(a.cache_key(), filtered.cache_key());
    assert_ne!(a, filtered);
}

#[test]
fn a_limited_animation_ends_with_its_rest_frame() {
    let mut spec = spec(2, 2, &[(0, 0), (2, 0), (4, 0)], 100);
    spec.loop_count = 2;
    spec.rest_offset = Point { x: 6, y: 0 };
    assert!(spec.plays_once());
    let frames = slice_sprite_sheet(&sheet(4, 2, 2), &spec, PLENTY);
    assert_eq!(frames.len(), 4);
    assert_eq!(pixel(&frames[0], 0, 0)[0], 10);
    assert_eq!(pixel(&frames[2], 0, 0)[0], 30);
    assert_eq!(pixel(&frames[3], 0, 0)[0], 40);
    assert_eq!(frames[3].duration_ms, 0);
}

#[test]
fn a_looping_animation_has_no_rest_frame() {
    let spec = spec(2, 2, &[(0, 0), (2, 0)], 100);
    assert!(!spec.plays_once());
    assert_eq!(slice_sprite_sheet(&sheet(3, 2, 2), &spec, PLENTY).len(), 2);
}

#[test]
fn the_cache_key_knows_about_plays_and_instances() {
    let a = spec(2, 2, &[(0, 0), (2, 0)], 100);
    let mut b = a.clone();
    assert_eq!(a.cache_key(), b.cache_key());
    b.loop_count = 2;
    assert_ne!(a.cache_key(), b.cache_key());
    let mut c = b.clone();
    c.instance_id = 1;
    assert_ne!(b.cache_key(), c.cache_key());
}

#[test]
fn drop_shadow_puts_a_glow_into_the_room_around_the_frame() {
    let mut spec = spec(6, 6, &[(0, 0)], 100);
    spec.glow_margin = 4;
    spec.filters.push(SpriteColorFilter {
        kind: SpriteFilterKind::DropShadow,
        shadow_blur: 4.0,
        shadow_rgba: [255.0, 0.0, 0.0, 1.0],
        ..SpriteColorFilter::default()
    });
    let frames = slice_sprite_sheet(&sheet(1, 6, 6), &spec, PLENTY);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].image.size(), (14, 14));
    assert_eq!(pixel(&frames[0], 7, 7)[0], 10);
    let glow = pixel(&frames[0], 3, 7);
    assert!(glow[3] > 0);
    assert!(glow[0] > 200);
    assert!(pixel(&frames[0], 0, 0)[3] <= 2);
    let margins = spec.canvas_margins();
    assert_eq!(
        (margins.left, margins.top, margins.right, margins.bottom),
        (4, 4, 4, 4)
    );
}
