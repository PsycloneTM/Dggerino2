// SPDX-License-Identifier: MIT
//! Committed tests for image decoding, emoji replacement and sprite-sheet slicing.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chat_images::{Bitmap, DecodeOptions, Emojis, decode_image, slice_sprite_sheet};
use emote_css::{Point, Size, SpriteSheetSpec};
use image::ImageReader;
use std::io::Cursor;

fn expected_premultiplied_png(bytes: &[u8]) -> Vec<u8> {
    let image = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap()
        .to_rgba8();
    let mut pixels = image.into_raw();
    for px in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(px[3]);
        for channel in &mut px[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    pixels
}

#[test]
fn static_rgb_and_rgba_images_match_committed_expected_pngs() {
    let rgb = decode_image(include_bytes!("rgb.png"), DecodeOptions::default()).unwrap();
    assert_eq!(rgb.native_size, (8, 8));
    assert_eq!(rgb.frames.len(), 1);
    assert_eq!(
        rgb.frames[0].bitmap.data(),
        expected_premultiplied_png(include_bytes!("rgb.expected.png"))
    );

    let rgba = decode_image(include_bytes!("rgba_alpha.png"), DecodeOptions::default()).unwrap();
    assert_eq!(rgba.native_size, (8, 8));
    assert_eq!(rgba.frames.len(), 1);
    assert_eq!(
        rgba.frames[0].bitmap.data(),
        expected_premultiplied_png(include_bytes!("rgba_alpha.expected.png"))
    );
}

#[test]
fn still_image_ram_limit_is_applied_before_decoding() {
    let options = DecodeOptions {
        auto_scale: None,
        max_bytes: 8 * 8 * 4 - 1,
    };
    assert!(decode_image(include_bytes!("rgb.png"), options).is_err());
}

#[test]
fn sprite_sheet_slicing_preserves_offsets_and_animation_durations() {
    // Four opaque pixels: red, green, blue, white.
    let sheet = Bitmap::new(
        4,
        1,
        vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    )
    .unwrap();
    let spec = SpriteSheetSpec {
        frame_size: Size::new(2, 1),
        offsets: vec![Point::new(0, 0), Point::new(2, 0)],
        durations_ms: vec![40, 80],
        ..SpriteSheetSpec::default()
    };
    let frames = slice_sprite_sheet(&sheet, &spec, 1024);
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].image.size(), (2, 1));
    assert_eq!(frames[0].image.data(), &[255, 0, 0, 255, 0, 255, 0, 255]);
    assert_eq!(frames[0].duration_ms, 40);
    assert_eq!(
        frames[1].image.data(),
        &[0, 0, 255, 255, 255, 255, 255, 255]
    );
    assert_eq!(frames[1].duration_ms, 80);
}

#[test]
fn sprite_sheet_clamps_frames_to_the_animation_clock_resolution() {
    let sheet = Bitmap::new(1, 1, vec![10, 20, 30, 255]).unwrap();
    let spec = SpriteSheetSpec {
        frame_size: Size::new(1, 1),
        offsets: vec![Point::new(0, 0)],
        durations_ms: vec![1],
        ..SpriteSheetSpec::default()
    };
    let frames = slice_sprite_sheet(&sheet, &spec, 1024);
    assert_eq!(frames.len(), 1);
    // a single frame is static, as in the C++ sliceSpriteSheet()
    assert_eq!(frames[0].duration_ms, 0);

    let animated = SpriteSheetSpec {
        offsets: vec![Point::new(0, 0); 2],
        durations_ms: vec![1, 1],
        ..spec
    };
    let frames = slice_sprite_sheet(&sheet, &animated, 1024);
    assert_eq!(frames.len(), 2);
    assert!(frames.iter().all(|f| f.duration_ms == 20));
}

#[test]
fn embedded_emoji_table_replaces_short_codes_with_context_boundaries() {
    let emojis = Emojis::embedded().unwrap();
    assert_eq!(
        emojis.replace_short_codes("hello :JOY: :thumbsup:!"),
        "hello 😂 👍!"
    );
    // A short code adjacent to a word character is not replaced (C++ negative lookbehind/ahead).
    assert_eq!(emojis.replace_short_codes("x:joy: :joy:x"), "x:joy: :joy:x");
    assert!(emojis.by_short_code("joy").is_some());
    assert!(emojis.by_short_code("does_not_exist").is_none());
}
