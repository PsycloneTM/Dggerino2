// SPDX-License-Identifier: MIT
//! The scrolling rainbow of destiny.gg nicks with a rainbow flair
//! (`providers/dgg/DggRainbowPaint.cpp`).
//!
//! GPUI draws text in one colour, so the nick is painted once for every narrow strip of it,
//! clipped to the strip and in the gradient's colour there.

use std::{sync::LazyLock, time::Instant};

use gpui::{
    App, Bounds, ContentMask, Font, GLYPH_TAGS, Pixels, ShapedLine, SharedString, TextAlign,
    TextRun, Window, point, px, size,
};

/// `animation: move 3s linear infinite` of the site.
const CYCLE_SECONDS: f64 = 3.0;
/// The width of a strip in device pixels.
const STRIP_PIXELS: f32 = 2.0;
/// `hsl(0, 100%, 65%)`, `hsl(45, …)` and so on, once around the hue wheel.
const STOPS: [[u8; 3]; 8] = [
    [255, 77, 77],
    [255, 211, 77],
    [166, 255, 77],
    [77, 255, 122],
    [77, 255, 255],
    [77, 122, 255],
    [166, 77, 255],
    [255, 77, 211],
];

/// All nicks share one clock, so every rainbow is in step.
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// The colour `t` periods along the gradient.
fn color_at(t: f32) -> gpui::Rgba {
    let along = t.rem_euclid(1.0) * STOPS.len() as f32;
    let index = along.floor() as usize;
    let mix = along.fract();
    let from = STOPS[index % STOPS.len()];
    let to = STOPS[(index + 1) % STOPS.len()];
    let channel = |i: usize| {
        let (from, to) = (f32::from(from[i]), f32::from(to[i]));
        (from + (to - from) * mix) / 255.0
    };
    gpui::Rgba {
        r: channel(0),
        g: channel(1),
        b: channel(2),
        a: 1.0,
    }
}

/// Where along the rainbow a strip is, as the tag of its glyphs.
fn tag(along: f32) -> u32 {
    (along.rem_euclid(1.0) * GLYPH_TAGS as f32) as u32
}

/// How far the rainbow has scrolled, in periods.
fn phase() -> f32 {
    (START.elapsed().as_secs_f64() % CYCLE_SECONDS / CYCLE_SECONDS) as f32
}

/// The colour now of the glyphs [`paint`] painted with a tag.
pub(crate) fn recolor() -> impl Fn(u32) -> gpui::Hsla {
    let phase = phase();
    move |tag| color_at(tag as f32 / GLYPH_TAGS as f32 - phase).into()
}

fn shape(
    text: SharedString,
    font: &Font,
    font_size: Pixels,
    color: gpui::Rgba,
    window: &Window,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: font.clone(),
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, font_size, &[run], None)
}

/// Paints the nick `text` into `area` in the rainbow, as it is at this moment.
pub(crate) fn paint(
    text: &SharedString,
    font: &Font,
    font_size: Pixels,
    area: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    // One rainbow period is the width of the nick itself. The colon of a chat line ("nick:")
    // doesn't stretch it, it just continues the pattern.
    let name = match text.strip_suffix(':') {
        Some(name) if !name.is_empty() => SharedString::from(name.to_owned()),
        _ => text.clone(),
    };
    let period = f32::from(shape(name, font, font_size, color_at(0.0), window).width()).max(1.0);
    let phase = phase();

    // Strips begin on device pixels, so that there is no seam between two of them. One more at
    // each side takes the antialiasing that reaches beyond the text.
    let pixel = 1.0 / window.scale_factor();
    let step = STRIP_PIXELS * pixel;
    let left = f32::from(area.origin.x);
    let start = (left / pixel).floor() * pixel - pixel;
    let end = left + f32::from(area.size.width) + pixel;
    let strips = ((end - start) / step).ceil() as u32;

    for strip in 0..strips {
        let x = start + strip as f32 * step;
        let along = (x + step / 2.0 - left) / period;
        let color = color_at(along - phase);
        let line = shape(text.clone(), font, font_size, color, window);
        let bounds = Bounds::new(
            point(px(x), area.origin.y),
            size(px(step), area.size.height),
        );
        let painted = window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.with_glyph_tag(tag(along), |window| {
                line.paint(
                    area.origin,
                    area.size.height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
            })
        });
        if let Err(error) = painted {
            tracing::warn!(%error, "could not paint a rainbow nick");
            return;
        }
    }
}
