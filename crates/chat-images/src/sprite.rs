// SPDX-License-Identifier: MIT
//! The image side of `messages/SpriteSheet.cpp`: cutting the frames of a [`SpriteSheetSpec`] out
//! of a sheet and drawing CSS filters, poses and glows on them.
//!
//! The plain data (`SpriteSheetSpec`, `SpritePose`, ...) lives in `emote-css`.
//!
//! Implemented: [`slice_sprite_sheet`] (offsets, tiling, rest frame, memory cap, 20 ms minimum
//! duration, glow margin, canvas), [`apply_sprite_filters`] (colour functions and
//! `drop-shadow()`), [`apply_sprite_pose`] (filters, polygon clip, opacity, affine transform),
//! [`pad_sprite_frame`].
//!
//! Also implemented: overlays (`::before`/`::after` text, box shadows, transform; the text is
//! drawn by an [`OverlayTextRenderer`] the application installs), image layers and the radial
//! mask ([`compose_image_layers_bitmap`]), and the canvas mirror.

mod layers;
mod overlay;
mod text;

pub use layers::compose_image_layers_bitmap;
pub use text::{OverlayFont, OverlayTextRenderer, TextCanvas, TextMetrics, overlay_font};

use std::sync::atomic::{AtomicBool, Ordering};

use emote_css::{SpriteColorFilter, SpriteFilterKind, SpriteOverlay, SpritePose, SpriteSheetSpec};

use crate::bitmap::Bitmap;

/// The animation clock ticks every 20 ms, so shorter frames can't be shown.
const MIN_FRAME_DURATION_MS: i32 = 20;

/// One frame of a sliced sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteFrame {
    /// The pixels (premultiplied RGBA8, like every [`Bitmap`]).
    pub image: Bitmap,
    /// How long the frame is shown, in ms. 0 for a still image and for the rest frame.
    pub duration_ms: u32,
}

/// A plain RGBA8 buffer. Whether it is premultiplied is stated by each function using it.
#[derive(Debug, Clone)]
struct Raster {
    w: usize,
    h: usize,
    data: Vec<u8>,
}

impl Raster {
    fn transparent(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            data: vec![0; w * h * 4],
        }
    }

    /// Straight (not premultiplied) pixels from a premultiplied bitmap.
    fn from_bitmap(bitmap: &Bitmap) -> Self {
        let mut data = bitmap.data().to_vec();
        for px in data.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            if a == 0 {
                px.fill(0);
            } else if a != 255 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Self {
            w: bitmap.width() as usize,
            h: bitmap.height() as usize,
            data,
        }
    }

    /// A premultiplied bitmap from straight pixels.
    fn into_bitmap(self) -> Option<Bitmap> {
        let w = u32::try_from(self.w).ok()?;
        let h = u32::try_from(self.h).ok()?;
        Bitmap::new(w, h, self.premultiplied().data)
    }

    fn premultiplied(mut self) -> Self {
        for px in self.data.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            if a != 255 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * a + 127) / 255) as u8;
                }
            }
        }
        self
    }

    fn straightened(mut self) -> Self {
        for px in self.data.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            if a == 0 {
                px.fill(0);
            } else if a != 255 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        self
    }

    fn px(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.w + x) * 4;
        [
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]
    }

    fn set(&mut self, x: usize, y: usize, px: [u8; 4]) {
        let i = (y * self.w + x) * 4;
        self.data[i..i + 4].copy_from_slice(&px);
    }
}

fn dim(v: i32) -> usize {
    usize::try_from(v).unwrap_or(0)
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// `0..=1` to a byte, rounded (NaN becomes 0).
fn to_byte(v: f64) -> u8 {
    if v.is_nan() {
        return 0;
    }
    (clamp01(v) * 255.0).round() as u8
}

// ---------------------------------------------------------------------------------------------
// Colour filters
// ---------------------------------------------------------------------------------------------

type Rgba = [f64; 4];

fn apply_matrix(px: Rgba, m: [f64; 9]) -> Rgba {
    [
        m[0] * px[0] + m[1] * px[1] + m[2] * px[2],
        m[3] * px[0] + m[4] * px[1] + m[5] * px[2],
        m[6] * px[0] + m[7] * px[1] + m[8] * px[2],
        px[3],
    ]
}

/// One pixel (0..1, not premultiplied) through one filter: the formulas of the CSS Filter Effects
/// spec.
fn apply_filter(mut px: Rgba, filter: &SpriteColorFilter) -> Rgba {
    match filter.kind {
        SpriteFilterKind::Brightness => {
            let a = filter.amount.max(0.0);
            for c in &mut px[..3] {
                *c = clamp01(*c * a);
            }
            px
        }
        SpriteFilterKind::Contrast => {
            let a = filter.amount.max(0.0);
            for c in &mut px[..3] {
                *c = clamp01(a * *c + (0.5 - 0.5 * a));
            }
            px
        }
        SpriteFilterKind::Saturate => {
            let s = filter.amount.max(0.0);
            apply_matrix(
                px,
                [
                    0.213 + 0.787 * s,
                    0.715 - 0.715 * s,
                    0.072 - 0.072 * s,
                    0.213 - 0.213 * s,
                    0.715 + 0.285 * s,
                    0.072 - 0.072 * s,
                    0.213 - 0.213 * s,
                    0.715 - 0.715 * s,
                    0.072 + 0.928 * s,
                ],
            )
        }
        SpriteFilterKind::HueRotate => {
            let rad = filter.amount.to_radians();
            let (s, c) = rad.sin_cos();
            apply_matrix(
                px,
                [
                    0.213 + c * 0.787 - s * 0.213,
                    0.715 - c * 0.715 - s * 0.715,
                    0.072 - c * 0.072 + s * 0.928,
                    0.213 - c * 0.213 + s * 0.143,
                    0.715 + c * 0.285 + s * 0.140,
                    0.072 - c * 0.072 - s * 0.283,
                    0.213 - c * 0.213 - s * 0.787,
                    0.715 - c * 0.715 + s * 0.715,
                    0.072 + c * 0.928 + s * 0.072,
                ],
            )
        }
        SpriteFilterKind::Grayscale => {
            let k = 1.0 - clamp01(filter.amount);
            apply_matrix(
                px,
                [
                    0.2126 + 0.7874 * k,
                    0.7152 - 0.7152 * k,
                    0.0722 - 0.0722 * k,
                    0.2126 - 0.2126 * k,
                    0.7152 + 0.2848 * k,
                    0.0722 - 0.0722 * k,
                    0.2126 - 0.2126 * k,
                    0.7152 - 0.7152 * k,
                    0.0722 + 0.9278 * k,
                ],
            )
        }
        SpriteFilterKind::Sepia => {
            let k = 1.0 - clamp01(filter.amount);
            apply_matrix(
                px,
                [
                    0.393 + 0.607 * k,
                    0.769 - 0.769 * k,
                    0.189 - 0.189 * k,
                    0.349 - 0.349 * k,
                    0.686 + 0.314 * k,
                    0.168 - 0.168 * k,
                    0.272 - 0.272 * k,
                    0.534 - 0.534 * k,
                    0.131 + 0.869 * k,
                ],
            )
        }
        SpriteFilterKind::Invert => {
            let a = clamp01(filter.amount);
            for c in &mut px[..3] {
                *c = a * (1.0 - *c) + (1.0 - a) * *c;
            }
            px
        }
        SpriteFilterKind::Opacity => {
            px[3] *= clamp01(filter.amount);
            px
        }
        // needs the neighbours: see `apply_drop_shadow`
        SpriteFilterKind::DropShadow => px,
    }
}

/// The colour functions of `filters` over every pixel of `image` (straight RGBA).
fn apply_color_filters(image: &mut Raster, filters: &[SpriteColorFilter]) {
    for px in image.data.as_chunks_mut::<4>().0 {
        let mut c: Rgba = [
            f64::from(px[0]) / 255.0,
            f64::from(px[1]) / 255.0,
            f64::from(px[2]) / 255.0,
            f64::from(px[3]) / 255.0,
        ];
        for filter in filters {
            c = apply_filter(c, filter);
            // every filter function of a chain clamps its result, as browsers do: without it
            // saturate(60) overshoots by far and the next filter turns the emote plain red
            for v in &mut c[..3] {
                *v = clamp01(*v);
            }
        }
        px[0] = to_byte(c[0]);
        px[1] = to_byte(c[1]);
        px[2] = to_byte(c[2]);
        px[3] = to_byte(c[3]);
    }
}

// ---------------------------------------------------------------------------------------------
// Blur and drop shadow
// ---------------------------------------------------------------------------------------------

/// One pass of a box blur over every channel (premultiplied; outside of the image is
/// transparent).
fn blur_pass(image: &mut Raster, radius: usize, horizontal: bool) {
    let (length, lines) = if horizontal {
        (image.w, image.h)
    } else {
        (image.h, image.w)
    };
    let window = 2 * radius + 1;
    let mut input = vec![[0usize; 4]; length];
    let index = |line: usize, i: usize| {
        let (x, y) = if horizontal { (i, line) } else { (line, i) };
        (y * image.w + x) * 4
    };
    for line in 0..lines {
        for (i, slot) in input.iter_mut().enumerate() {
            let at = index(line, i);
            for (c, v) in slot.iter_mut().enumerate() {
                *v = usize::from(image.data[at + c]);
            }
        }
        let mut sum = [0usize; 4];
        for slot in input.iter().take(radius + 1) {
            for (s, v) in sum.iter_mut().zip(slot) {
                *s += v;
            }
        }
        for i in 0..length {
            let at = index(line, i);
            for (c, s) in sum.iter().enumerate() {
                image.data[at + c] = (s / window).min(255) as u8;
            }
            if i >= radius {
                for (s, v) in sum.iter_mut().zip(&input[i - radius]) {
                    *s -= v;
                }
            }
            let entering = i + radius + 1;
            if entering < length {
                for (s, v) in sum.iter_mut().zip(&input[entering]) {
                    *s += v;
                }
            }
        }
    }
}

/// A gaussian blur of standard deviation `sigma`, as three box blurs (premultiplied pixels).
fn blur_image(image: &mut Raster, sigma: f64) {
    // `!(...)` also catches NaN
    if sigma.is_nan() || sigma < 0.3 || image.w == 0 || image.h == 0 {
        return;
    }
    // a blur wider than the picture changes nothing a smaller one does not
    let sigma = sigma.min(image.w.max(image.h) as f64);
    let radius = ((sigma - 0.5).round() as usize).max(1);
    for _ in 0..3 {
        blur_pass(image, radius, true);
        blur_pass(image, radius, false);
    }
}

fn sample(src: &Raster, x: i64, y: i64) -> [f32; 4] {
    if x < 0 || y < 0 || x >= src.w as i64 || y >= src.h as i64 {
        return [0.0; 4];
    }
    let i = (y as usize * src.w + x as usize) * 4;
    [
        f32::from(src.data[i]),
        f32::from(src.data[i + 1]),
        f32::from(src.data[i + 2]),
        f32::from(src.data[i + 3]),
    ]
}

/// Draws the premultiplied `src` over the premultiplied `dst`, mapped by the CSS-style matrix
/// `m` (`x' = a x + c y + e`, `y' = b x + d y + f`), with bilinear filtering. What lies outside of
/// `src` is transparent, so its edges are smooth.
fn draw_affine(dst: &mut Raster, src: &Raster, m: [f64; 6], opacity: f64) {
    let [a, b, c, d, e, f] = m;
    let det = a * d - b * c;
    if !det.is_finite() || det.abs() < 1e-12 || src.w == 0 || src.h == 0 || dst.w == 0 {
        return;
    }
    if !m.iter().all(|v| v.is_finite()) || opacity.is_nan() {
        return;
    }
    let opacity = clamp01(opacity) as f32;
    if opacity <= 0.0 {
        return;
    }

    let (sw, sh) = (src.w as f64, src.h as f64);
    let corners = [(0.0, 0.0), (sw, 0.0), (0.0, sh), (sw, sh)]
        .map(|(x, y)| (a * x + c * y + e, b * x + d * y + f));
    let min_x = corners.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let max_x = corners
        .iter()
        .map(|p| p.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = corners.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let max_y = corners
        .iter()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let x0 = (min_x.floor() - 1.0).clamp(0.0, dst.w as f64) as usize;
    let x1 = (max_x.ceil() + 1.0).clamp(0.0, dst.w as f64) as usize;
    let y0 = (min_y.floor() - 1.0).clamp(0.0, dst.h as f64) as usize;
    let y1 = (max_y.ceil() + 1.0).clamp(0.0, dst.h as f64) as usize;

    for y in y0..y1 {
        for x in x0..x1 {
            let px = x as f64 + 0.5 - e;
            let py = y as f64 + 0.5 - f;
            let u = (d * px - c * py) / det - 0.5;
            let v = (-b * px + a * py) / det - 0.5;
            if u < -2.0 || v < -2.0 || u > sw + 1.0 || v > sh + 1.0 {
                continue;
            }
            let (fu, fv) = (u.floor(), v.floor());
            let (tx, ty) = ((u - fu) as f32, (v - fv) as f32);
            let (ix, iy) = (fu as i64, fv as i64);
            let p00 = sample(src, ix, iy);
            let p10 = sample(src, ix + 1, iy);
            let p01 = sample(src, ix, iy + 1);
            let p11 = sample(src, ix + 1, iy + 1);
            let mut s = [0.0f32; 4];
            for (k, v) in s.iter_mut().enumerate() {
                let top = p00[k] + (p10[k] - p00[k]) * tx;
                let bottom = p01[k] + (p11[k] - p01[k]) * tx;
                *v = (top + (bottom - top) * ty) * opacity;
            }
            if s[3] <= 0.0 {
                continue;
            }
            let inv = 1.0 - s[3] / 255.0;
            let at = (y * dst.w + x) * 4;
            for (v, d) in s.iter().zip(&mut dst.data[at..at + 4]) {
                let out = v + f32::from(*d) * inv;
                *d = out.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// `drop-shadow()`: the image's silhouette in the shadow's colour, moved and blurred, with the
/// image on top. The image must have room for the glow (the result has its size). Straight pixels
/// in and out.
fn apply_drop_shadow(image: &Raster, filter: &SpriteColorFilter) -> Raster {
    let mut shadow = Raster::transparent(image.w, image.h);
    let c = filter.shadow_rgba;
    for y in 0..image.h {
        for x in 0..image.w {
            let a = f64::from(image.px(x, y)[3]) / 255.0 * clamp01(c[3]);
            if a <= 0.0 {
                continue;
            }
            shadow.set(
                x,
                y,
                [
                    to_byte(c[0] / 255.0 * a),
                    to_byte(c[1] / 255.0 * a),
                    to_byte(c[2] / 255.0 * a),
                    to_byte(a),
                ],
            );
        }
    }
    blur_image(&mut shadow, filter.shadow_blur / 2.0);

    let mut result = Raster::transparent(image.w, image.h);
    draw_affine(
        &mut result,
        &shadow,
        [1.0, 0.0, 0.0, 1.0, filter.shadow_x, filter.shadow_y],
        1.0,
    );
    let top = image.clone().premultiplied();
    draw_affine(&mut result, &top, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 1.0);
    result.straightened()
}

/// A filter chain over straight pixels: runs of colour functions are applied per pixel, each
/// `drop-shadow()` needs the neighbours and is applied on its own.
fn filter_raster(image: &Raster, filters: &[SpriteColorFilter]) -> Raster {
    let mut out = image.clone();
    let mut i = 0;
    while i < filters.len() {
        if filters[i].kind == SpriteFilterKind::DropShadow {
            out = apply_drop_shadow(&out, &filters[i]);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < filters.len() && filters[j].kind != SpriteFilterKind::DropShadow {
            j += 1;
        }
        apply_color_filters(&mut out, &filters[i..j]);
        i = j;
    }
    out
}

/// Applies a filter chain to a bitmap (C++ `applySpriteFilters`).
#[must_use]
pub fn apply_sprite_filters(image: &Bitmap, filters: &[SpriteColorFilter]) -> Bitmap {
    filter_raster(&Raster::from_bitmap(image), filters)
        .into_bitmap()
        .unwrap_or_else(|| image.clone())
}

// ---------------------------------------------------------------------------------------------
// Frames, padding, poses
// ---------------------------------------------------------------------------------------------

/// The `w` x `h` area of `source` (straight pixels) at (`ox`, `oy`). What lies outside of the sheet
/// is transparent, unless the sheet repeats in that direction: then it's the other end of the
/// sheet, like a CSS background that is `repeat`ed.
fn copy_frame(
    source: &Raster,
    ox: i32,
    oy: i32,
    w: usize,
    h: usize,
    tile_x: bool,
    tile_y: bool,
) -> Raster {
    let mut out = Raster::transparent(w, h);
    if source.w == 0 || source.h == 0 {
        return out;
    }
    let (sw, sh) = (source.w as i64, source.h as i64);
    for y in 0..h {
        let mut sy = i64::from(oy) + y as i64;
        if tile_y {
            sy = sy.rem_euclid(sh);
        } else if sy < 0 || sy >= sh {
            continue;
        }
        for x in 0..w {
            let mut sx = i64::from(ox) + x as i64;
            if tile_x {
                sx = sx.rem_euclid(sw);
            } else if sx < 0 || sx >= sw {
                continue;
            }
            out.set(x, y, source.px(sx as usize, sy as usize));
        }
    }
    out
}

/// `frame` on a transparent image that is `margin` pixels bigger on every side.
fn pad_raster(frame: &Raster, margin: usize) -> Raster {
    if margin == 0 {
        return frame.clone();
    }
    let mut out = Raster::transparent(frame.w + 2 * margin, frame.h + 2 * margin);
    for y in 0..frame.h {
        for x in 0..frame.w {
            out.set(x + margin, y + margin, frame.px(x, y));
        }
    }
    out
}

/// `frame` on a transparent image that is `margin` pixels bigger on every side (C++
/// `padSpriteFrame`). Returns the frame itself if `margin` is 0 or less.
#[must_use]
pub fn pad_sprite_frame(frame: &Bitmap, margin: i32) -> Bitmap {
    if margin <= 0 {
        return frame.clone();
    }
    pad_raster(&Raster::from_bitmap(frame), dim(margin))
        .into_bitmap()
        .unwrap_or_else(|| frame.clone())
}

/// Whether the point is inside the polygon (even-odd rule, like `QPainterPath`'s default).
fn inside_polygon(poly: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Keeps what lies inside `poly` of the premultiplied image, with smooth edges (4x4 samples per
/// pixel).
fn clip_to_polygon(image: &mut Raster, poly: &[(f64, f64)]) {
    if poly.len() < 3 {
        return;
    }
    const N: usize = 4;
    for y in 0..image.h {
        for x in 0..image.w {
            let mut hits = 0u32;
            for sy in 0..N {
                for sx in 0..N {
                    let px = x as f64 + (sx as f64 + 0.5) / N as f64;
                    let py = y as f64 + (sy as f64 + 0.5) / N as f64;
                    if inside_polygon(poly, px, py) {
                        hits += 1;
                    }
                }
            }
            if hits == (N * N) as u32 {
                continue;
            }
            let at = (y * image.w + x) * 4;
            for c in &mut image.data[at..at + 4] {
                *c = ((u32::from(*c) * hits + (N * N) as u32 / 2) / (N * N) as u32) as u8;
            }
        }
    }
}

/// Draws `pose` on `frame` (straight pixels): filters, clip, opacity, transform. `pad` is the
/// number of transparent pixels around the frame (the glow margin); the pose is still laid out
/// against the unpadded frame.
fn pose_raster(frame: &Raster, pose: &SpritePose, pad: usize) -> Raster {
    let filtered = filter_raster(frame, &pose.filters);
    if pose.is_identity() {
        return filtered;
    }
    let mut premul = filtered.premultiplied();
    if pose.clip.len() >= 3 {
        // the polygon is in the element's own coordinates, so it is cut before the transform
        let p = pad as f64;
        let poly: Vec<(f64, f64)> = pose.clip.iter().map(|&(x, y)| (x + p, y + p)).collect();
        clip_to_polygon(&mut premul, &poly);
    }
    // the matrix is in frame pixels; the image has `pad` more on each side:
    // p' = M (p - pad) + pad
    let m = pose.matrix;
    let p = pad as f64;
    let matrix = [
        m[0],
        m[1],
        m[2],
        m[3],
        m[4] + p - (m[0] * p + m[2] * p),
        m[5] + p - (m[1] * p + m[3] * p),
    ];
    let mut out = Raster::transparent(premul.w, premul.h);
    draw_affine(&mut out, &premul, matrix, pose.opacity);
    out.straightened()
}

/// Draws `pose` on `frame` (C++ `applySpritePose`): filters, clip, opacity, transform. The result
/// has the size of `frame`.
///
/// `pad`: `frame` has this many transparent pixels on every side (the glow margin); the pose is
/// still laid out against the unpadded frame.
#[must_use]
pub fn apply_sprite_pose(frame: &Bitmap, pose: &SpritePose, pad: i32) -> Bitmap {
    pose_raster(&Raster::from_bitmap(frame), pose, dim(pad))
        .into_bitmap()
        .unwrap_or_else(|| frame.clone())
}

// ---------------------------------------------------------------------------------------------
// Slicing
// ---------------------------------------------------------------------------------------------

/// Copies `src` onto `dst` at (`ox`, `oy`); what falls outside of `dst` is lost. Both straight.
/// Used where the destination is transparent, so source-over and copy are the same.
fn blit(dst: &mut Raster, src: &Raster, ox: i32, oy: i32) {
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
            dst.set(tx as usize, ty as usize, src.px(x, y));
        }
    }
}

fn warn_no_text_renderer() {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !WARNED.swap(true, Ordering::Relaxed) {
        tracing::warn!("sprite sheet: no text renderer is installed, overlay text is left out");
    }
}

/// Cuts the frames of `spec` out of `sheet` and applies its filters (C++ `sliceSpriteSheet`).
///
/// Returns nothing if the spec is invalid or the sheet is empty. If all the frames together would
/// need more than `max_bytes` of memory, only the first frame is returned (a static image is
/// better than none). If even one frame is bigger than `max_bytes`, nothing is returned (the C++
/// version builds it anyway; the size comes from a stylesheet).
///
/// For a spec that `plays_once()`, one more frame is returned after the frames of `offsets`: the
/// one the animation rests on (duration 0). It is missing if only the first frame was returned
/// because of `max_bytes`.
///
/// Every frame takes at least 20 ms: that is the resolution of the animation clock, and anything
/// faster would just be dropped frames.
///
/// A spec with image layers is one frame: the sheet put through the layers (and the mask).
///
/// Overlay text is left out (their shadows are drawn); use [`slice_sprite_sheet_with`] to draw
/// it.
#[must_use]
pub fn slice_sprite_sheet(
    sheet: &Bitmap,
    spec: &SpriteSheetSpec,
    max_bytes: u64,
) -> Vec<SpriteFrame> {
    slice_sprite_sheet_with(sheet, spec, max_bytes, None)
}

/// [`slice_sprite_sheet`] with the renderer that draws the text of the overlays.
#[must_use]
pub fn slice_sprite_sheet_with(
    sheet: &Bitmap,
    spec: &SpriteSheetSpec,
    max_bytes: u64,
    text: Option<&dyn OverlayTextRenderer>,
) -> Vec<SpriteFrame> {
    let mut out = Vec::new();
    if sheet.is_empty() || !spec.is_valid() {
        return out;
    }
    if spec.has_image_layers() {
        if let Some(image) = compose_image_layers_bitmap(sheet, spec) {
            out.push(SpriteFrame {
                image,
                duration_ms: 0,
            });
        }
        return out;
    }
    if text.is_none() && overlay::needs_text_renderer(spec) {
        warn_no_text_renderer();
    }

    let source = Raster::from_bitmap(sheet);
    let frame_w = dim(spec.frame_size.w);
    let frame_h = dim(spec.frame_size.h);
    let pad = if spec.canvas_size.is_empty() {
        dim(spec.glow_margin)
    } else {
        0
    };
    let (out_w, out_h) = if spec.canvas_size.is_empty() {
        (
            frame_w as u64 + 2 * pad as u64,
            frame_h as u64 + 2 * pad as u64,
        )
    } else {
        (
            dim(spec.canvas_size.w) as u64,
            dim(spec.canvas_size.h) as u64,
        )
    };
    let frame_bytes = out_w * out_h * 4;
    // the cut-out area can be bigger than the canvas only with `canvas_from_sheet`, where it is
    // the canvas
    if frame_bytes == 0 || frame_bytes > max_bytes || frame_bytes > u64::from(u32::MAX) {
        return out;
    }

    let mut count = spec.offsets.len();
    let mut add_rest = spec.plays_once();
    if frame_bytes.saturating_mul(count as u64 + u64::from(add_rest)) > max_bytes {
        count = 1;
        add_rest = false;
    }

    let finish = |mut frame: Raster,
                  pose: Option<&SpritePose>,
                  overlays: Option<&[SpriteOverlay]>|
     -> Raster {
        if pad > 0 {
            frame = pad_raster(&frame, pad);
        }
        if let Some(pose) = pose {
            frame = pose_raster(&frame, pose, pad);
        } else if !spec.filters.is_empty() {
            frame = filter_raster(&frame, &spec.filters);
        }
        overlay::compose_frame(frame, spec, overlays, text)
    };

    for i in 0..count {
        let offset = spec.offsets[i];
        let frame = if spec.canvas_from_sheet {
            copy_frame(
                &source,
                offset.x.saturating_sub(spec.canvas_image_pos.x),
                offset.y.saturating_sub(spec.canvas_image_pos.y),
                dim(spec.canvas_size.w),
                dim(spec.canvas_size.h),
                spec.tile_x,
                spec.tile_y,
            )
        } else {
            copy_frame(
                &source,
                offset.x,
                offset.y,
                frame_w,
                frame_h,
                spec.tile_x,
                spec.tile_y,
            )
        };
        let overlays = if spec.overlays.is_empty() {
            None
        } else {
            spec.overlays.get(i).map(Vec::as_slice)
        };
        let frame = finish(frame, spec.has_poses().then(|| &spec.poses[i]), overlays);
        let duration_ms = if count > 1 {
            u32::try_from(MIN_FRAME_DURATION_MS.max(spec.durations_ms[i])).unwrap_or(0)
        } else {
            0
        };
        if let Some(image) = frame.into_bitmap() {
            out.push(SpriteFrame { image, duration_ms });
        }
    }

    if add_rest {
        let mut rest = copy_frame(
            &source,
            spec.rest_offset.x,
            spec.rest_offset.y,
            frame_w,
            frame_h,
            spec.tile_x,
            spec.tile_y,
        );
        if spec.canvas_from_sheet {
            // at rest the box is the emote's own: no overhang
            let mut canvas = Raster::transparent(dim(spec.canvas_size.w), dim(spec.canvas_size.h));
            blit(
                &mut canvas,
                &rest,
                spec.canvas_image_pos.x,
                spec.canvas_image_pos.y,
            );
            rest = canvas;
        }
        let rest_overlays = (!spec.overlays.is_empty()).then_some(spec.rest_overlays.as_slice());
        let rest = finish(
            rest,
            spec.has_poses().then_some(&spec.rest_pose),
            rest_overlays,
        );
        if let Some(image) = rest.into_bitmap() {
            out.push(SpriteFrame {
                image,
                duration_ms: 0,
            });
        }
    }
    out
}
