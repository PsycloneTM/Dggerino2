// SPDX-License-Identifier: MIT
//! Pixel-level APNG parity tests using the original C++ test fixtures.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chat_images::{DecodeOptions, decode_apng, decode_image, is_apng};

fn assert_apng_fixture(
    input: &[u8],
    expected_straight_rgba: &[u8],
    expected_durations: &[u32],
    expected_size: (u32, u32),
) {
    let decoded = decode_apng(input, u64::MAX).expect("fixture should decode");
    assert_eq!((decoded.width, decoded.height), expected_size);
    assert_eq!(decoded.frames.len(), expected_durations.len());
    assert_eq!(
        expected_straight_rgba.len(),
        expected_size.0 as usize * expected_size.1 as usize * 4 * expected_durations.len()
    );

    for (index, (frame, expected_duration)) in
        decoded.frames.iter().zip(expected_durations).enumerate()
    {
        assert_eq!(
            frame.duration_ms, *expected_duration,
            "frame {index} duration"
        );
        let start = index * expected_size.0 as usize * expected_size.1 as usize * 4;
        let end = start + expected_size.0 as usize * expected_size.1 as usize * 4;
        let mut expected = expected_straight_rgba[start..end].to_vec();
        for px in expected.as_chunks_mut::<4>().0 {
            let alpha = u16::from(px[3]);
            for channel in &mut px[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        assert_eq!(frame.rgba_premultiplied, expected, "frame {index} pixels");
    }
}

#[test]
fn apng_disposal_none_matches_cpp_pixels() {
    assert_apng_fixture(
        include_bytes!("../../../fixtures/inline/apng/kNone.bin"),
        include_bytes!("fixtures/kNoneFrames.rgba"),
        &[50, 60, 70, 100, 100],
        (10, 8),
    );
}

#[test]
fn apng_disposal_background_and_over_blend_match_cpp_pixels() {
    assert_apng_fixture(
        include_bytes!("../../../fixtures/inline/apng/kBackgroundOver.bin"),
        include_bytes!("fixtures/kBackgroundOverFrames.rgba"),
        &[40, 40, 40, 40],
        (10, 8),
    );
}

#[test]
fn apng_disposal_previous_matches_cpp_pixels() {
    assert_apng_fixture(
        include_bytes!("../../../fixtures/inline/apng/kPrevious.bin"),
        include_bytes!("fixtures/kPreviousFrames.rgba"),
        &[30, 30, 30, 30],
        (10, 8),
    );
}

#[test]
fn apng_palette_frames_match_cpp_pixels() {
    assert_apng_fixture(
        include_bytes!("../../../fixtures/inline/apng/kPalette.bin"),
        include_bytes!("fixtures/kPaletteFrames.rgba"),
        &[80, 80, 80],
        (10, 8),
    );
}

#[test]
fn apng_detection_and_memory_limit_are_checked() {
    let fixture = include_bytes!("../../../fixtures/inline/apng/kNone.bin");
    assert!(is_apng(fixture));
    assert!(!is_apng(b"not a png"));
    assert!(decode_apng(b"not a png", 1024).is_err());
    assert!(decode_apng(&fixture[..fixture.len() - 8], 1024).is_err());

    // 10 * 8 pixels * 4 bytes * 5 frames = 1600 bytes.
    assert!(decode_apng(fixture, 1599).is_err());
    assert!(decode_apng(fixture, 1600).is_ok());
}

#[test]
fn generic_image_decoder_reads_static_png_and_enforces_ram_limit() {
    let rgb = include_bytes!("rgb.png");
    let decoded = decode_image(rgb, DecodeOptions::default()).unwrap();
    assert_eq!(decoded.native_size, (8, 8));
    assert_eq!(decoded.frames.len(), 1);
    assert_eq!(decoded.frames[0].bitmap.size(), (8, 8));
    assert_eq!(decoded.frames[0].bitmap.data().len(), 8 * 8 * 4);

    let too_small = DecodeOptions {
        auto_scale: None,
        max_bytes: 8 * 8 * 4 - 1,
    };
    assert!(decode_image(rgb, too_small).is_err());
}

#[test]
fn generic_image_decoder_keeps_alpha_premultiplied() {
    let rgba = include_bytes!("rgba_alpha.png");
    let decoded = decode_image(rgba, DecodeOptions::default()).unwrap();
    assert_eq!(decoded.native_size, (8, 8));
    assert_eq!(decoded.frames.len(), 1);
    for px in decoded.frames[0].bitmap.data().as_chunks::<4>().0 {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }
}
