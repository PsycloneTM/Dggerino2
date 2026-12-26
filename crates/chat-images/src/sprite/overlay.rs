// SPDX-License-Identifier: MIT
//! Overlays (the `::before` / `::after` of an emote): text, box shadows, a transform, and the
//! canvas they are drawn on. C++ `drawOverlay`, `drawOuterShadow`, `drawInsetShadow`,
//! `composeFrame`.

use emote_css::{RectF, SpriteFilterKind, SpriteOverlay, SpriteShadow, SpriteSheetSpec};

use super::text::{OverlayTextRenderer, TextCanvas, overlay_font, wrap_text};
use super::{Raster, blur_image, dim, draw_affine, filter_raster};

/// The largest layer an overlay is drawn into (bytes); bigger ones are skipped. The size comes
/// from a stylesheet.
const MAX_LAYER_BYTES: usize = 128 << 20;

/// `rgba` (r, g, b in 0..255, a in 0..1) as bytes (C++ `toQColor`/`toByte255`).
fn qcolor(rgba: &[f64; 4]) -> [u8; 4] {
    let byte = |v: f64| {
        if v.is_nan() {
            0
        } else {
            v.clamp(0.0, 255.0).round() as u8
        }
    };
    [
        byte(rgba[0]),
        byte(rgba[1]),
        byte(rgba[2]),
        byte(rgba[3] * 255.0),
    ]
}

/// How much of pixel `i` lies in `lo..hi`.
fn span_coverage(lo: f64, hi: f64, i: usize) -> f64 {
    (hi.min(i as f64 + 1.0) - lo.max(i as f64)).clamp(0.0, 1.0)
}

/// The pixel range a rectangle can touch, clamped to `0..limit`.
fn pixel_range(lo: f64, hi: f64, limit: usize) -> std::ops::Range<usize> {
    if lo.is_nan() || hi.is_nan() {
        return 0..0;
    }
    let a = lo.floor().clamp(0.0, limit as f64) as usize;
    let b = (hi.ceil() + 1.0).clamp(0.0, limit as f64) as usize;
    a..b.max(a)
}

/// Calls `f(index of the pixel, coverage)` for every pixel the (anti-aliased) rectangle touches.
fn for_rect_pixels(image: &Raster, rect: &RectF, mut f: impl FnMut(usize, f64)) {
    let (x1, y1) = (rect.x + rect.w, rect.y + rect.h);
    for y in pixel_range(rect.y, y1, image.h) {
        let cy = span_coverage(rect.y, y1, y);
        if cy <= 0.0 {
            continue;
        }
        for x in pixel_range(rect.x, x1, image.w) {
            let cx = span_coverage(rect.x, x1, x);
            if cx > 0.0 {
                f((y * image.w + x) * 4, cx * cy);
            }
        }
    }
}

/// `drawRect` with a solid brush, source-over, on premultiplied pixels.
fn fill_rect(image: &mut Raster, rect: &RectF, color: [u8; 4]) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let a = f64::from(color[3]) / 255.0;
    let premul = [
        f64::from(color[0]) * a,
        f64::from(color[1]) * a,
        f64::from(color[2]) * a,
        f64::from(color[3]),
    ];
    let mut touched = Vec::new();
    for_rect_pixels(image, rect, |at, cov| touched.push((at, cov)));
    for (at, cov) in touched {
        let s_alpha = premul[3] * cov / 255.0;
        for (c, d) in premul.iter().zip(&mut image.data[at..at + 4]) {
            let out = c * cov + f64::from(*d) * (1.0 - s_alpha);
            *d = out.round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// `CompositionMode_DestinationOut` with an opaque rectangle: what the rectangle covers goes.
fn erase_rect(image: &mut Raster, rect: &RectF) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let mut touched = Vec::new();
    for_rect_pixels(image, rect, |at, cov| touched.push((at, cov)));
    for (at, cov) in touched {
        for d in &mut image.data[at..at + 4] {
            *d = (f64::from(*d) * (1.0 - cov)).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// `CompositionMode_DestinationIn` with an opaque rectangle: only what the rectangle covers stays.
fn keep_inside_rect(image: &mut Raster, rect: &RectF) {
    let (x1, y1) = (rect.x + rect.w, rect.y + rect.h);
    for y in 0..image.h {
        let cy = if rect.h > 0.0 {
            span_coverage(rect.y, y1, y)
        } else {
            0.0
        };
        for x in 0..image.w {
            let cx = if rect.w > 0.0 {
                span_coverage(rect.x, x1, x)
            } else {
                0.0
            };
            let cov = cx * cy;
            if cov >= 1.0 {
                continue;
            }
            let at = (y * image.w + x) * 4;
            for d in &mut image.data[at..at + 4] {
                *d = (f64::from(*d) * cov).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Source-over of the premultiplied `src` on the premultiplied `dst`, with `src`'s top-left at
/// (`ox`, `oy`). What falls outside of `dst` is lost.
pub(super) fn over(dst: &mut Raster, src: &Raster, ox: i32, oy: i32) {
    for y in 0..src.h {
        let ty = i64::from(oy) + y as i64;
        if ty < 0 || ty >= dst.h as i64 {
            continue;
        }
        for x in 0..src.w {
            let tx = i64::from(ox) + x as i64;
            if tx < 0 || tx >= dst.w as i64 {
                continue;
            }
            let s = (y * src.w + x) * 4;
            let sa = u32::from(src.data[s + 3]);
            if sa == 0 {
                continue;
            }
            let d = (ty as usize * dst.w + tx as usize) * 4;
            let inv = 255 - sa;
            for c in 0..4 {
                let out = u32::from(src.data[s + c]) * 255 + u32::from(dst.data[d + c]) * inv;
                dst.data[d + c] = ((out + 127) / 255).min(255) as u8;
            }
        }
    }
}

/// A shadow that falls outside of `rect` (CSS never draws it below the box).
fn draw_outer_shadow(target: &mut Raster, rect: &RectF, s: &SpriteShadow) {
    let shape = RectF {
        x: rect.x + s.x - s.spread,
        y: rect.y + s.y - s.spread,
        w: rect.w + 2.0 * s.spread,
        h: rect.h + 2.0 * s.spread,
    };
    if shape.w <= 0.0 || shape.h <= 0.0 {
        return;
    }
    let mut mask = Raster::transparent(target.w, target.h);
    fill_rect(&mut mask, &shape, qcolor(&s.rgba));
    blur_image(&mut mask, s.blur / 2.0);
    erase_rect(&mut mask, rect);
    over(target, &mask, 0, 0);
}

/// A shadow inside of `rect`: what is left of the box when its shifted and shrunk copy is taken
/// away.
fn draw_inset_shadow(target: &mut Raster, rect: &RectF, s: &SpriteShadow) {
    let mut mask = Raster::transparent(target.w, target.h);
    fill_rect(&mut mask, rect, qcolor(&s.rgba));
    let hole = RectF {
        x: rect.x + s.x + s.spread,
        y: rect.y + s.y + s.spread,
        w: rect.w - 2.0 * s.spread,
        h: rect.h - 2.0 * s.spread,
    };
    if hole.w > 0.0 && hole.h > 0.0 {
        erase_rect(&mut mask, &hole);
    }
    blur_image(&mut mask, s.blur / 2.0);
    // the blur spreads outwards, too: only what is inside of the box stays
    keep_inside_rect(&mut mask, rect);
    over(target, &mask, 0, 0);
}

/// `QRectF::united` / `intersected` for the layer area (no null rectangles are involved).
fn union(a: &RectF, b: &RectF) -> RectF {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
    RectF {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

fn intersection(a: &RectF, b: &RectF) -> Option<RectF> {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = ((a.x + a.w).min(b.x + b.w), (a.y + a.h).min(b.y + b.h));
    (x1 > x0 && y1 > y0).then_some(RectF {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// Draws one overlay on `target` (premultiplied). The emote's box is `target` without `pad`
/// pixels on every side. Whatever sticks out of `target` is lost.
fn draw_overlay(
    target: &mut Raster,
    o: &SpriteOverlay,
    pad: usize,
    text: Option<&dyn OverlayTextRenderer>,
) {
    let (box_w, box_h) = ((target.w - 2 * pad) as f64, (target.h - 2 * pad) as f64);
    let font = overlay_font(o);
    // without a renderer the text is left out; the shadows are still drawn
    let renderer = if o.text.is_empty() { None } else { text };
    let metrics = renderer.map(|r| r.metrics(&font));
    let line_height = if o.line_height_px > 0.0 {
        o.line_height_px
    } else {
        metrics.map_or(0.0, |m| m.height)
    };

    let mut lines: Vec<String> = Vec::new();
    let mut text_width = 0.0f64;
    if let Some(renderer) = renderer {
        lines = match o.width {
            Some(width) => wrap_text(renderer, &font, &o.text, width),
            None => vec![o.text.clone()],
        };
        for line in &lines {
            text_width = text_width.max(renderer.advance(&font, line));
        }
    }
    let element_w = o.width.unwrap_or(text_width);
    let element_h = o.height.unwrap_or(lines.len() as f64 * line_height);

    // absolute positioning against the box; `auto` on both sides is the top-left corner
    let x = match (o.left, o.right) {
        (Some(left), _) => left,
        (None, Some(right)) => box_w - right - element_w,
        (None, None) => 0.0,
    };
    let y = match (o.top, o.bottom) {
        (Some(top), _) => top,
        (None, Some(bottom)) => box_h - bottom - element_h,
        (None, None) => 0.0,
    };
    // from the box to the target
    let (x, y) = (x + pad as f64, y + pad as f64);
    if ![x, y, element_w, element_h].iter().all(|v| v.is_finite()) {
        return;
    }

    // The element is drawn into a layer of its own (so that the transform moves its shadows
    // too), which has to be big enough for it wherever it lies and for the blur of its shadows.
    let mut reach = 2.0f64;
    for shadow in &o.shadows {
        reach = reach.max(
            shadow.blur * 1.5 + shadow.spread.abs() + shadow.x.abs().max(shadow.y.abs()) + 2.0,
        );
    }
    for filter in &o.filters {
        if filter.kind == SpriteFilterKind::DropShadow {
            reach = reach.max(
                filter.shadow_blur * 1.5 + filter.shadow_x.abs().max(filter.shadow_y.abs()) + 2.0,
            );
        }
    }
    let reach = if reach.is_nan() { 2.0 } else { reach.min(64.0) };
    let element_area = RectF {
        x: x - reach,
        y: y - reach,
        w: element_w + 2.0 * reach,
        h: element_h + 2.0 * reach,
    };
    let own_box = RectF {
        x: 0.0,
        y: 0.0,
        w: target.w as f64,
        h: target.h as f64,
    };
    let limit = RectF {
        x: -256.0,
        y: -256.0,
        w: target.w as f64 + 512.0,
        h: target.h as f64 + 512.0,
    };
    let Some(area) = intersection(&union(&own_box, &element_area), &limit) else {
        return;
    };
    let origin = (area.x.floor() as i32, area.y.floor() as i32);
    let size = (
        (area.x + area.w).ceil() as i32 - origin.0,
        (area.y + area.h).ceil() as i32 - origin.1,
    );
    if size.0 <= 0 || size.1 <= 0 || dim(size.0) * dim(size.1) * 4 > MAX_LAYER_BYTES {
        return;
    }

    let mut layer = Raster::transparent(dim(size.0), dim(size.1));
    let rect = RectF {
        x: x - f64::from(origin.0),
        y: y - f64::from(origin.1),
        w: element_w,
        h: element_h,
    };
    for shadow in o.shadows.iter().rev().filter(|s| !s.inset) {
        draw_outer_shadow(&mut layer, &rect, shadow);
    }
    for shadow in o.shadows.iter().rev().filter(|s| s.inset) {
        draw_inset_shadow(&mut layer, &rect, shadow);
    }
    if let (Some(renderer), Some(metrics)) = (renderer, metrics) {
        let color = qcolor(&o.color);
        let (w, h) = (layer.w, layer.h);
        let mut canvas = TextCanvas {
            width: w,
            height: h,
            data: &mut layer.data,
        };
        for (i, line) in lines.iter().enumerate() {
            let baseline = rect.y
                + i as f64 * line_height
                + (line_height - metrics.height) / 2.0
                + metrics.ascent;
            renderer.draw(&font, line, color, &mut canvas, rect.x, baseline);
        }
    }

    if !o.filters.is_empty() {
        layer = filter_raster(&layer.straightened(), &o.filters).premultiplied();
    }

    let origin_x = x + if o.origin_x_percent {
        o.origin_x * element_w / 100.0
    } else {
        o.origin_x
    };
    let origin_y = y + if o.origin_y_percent {
        o.origin_y * element_h / 100.0
    } else {
        o.origin_y
    };
    // p' = M (p - origin) + origin, with p in target coordinates = layer pixel + layer origin
    let [a, b, c, d, e, f] = o.matrix;
    let e2 = e + origin_x - (a * origin_x + c * origin_y);
    let f2 = f + origin_y - (b * origin_x + d * origin_y);
    let (lx, ly) = (f64::from(origin.0), f64::from(origin.1));
    let matrix = [a, b, c, d, a * lx + c * ly + e2, b * lx + d * ly + f2];
    draw_affine(target, &layer, matrix, o.opacity);
}

/// A frame with its overlays on it, on its canvas (C++ `composeFrame`). `frame` and the result
/// are straight pixels.
pub(super) fn compose_frame(
    frame: Raster,
    spec: &SpriteSheetSpec,
    overlays: Option<&[SpriteOverlay]>,
    text: Option<&dyn OverlayTextRenderer>,
) -> Raster {
    let overlays = overlays.filter(|o| !o.is_empty());
    if spec.canvas_size.is_empty() && overlays.is_none() {
        return frame;
    }
    let (canvas_w, canvas_h) = if spec.canvas_size.is_empty() {
        (frame.w, frame.h)
    } else {
        (dim(spec.canvas_size.w), dim(spec.canvas_size.h))
    };
    let mut canvas = Raster::transparent(canvas_w, canvas_h);
    // (a frame cut out of the sheet is the canvas already)
    let (ox, oy) = if spec.canvas_from_sheet {
        (0, 0)
    } else {
        (spec.canvas_image_pos.x, spec.canvas_image_pos.y)
    };
    let frame = frame.premultiplied();
    // The pieces with a negative `z-index` go under the picture, the others over it.
    for behind in [true, false] {
        if !behind {
            over(&mut canvas, &frame, ox, oy);
        }
        let Some(overlays) = overlays else {
            continue;
        };
        // The overlays are laid out against the emote's box. That is the canvas, except for the
        // room around it (`frame` is padded then), which they may reach into.
        let pad = if spec.canvas_size.is_empty() {
            dim(spec.glow_margin)
        } else {
            0
        };
        if canvas_w > 2 * pad && canvas_h > 2 * pad {
            let mut layer = Raster::transparent(canvas_w, canvas_h);
            for overlay in overlays.iter().filter(|overlay| overlay.behind == behind) {
                draw_overlay(&mut layer, overlay, pad, text);
            }
            if spec.canvas_mirror {
                mirror_horizontally(&mut layer);
            }
            over(&mut canvas, &layer, 0, 0);
        }
    }
    canvas.straightened()
}

fn mirror_horizontally(image: &mut Raster) {
    for row in image.data.chunks_exact_mut(image.w * 4) {
        let mut left = 0;
        let mut right = image.w;
        while left + 1 < right {
            right -= 1;
            for c in 0..4 {
                row.swap(left * 4 + c, right * 4 + c);
            }
            left += 1;
        }
    }
}

/// Whether `overlays` has text that needs a renderer.
pub(super) fn needs_text_renderer(spec: &SpriteSheetSpec) -> bool {
    spec.overlays
        .iter()
        .flatten()
        .chain(&spec.rest_overlays)
        .any(|o| !o.text.is_empty())
}
